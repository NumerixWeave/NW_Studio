//! The outer surface of a mesh: the faces that belong to one element only.

use rayon::prelude::*;
use std::ops::Range;
use std::sync::atomic::{AtomicU8, Ordering};

use super::index::{Mesh, Results};
use crate::elements::{Element, Faces};

/// In the place of the fourth corner of a triangle.
pub const NONE: u32 = u32::MAX;
/// Faces that are compared at a time, 16 bytes each. A mesh with more is searched in several
/// rounds, so that the search does not need more memory than the mesh itself.
const FACES_AT_A_TIME: usize = 20_000_000;
/// No element has more.
pub(crate) const MOST_FACES: usize = 6;
/// Between two looks at the number of faces that a cut may lay open.
const ELEMENTS_AT_A_TIME: usize = 2_000_000;
/// Many more than can be shown. A thin part whose elements lie on both sides of a plane by turns
/// has so many.
const MOST_COMPARED: usize = 40_000_000;
/// Of faces between what is shown and what is not.
pub(super) const TOO_MANY: &str =
    "Too many faces are laid open. Move the cut a little, or show the eroded elements.";
/// Faces that meet at a larger angle, in degrees, have an edge in the outline of a part.
const SHARP: f64 = 30.0;
/// The nodes are counted in this many groups when the rounds are cut.
const GROUPS: usize = 1 << 16;

/// Faces in the order of their elements. The corners run counterclockwise, seen from outside.
#[derive(Debug, Default, PartialEq)]
pub struct Surface {
    pub corners: Vec<[u32; 4]>,
    /// The element behind each face.
    pub owner: Vec<u32>,
}

/// Elements whose middle lies beyond a plane are hidden. The plane follows the elements instead of
/// cutting through them, so every number on it is one of the file.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
pub struct Cut {
    /// Across x, y or z: 0, 1 or 2.
    pub axis: usize,
    pub at: f64,
    /// Show the side with the higher coordinates.
    pub above: bool,
}

struct Block {
    corners: Vec<u32>,
    width: usize,
    faces: Faces,
    /// Number of its first element.
    first: usize,
}

impl Block {
    fn element(&self, number: usize) -> &[u32] {
        let place = (number - self.first) * self.width;
        &self.corners[place..place + self.width]
    }

    fn face(&self, number: usize, face: usize) -> [u32; 4] {
        let element = self.element(number);
        let mut corners = [NONE; 4];
        for (corner, place) in corners.iter_mut().zip(self.faces[face]) {
            *corner = element[*place as usize];
        }
        // Meshes have elements with corners that are one node, such as a block closed to a wedge.
        // A square whose neighbouring corners are one node is a triangle.
        if let Some(twice) = (0..4).find(|i| corners[*i] == corners[(i + 1) % 4]) {
            corners[twice..].rotate_left(1);
            corners[3] = NONE;
        }
        corners
    }

    /// The three smallest nodes, which name a face, because two faces share an edge at most. `None`
    /// for a face without an area.
    fn name(&self, number: usize, face: usize) -> Option<[u32; 3]> {
        let mut corners = self.face(number, face);
        corners.sort_unstable();
        let is_flat = corners[2] == NONE || corners.windows(2).any(|two| two[0] == two[1]);
        (!is_flat).then_some([corners[0], corners[1], corners[2]])
    }

    /// The names of the triangles that can lie against a face: a square can have two of them on it,
    /// cut either way.
    fn names(&self, number: usize, face: usize) -> impl Iterator<Item = [u32; 3]> {
        let mut corners = self.face(number, face);
        corners.sort_unstable();
        let [a, b, c, d] = corners;
        let is_square = d != NONE && corners.windows(2).all(|two| two[0] != two[1]);
        let others = is_square.then_some([[a, b, d], [a, c, d], [b, c, d]]);
        (self.name(number, face).into_iter()).chain(others.into_iter().flatten())
    }

    fn elements_range(&self) -> Range<usize> {
        self.first..self.first + self.corners.len() / self.width
    }

