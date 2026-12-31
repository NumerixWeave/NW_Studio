//! A choice of nodes or elements, kept as the rule that makes it and not as a list, so that it is
//! small, can be read by a person, and holds for another run.

use rayon::prelude::*;
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, PoisonError};

use super::values::{for_each_element, for_each_value, nodes_of, Limit, Which};
use crate::elements::Element;
use crate::view::field::{own, Over, Reduce};
use crate::view::index::{Mesh, Results, Shape, NO_REGION};
use crate::view::open::Opened;
use crate::view::surface::{Surface, NONE};

type Place = [f32; 3];

/// One byte each. Only a grid can have more.
const MOST: usize = 1_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Nodes,
    /// Also the cells of a grid, which count along z first, then y, then x.
    Elements,
}

/// The changes are made in their order, beginning with nothing.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    pub of: Kind,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Add(Rule),
    Remove(Rule),
    Invert,
}

/// A rule for nodes also chooses elements: those that have one of the nodes. A rule for elements also
/// chooses nodes: all that these elements have. Places are those before any displacement.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Nodes(Vec<u32>),
    Elements(Vec<u32>),
    /// By its name in the index.
    NodeSet(String),
    ElementSet(String),
    /// The nodes of the faces, or the elements that have one of the faces.
    FaceSet(String),
    Region(i64),
    /// An element counts by its middle, the mean of its corners.
    Box {
        low: [f64; 3],
        high: [f64; 3],
    },
    Sphere {
        middle: [f64; 3],
        radius: f64,
    },
    /// The nodes on a plane across x, y or z: 0, 1 or 2.
    Plane {
        axis: usize,
        at: f64,
    },
    /// The nodes at one end of the part.
    End {
        axis: usize,
        is_high: bool,
    },
    /// A face on the outside, and all that are connected with it over edges where the surface bends by
    /// no more than an angle in degrees. Its nodes, or the elements behind it. A flat face ends where
    /// it bends by the angle against the first face, others only at an edge of that angle.
    Face {
        element: u32,
        /// As the picture has them: a triangle has its last twice.
        nodes: [u32; 4],
        angle: f64,
        #[serde(default)]
        is_flat: bool,
    },
    /// Where the raw value of a field is above a limit, or below it. A place without a number is
    /// neither, nor is one that equals the limit, see [`Limit`].
    Value {
        step: u64,
        field: String,
        reduce: Reduce,
        #[serde(default)]
        over: Over,
        is_above: bool,
        limit: f64,
        /// Leaves out what is eroded in this step, as a picture without it does.
        #[serde(default)]
        without_eroded: bool,
    },
}

/// What a selection has chosen in a run.
#[derive(Debug, Clone, PartialEq)]
pub struct Selected {
    pub of: Kind,
    /// For each node or element of the run.
    pub marks: Vec<bool>,
}

impl Selected {
    pub fn count(&self) -> usize {
        self.marks.par_iter().filter(|is_in| **is_in).count()
    }

    /// As "3 selected nodes".
    pub fn words(&self) -> String {
        let one = match self.of {
            Kind::Nodes => "node",
            Kind::Elements => "element",
        };
        match self.count() {
            1 => format!("1 selected {one}"),
            count => format!("{count} selected {one}s"),
        }
    }

    /// Of the nodes or elements that are chosen, rising.
    pub fn numbers(&self) -> Vec<u32> {
        let all = (0..).zip(&self.marks);
        all.filter(|(_, is_in)| **is_in).map(|(n, _)| n).collect()
    }
}

impl Opened {
    /// What a selection has chosen, from memory when it was the last one: it does not depend on the
    /// step or the cut on the screen. Locked during the search, so that a second question waits.
    pub(crate) fn selected(&self, selection: &Selection) -> Result<Arc<Selected>, String> {
        let mut last = self.selected.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, known)) = last.as_ref().filter(|(of, _)| of == selection) {
            return Ok(known.clone());
        }
        // Both together would need twice the memory.
        *last = None;
        let found = Arc::new(selection.find(self)?);
        *last = Some((selection.clone(), found.clone()));
        Ok(found)
    }
}

