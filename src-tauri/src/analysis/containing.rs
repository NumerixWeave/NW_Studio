//! Where a place lies in a mesh: the element around it, and the place within that element.
//!
//! The elements are sorted into the cells of a grid by the boxes around them. The place within an
//! element comes from Newton's method, because the shape functions give only the way back.

use super::body::{cross, dot, length, mean, minus, plus_times, Vector};
use super::values::for_each_element;
use crate::elements::{Element, MOST_NODES};
use crate::view::index::{Mesh, Results};

/// A place on a face belongs to the element on the side of the body that asks. Which one that is shows
/// this part of half an element further, on the way to the middle of the element that asks. Otherwise
/// a node on one face of a crack could get the value of the other face.
const PULLED: f64 = 0.01;
/// A place may lie outside of an element by this part of half its length. Two meshes of one round
/// surface do not lie on each other.
const SLACK: f64 = 0.02;
/// The same for a place that lies on the face of an element.
const ON_FACE: f64 = 1e-3;
/// Two elements are joined at a place when they share the nodes that count there, up to this part.
const JOINED: f64 = 0.02;
/// An element is on the side that asks up to this distance, when the way to it runs along the face.
const ALONG: f64 = 1e-4;
/// The boxes are wider than the nodes by this part, because the side of a curved element can lie beyond
/// its nodes.
const WIDER: f64 = 0.05;
/// Cells that an element may have in the mean. Long thin elements get larger cells.
const MOST_CELLS: usize = 32;
const ROUNDS: usize = 30;
/// Of the reference element.
const NEAR_ENOUGH: f64 = 1e-11;

/// Entry of the mesh, whose elements have one kind.
struct Entry {
    element: &'static Element,
    /// Number of its first element.
    first: usize,
    nodes: Vec<u32>,
}

/// The nodes and elements of a mesh in memory.
pub struct Elements {
    /// Of all nodes, before any displacement.
    pub places: Vec<Vector>,
    entries: Vec<Entry>,
    count: usize,
}

impl Elements {
    pub fn read(results: &Results, mesh: &Mesh) -> Result<Self, String> {
        results.check(&mesh.points)?;
        let mut places = Vec::with_capacity(mesh.node_count());
        results.for_each_piece(&mesh.points, 3, |numbers| {
            places.extend(numbers.chunks_exact(3).map(|p| [p[0], p[1], p[2]]));
            Ok(())
        })?;
        let mut entries = Vec::new();
        let mut first = 0;
        for cells in &mesh.cells {
            results.check(&cells.nodes)?;
            let [count, width] = cells.nodes.shape[..] else {
                return Err("The elements of the mesh are not a table.".into());
            };
            entries.push(Entry {
                element: Element::of(cells.vtk_type).ok_or("This element is not known.")?,
                first,
                nodes: Vec::with_capacity(count * width),
            });
            first += count;
        }
        let mut entry = 0;
        for_each_element(results, mesh, |number, nodes| {
            while entries
                .get(entry + 1)
                .is_some_and(|next: &Entry| next.first <= number)
            {
                entry += 1;
            }
            entries[entry].nodes.extend_from_slice(nodes);
        })?;
        Ok(Self {
            places,
            entries,
            count: first,
        })
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn of(&self, number: usize) -> (&'static Element, &[u32]) {
        let entry = self.entries.partition_point(|entry| entry.first <= number) - 1;
        let Entry {
            element,
            first,
            nodes,
        } = &self.entries[entry];
        let width = element.nodes.len();
        (element, &nodes[(number - first) * width..][..width])
    }

    /// The edges of the box around the body. Nodes without an element do not count.
    pub fn edges(&self) -> Vector {
        let mut ends = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for node in self.entries.iter().flat_map(|entry| &entry.nodes) {
            for (axis, x) in self.places[*node as usize].into_iter().enumerate() {
                ends[0][axis] = ends[0][axis].min(x);
                ends[1][axis] = ends[1][axis].max(x);
            }
        }
        minus(ends[1], ends[0])
    }

    /// The longest way between two corners of that box.
    pub fn size(&self) -> f64 {
        length(self.edges())
    }

    /// The mean place of the corners of an element.
    pub fn middle(&self, number: usize) -> Vector {
        let (element, nodes) = self.of(number);
        let corners = &nodes[..element.corners];
        mean(corners.iter().map(|node| self.places[*node as usize]))
    }

    /// The place of a point of the reference element.
    pub fn place(&self, number: usize, shape: &[f64]) -> Vector {
        let (_, nodes) = self.of(number);
        let shares = shape.iter().zip(nodes);
        shares.fold([0.; 3], |sum, (share, node)| {
            plus_times(sum, *share, self.places[*node as usize])
        })
    }

    fn is_same_kind(&self, other: &Self) -> bool {
        let kinds = |all: &Self| -> Vec<_> {
            let entries = all.entries.iter();
            entries
                .map(|entry| (entry.element.vtk_type, entry.first))
                .collect()
        };
        kinds(self) == kinds(other)
    }

    /// Whether another mesh has the same nodes and elements in the same order. `scale` brings places
    /// of this one to the unit of the other. `rounding` is that of the coordinates in the files.
    pub fn is_same(&self, other: &Self, scale: f64, rounding: f64) -> bool {
        let far = |all: &Self| {
            let numbers = all.places.iter().flatten();
            numbers.fold(0., |far: f64, x| far.max(x.abs()))
        };
        if self.places.len() != other.places.len() || !self.is_same_kind(other) {
            return false;
        }
        let near = 4. * rounding * far(other);
        let is_near = |(a, b): (&Vector, &Vector)| {
            a.iter().zip(b).all(|(a, b)| (a * scale - b).abs() <= near)
        };
        let mut entries = self.entries.iter().zip(&other.entries);
        self.places.iter().zip(&other.places).all(is_near)
            && entries.all(|(a, b)| a.nodes == b.nodes)
    }
}

/// A place in an element, by the coordinates of the reference element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Inside {
    pub element: u32,
    pub at: Vector,
}