    fn elements(&self) -> impl IndexedParallelIterator<Item = usize> {
        self.elements_range().into_par_iter()
    }
}

impl Surface {
    pub fn triangles(&self) -> usize {
        self.corners
            .iter()
            .map(|corners| if corners[3] == NONE { 1 } else { 2 })
            .sum()
    }

    pub fn find(results: &Results, mesh: &Mesh, points: &[[f32; 3]]) -> Result<Self, String> {
        Self::find_in_rounds(results, mesh, points, FACES_AT_A_TIME)
    }

    pub(super) fn find_in_rounds(
        results: &Results,
        mesh: &Mesh,
        points: &[[f32; 3]],
        at_a_time: usize,
    ) -> Result<Self, String> {
        let nodes = mesh.node_count();
        let blocks = blocks_of(results, mesh)?;
        let mut outer = Vec::new();
        for range in rounds(&blocks, nodes, at_a_time)? {
            results.go_on()?;
            outer.extend(single_faces(&blocks, range)?);
        }
        if outer.is_empty() {
            return Err(DAMAGED.into());
        }
        outer.par_sort_unstable();
        Ok(Self::of_faces(&blocks, &outer, points))
    }

    fn of_faces(blocks: &[Block], ids: &[u32], points: &[[f32; 3]]) -> Self {
        let (corners, owner) = ids
            .par_iter()
            .map(|id| {
                let (element, face) = (*id as usize / MOST_FACES, *id as usize % MOST_FACES);
                let place = blocks.partition_point(|block| block.first <= element);
                let block = &blocks[place - 1];
                let corners = block.face(element, face);
                let corners = outward(corners, block.element(element), points);
                (corners, element as u32)
            })
            .unzip();
        Self { corners, owner }
    }

    /// The lowest x, y and z, and the highest.
    pub fn ends(&self, points: &[[f32; 3]]) -> [[f32; 3]; 2] {
        let mut ends = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];
        for node in self.corners.iter().flatten().filter(|node| **node != NONE) {
            for (axis, x) in points[*node as usize].into_iter().enumerate() {
                ends[0][axis] = ends[0][axis].min(x);
                ends[1][axis] = ends[1][axis].max(x);
            }
        }
        ends
    }

    /// The edges at which the surface bends sharply or ends, each by its two nodes.
    pub fn sharp_edges(&self, points: &[[f32; 3]]) -> Vec<[u32; 2]> {
        let mut edges: Vec<[u32; 3]> = (self.corners.par_iter().enumerate())
            .flat_map_iter(|(face, corners)| {
                let count = if corners[3] == NONE { 3 } else { 4 };
                (0..count).map(move |n| {
                    let (a, b) = (corners[n], corners[(n + 1) % count]);
                    [a.min(b), a.max(b), face as u32]
                })
            })
            .collect();
        edges.par_sort_unstable();
        let is_even = |a: u32, b: u32| {
            let [a, b] = [a, b].map(|face| normal(&self.corners[face as usize], points));
            dot(a, b) > SHARP.to_radians().cos() * (dot(a, a) * dot(b, b)).sqrt()
        };
        (edges.chunk_by(|a, b| a[..2] == b[..2]))
            .filter(|same| !matches!(same, [a, b] if is_even(a[2], b[2])))
            .map(|same| [same[0][0], same[0][1]])
            .collect()
    }

    /// The surface of the elements that are shown. `self` is the surface of the whole mesh.
    pub fn of_shown(
        &self,
        results: &Results,
        elements: &Elements,
        points: &[[f32; 3]],
        is_shown: &[bool],
    ) -> Result<Self, String> {
        let blocks = &elements.0;
        results.go_on()?;
        // A face between the two sides has only nodes that elements of both sides have. That leaves
        // few faces to compare.
        let sides: Vec<AtomicU8> = (0..points.len()).map(|_| AtomicU8::new(0)).collect();
        let side = |element: usize| 1 + u8::from(is_shown[element]);
        for block in blocks {
            block.elements().for_each(|element| {
                for node in block.element(element) {
                    sides[*node as usize].fetch_or(side(element), Ordering::Relaxed);
                }
            });
        }
        // Squares lie against triangles only where kinds of elements meet.
        let is_mixed = blocks.iter().any(|block| block.width != blocks[0].width);
        let is_between = |node: &u32| sides[*node as usize].load(Ordering::Relaxed) == 3;
        let mut faces: Vec<[u32; 4]> = Vec::new();
        for block in blocks {
            let end = block.first + block.corners.len() / block.width;
            for from in (block.first..end).step_by(ELEMENTS_AT_A_TIME) {
                results.go_on()?;
                let some = from..end.min(from + ELEMENTS_AT_A_TIME);
                faces.par_extend(some.into_par_iter().flat_map_iter(|element| {
                    let corners = block.element(element);
                    let is_near = corners.iter().filter(|n| is_between(n)).count() > 2;
                    let all = if is_near { block.faces.len() } else { 0 };
                    (0..all).flat_map(move |face| {
                        let id = (element * MOST_FACES + face) as u32;
                        let names = block
                            .names(element, face)
                            .take(if is_mixed { 4 } else { 1 });
                        names
                            .filter(move |name| name.iter().all(is_between))
                            .map(move |[a, b, c]| [a, b, c, id])
                    })
                }));
                if faces.len() > MOST_COMPARED {
                    return Err(TOO_MANY.into());
                }
            }
        }
        faces.par_sort_unstable();
        let shown = |face: &[u32; 4]| is_shown[face[3] as usize / MOST_FACES];
        let mut ids: Vec<u32> = faces
            .chunk_by(|a, b| a[..3] == b[..3])
            .filter(|same| same.len() == 2 && shown(&same[0]) != shown(&same[1]))
            .map(|same| {
                if shown(&same[0]) {
                    same[0][3]
                } else {
                    same[1][3]
                }
            })
            .collect();
        ids.par_sort_unstable();
        // A square against two triangles is found twice.
        ids.dedup();
        let mut left = Self::of_faces(blocks, &ids, points);
        for (corners, owner) in self.corners.iter().zip(&self.owner) {
            if is_shown[*owner as usize] {
                left.corners.push(*corners);
                left.owner.push(*owner);
            }
        }
        if left.owner.is_empty() {
            return Err("No element is left to show.".into());
        }
        Ok(left)
    }
}

