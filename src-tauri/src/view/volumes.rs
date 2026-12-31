//! The volume of each integration point, for runs that do not give it: the weight of the point times
//! the determinant of the Jacobian, before any displacement.
//!
//! Only the shares within an element matter, for the mean of its points. A mirrored element has a
//! negative determinant at all points, and the same shares. That also covers the two orders in which
//! files count the nodes of a wedge.

use rayon::prelude::*;
use std::sync::Arc;

use super::index::{At, Cells, Field, Mesh, Number, Results, Shape};
use super::recovery::ABOVE_ROUNDING;
use crate::elements::{Element, Rule, MOST_NODES};

/// Integration points whose shares are kept, 200 MB. A larger mesh has plain means: its first picture
/// would take several times as long, and much more memory.
pub(super) const MOST_SHARES: usize = 50_000_000;
/// Shares that differ less count as equal. The mean then changes less than a 32 bit number shows.
const EQUAL: f64 = 1e-7;

type Point = [f64; 3];

/// The shares of the integration points in the volume of their element.
#[derive(Debug)]
pub(super) struct Shares {
    /// Integration points in each element.
    count: usize,
    /// Element, then point. `None` when the points of every element have equal shares.
    pub(super) of_points: Option<Vec<f32>>,
    /// Elements without usable volumes. Their shares are equal, which gives the plain mean.
    pub(super) unknown: usize,
}

/// What the volumes of one entry of the mesh need.
struct Kind {
    nodes: usize,
    weights: Vec<f64>,
    /// Derivatives of the shape functions, by point and node.
    slopes: Vec<[Point; MOST_NODES]>,
}

impl Kind {
    /// `None` where the integration points are not known.
    fn of(cells: &Cells, count: usize) -> Option<Self> {
        let points = Rule::of(cells.vtk_type, count, cells.point_order.as_deref())?.points;
        let element = Element::of(cells.vtk_type)?;
        let slopes = |at: Point| {
            let mut all = [[0.0; 3]; MOST_NODES];
            let slopes = element.slopes(at);
            all[..slopes.len()].copy_from_slice(&slopes);
            all
        };
        Some(Self {
            nodes: element.nodes.len(),
            weights: points.iter().map(|point| point.weight).collect(),
            slopes: points.iter().map(|point| slopes(point.at)).collect(),
        })
    }

    /// The shares of the points of an element. `false` when they cannot be trusted: a determinant
    /// that is zero, not a number or lost in the rounding of the coordinates, or one that changes
    /// its sign, as in an element that is folded.
    fn shares(&self, places: &[Point], rounding: f64, shares: &mut [f32]) -> bool {
        let mut volumes = [0.0; 27];
        let volumes = &mut volumes[..self.weights.len()];
        let mut whole = 0.0;
        let far = places
            .iter()
            .flatten()
            .fold(0.0, |far: f64, x| far.max(x.abs()));
        for ((volume, weight), slopes) in volumes.iter_mut().zip(&self.weights).zip(&self.slopes) {
            // Derivatives of the place by each reference coordinate.
            let mut by = [[0.0; 3]; 3];
            for (slope, place) in slopes[..self.nodes].iter().zip(places) {
                for (by, slope) in by.iter_mut().zip(slope) {
                    for (by, x) in by.iter_mut().zip(place) {
                        *by += slope * x;
                    }
                }
            }
            let sides = [
                cross(by[1], by[2]),
                cross(by[2], by[0]),
                cross(by[0], by[1]),
            ];
            let size = dot(by[0], sides[0]);
            let area = sides
                .iter()
                .map(|side| dot(*side, *side))
                .fold(0.0, f64::max)
                .sqrt();
            // So written that something that is not a number ends here too.
            let is_sure = size.abs() > ABOVE_ROUNDING * rounding * far * area;
            if !is_sure || size * whole < 0.0 {
                return false;
            }
            *volume = weight * size;
            whole += *volume;
        }
        for (share, volume) in shares.iter_mut().zip(volumes) {
            *share = (*volume / whole) as f32;
        }
        whole.is_finite()
    }
}

/// The nodes of an element as places in a table; `None` when one is not there.
fn places_of<T: Copy + Into<f64>>(nodes: &[f64], places: &[[T; 3]]) -> Option<[Point; MOST_NODES]> {
    let mut own = [[0.0; 3]; MOST_NODES];
    for (own, node) in own.iter_mut().zip(nodes) {
        *own = places
            .get(*node as usize)
            .filter(|_| *node >= 0.0)?
            .map(Into::into);
    }
    Some(own)
}

