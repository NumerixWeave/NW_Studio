//! The elements of a run in memory, which of them touch, and what the outside of the part is made of.
//!
//! A cell of a grid is an element with eight corners here, so that nothing else has to tell a grid
//! from a mesh. Places are those before any displacement.

use rayon::prelude::*;
use std::collections::BTreeMap;

use super::body::{cross, dot, mean, minus, Vector};
use super::values::{self, Which};
use crate::elements::Element;
use crate::view::field::own;
use crate::view::index::{Grid, Results, Shape, MAX_ELEMENTS};
use crate::view::surface::{Elements, MOST_FACES, NONE};

/// Pairs of a node or an edge with an element that are sorted at a time, 12 bytes each.
const AT_A_TIME: usize = 20_000_000;

/// What two elements must have in common to be connected.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    #[default]
    Faces,
    /// Or a face.
    Edges,
    /// Or an edge or a face.
    Corners,
}

enum Form {
    Mesh {
        elements: Elements,
        places: Vec<[f32; 3]>,
        /// See [`Elements::pairs`].
        pairs: Vec<[u32; 2]>,
        /// The faces that no other element has, and the side that each belongs to.
        outer: Vec<(u32, u32)>,
    },
    Grid {
        grid: Grid,
        /// The faces of a cell at its lower and its upper end along x, y and z.
        ends: [[usize; 2]; 3],
    },
}

pub struct Solid {
    form: Form,
    pub count: usize,
    /// Of each element, or one for all cells. The error is the reason why there are none.
    volumes: Result<Vec<f32>, String>,
    /// Names of the sides of the part. The first six are its ends along x, y and z.
    pub sides: Vec<String>,
}

impl Solid {
    pub fn read(results: &Results) -> Result<Self, String> {
        let mut sides: Vec<String> = ["x", "y", "z"]
            .iter()
            .flat_map(|axis| [format!("lowest {axis}"), format!("highest {axis}")])
            .collect();
        let mesh = match &results.shape {
            Shape::Mesh(mesh) => mesh,
            Shape::Grid(grid) => return Self::of_grid(grid, sides),
        };
        let elements = Elements::read(results, mesh)?;
        let places = results.points(mesh)?;
        let (pairs, outer) = elements.pairs(results, mesh)?;
        results.go_on()?;
        let volumes = values::volumes(results, mesh, &Which::All);
        results.go_on()?;
        let mut solid = Self {
            form: Form::Mesh {
                elements,
                places,
                pairs,
                outer: Vec::new(),
            },
            count: mesh.element_count(),
            volumes,
            sides: Vec::new(),
        };
        let found = solid.sides_of(&outer, &mut sides);
        if let Form::Mesh { outer: own, .. } = &mut solid.form {
            *own = outer.into_iter().zip(found).collect();
        }
        solid.sides = sides;
        Ok(solid)
    }

    fn of_grid(grid: &Grid, sides: Vec<String>) -> Result<Self, String> {
        let count = grid.shape.iter().product();
        let corners: f64 = grid.shape.iter().map(|n| *n as f64 + 1.0).product();
        if count > MAX_ELEMENTS || corners >= f64::from(u32::MAX) {
            return Err("This grid is too large to look for cracks in it.".into());
        }
        let cube = Element::of(12).ok_or("This element is not known.")?;
        let at_end = |axis: usize, end: f64| {
            let is_there =
                |face: &[u8]| (face.iter()).all(|corner| cube.nodes[*corner as usize][axis] == end);
            cube.faces.iter().position(|face| is_there(face))
        };
        let mut ends = [[0; 2]; 3];
        for (axis, ends) in ends.iter_mut().enumerate() {
            *ends = [-1.0, 1.0].map(|end| at_end(axis, end).unwrap_or_default());
        }
        Ok(Self {
            form: Form::Grid {
                grid: grid.clone(),
                ends,
            },
            count,
            volumes: Ok(vec![grid.spacing.iter().product::<f64>() as f32]),
            sides,
        })
    }

    /// The nodes at the corners of an element.
    pub fn corners(&self, element: usize) -> ([u32; 8], usize) {
        let mut all = [NONE; 8];
        match &self.form {
            Form::Mesh { elements, .. } => {
                let corners = elements.corners(element);
                all[..corners.len()].copy_from_slice(corners);
                (all, corners.len())
            }
            Form::Grid { grid, .. } => {
                let [_, ny, nz] = grid.shape;
                let cell = [element / nz / ny, element / nz % ny, element % nz];
                for (corner, node) in all.iter_mut().enumerate() {
                    // The order of a hexahedron: once around the lower face, then the upper one.
                    let [x, y, z] = [
                        cell[0] + usize::from(matches!(corner % 4, 1 | 2)),
                        cell[1] + usize::from(corner % 4 > 1),
                        cell[2] + corner / 4,
                    ];
                    *node = ((x * (ny + 1) + y) * (nz + 1) + z) as u32;
                }
                (all, 8)
            }
        }
    }