pub struct Search<'a> {
    elements: &'a Elements,
    low: Vector,
    /// Edge of a cell.
    edge: f64,
    shape: [usize; 3],
    /// Lowest x, y and z of each element, then the highest.
    boxes: Vec<[f32; 6]>,
    /// Where the elements of each cell begin in `lists`.
    starts: Vec<usize>,
    lists: Vec<u32>,
    /// How far a place can be off, because files often have 32 bits for a coordinate.
    rounding: f64,
}

/// Where a place was found.
pub struct There {
    pub inside: Inside,
    /// Other elements at the same place do not share its nodes there, as on the faces of a crack.
    pub is_split: bool,
}

impl<'a> Search<'a> {
    pub fn new(elements: &'a Elements) -> Result<Self, String> {
        let box_of = |number: usize| {
            let (_, nodes) = elements.of(number);
            let mut ends = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
            for node in nodes {
                for (axis, x) in elements.places[*node as usize].into_iter().enumerate() {
                    ends[0][axis] = ends[0][axis].min(x);
                    ends[1][axis] = ends[1][axis].max(x);
                }
            }
            let widest = (0..3).map(|i| ends[1][i] - ends[0][i]).fold(0., f64::max);
            let far = ends
                .iter()
                .flatten()
                .fold(0., |far: f64, x| far.max(x.abs()));
            // The second part is for the 32 bits of the box.
            let more = WIDER * widest + 2. * f64::from(f32::EPSILON) * far;
            let [low, high] = ends;
            [
                low[0] - more,
                low[1] - more,
                low[2] - more,
                high[0] + more,
                high[1] + more,
                high[2] + more,
            ]
            .map(|x| x as f32)
        };
        let boxes: Vec<[f32; 6]> = (0..elements.count()).map(box_of).collect();
        if !boxes.iter().flatten().all(|x| x.is_finite()) {
            return Err("A node of the other mesh has no usable place.".into());
        }
        let end = |axis: usize, pick: fn(f64, f64) -> f64, start: f64| {
            let all = boxes.iter().map(|own| f64::from(own[axis]));
            all.fold(start, pick)
        };
        let low = [0, 1, 2].map(|axis| end(axis, f64::min, f64::INFINITY));
        let high = [3, 4, 5].map(|axis| end(axis, f64::max, f64::NEG_INFINITY));
        let size = minus(high, low);
        let mut edge = (size.iter().product::<f64>() / boxes.len() as f64).cbrt();
        if !(edge > 0. && edge.is_finite()) {
            return Err("The other mesh has no volume.".into());
        }
        let mut search = Self {
            elements,
            low,
            edge,
            shape: [1; 3],
            boxes,
            starts: Vec::new(),
            lists: Vec::new(),
            rounding: 4.
                * f64::from(f32::EPSILON)
                * low
                    .iter()
                    .chain(&high)
                    .fold(0., |far: f64, x| far.max(x.abs())),
        };
        let mut counts;
        loop {
            search.edge = edge;
            search.shape = size.map(|size| (size / edge).ceil().max(1.) as usize);
            counts = vec![0_usize; search.shape.iter().product::<usize>() + 1];
            let mut all = 0;
            for own in &search.boxes {
                search.for_each_cell(own, |cell| {
                    counts[cell + 1] += 1;
                    all += 1;
                });
                if all > MOST_CELLS * search.boxes.len() {
                    break;
                }
            }
            if all <= MOST_CELLS * search.boxes.len() || search.shape == [1; 3] {
                break;
            }
            edge *= 1.5;
        }
        for cell in 1..counts.len() {
            counts[cell] += counts[cell - 1];
        }
        let mut next = counts.clone();
        let mut lists = vec![0; counts[counts.len() - 1]];
        for (number, own) in search.boxes.iter().enumerate() {
            search.for_each_cell(own, |cell| {
                lists[next[cell]] = number as u32;
                next[cell] += 1;
            });
        }
        search.starts = counts;
        search.lists = lists;
        Ok(search)
    }

