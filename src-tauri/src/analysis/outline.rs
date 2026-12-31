//! The outer faces of a mesh, node by node: where they meet at an edge, a support can push in more
//! directions than one.

use rayon::prelude::*;
use std::sync::Arc;

use super::body::{cross, length, minus, times, Vector};
use crate::elements::Element;
use crate::view::index::Mesh;
use crate::view::open::Opened;
use crate::view::surface::{Surface, NONE};

pub struct Outline {
    surface: Arc<Surface>,
    /// Each node with a face that it lies in, in the order of the nodes.
    faces: Vec<(u32, u32)>,
}

impl Outline {
    /// Of all elements, also those that erode later.
    pub(crate) fn find(run: &Opened, mesh: &Mesh) -> Result<Self, String> {
        let surface = run.outer_surface()?;
        let (corners, owner) = (&surface.corners, &surface.owner);
        let mut faces = Vec::new();
        for (face, corners) in corners.iter().enumerate() {
            let nodes = corners.iter().filter(|node| **node != NONE);
            faces.extend(nodes.map(|node| (*node, face as u32)));
        }
        // The nodes in the middles of the edges.
        let mut end = 0;
        for cells in &mesh.cells {
            let element = Element::of(cells.vtk_type).ok_or("This element is not known.")?;
            let (first, count) = (end, element.nodes.len());
            end += cells.nodes.shape[0];
            if count == element.corners {
                continue;
            }
            let ends: Vec<_> = (element.corners..count)
                .filter_map(|node| Some((node, ends_of(element, node)?)))
                .collect();
            let place = |element: usize| owner.partition_point(|own| (*own as usize) < element);
            let own = place(first)..place(end);
            let mut elements: Vec<u32> = owner[own.clone()].to_vec();
            elements.dedup();
            elements.iter_mut().for_each(|n| *n -= first as u32);
            let rows = run.results.rows(&cells.nodes, count, &elements)?;
            for face in own {
                let element = owner[face] - first as u32;
                let row = elements.partition_point(|n| *n < element) * count;
                let nodes = &rows[row..row + count];
                let is_in = |corner: usize| corners[face].contains(&(nodes[corner] as u32));
                let middles = ends.iter().filter(|(_, [a, b])| is_in(*a) && is_in(*b));
                faces.extend(middles.map(|(node, _)| (nodes[*node] as u32, face as u32)));
            }
        }
        faces.par_sort_unstable();
        Ok(Self { surface, faces })
    }

    /// Across each face, with the nodes at `places`. Zero for a face without an area.
    pub fn normals(&self, places: &[Vector]) -> Vec<Vector> {
        let of_face = |corners: &[u32; 4]| {
            let at = |corner: usize| places[corners[corner] as usize];
            let area = match corners[3] {
                NONE => cross(minus(at(1), at(0)), minus(at(2), at(0))),
                _ => cross(minus(at(2), at(0)), minus(at(3), at(1))),
            };
            let size = length(area);
            times(if size > 0. { 1. / size } else { 0. }, area)
        };
        self.surface.corners.par_iter().map(of_face).collect()
    }

    /// The faces that a node lies in.
    pub fn of_node(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        let first = (self.faces).partition_point(|(own, _)| (*own as usize) < node);
        let own = self.faces[first..].iter();
        own.take_while(move |(own, _)| *own as usize == node)
            .map(|(_, face)| *face as usize)
    }
}

/// The corners at both ends of the edge that has a node in its middle.
fn ends_of(element: &Element, node: usize) -> Option<[usize; 2]> {
    let corner = |number: usize| element.nodes[number];
    let twice = element.nodes[node].map(|x| 2. * x);
    let mut pairs =
        (0..element.corners).flat_map(|a| (a + 1..element.corners).map(move |b| [a, b]));
    pairs.find(|[a, b]| [0, 1, 2].map(|i| corner(*a)[i] + corner(*b)[i]) == twice)
}
