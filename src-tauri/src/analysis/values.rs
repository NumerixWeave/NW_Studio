//! What the analyses read of a run: the values of a field at some places, what is still there, and
//! volumes. Nothing here keeps more than one number for each node, element or integration point.

use rayon::prelude::*;

use super::body::AtPoint;
use super::selection::Kind;
use crate::elements::{Element, Rule};
use crate::view::field::{Over, Reduce};
use crate::view::index::{Array, At, Field, Mesh, Results, Shape};

/// One place read alone takes as long as this many in a row, about.
const ALONE: usize = 1000;

/// The nodes, elements or cells that count.
pub enum Which {
    All,
    Marked(Vec<bool>),
    /// So few that each is read alone. They rise.
    Few(Vec<usize>),
}

impl Which {
    pub fn of(marks: Vec<bool>) -> Self {
        let count = marks.par_iter().filter(|is_in| **is_in).count();
        if count.saturating_mul(ALONE) >= marks.len() {
            return Self::Marked(marks);
        }
        let all = marks.iter().enumerate();
        Self::Few(all.filter(|(_, is_in)| **is_in).map(|(n, _)| n).collect())
    }

    pub fn has(&self, number: usize) -> bool {
        match self {
            Self::All => true,
            Self::Marked(marks) => marks[number],
            Self::Few(numbers) => numbers.binary_search(&number).is_ok(),
        }
    }
}

/// A limit for the values of a field. A typed 20.1 is not what 32 bits have for it, and a mean is
/// rounded too, so values that equal the limit in seven digits lie on it: neither above nor below.
/// Whole numbers have no rounding.
#[derive(Clone, Copy)]
pub struct Limit {
    low: f64,
    high: f64,
}

impl Limit {
    pub fn new(limit: f64, field: &Field) -> Self {
        let near = match field.values.dtype.is_whole() {
            true => 0.0,
            false => f64::from(f32::EPSILON) * limit.abs(),
        };
        Self {
            low: limit - near,
            high: limit + near,
        }
    }

    pub fn is_exceeded_by(self, x: f64) -> bool {
        x > self.high
    }

    pub fn is_above(self, x: f64) -> bool {
        x < self.low
    }
}

/// Hands over the number of each place that counts, and the value that it has in the picture, with all
/// digits. The numbers rise.
pub fn for_each_value(
    results: &Results,
    step: u64,
    name: &str,
    (reduce, over): (Reduce, Over),
    which: &Which,
    mut take: impl FnMut(usize, f64),
) -> Result<(), String> {
    let grid = match &results.shape {
        Shape::Grid(grid) => Some(grid.shape),
        Shape::Mesh(_) => None,
    };
    if let Which::Few(numbers) = which {
        for number in numbers {
            results.go_on()?;
            let place = match grid {
                Some([_, ny, nz]) => vec![number / nz / ny, number / nz % ny, number % nz],
                None => vec![*number],
            };
            let probe = results.probe(step, name, reduce, &place)?;
            take(*number, probe.shown(over));
        }
        return Ok(());
    }
    if let Some([nx, ny, nz]) = grid {
        for x in 0..nx {
            results.go_on()?;
            // y runs fastest in a layer across x, and z in the numbers of the cells.
            let layer = results.exact_slice(step, name, reduce, 0, x)?;
            for (at, number) in ((x * ny * nz)..).enumerate().take(ny * nz) {
                if which.has(number) {
                    take(number, layer[at / nz + ny * (at % nz)]);
                }
            }
        }
        return Ok(());
    }
    let values = results.exact_values(step, name, (reduce, over))?;
    for (number, value) in values.into_iter().enumerate() {
        if which.has(number) {
            take(number, value);
        }
    }
    Ok(())
}

/// Bytes of an array. One that is too large for a file is refused when it is read.
pub fn length_of(array: &Array) -> u64 {
    array.length().unwrap_or(0) as u64
}

/// Bytes that [`for_each_value`] reads in a step, about.
pub fn bytes_of(results: &Results, step: u64, name: &str, which: &Which) -> Result<u64, String> {
    let field = results.field(step, name)?;
    let whole = length_of(&field.values);
    Ok(match which {
        Which::Few(numbers) => {
            let places: usize = match field.at {
                At::Cell => field.values.shape[..3].iter().product(),
                _ => field.values.shape[0],
            };
            whole / places as u64 * numbers.len() as u64
        }
        _ => whole,
    })
}