    fn cell(&self, axis: usize, x: f64) -> usize {
        let cell = ((x - self.low[axis]) / self.edge).max(0.) as usize;
        cell.min(self.shape[axis] - 1)
    }

    fn for_each_cell(&self, own: &[f32; 6], mut take: impl FnMut(usize)) {
        let range =
            |axis: usize| self.cell(axis, own[axis].into())..=self.cell(axis, own[axis + 3].into());
        for x in range(0) {
            for y in range(1) {
                for z in range(2) {
                    take((x * self.shape[1] + y) * self.shape[2] + z);
                }
            }
        }
    }

    /// The element around a place. `towards` is the middle of the element that asks, in the other mesh.
    /// Without it any side of a face will do. `last` is an element that is likely to be the answer.
    /// `None` outside of the body.
    pub fn find(&self, place: Vector, towards: Option<Vector>, last: Option<u32>) -> Option<There> {
        let all = self.touching(place, last);
        let sides = self.pulled(&all, place, towards);
        let least = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
        let inside = least?.1;
        let mut on_face = all.iter().filter(|(excess, _)| *excess <= ON_FACE);
        let is_split = all.len() > 1 && on_face.any(|(_, one)| !self.is_joined(&inside, one));
        Some(There { inside, is_split })
    }

    /// Where a place is split, one element for each part on the side that asks, without those joined
    /// to one of `known`.
    pub fn more_sides(&self, place: Vector, towards: Option<Vector>, known: &mut Vec<Inside>) {
        let mut all = self.touching(place, None);
        all.retain(|(excess, _)| *excess <= ON_FACE);
        let sides = self.pulled(&all, place, towards);
        let least = sides
            .iter()
            .fold(f64::INFINITY, |least, one| least.min(one.0));
        for (excess, inside) in sides {
            let is_there = |one: &Inside| self.is_joined(one, &inside);
            if excess <= least.max(ALONG) && !known.iter().any(is_there) {
                known.push(inside);
            }
        }
    }

    /// The elements that have a place inside or near one of their faces, and how far it lies outside.
    /// Only one when the place is well inside of it.
    fn touching(&self, place: Vector, last: Option<u32>) -> Vec<(f64, Inside)> {
        let mut all = Vec::new();
        let mut look = |element: u32| {
            let own = &self.boxes[element as usize];
            let is_near =
                (0..3).all(|i| f64::from(own[i]) <= place[i] && place[i] <= f64::from(own[i + 3]));
            if !is_near {
                return false;
            }
            let Some(at) = self.within(element, place, SLACK) else {
                return false;
            };
            let excess = self.elements.of(element as usize).0.excess(at);
            let is_well_inside = excess < -SLACK;
            if is_well_inside {
                all.clear();
            }
            all.push((excess, Inside { element, at }));
            is_well_inside
        };
        if !last.is_some_and(&mut look) {
            let [x, y, z] = [0, 1, 2].map(|axis| self.cell(axis, place[axis]));
            let cell = (x * self.shape[1] + y) * self.shape[2] + z;
            let mut own = self.lists[self.starts[cell]..self.starts[cell + 1]].iter();
            own.any(|element| Some(*element) != last && look(*element));
        }
        all
    }