    pub fn place(&self, node: u32) -> Vector {
        match &self.form {
            Form::Mesh { places, .. } => places[node as usize].map(f64::from),
            Form::Grid { grid, .. } => {
                let [_, ny, nz] = grid.shape.map(|n| n + 1);
                let node = node as usize;
                let at = [node / nz / ny, node / nz % ny, node % nz];
                [0, 1, 2].map(|i| grid.origin[i] + at[i] as f64 * grid.spacing[i])
            }
        }
    }

    /// The mean of its corners.
    pub fn middle(&self, element: usize) -> Vector {
        let (corners, count) = self.corners(element);
        mean(corners[..count].iter().map(|node| self.place(*node)))
    }

    pub fn volume(&self, element: usize) -> Result<f64, &str> {
        match (&self.volumes, &self.form) {
            (Err(why), _) => Err(why),
            (Ok(volumes), Form::Mesh { .. }) => Ok(f64::from(volumes[element])),
            (Ok(volumes), Form::Grid { .. }) => Ok(f64::from(volumes[0])),
        }
    }

    pub fn volume_of(&self, elements: &[u32]) -> Result<f64, &str> {
        let each = elements
            .iter()
            .map(|element| self.volume(*element as usize));
        each.sum()
    }

    /// Of the whole part.
    pub fn whole(&self) -> Result<f64, &str> {
        match (&self.volumes, &self.form) {
            (Err(why), _) => Err(why),
            (Ok(volumes), Form::Mesh { .. }) => Ok(volumes.iter().map(|x| f64::from(*x)).sum()),
            (Ok(volumes), Form::Grid { .. }) => Ok(f64::from(volumes[0]) * self.count as f64),
        }
    }

    /// The corners of a face. A triangle has its last one twice.
    pub fn face(&self, id: u32) -> [Vector; 4] {
        self.face_nodes(id).map(|node| self.place(node))
    }

    pub fn face_nodes(&self, id: u32) -> [u32; 4] {
        match &self.form {
            Form::Mesh { elements, .. } => own(&elements.face(id)),
            Form::Grid { .. } => {
                let (corners, _) = self.corners(id as usize / MOST_FACES);
                let cube = Element::of(12).expect("Studio knows the hexahedron");
                let face = cube.faces[id as usize % MOST_FACES];
                [0, 1, 2, 3].map(|n| corners[usize::from(face[n])])
            }
        }
    }

    /// Hands over the faces of two elements that lie on each other.
    pub fn for_each_pair(&self, mut take: impl FnMut(u32, u32)) {
        match &self.form {
            Form::Mesh { pairs, .. } => pairs.iter().for_each(|[one, other]| take(*one, *other)),
            Form::Grid { grid, ends } => {
                let [nx, ny, nz] = grid.shape;
                let id = |cell: usize, face: usize| (cell * MOST_FACES + face) as u32;
                for cell in 0..self.count {
                    let at = [cell / nz / ny, cell / nz % ny, cell % nz];
                    for (axis, way) in [ny * nz, nz, 1].into_iter().enumerate() {
                        if at[axis] + 1 < [nx, ny, nz][axis] {
                            take(id(cell, ends[axis][1]), id(cell + way, ends[axis][0]));
                        }
                    }
                }
            }
        }
    }