/// The elements of a mesh, by their corners.
pub struct Elements(Vec<Block>);

impl Elements {
    pub fn read(results: &Results, mesh: &Mesh) -> Result<Self, String> {
        blocks_of(results, mesh).map(Self)
    }

    fn block_of(&self, element: usize) -> &Block {
        &self.0[self.0.partition_point(|block| block.first <= element) - 1]
    }

    pub(crate) fn corners(&self, element: usize) -> &[u32] {
        self.block_of(element).element(element)
    }

    /// The corners of a face by its number, which is six times that of its element and its place there.
    pub(crate) fn face(&self, id: u32) -> [u32; 4] {
        let (element, face) = (id as usize / MOST_FACES, id as usize % MOST_FACES);
        self.block_of(element).face(element, face)
    }

    /// The faces of two elements that lie on each other, by their numbers, and the faces that are
    /// there once. Both rise.
    pub(crate) fn pairs(
        &self,
        results: &Results,
        mesh: &Mesh,
    ) -> Result<(Vec<[u32; 2]>, Vec<u32>), String> {
        let blocks = &self.0;
        // As in `Surface::of_shown`: a square can lie against two triangles.
        let is_mixed = blocks.iter().any(|block| block.width != blocks[0].width);
        let names = if is_mixed { 4 } else { 1 };
        let mut pairs = Vec::new();
        for range in rounds(blocks, mesh.node_count(), FACES_AT_A_TIME / names)? {
            results.go_on()?;
            let mut faces: Vec<[u32; 4]> = Vec::new();
            for block in blocks {
                faces.par_extend(block.elements().flat_map_iter(|element| {
                    let range = range.clone();
                    (0..block.faces.len()).flat_map(move |face| {
                        let id = (element * MOST_FACES + face) as u32;
                        let range = range.clone();
                        (block.names(element, face).take(names))
                            .filter(move |name| range.contains(&(name[0] as usize)))
                            .map(move |[a, b, c]| [a, b, c, id])
                    })
                }));
            }
            faces.par_sort_unstable();
            for same in faces.chunk_by(|a, b| a[..3] == b[..3]) {
                match same {
                    [_] => {}
                    [one, other] => pairs.push([one[3], other[3]]),
                    _ => return Err(DAMAGED.into()),
                }
            }
        }
        pairs.par_sort_unstable();
        // Two squares have all their names in common.
        pairs.dedup();
        let count = mesh.element_count();
        let mut is_inner = vec![false; count * MOST_FACES];
        for face in pairs.iter().flatten() {
            is_inner[*face as usize] = true;
        }
        let mut outer = Vec::new();
        for block in blocks {
            outer.par_extend(block.elements().flat_map_iter(|element| {
                let is_inner = &is_inner;
                (0..block.faces.len())
                    .filter(move |face| {
                        !is_inner[element * MOST_FACES + face]
                            && block.name(element, *face).is_some()
                    })
                    .map(move |face| (element * MOST_FACES + face) as u32)
            }));
        }
        Ok((pairs, outer))
    }