impl Selection {
    pub(crate) fn find(&self, run: &Opened) -> Result<Selected, String> {
        let results = &run.results;
        let count = match (&results.shape, self.of) {
            (Shape::Mesh(mesh), Kind::Nodes) => mesh.node_count(),
            (Shape::Mesh(mesh), Kind::Elements) => mesh.element_count(),
            (Shape::Grid(grid), Kind::Elements) => grid.shape.iter().product(),
            (Shape::Grid(_), Kind::Nodes) => return Err(NO_NODES.into()),
        };
        if count > MOST {
            return Err("This grid is too large to select cells in it.".into());
        }
        let finder = Finder {
            run,
            of: self.of,
            count,
            points: OnceCell::new(),
        };
        let mut marks = vec![false; count];
        for change in &self.changes {
            results.go_on()?;
            let (rule, is_in) = match change {
                Change::Add(rule) => (rule, true),
                Change::Remove(rule) => (rule, false),
                Change::Invert => {
                    marks.par_iter_mut().for_each(|mark| *mark = !*mark);
                    continue;
                }
            };
            let found = finder.find(rule)?;
            (marks.par_iter_mut().zip(&found))
                .filter(|(_, found)| **found)
                .for_each(|(mark, _)| *mark = is_in);
        }
        Ok(Selected { of: self.of, marks })
    }
}

const NO_NODES: &str = "A grid of voxels has cells and no nodes.";

/// Evaluates the rules of one selection, and reads the points of the mesh once for all of them.
struct Finder<'a> {
    run: &'a Opened,
    of: Kind,
    /// Of what can be chosen.
    count: usize,
    points: OnceCell<Vec<Place>>,
}