/// Hands over the number and the nodes of each element.
pub fn for_each_element(
    results: &Results,
    mesh: &Mesh,
    mut take: impl FnMut(usize, &[u32]),
) -> Result<(), String> {
    let count = mesh.node_count() as f64;
    let mut number = 0;
    let mut nodes = Vec::new();
    for cells in &mesh.cells {
        let width = cells.nodes.shape[1];
        results.for_each_piece(&cells.nodes, width, |piece| {
            if !piece.par_iter().all(|node| *node >= 0.0 && *node < count) {
                return Err("The elements of this mesh name a node that is not there.".into());
            }
            nodes.clear();
            nodes.par_extend(piece.par_iter().map(|node| *node as u32));
            for own in nodes.chunks_exact(width) {
                take(number, own);
                number += 1;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// The numbers of the elements that have a node.
pub fn elements_with(results: &Results, mesh: &Mesh, node: usize) -> Result<Vec<usize>, String> {
    let mut found = Vec::new();
    for_each_element(results, mesh, |element, nodes| {
        if nodes.contains(&(node as u32)) {
            found.push(element);
        }
    })?;
    Ok(found)
}

/// The nodes that at least one of the marked elements has.
pub fn nodes_of(results: &Results, mesh: &Mesh, elements: &[bool]) -> Result<Vec<bool>, String> {
    let mut marks = vec![false; mesh.node_count()];
    for_each_element(results, mesh, |element, nodes| {
        if elements[element] {
            for node in nodes {
                marks[*node as usize] = true;
            }
        }
    })?;
    Ok(marks)
}

/// The nodes or elements that the run has not taken out by a step. `None` where it does not say so, or
/// where all are there. A node goes with the last of its elements, so one that has none stays.
pub fn alive(results: &Results, step: u64, of: Kind) -> Result<Option<Vec<bool>>, String> {
    let Shape::Mesh(mesh) = &results.shape else {
        return Ok(None);
    };
    let elements = results.alive(step)?.filter(|alive| alive.contains(&false));
    let (Some(elements), Kind::Nodes) = (&elements, of) else {
        return Ok(elements);
    };
    let mut is_left = vec![false; mesh.node_count()];
    let mut has_gone = vec![false; mesh.node_count()];
    for_each_element(results, mesh, |element, nodes| {
        let marks = match elements[element] {
            true => &mut is_left,
            false => &mut has_gone,
        };
        for node in nodes {
            marks[*node as usize] = true;
        }
    })?;
    for (is_left, has_gone) in is_left.iter_mut().zip(has_gone) {
        *is_left |= !has_gone;
    }
    Ok(Some(is_left))
}

/// The volumes of the elements before any displacement, zero for one that does not count. The error is
/// the reason why there are none.
pub fn volumes(results: &Results, mesh: &Mesh, which: &Which) -> Result<Vec<f32>, String> {
    let elements = if let Some(array) = &mesh.point_volumes {
        let points = array.shape[1];
        let mut volumes = Vec::with_capacity(mesh.element_count());
        results.for_each_piece(array, points, |numbers| {
            let elements = numbers.par_chunks_exact(points);
            volumes.par_extend(elements.map(|own| own.iter().sum::<f64>() as f32));
            Ok(())
        })?;
        volumes
    } else {
        // Any rule has the volume; the one with the most points is exact for the most shapes.
        let most = |vtk_type: u8| {
            let mut counts = [27, 8, 6, 4, 1].into_iter();
            counts.find_map(|count| Rule::of_shape(vtk_type, count))
        };
        let rules = mesh.cells.iter().map(|cells| most(cells.vtk_type));
        let rules = (rules.collect::<Option<Vec<_>>>())
            .ok_or("Studio does not know the volume of the elements in this mesh")?;
        from_shape(results, mesh, which, &rules)?
    };
    let is_volume = |x: &f32| x.is_finite() && *x > 0.0;
    let all = elements.par_iter().enumerate();
    match all.all(|(element, volume)| !which.has(element) || is_volume(volume)) {
        true => Ok(elements),
        false => Err("some of the elements have no usable volume".into()),
    }
}

/// Volumes from the shape of the elements, with a rule for each entry of the mesh. Zero for an element
/// that does not count, and not a number for one that is flat or folded.
fn from_shape(
    results: &Results,
    mesh: &Mesh,
    which: &Which,
    rules: &[Rule],
) -> Result<Vec<f32>, String> {
    let places = results.points(mesh)?;
    let mut volumes = Vec::with_capacity(mesh.element_count());
    for (cells, rule) in mesh.cells.iter().zip(rules) {
        let element = Element::of(cells.vtk_type).ok_or("This element is not known.")?;
        let count = cells.nodes.shape[1];
        results.for_each_piece(&cells.nodes, count, |nodes| {
            let first = volumes.len();
            volumes.resize(first + nodes.len() / count, 0.0);
            let elements = volumes[first..].par_iter_mut();
            let elements = elements.zip(nodes.par_chunks_exact(count)).enumerate();
            elements.for_each(|(row, (volume, nodes))| {
                if !which.has(first + row) {
                    return;
                }
                let own = nodes
                    .iter()
                    .map(|node| Some(places.get(*node as usize)?.map(f64::from)));
                let own = own.collect::<Option<Vec<_>>>();
                let found = own.and_then(|own| volume_of(element, rule, &own));
                *volume = found.map_or(f32::NAN, |found| found as f32);
            });
            Ok(())
        })?;
    }
    Ok(volumes)
}

/// `None` for an element that is flat or folded.
fn volume_of(element: &Element, rule: &Rule, places: &[[f64; 3]]) -> Option<f64> {
    let volumes = rule
        .points
        .iter()
        .map(|point| Some(AtPoint::new(element, point, places)?.volume))
        .collect::<Option<Vec<_>>>()?;
    // A mirrored element has only negative ones.
    let is_even = volumes.windows(2).all(|two| two[0] * two[1] > 0.0);
    is_even.then(|| volumes.iter().sum::<f64>().abs())
}