    /// Hide what lies beyond a cut.
    pub fn cut(&self, points: &[[f32; 3]], cut: Cut, is_shown: &mut [bool]) -> Result<(), String> {
        if cut.axis > 2 || !cut.at.is_finite() {
            return Err("This is not a cut across x, y or z.".into());
        }
        for block in &self.0 {
            let own = &mut is_shown[block.elements_range()];
            own.par_iter_mut()
                .enumerate()
                .for_each(|(place, is_shown)| {
                    let corners = block.element(block.first + place);
                    let along = |node: &u32| f64::from(points[*node as usize][cut.axis]);
                    let middle = corners.iter().map(along).sum::<f64>() / corners.len() as f64;
                    *is_shown &= (middle > cut.at) == cut.above;
                });
        }
        Ok(())
    }

    /// Nodes that at least one of the marked elements has, also those between its corners.
    pub fn nodes_of(
        &self,
        results: &Results,
        mesh: &Mesh,
        is_marked: &[bool],
    ) -> Result<Vec<bool>, String> {
        let nodes = mesh.node_count();
        let marks: Vec<AtomicU8> = (0..nodes).map(|_| AtomicU8::new(0)).collect();
        for block in &self.0 {
            block
                .elements()
                .filter(|element| is_marked[*element])
                .for_each(|element| {
                    for node in block.element(element) {
                        marks[*node as usize].store(1, Ordering::Relaxed);
                    }
                });
        }
        for (block, cells) in self.0.iter().zip(&mesh.cells) {
            let all = cells.nodes.shape[1];
            if all == block.width {
                continue;
            }
            let mut first = block.first;
            results.for_each_piece(&cells.nodes, all, |numbers| {
                let rows = numbers.par_chunks_exact(all).enumerate();
                rows.filter(|(row, _)| is_marked[first + row])
                    .flat_map_iter(|(_, element)| &element[block.width..])
                    .try_for_each(|node| {
                        let is_node = *node >= 0.0 && *node < nodes as f64;
                        let mark = is_node.then(|| &marks[*node as usize]);
                        mark.map(|mark| mark.store(1, Ordering::Relaxed))
                            .ok_or("The elements of this mesh name a node that is not there.")
                    })?;
                first += numbers.len() / all;
                Ok(())
            })?;
        }
        let is_one = |mark: AtomicU8| mark.into_inner() == 1;
        Ok(marks.into_iter().map(is_one).collect())
    }
}

fn blocks_of(results: &Results, mesh: &Mesh) -> Result<Vec<Block>, String> {
    let mut blocks = Vec::new();
    let mut first = 0;
    for cells in &mesh.cells {
        // VTK puts the corners first, so an element with curved edges is shown with straight ones.
        let element = Element::of(cells.vtk_type).ok_or("This element is not known.")?;
        let (all, width) = (element.nodes.len(), element.corners);
        let corners = results.whole_numbers(&cells.nodes, all, width, mesh.node_count())?;
        blocks.push(Block {
            corners,
            width,
            faces: element.faces,
            first,
        });
        first += cells.nodes.shape[0];
    }
    Ok(blocks)
}