impl Finder<'_> {
    fn results(&self) -> &Results {
        &self.run.results
    }

    fn mesh(&self) -> Result<&Mesh, String> {
        match &self.results().shape {
            Shape::Mesh(mesh) => Ok(mesh),
            Shape::Grid(_) => Err(
                "This is only there for a mesh. In a grid, select cells by a box, a sphere, their \
                 numbers or their values."
                    .into(),
            ),
        }
    }

    fn points(&self) -> Result<&[Place], String> {
        if self.points.get().is_none() {
            let points = self.results().points(self.mesh()?)?;
            let _ = self.points.set(points);
        }
        Ok(self.points.get().map(Vec::as_slice).unwrap_or_default())
    }

    /// The lowest and the highest coordinate along an axis, and how far beside a plane a node may
    /// lie: a little, because the numbers of a mesh file are rounded.
    fn ends(&self, axis: usize) -> Result<(f64, f64, f64), String> {
        if axis > 2 {
            return Err("There are only the axes x, y and z.".into());
        }
        let points = self.points()?;
        let along = points.par_iter().map(|point| f64::from(point[axis]));
        let (low, high) = along
            .map(|x| (x, x))
            .reduce(|| (f64::MAX, f64::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        let rounding = 2.0 * f64::from(f32::EPSILON) * low.abs().max(high.abs());
        Ok((low, high, 1e-5 * (high - low) + rounding))
    }

    fn find(&self, rule: &Rule) -> Result<Vec<bool>, String> {
        match rule {
            Rule::Nodes(numbers) => {
                let count = self.mesh()?.node_count();
                self.of_nodes(marked(count, numbers, "node")?)
            }
            Rule::Elements(numbers) => {
                let count = match &self.results().shape {
                    Shape::Mesh(mesh) => mesh.element_count(),
                    Shape::Grid(_) => self.count,
                };
                self.of_elements(marked(count, numbers, "element")?)
            }
            Rule::NodeSet(name) => {
                let mesh = self.mesh()?;
                let set = mesh.node_sets.get(name);
                let set = set.ok_or_else(|| format!("This run has no node set {name:?}."))?;
                let count = mesh.node_count();
                let numbers = self.results().whole_numbers(set, 1, 1, count)?;
                self.of_nodes(marked(count, &numbers, "node")?)
            }
            Rule::ElementSet(name) => {
                let mesh = self.mesh()?;
                let set = mesh.element_sets.get(name);
                let set = set.ok_or_else(|| format!("This run has no element set {name:?}."))?;
                let count = mesh.element_count();
                let numbers = self.results().whole_numbers(set, 1, 1, count)?;
                self.of_elements(marked(count, &numbers, "element")?)
            }
            Rule::FaceSet(name) => self.face_set(name),
            Rule::Region(number) => self.region(*number),
            Rule::Box { low, high } => {
                let is_box = (0..3).all(|axis| low[axis] <= high[axis]);
                if !is_box {
                    return Err("The lower corner of a box must be below its upper one.".into());
                }
                self.by_place(|place, near| {
                    (0..3).all(|axis| (low[axis] - near..=high[axis] + near).contains(&place[axis]))
                })
            }
            Rule::Sphere { middle, radius } => {
                if radius.is_nan() || *radius < 0.0 {
                    return Err("The radius of a sphere must be a number from 0 on.".into());
                }
                self.by_place(|place, near| {
                    let way = [0, 1, 2].map(|axis| place[axis] - middle[axis]);
                    way.iter().map(|x| x * x).sum::<f64>().sqrt() <= radius + near
                })
            }
            Rule::Plane { axis, at } => {
                let (.., near) = self.ends(*axis)?;
                self.on_plane(*axis, *at, near)
            }
            Rule::End { axis, is_high } => {
                let (low, high, near) = self.ends(*axis)?;
                self.on_plane(*axis, if *is_high { high } else { low }, near)
            }
            Rule::Face {
                element,
                nodes,
                angle,
                is_flat,
            } => self.face(*element, *nodes, *angle, *is_flat),
            Rule::Value {
                step,
                field,
                reduce,
                over,
                is_above,
                limit,
                without_eroded,
            } => {
                let results = self.results();
                let is_at_nodes = results.is_at_nodes(*step, field)?;
                let count = match &results.shape {
                    Shape::Mesh(mesh) if is_at_nodes => mesh.node_count(),
                    Shape::Mesh(mesh) => mesh.element_count(),
                    Shape::Grid(_) => self.count,
                };
                let limit = Limit::new(*limit, results.field(*step, field)?);
                let mut marks = vec![false; count];
                // As the picture has them, which the user sees.
                let how = (*reduce, *over);
                for_each_value(results, *step, field, how, &Which::All, |n, x| {
                    marks[n] = match *is_above {
                        true => limit.is_exceeded_by(x),
                        false => limit.is_above(x),
                    };
                })?;
                let left = match without_eroded {
                    true => results.alive(*step)?,
                    false => None,
                };
                let keep = |marks: &mut [bool], left: &[bool]| {
                    let both = marks.iter_mut().zip(left);
                    both.for_each(|(mark, is_left)| *mark &= is_left);
                };
                if let (Some(left), false) = (&left, is_at_nodes) {
                    keep(&mut marks, left);
                }
                let mut marks = match is_at_nodes {
                    true => self.of_nodes(marks)?,
                    false => self.of_elements(marks)?,
                };
                if let (Some(left), true) = (left, is_at_nodes) {
                    keep(&mut marks, &self.of_elements(left)?);
                }
                Ok(marks)
            }
        }
    }

    /// What some nodes stand for: themselves, or the elements that have one of them.
    fn of_nodes(&self, nodes: Vec<bool>) -> Result<Vec<bool>, String> {
        if self.of == Kind::Nodes {
            return Ok(nodes);
        }
        let mut marks = vec![false; self.count];
        for_each_element(self.results(), self.mesh()?, |element, own| {
            marks[element] = own.iter().any(|node| nodes[*node as usize]);
        })?;
        Ok(marks)
    }

    fn of_elements(&self, elements: Vec<bool>) -> Result<Vec<bool>, String> {
        match self.of {
            Kind::Elements => Ok(elements),
            Kind::Nodes => nodes_of(self.results(), self.mesh()?, &elements),
        }
    }

    fn face_set(&self, name: &str) -> Result<Vec<bool>, String> {
        let mesh = self.mesh()?;
        let set = mesh.face_sets.get(name);
        let set = set.ok_or_else(|| format!("This run has no face set {name:?}."))?;
        let (width, count) = (set.shape[1], mesh.node_count());
        let nodes = self.results().whole_numbers(set, width, width, count)?;
        if self.of == Kind::Nodes {
            return marked(count, &nodes, "node");
        }
        // The corners come first, then the nodes between them.
        let corners = if width % 3 == 0 && width != 9 { 3 } else { 4 };
        let key = |nodes: &mut dyn Iterator<Item = u32>| {
            let mut key = [NONE; 4];
            key.iter_mut()
                .zip(nodes)
                .for_each(|(key, node)| *key = node);
            key.sort_unstable();
            key
        };
        let faces = nodes.chunks_exact(width);
        let faces: HashSet<[u32; 4]> = faces
            .map(|face| key(&mut face[..corners].iter().copied()))
            .collect();
        let mut kinds = mesh
            .cells
            .iter()
            .map(|cells| (cells.nodes.shape[0], cells.vtk_type));
        let (mut end, mut own): (usize, crate::elements::Faces) = (0, &[]);
        let mut marks = vec![false; self.count];
        for_each_element(self.results(), mesh, |number, nodes| {
            while number >= end {
                let Some((count, kind)) = kinds.next() else {
                    return;
                };
                end += count;
                own = Element::of(kind).map_or(&[], |kind| kind.faces);
            }
            let mut own = own.iter();
            marks[number] = own.any(|face| {
                faces.contains(&key(&mut face.iter().map(|place| nodes[*place as usize])))
            });
        })?;
        Ok(marks)
    }

    fn region(&self, number: i64) -> Result<Vec<bool>, String> {
        let mesh = self.mesh()?;
        let regions = (mesh.element_region.as_ref())
            .ok_or("This run does not say to which region its elements belong.")?;
        self.results().check(regions)?;
        let mut marks = Vec::with_capacity(mesh.element_count());
        let mut others = BTreeSet::new();
        self.results().for_each_piece(regions, 1, |numbers| {
            marks.extend(numbers.iter().map(|own| *own as i64 == number));
            for own in numbers.chunk_by(|a, b| a == b) {
                if others.len() <= 20 {
                    others.insert(own[0] as i64);
                }
            }
            Ok(())
        })?;
        if !marks.contains(&true) {
            let some: Vec<String> = others
                .iter()
                .filter(|other| **other != NO_REGION)
                .take(20)
                .map(i64::to_string)
                .collect();
            let more = if others.len() > 20 { " and more" } else { "" };
            if number == NO_REGION {
                return Err("Every element of this run belongs to a region.".into());
            }
            return Err(format!(
                "There is no region {number}. This run has the regions {}{more}.",
                some.join(", ")
            ));
        }
        self.of_elements(marks)
    }

    fn on_plane(&self, axis: usize, at: f64, near: f64) -> Result<Vec<bool>, String> {
        let points = self.points()?.par_iter();
        let is_on = |point: &Place| (f64::from(point[axis]) - at).abs() <= near;
        self.of_nodes(points.map(is_on).collect())
    }

    /// `is_in` gets a place, and how far beside its edge the shape still counts.
    fn by_place(&self, is_in: impl Fn([f64; 3], f64) -> bool + Sync) -> Result<Vec<bool>, String> {
        if let Shape::Grid(grid) = &self.results().shape {
            let [_, ny, nz] = grid.shape;
            let near = 1e-9 * grid.spacing.iter().copied().fold(0.0, f64::max);
            let middle = |cell: usize| {
                let cell = [cell / nz / ny, cell / nz % ny, cell % nz];
                [0, 1, 2].map(|i| grid.origin[i] + (cell[i] as f64 + 0.5) * grid.spacing[i])
            };
            let cells = (0..self.count).into_par_iter();
            return Ok(cells.map(|cell| is_in(middle(cell), near)).collect());
        }
        let near = [0, 1, 2]
            .into_iter()
            .map(|axis| self.ends(axis).map(|(.., near)| near))
            .try_fold(0.0, |most: f64, near| near.map(|near| most.max(near)))?;
        let points = self.points()?;
        if self.of == Kind::Nodes {
            let marks = points.par_iter();
            return Ok(marks
                .map(|point| is_in(point.map(f64::from), near))
                .collect());
        }
        let mesh = self.mesh()?;
        let mut corners = Vec::new();
        for cells in &mesh.cells {
            let element = Element::of(cells.vtk_type).ok_or("This element is not known.")?;
            corners.push((cells.nodes.shape[0], element.corners));
        }
        let mut marks = vec![false; self.count];
        let (mut entry, mut end) = (0, corners[0].0);
        for_each_element(self.results(), mesh, |number, nodes| {
            while number >= end {
                entry += 1;
                end += corners[entry].0;
            }
            let own = &nodes[..corners[entry].1];
            let sum = |axis: usize| -> f64 {
                own.iter()
                    .map(|node| f64::from(points[*node as usize][axis]))
                    .sum()
            };
            let middle = [0, 1, 2].map(|axis| sum(axis) / own.len() as f64);
            marks[number] = is_in(middle, near);
        })?;
        Ok(marks)
    }

    fn face(
        &self,
        element: u32,
        nodes: [u32; 4],
        angle: f64,
        is_flat: bool,
    ) -> Result<Vec<bool>, String> {
        let mesh = self.mesh()?;
        if !(0.0..=90.0).contains(&angle) {
            return Err("The angle must be from 0 to 90 degrees.".into());
        }
        let surface = self.run.outer_surface()?;
        let sorted = |mut nodes: [u32; 4]| {
            nodes.sort_unstable();
            nodes
        };
        // The faces of an element are beside each other.
        let first = surface.owner.partition_point(|owner| *owner < element);
        let start = (first..surface.owner.len())
            .take_while(|face| surface.owner[*face] == element)
            .find(|face| sorted(own(&surface.corners[*face])) == sorted(nodes))
            .ok_or(
                "This face lies inside of the part, where a cut or eroded elements have laid it \
                 open. Choose one on the outside.",
            )?;
        let faces = connected(&surface, self.points()?, start, angle, is_flat);
        if self.of == Kind::Elements {
            let mut marks = vec![false; self.count];
            for face in faces {
                marks[surface.owner[face] as usize] = true;
            }
            return Ok(marks);
        }
        let mut marks = vec![false; self.count];
        for node in faces.iter().flat_map(|face| own(&surface.corners[*face])) {
            marks[node as usize] = true;
        }
        self.add_middle_nodes(mesh, &surface, &faces, &mut marks)?;
        Ok(marks)
    }

    /// The nodes between the corners of faces. A surface has only the corners.
    fn add_middle_nodes(
        &self,
        mesh: &Mesh,
        surface: &Surface,
        faces: &[usize],
        marks: &mut [bool],
    ) -> Result<(), String> {
        let mut kinds = Vec::new();
        for cells in &mesh.cells {
            let element = Element::of(cells.vtk_type).ok_or("This element is not known.")?;
            kinds.push((element.nodes.len(), element));
        }
        if kinds.iter().all(|(count, kind)| *count == kind.corners) {
            return Ok(());
        }
        // Both rise.
        let mut left = faces.iter().copied().peekable();
        for_each_element(self.results(), mesh, |element, nodes| {
            while let Some(face) = left.next_if(|face| surface.owner[*face] as usize == element) {
                let Some((_, kind)) = kinds.iter().find(|(count, _)| *count == nodes.len()) else {
                    continue;
                };
                let corners = surface.corners[face];
                let on_face: Vec<[f64; 3]> = (0..kind.corners)
                    .filter(|corner| corners.contains(&nodes[*corner]))
                    .map(|corner| kind.nodes[corner])
                    .collect();
                for place in kind.corners..nodes.len() {
                    let at = kind.nodes[place];
                    // It lies half way between two corners of the face.
                    let is_end =
                        |end: &[f64; 3]| on_face.contains(&[0, 1, 2].map(|i| 2.0 * at[i] - end[i]));
                    if on_face.iter().any(is_end) {
                        marks[nodes[place] as usize] = true;
                    }
                }
            }
        })
    }
}

fn marked(count: usize, numbers: &[u32], what: &str) -> Result<Vec<bool>, String> {
    let mut marks = vec![false; count];
    for number in numbers {
        let mark = marks.get_mut(*number as usize);
        *mark.ok_or_else(|| format!("There is no {what} {number} in this run."))? = true;
    }
    Ok(marks)
}

/// The faces that are connected with one over edges where the surface bends little, in their order.
fn connected(
    surface: &Surface,
    points: &[Place],
    start: usize,
    angle: f64,
    is_flat: bool,
) -> Vec<usize> {
    let edges_of = |face: usize| {
        let corners = own(&surface.corners[face]);
        [0, 1, 2, 3].map(|n| {
            let (a, b) = (corners[n], corners[(n + 1) % 4]);
            [a.min(b), a.max(b)]
        })
    };
    let mut edges: Vec<([u32; 2], u32)> = (0..surface.corners.len())
        .into_par_iter()
        .flat_map_iter(|face| edges_of(face).map(|edge| (edge, face as u32)))
        // The last corner of a triangle is there twice.
        .filter(|([a, b], _)| a != b)
        .collect();
    edges.par_sort_unstable();
    let normal = |face: usize| {
        let [a, b, c, d] = surface.corners[face];
        let at = |node: u32| points[node as usize].map(f64::from);
        let minus = |p: [f64; 3], q: [f64; 3]| [0, 1, 2].map(|i| p[i] - q[i]);
        let (u, v) = match d {
            NONE => (minus(at(b), at(a)), minus(at(c), at(a))),
            _ => (minus(at(c), at(a)), minus(at(d), at(b))),
        };
        let normal = super::body::cross(u, v);
        let length = super::body::dot(normal, normal).sqrt();
        normal.map(|x| x / length)
    };
    // A little more than the angle, because the places are rounded.
    let least = angle.to_radians().cos() - 1e-6;
    let mut is_in = vec![false; surface.corners.len()];
    is_in[start] = true;
    let mut open = vec![start];
    while let Some(face) = open.pop() {
        let own_normal = normal(if is_flat { start } else { face });
        for edge in edges_of(face) {
            let first = edges.partition_point(|(other, _)| *other < edge);
            let same = edges[first..]
                .iter()
                .take_while(|(other, _)| *other == edge);
            for (_, other) in same {
                let other = *other as usize;
                if !is_in[other] && super::body::dot(own_normal, normal(other)) >= least {
                    is_in[other] = true;
                    open.push(other);
                }
            }
        }
    }
    (0..is_in.len()).filter(|face| is_in[*face]).collect()
}