    /// The same elements, with how far outside the place lies a little further on the way to `towards`.
    fn pulled(
        &self,
        all: &[(f64, Inside)],
        place: Vector,
        towards: Option<Vector>,
    ) -> Vec<(f64, Inside)> {
        let way = towards.map(|towards| minus(towards, place));
        let way = way.filter(|way| all.len() > 1 && length(*way) > 0.);
        let Some(way) = way else {
            return all.to_vec();
        };
        let half = |(_, one): &(f64, Inside)| {
            let own = &self.boxes[one.element as usize];
            let edges = (0..3).map(|i| f64::from(own[i + 3]) - f64::from(own[i]));
            0.5 * edges.fold(0., f64::max)
        };
        // By the least of the elements here, so that the place does not leave it.
        let step = PULLED * all.iter().map(half).fold(f64::INFINITY, f64::min);
        let probe = plus_times(place, step / length(way), way);
        let of = |(_, one): &(f64, Inside)| {
            let at = self.within(one.element, probe, f64::INFINITY);
            let element = self.elements.of(one.element as usize).0;
            (at.map_or(f64::INFINITY, |at| element.excess(at)), *one)
        };
        all.iter().map(of).collect()
    }

    /// Whether two elements at one place take their values there from the same nodes.
    fn is_joined(&self, a: &Inside, b: &Inside) -> bool {
        if a.element == b.element {
            return true;
        }
        let mut shares = Vec::with_capacity(2 * MOST_NODES);
        for (one, sign) in [(a, 1.), (b, -1.)] {
            let (element, nodes) = self.elements.of(one.element as usize);
            let parts = element.shape_and_slopes(one.at).zip(nodes);
            shares.extend(parts.map(|((share, _), node)| (*node, sign * share)));
        }
        shares.sort_unstable_by_key(|(node, _)| *node);
        let of_nodes = shares.chunk_by(|a, b| a.0 == b.0);
        let apart = of_nodes.map(|all| all.iter().map(|(_, share)| share).sum::<f64>().abs());
        apart.sum::<f64>() <= JOINED
    }

    /// The place within an element that it lies outside of by `most` at most. `None` when there is none.
    fn within(&self, number: u32, place: Vector, most: f64) -> Option<Vector> {
        let (element, nodes) = self.elements.of(number as usize);
        let mut places = [[0.; 3]; MOST_NODES];
        // From the first node, so that a body far from the origin loses no digits.
        let first = self.elements.places[nodes[0] as usize];
        for (own, node) in places.iter_mut().zip(nodes) {
            *own = minus(self.elements.places[*node as usize], first);
        }
        let place = minus(place, first);
        let mut at = element.middle();
        // Where nodes lie on each other, as at the front of a crack, one place has many coordinates and
        // the method does not come to an end. Any of them that gives the place is good.
        let mut near: Option<(f64, Vector)> = None;
        for _ in 0..ROUNDS {
            let mut left = place;
            // Rows: the axes of the reference element. Columns: x, y, z.
            let mut by = [[0.; 3]; 3];
            for ((shape, slopes), own) in element.shape_and_slopes(at).zip(&places) {
                left = plus_times(left, -shape, *own);
                for (by, slope) in by.iter_mut().zip(slopes) {
                    *by = plus_times(*by, slope, *own);
                }
            }
            let way = length(left);
            let is_better = way <= self.rounding && near.is_none_or(|(least, _)| way < least);
            if is_better && element.excess(at) <= most {
                near = Some((way, at));
            }
            let [a, b, c] = by;
            let sides = [cross(b, c), cross(c, a), cross(a, b)];
            let size = dot(a, sides[0]);
            let step = sides.map(|side| dot(side, left) / size);
            if !step.iter().all(|x| x.is_finite()) {
                break;
            }
            let longest = step.iter().fold(0., |most: f64, x| most.max(x.abs()));
            // A long step from a bent element can lead far away.
            let factor = if longest > 1. { 1. / longest } else { 1. };
            at = plus_times(at, factor, step);
            if longest < NEAR_ENOUGH && element.excess(at) <= most {
                return Some(at);
            }
            if longest < NEAR_ENOUGH || element.excess(at) > 4. {
                break;
            }
        }
        near.map(|(_, at)| at)
    }
}