    /// Hands over the faces on the outside, each with its side.
    pub fn for_each_outer(&self, mut take: impl FnMut(u32, u32)) {
        match &self.form {
            Form::Mesh { outer, .. } => outer.iter().for_each(|(face, side)| take(*face, *side)),
            Form::Grid { grid, ends } => {
                let [_, ny, nz] = grid.shape;
                for axis in 0..3 {
                    let others = [[1, 2], [0, 2], [0, 1]][axis];
                    for (end, face) in ends[axis].into_iter().enumerate() {
                        let mut at = [0; 3];
                        at[axis] = end * (grid.shape[axis] - 1);
                        for a in 0..grid.shape[others[0]] {
                            for b in 0..grid.shape[others[1]] {
                                (at[others[0]], at[others[1]]) = (a, b);
                                let cell = (at[0] * ny + at[1]) * nz + at[2];
                                take((cell * MOST_FACES + face) as u32, (2 * axis + end) as u32);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Puts the marked elements into connected groups. Gives the lowest element of the group for each
    /// of them, and `NONE` for the others.
    pub fn groups(&self, is_in: &[bool], by: By) -> Vec<u32> {
        let mut groups = Groups::new(self.count);
        self.for_each_pair(|one, other| {
            let (one, other) = (one / MOST_FACES as u32, other / MOST_FACES as u32);
            if is_in[one as usize] && is_in[other as usize] {
                groups.join(one, other);
            }
        });
        if by != By::Faces {
            self.join_over_nodes(is_in, by, &mut groups);
        }
        (0..self.count as u32)
            .map(|element| match is_in[element as usize] {
                true => groups.first(element),
                false => NONE,
            })
            .collect()
    }

    fn join_over_nodes(&self, is_in: &[bool], by: By, groups: &mut Groups) {
        let marked: Vec<u32> = (0..self.count as u32)
            .filter(|element| is_in[*element as usize])
            .collect();
        // An element has 8 corners or 12 edges at most.
        let rounds = 1 + marked.len() * 12 / AT_A_TIME;
        for round in 0..rounds {
            let keys = |element: &u32| {
                let element = *element;
                let mut keys = Vec::with_capacity(12);
                let mut add = |a: u32, b: u32| {
                    if a as usize % rounds == round {
                        keys.push([a, b, element]);
                    }
                };
                let (corners, count) = self.corners(element as usize);
                if by == By::Corners {
                    corners[..count].iter().for_each(|node| add(*node, *node));
                } else {
                    let kind = Element::with_corners(count);
                    for face in kind.map_or(&[][..], |kind| kind.faces) {
                        for (n, corner) in face.iter().enumerate() {
                            let ends = [*corner, face[(n + 1) % face.len()]];
                            let [a, b] = ends.map(|corner| corners[usize::from(corner)]);
                            // The other face at this edge has it the other way round.
                            if a < b {
                                add(a, b);
                            }
                        }
                    }
                }
                keys
            };
            let mut all: Vec<[u32; 3]> = marked.par_iter().flat_map_iter(keys).collect();
            all.par_sort_unstable();
            for two in all.windows(2).filter(|two| two[0][..2] == two[1][..2]) {
                groups.join(two[0][2], two[1][2]);
            }
        }
    }

    /// The side of each outer face. Faces at an end of the part along x, y or z belong to that end.
    /// The others are taken together as far as they are connected over edges, and get a name from
    /// their shape.
    fn sides_of(&self, outer: &[u32], sides: &mut Vec<String>) -> Vec<u32> {
        let Form::Mesh {
            elements, places, ..
        } = &self.form
        else {
            return Vec::new();
        };
        let corners: Vec<[u32; 4]> = outer.iter().map(|id| own(&elements.face(*id))).collect();
        let mut ends = [[f32::MAX, f32::MIN]; 3];
        for node in corners.iter().flatten() {
            for (end, x) in ends.iter_mut().zip(places[*node as usize]) {
                *end = [end[0].min(x), end[1].max(x)];
            }
        }
        let end_of = |corners: &[u32; 4]| {
            (0..6).find(|side| {
                let (axis, end) = (side / 2, side % 2);
                let [low, high] = ends[axis];
                let near = 1e-5 * (high - low) + 2.0 * f32::EPSILON * low.abs().max(high.abs());
                let is_there =
                    |node: &u32| (places[*node as usize][axis] - ends[axis][end]).abs() <= near;
                corners.iter().all(is_there)
            })
        };
        let mut found: Vec<u32> = (corners.par_iter())
            .map(|corners| end_of(corners).map_or(NONE, |side| side as u32))
            .collect();
        // The faces at each edge.
        let mut edges: Vec<[u32; 3]> = (corners.par_iter().enumerate())
            .flat_map_iter(|(face, corners)| {
                (0..4).filter_map(move |n| {
                    let (a, b) = (corners[n], corners[(n + 1) % 4]);
                    (a != b).then_some([a.min(b), a.max(b), face as u32])
                })
            })
            .collect();
        edges.par_sort_unstable();
        let mut groups = Groups::new(outer.len());
        // Edges between such a group and an end of the part, with one face of the group.
        let mut rim = Vec::new();
        for same in edges.chunk_by(|a, b| a[..2] == b[..2]) {
            let mut others = same.iter().filter(|edge| found[edge[2] as usize] == NONE);
            let Some([a, b, first]) = others.next() else {
                continue;
            };
            let count = 1 + others.map(|other| groups.join(*first, other[2])).count();
            if count < same.len() {
                rim.push([*a, *b, *first]);
            }
        }
        let mut shapes: BTreeMap<u32, Outside> = BTreeMap::new();
        for (face, id) in outer.iter().enumerate().filter(|(n, _)| found[*n] == NONE) {
            let shape = shapes.entry(groups.first(face as u32)).or_default();
            shape.add(&self.face(*id), self.middle(*id as usize / MOST_FACES));
        }
        for [a, b, face] in rim {
            if let Some(shape) = shapes.get_mut(&groups.first(face)) {
                shape.rim.push([a, b]);
            }
        }
        let mut counts = BTreeMap::new();
        for shape in shapes.values_mut() {
            let kind = shape.kind();
            let count = counts.entry(kind).or_insert(0);
            *count += 1;
            shape.side = sides.len() as u32;
            sides.push(format!("{kind} {count}"));
        }
        for (face, side) in found.iter_mut().enumerate() {
            if *side == NONE {
                *side = shapes[&groups.first(face as u32)].side;
            }
        }
        found
    }
}

/// Connected faces on the outside that are not at an end of the part.
#[derive(Default)]
struct Outside {
    area: f64,
    /// The sum of the areas as vectors that look outward.
    vector: Vector,
    /// The sum of place times area, for the middle.
    moment: Vector,
    /// The sum of the products of place and area vector: three times the volume inside of a closed
    /// surface.
    inside: f64,
    /// The edges that these faces share with an end of the part.
    rim: Vec<[u32; 2]>,
    side: u32,
}

impl Outside {
    fn add(&mut self, corners: &[Vector; 4], inner: Vector) {
        let vector = outward(corners, inner);
        let middle = mean(corners.iter().copied());
        let area = dot(vector, vector).sqrt();
        self.area += area;
        self.inside += dot(middle, vector);
        for i in 0..3 {
            self.vector[i] += vector[i];
            self.moment[i] += area * middle[i];
        }
    }

    /// Faces that look at each other enclose a space without material: a hole when that space is
    /// open at two ends or more, a notch with one, and a void with none.
    fn kind(&self) -> &'static str {
        let middle = self.moment.map(|x| x / self.area);
        let enclosed = self.inside - dot(middle, self.vector);
        if enclosed.abs() < 1e-4 * self.area.powf(1.5) {
            let is_closed = dot(self.vector, self.vector).sqrt() < 1e-3 * self.area;
            return if is_closed { "slit" } else { "side" };
        }
        match self.openings() {
            _ if enclosed > 0.0 => "side",
            0 => "void",
            1 => "notch",
            _ => "hole",
        }
    }

    /// How many closed lines the rim has.
    fn openings(&self) -> usize {
        let mut nodes: Vec<u32> = self.rim.iter().flatten().copied().collect();
        nodes.sort_unstable();
        nodes.dedup();
        let at = |node: u32| nodes.partition_point(|other| *other < node) as u32;
        let mut lines = Groups::new(nodes.len());
        for [a, b] in &self.rim {
            lines.join(at(*a), at(*b));
        }
        (0..nodes.len() as u32)
            .filter(|node| lines.first(*node) == *node)
            .count()
    }
}

/// Numbers in groups, each named by its lowest number.
pub struct Groups(Vec<u32>);

impl Groups {
    pub fn new(count: usize) -> Self {
        Self((0..count as u32).collect())
    }

    pub fn first(&mut self, number: u32) -> u32 {
        let all = &mut self.0;
        let mut at = number;
        while all[at as usize] != at {
            all[at as usize] = all[all[at as usize] as usize];
            at = all[at as usize];
        }
        at
    }

    pub fn join(&mut self, one: u32, other: u32) {
        let (one, other) = (self.first(one), self.first(other));
        self.0[one.max(other) as usize] = one.min(other);
    }
}

/// The area of a face as a vector across it. A square that is not flat has that of its rim.
fn area_of(corners: &[Vector; 4]) -> Vector {
    let [a, b, c, d] = *corners;
    cross(minus(c, a), minus(d, b)).map(|x| x / 2.0)
}

/// The same, looking away from a place.
pub fn outward(corners: &[Vector; 4], from: Vector) -> Vector {
    let area = area_of(corners);
    let way = minus(mean(corners.iter().copied()), from);
    if dot(area, way) < 0.0 {
        area.map(|x| -x)
    } else {
        area
    }
}