impl Results {
    /// Whether Studio computes the volumes of the points of a field. Those of the run come first.
    fn computed<'a>(&'a self, field: &Field) -> Option<(&'a Mesh, usize)> {
        let Shape::Mesh(mesh) = &self.shape else {
            return None;
        };
        if field.at != At::Point || self.volumes(field).is_some() {
            return None;
        }
        let count = field.values.shape[1];
        let is_known = mesh.cells.iter().any(|cells| cells.rule(count).is_some());
        let fits = mesh.element_count().saturating_mul(count) <= MOST_SHARES;
        (count > 1 && is_known && fits).then_some((mesh, count))
    }

    /// The shares of the points of a field, when Studio computes them. They are kept, as all steps
    /// have the same.
    pub(super) fn shares(&self, field: &Field) -> Result<Option<Arc<Shares>>, String> {
        let Some((mesh, count)) = self.computed(field) else {
            return Ok(None);
        };
        // Locked during the work, so that a second question waits for the first.
        let mut last = self.shares.lock().unwrap_or_else(|gone| gone.into_inner());
        if let Some(last) = last.as_ref().filter(|last| last.count == count) {
            return Ok(Some(last.clone()));
        }
        // Both together would need twice the memory.
        *last = None;
        let shares = Arc::new(match mesh.points.dtype {
            Number::Float32 => self.find_shares(mesh, count, |x| x as f32)?,
            _ => self.find_shares(mesh, count, |x| x)?,
        });
        *last = Some(shares.clone());
        Ok(Some(shares))
    }

    /// `kept` makes a coordinate as short as it is in the file.
    fn find_shares<T: Copy + Into<f64> + Send + Sync>(
        &self,
        mesh: &Mesh,
        count: usize,
        kept: impl Fn(f64) -> T + Sync,
    ) -> Result<Shares, String> {
        self.check(&mesh.points)?;
        let mut places: Vec<[T; 3]> = Vec::with_capacity(mesh.node_count());
        self.for_each_piece(&mesh.points, 3, |numbers| {
            let rows = numbers.par_chunks_exact(3);
            places.par_extend(rows.map(|p| [p[0], p[1], p[2]].map(&kept)));
            Ok(())
        })?;
        let rounding = mesh.rounding();
        let equal = 1.0 / count as f32;
        let is_equal = |share: &f32| f64::from((share - equal).abs()) < EQUAL;
        // Made with the first shares that are not equal: many meshes have none.
        let mut of_points: Option<Vec<f32>> = None;
        let mut own = Vec::new();
        let (mut first, mut unknown) = (0, 0);
        for cells in &mesh.cells {
            let [elements, width] = cells.nodes.shape[..] else {
                continue;
            };
            let Some(kind) = Kind::of(cells, count) else {
                unknown += elements;
                first += elements * count;
                continue;
            };
            self.for_each_piece(&cells.nodes, width, |numbers| {
                own.resize(numbers.len() / width * count, equal);
                let elements = own
                    .par_chunks_exact_mut(count)
                    .zip(numbers.par_chunks_exact(width));
                unknown += elements
                    .filter_map(|(shares, nodes)| {
                        let is_sure = places_of(nodes, &places)
                            .is_some_and(|own| kind.shares(&own[..width], rounding, shares));
                        if !is_sure {
                            shares.fill(equal);
                        }
                        (!is_sure).then_some(())
                    })
                    .count();
                if of_points.is_some() || !own.par_iter().all(is_equal) {
                    let all =
                        of_points.get_or_insert_with(|| vec![equal; mesh.element_count() * count]);
                    all[first..first + own.len()].copy_from_slice(&own);
                }
                first += own.len();
                Ok(())
            })?;
        }
        Ok(Shares {
            count,
            of_points,
            unknown,
        })
    }

    /// The shares of the points of one element, read for it alone. `None` when it has a plain mean.
    pub(super) fn shares_of(
        &self,
        field: &Field,
        element: usize,
    ) -> Result<Option<Vec<f64>>, String> {
        let Some((mesh, count)) = self.computed(field) else {
            return Ok(None);
        };
        let mut row = element;
        let mut entries = mesh.cells.iter();
        let cells = entries.find(|cells| {
            let elements = cells.nodes.shape[0];
            let is_here = row < elements;
            row -= if is_here { 0 } else { elements };
            is_here
        });
        let Some((cells, kind)) = cells.and_then(|cells| Some((cells, Kind::of(cells, count)?)))
        else {
            return Ok(None);
        };
        let mut nodes = Vec::new();
        let first = std::iter::once(row * kind.nodes);
        self.read_part(&cells.nodes, first, kind.nodes, |own| {
            nodes.extend_from_slice(own)
        })?;
        let is_there = |node: &f64| *node >= 0.0 && *node < mesh.node_count() as f64;
        if !nodes.iter().all(is_there) {
            return Ok(None);
        }
        let mut places = Vec::new();
        let rows = nodes.iter().map(|node| 3 * *node as usize);
        self.read_part(&mesh.points, rows, 3, |p| places.push([p[0], p[1], p[2]]))?;
        let mut shares = vec![0.0; count];
        let is_sure = kind.shares(&places, mesh.rounding(), &mut shares);
        Ok(is_sure.then(|| shares.into_iter().map(f64::from).collect()))
    }
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