const DAMAGED: &str = "The elements of this mesh are damaged: they have no proper outer surface.";

/// Ranges of nodes. Both copies of an inner face have the same smallest node, so they are in the
/// same range. Few nodes can have most of the faces, so the faces are counted first.
fn rounds(blocks: &[Block], nodes: usize, at_a_time: usize) -> Result<Vec<Range<usize>>, String> {
    let group = nodes.div_ceil(GROUPS);
    let mut counts = vec![0_usize; nodes.div_ceil(group)];
    for block in blocks {
        let part = block
            .elements()
            .fold(
                || vec![0_usize; counts.len()],
                |mut counts, element| {
                    for face in 0..block.faces.len() {
                        if let Some(name) = block.name(element, face) {
                            counts[name[0] as usize / group] += 1;
                        }
                    }
                    counts
                },
            )
            .reduce_with(|mut a, b| {
                a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
                a
            });
        for (all, part) in counts.iter_mut().zip(part.unwrap_or_default()) {
            *all += part;
        }
    }
    let mut ranges = Vec::new();
    let (mut from, mut faces) = (0, 0);
    for (place, count) in counts.iter().enumerate() {
        // No mesh has so many faces around a few nodes.
        if *count > 4 * FACES_AT_A_TIME {
            return Err(DAMAGED.into());
        }
        if faces > 0 && faces + count > at_a_time {
            ranges.push(from..place * group);
            (from, faces) = (place * group, 0);
        }
        faces += count;
    }
    ranges.push(from..nodes);
    Ok(ranges)
}

/// Numbers of the faces that are there once, among those whose smallest node is in `range`.
fn single_faces(blocks: &[Block], range: Range<usize>) -> Result<Vec<u32>, String> {
    let mut faces: Vec<[u32; 4]> = Vec::new();
    for block in blocks {
        faces.par_extend(block.elements().flat_map_iter(|element| {
            let range = range.clone();
            (0..block.faces.len()).filter_map(move |face| {
                let [a, b, c] = block.name(element, face)?;
                let id = (element * MOST_FACES + face) as u32;
                range.contains(&(a as usize)).then_some([a, b, c, id])
            })
        }));
    }
    faces.par_sort_unstable();
    let mut single = Vec::new();
    for same in faces.chunk_by(|a, b| a[..3] == b[..3]) {
        match same {
            [one] => single.push(one[3]),
            [_, _] => {}
            // An element that is there twice would leave a hole.
            _ => return Err(DAMAGED.into()),
        }
    }
    Ok(single)
}

/// Files differ in which way round they count the nodes of a wedge, so the geometry decides.
fn outward(mut corners: [u32; 4], element: &[u32], points: &[[f32; 3]]) -> [u32; 4] {
    let count = if corners[3] == NONE { 3 } else { 4 };
    let middle = |nodes: &[u32]| {
        let mut sum = [0.0_f64; 3];
        for node in nodes {
            for (sum, x) in sum.iter_mut().zip(points[*node as usize]) {
                *sum += f64::from(x);
            }
        }
        sum.map(|x| x / nodes.len() as f64)
    };
    let out = minus(middle(&corners[..count]), middle(element));
    if dot(normal(&corners, points), out) < 0.0 {
        corners[..count].reverse();
    }
    corners
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Across a face, with any length.
fn normal(corners: &[u32; 4], points: &[[f32; 3]]) -> [f64; 3] {
    let at = |corner: usize| points[corners[corner] as usize].map(f64::from);
    // The diagonals of a square, or two edges of a triangle.
    let (u, v) = match corners[3] {
        NONE => (minus(at(1), at(0)), minus(at(2), at(0))),
        _ => (minus(at(2), at(0)), minus(at(3), at(1))),
    };
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}
