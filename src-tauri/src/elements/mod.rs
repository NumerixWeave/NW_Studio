//! The kinds of elements that Studio knows, by VTK's number for them: nodes, faces, shape functions
//! and integration points.
//!
//! Nodes are in VTK's order. The reference hexahedron goes from -1 to 1 along each axis. The
//! reference tetrahedron has its corners at the origin and at 1 on each axis. The reference wedge
//! has a triangle like that at z = -1 and at z = 1.

#[cfg(test)]
mod tests;

/// Corners of the faces, by the place of the node within the element. They run counterclockwise,
/// seen from outside.
pub type Faces = &'static [&'static [u8]];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cell {
    Hexahedron,
    Tetrahedron,
    Wedge,
}

#[derive(Debug, PartialEq)]
pub struct Element {
    pub vtk_type: u8,
    /// Reference coordinates of the nodes: the corners, then the middles of edges.
    pub nodes: &'static [[f64; 3]],
    pub corners: usize,
    pub faces: Faces,
    /// Of the reference element.
    pub volume: f64,
    cell: Cell,
}

const HEXAHEDRON: &[[f64; 3]; 20] = &[
    [-1., -1., -1.],
    [1., -1., -1.],
    [1., 1., -1.],
    [-1., 1., -1.],
    [-1., -1., 1.],
    [1., -1., 1.],
    [1., 1., 1.],
    [-1., 1., 1.],
    [0., -1., -1.],
    [1., 0., -1.],
    [0., 1., -1.],
    [-1., 0., -1.],
    [0., -1., 1.],
    [1., 0., 1.],
    [0., 1., 1.],
    [-1., 0., 1.],
    [-1., -1., 0.],
    [1., -1., 0.],
    [1., 1., 0.],
    [-1., 1., 0.],
];
const TETRAHEDRON: &[[f64; 3]; 10] = &[
    [0., 0., 0.],
    [1., 0., 0.],
    [0., 1., 0.],
    [0., 0., 1.],
    [0.5, 0., 0.],
    [0.5, 0.5, 0.],
    [0., 0.5, 0.],
    [0., 0., 0.5],
    [0.5, 0., 0.5],
    [0., 0.5, 0.5],
];
/// The order of VTK since 9.7, and of Abaqus. Older files can have the triangles the other way
/// round. The Jacobian is then negative, but the shape functions still belong to their nodes.
const WEDGE: &[[f64; 3]; 6] = &[
    [0., 0., -1.],
    [1., 0., -1.],
    [0., 1., -1.],
    [0., 0., 1.],
    [1., 0., 1.],
    [0., 1., 1.],
];

const TETRAHEDRON_FACES: Faces = &[&[0, 2, 1], &[0, 1, 3], &[1, 2, 3], &[2, 0, 3]];
const HEXAHEDRON_FACES: Faces = &[
    &[0, 3, 2, 1],
    &[4, 5, 6, 7],
    &[0, 1, 5, 4],
    &[1, 2, 6, 5],
    &[2, 3, 7, 6],
    &[3, 0, 4, 7],
];
const WEDGE_FACES: Faces = &[
    &[0, 2, 1],
    &[3, 4, 5],
    &[0, 1, 4, 3],
    &[1, 2, 5, 4],
    &[2, 0, 3, 5],
];

const fn hexahedron(vtk_type: u8, nodes: &'static [[f64; 3]]) -> Element {
    Element {
        vtk_type,
        nodes,
        corners: 8,
        faces: HEXAHEDRON_FACES,
        volume: 8.0,
        cell: Cell::Hexahedron,
    }
}

const fn tetrahedron(vtk_type: u8, nodes: &'static [[f64; 3]]) -> Element {
    Element {
        vtk_type,
        nodes,
        corners: 4,
        faces: TETRAHEDRON_FACES,
        volume: 1.0 / 6.0,
        cell: Cell::Tetrahedron,
    }
}

/// Of one element.
pub const MOST_NODES: usize = 20;

static ELEMENTS: [Element; 5] = [
    tetrahedron(10, TETRAHEDRON.split_at(4).0),
    hexahedron(12, HEXAHEDRON.split_at(8).0),
    Element {
        vtk_type: WEDGE_TYPE,
        nodes: WEDGE,
        corners: 6,
        faces: WEDGE_FACES,
        volume: 1.0,
        cell: Cell::Wedge,
    },
    tetrahedron(24, TETRAHEDRON),
    hexahedron(25, HEXAHEDRON),
];

impl Element {
    pub fn of(vtk_type: u8) -> Option<&'static Self> {
        ELEMENTS.iter().find(|element| element.vtk_type == vtk_type)
    }

    /// It has nodes between its corners.
    pub fn is_curved(&self) -> bool {
        self.nodes.len() > self.corners
    }

    /// Whether a corner is at the end of the edge on which a node between corners lies. Both are
    /// places within the element.
    pub fn is_end(&self, corner: usize, node: usize) -> bool {
        let (corner, node) = (self.nodes[corner], self.nodes[node]);
        let other = [0, 1, 2].map(|i| 2. * node[i] - corner[i]);
        self.nodes[..self.corners].contains(&other)
    }

    /// The middle of the reference element.
    pub fn middle(&self) -> [f64; 3] {
        let corners = &self.nodes[..self.corners];
        [0, 1, 2].map(|i| corners.iter().map(|x| x[i]).sum::<f64>() / self.corners as f64)
    }

    /// How far a place of the reference element lies outside of it: below zero inside, zero on a face.
    /// 1 is half the length of the element.
    pub fn excess(&self, [x, y, z]: [f64; 3]) -> f64 {
        let of_triangle = |third: f64| 2. * (-x).max(-y).max(-third);
        match self.cell {
            Cell::Hexahedron => x.abs().max(y.abs()).max(z.abs()) - 1.,
            Cell::Tetrahedron => of_triangle(1. - x - y - z).max(-2. * z),
            Cell::Wedge => of_triangle(1. - x - y).max(z.abs() - 1.),
        }
    }

    pub fn is_tetrahedron(&self) -> bool {
        self.cell == Cell::Tetrahedron
    }

    /// The kind without nodes between its corners.
    pub fn with_corners(count: usize) -> Option<&'static Self> {
        let is_it = |kind: &&Self| kind.corners == count && kind.nodes.len() == count;
        ELEMENTS.iter().find(is_it)
    }

    /// The shape function of each node at a place of the reference element.
    pub fn shape(&self, at: [f64; 3]) -> Vec<f64> {
        self.shape_and_slopes(at).map(|(shape, _)| shape).collect()
    }

    /// The derivatives of the shape function of each node by the three reference coordinates.
    pub fn slopes(&self, at: [f64; 3]) -> Vec<[f64; 3]> {
        self.shape_and_slopes(at)
            .map(|(_, slopes)| slopes)
            .collect()
    }

    /// Both without a list for each, for work that needs them millions of times.
    pub fn shape_and_slopes(&self, at: [f64; 3]) -> impl Iterator<Item = (f64, [f64; 3])> + '_ {
        let is_curved = self.is_curved();
        self.nodes.iter().map(move |node| match self.cell {
            Cell::Hexahedron => hexahedron_at(*node, at, is_curved),
            Cell::Tetrahedron if is_curved => curved_tetrahedron_at(*node, at),
            Cell::Tetrahedron => share(*node, at),
            Cell::Wedge => {
                let (in_triangle, slopes) = share([node[0], node[1], 0.], [at[0], at[1], 0.]);
                let along = 0.5 * (1. + node[2] * at[2]);
                let by_z = in_triangle * 0.5 * node[2];
                (
                    in_triangle * along,
                    [slopes[0] * along, slopes[1] * along, by_z],
                )
            }
        })
    }
}

/// The product of one factor for each axis, and its derivatives.
fn product(factors: [f64; 3], slopes: [f64; 3]) -> (f64, [f64; 3]) {
    let [a, b, c] = factors;
    let by = [slopes[0] * b * c, a * slopes[1] * c, a * b * slopes[2]];
    (a * b * c, by)
}

fn hexahedron_at(node: [f64; 3], at: [f64; 3], is_curved: bool) -> (f64, [f64; 3]) {
    // A node in the middle of an edge has a zero for the axis along it.
    let is_middle = |axis: usize| node[axis] == 0.;
    let factors = [0, 1, 2].map(|axis| match is_middle(axis) {
        true => 1. - at[axis] * at[axis],
        false => 0.5 * (1. + node[axis] * at[axis]),
    });
    let slopes = [0, 1, 2].map(|axis| match is_middle(axis) {
        true => -2. * at[axis],
        false => 0.5 * node[axis],
    });
    let (shape, by) = product(factors, slopes);
    if !is_curved || (0..3).any(is_middle) {
        return (shape, by);
    }
    // Makes a corner zero at the middles of its edges.
    let more = (0..3).map(|axis| node[axis] * at[axis]).sum::<f64>() - 2.;
    let slope = |axis: usize| by[axis] * more + shape * node[axis];
    (shape * more, [0, 1, 2].map(slope))
}

/// The linear function of a tetrahedron that is 1 at a corner and 0 at the others.
fn share(corner: [f64; 3], at: [f64; 3]) -> (f64, [f64; 3]) {
    match corner.iter().position(|x| *x == 1.) {
        Some(axis) => (at[axis], [0, 1, 2].map(|i| f64::from(u8::from(i == axis)))),
        None => (1. - at.iter().sum::<f64>(), [-1.; 3]),
    }
}

fn curved_tetrahedron_at(node: [f64; 3], at: [f64; 3]) -> (f64, [f64; 3]) {
    // The share of each corner in the place of the node: 1 at the corner itself, 0.5 for both ends
    // of an edge.
    let ends = TETRAHEDRON[..4]
        .iter()
        .filter(|corner| share(**corner, node).0 > 0.);
    let mut ends = ends.map(|corner| share(*corner, at));
    let (a, by_a) = ends.next().expect("a node has a corner or an edge");
    match ends.next() {
        None => (a * (2. * a - 1.), by_a.map(|slope| (4. * a - 1.) * slope)),
        Some((b, by_b)) => (
            4. * a * b,
            [0, 1, 2].map(|i| 4. * (by_a[i] * b + a * by_b[i])),
        ),
    }
}

/// An integration point of the reference element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub at: [f64; 3],
    pub weight: f64,
}

/// Integration points in the order in which a file has their values.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// The name for it in an index of results.
    pub name: &'static str,
    pub points: Vec<Point>,
}

/// VTK's number of the element, number of points, and name. The first entry for an element and a
/// number of points is the order in which TiFEM keeps them, and it stands for a file that names
/// none, except for wedges, see [`WEDGE_TYPE`]. "z-first" says that z changes from each point to the
/// next, then y, then x. The names for wedges give the corners near which the three points of each
/// triangle lie, in their order; the lower triangle comes first.
const RULES: [(u8, usize, &str); 11] = [
    (10, 1, "tet4-gauss-1"),
    (12, 1, "hex8-gauss-1"),
    (12, 8, "hex8-gauss-2x2x2-z-first"),
    (24, 4, "tet10-gauss-4"),
    (25, 8, "hex20-gauss-2x2x2-x-first"),
    (25, 27, "hex20-gauss-3x3x3-x-first"),
    (12, 8, "hex8-gauss-2x2x2-x-first"),
    (25, 8, "hex20-gauss-2x2x2-z-first"),
    (25, 27, "hex20-gauss-3x3x3-z-first"),
    (WEDGE_TYPE, 6, "wedge6-gauss-3x2-corners-012"),
    (WEDGE_TYPE, 6, "wedge6-gauss-3x2-corners-021"),
];

/// TiFEM has no points of its own for a wedge: they come from a table that the user installs. So
/// there is no usual order that could stand for a file that names none.
const WEDGE_TYPE: u8 = 13;

/// The name that Studio writes for points that have none of the orders here.
pub const OWN_TABLE: &str = "own-table";

/// Whoever wrote the index has compared the points with the known orders, and none fits. Any other name
/// that is not known may be a mistake, which the user can correct, but this is final.
pub fn is_own_order(name: Option<&str>) -> bool {
    name.is_some_and(|name| name.starts_with("own-"))
}

impl Rule {
    /// The name of the order of `count` points of an element: the one that the file names, else
    /// TiFEM's, if it has one. `None` where the order is not known: nothing may then be said about single points.
    pub fn name_of(vtk_type: u8, count: usize, named: Option<&str>) -> Option<&'static str> {
        let (.., name) = RULES.into_iter().find(|(element, points, name)| {
            // One point has only one order, so a name for more points does not speak against it.
            let is_it = |named| {
                named == *name || (*points == 1 && Self::points_named(vtk_type, named).is_some())
            };
            let is_right = named.map_or(vtk_type != WEDGE_TYPE, is_it);
            (*element, *points) == (vtk_type, count) && is_right
        })?;
        Some(name)
    }

    /// All orders of `count` points of an element.
    pub fn names(vtk_type: u8, count: usize) -> impl Iterator<Item = &'static str> {
        let rules = RULES.into_iter();
        rules
            .filter(move |(element, points, _)| (*element, *points) == (vtk_type, count))
            .map(|(.., name)| name)
    }

    /// All orders of an element, whatever its number of points.
    pub fn all_names(vtk_type: u8) -> impl Iterator<Item = &'static str> {
        let rules = RULES.into_iter();
        rules
            .filter(move |(element, ..)| *element == vtk_type)
            .map(|(.., name)| name)
    }

    /// How many points of an element a name stands for. `None` for a name that is not known.
    pub fn points_named(vtk_type: u8, named: &str) -> Option<usize> {
        let mut rules = RULES.into_iter();
        let (_, count, _) =
            rules.find(|(element, _, name)| (*element, *name) == (vtk_type, named))?;
        Some(count)
    }

    /// The points in any order, for what depends on the shape of an element only, such as its volume.
    pub fn of_shape(vtk_type: u8, count: usize) -> Option<Self> {
        let name = Self::names(vtk_type, count).next()?;
        Self::of(vtk_type, count, Some(name))
    }

    /// The points themselves, in the order of [`Rule::name_of`].
    pub fn of(vtk_type: u8, count: usize, named: Option<&str>) -> Option<Self> {
        let name = Self::name_of(vtk_type, count, named)?;
        let points = match (vtk_type, count) {
            (10, _) => vec![Point {
                at: [0.25; 3],
                weight: 1. / 6.,
            }],
            (24, _) => near_corners(),
            (WEDGE_TYPE, _) => in_triangles(name.ends_with("021")),
            (12, 1) => cube(&[(0., 2.)]),
            (_, 27) => {
                let far = 0.6_f64.sqrt();
                cube(&[(-far, 5. / 9.), (0., 8. / 9.), (far, 5. / 9.)])
            }
            _ => {
                let far = (1. / 3_f64).sqrt();
                cube(&[(-far, 1.), (far, 1.)])
            }
        };
        let is_z_first = name.ends_with("z-first");
        let turned = |mut point: Point| {
            if is_z_first {
                point.at.reverse();
            }
            point
        };
        let points = points.into_iter().map(turned).collect();
        Some(Self { name, points })
    }
}

/// The places and weights of one axis, taken for all three. x changes from each point to the next.
fn cube(line: &[(f64, f64)]) -> Vec<Point> {
    let mut points = Vec::new();
    for (z, by_z) in line {
        for (y, by_y) in line {
            for (x, by_x) in line {
                points.push(Point {
                    at: [*x, *y, *z],
                    weight: by_x * by_y * by_z,
                });
            }
        }
    }
    points
}

/// Four points of a tetrahedron, each near the corner with the same number.
fn near_corners() -> Vec<Point> {
    let root = 5_f64.sqrt();
    let (far, near) = ((5. - root) / 20., (5. + 3. * root) / 20.);
    TETRAHEDRON[..4]
        .iter()
        .map(|corner| Point {
            at: corner.map(|x| if x == 1. { near } else { far }),
            weight: 1. / 24.,
        })
        .collect()
}

/// Three points of each of two triangles of a wedge, each near a corner. The rule is exact for squares
/// in the triangle and for cubes along z, so for the volume of any wedge with straight edges.
fn in_triangles(is_turned: bool) -> Vec<Point> {
    let far = (1. / 3_f64).sqrt();
    let corners = if is_turned { [0, 2, 1] } else { [0, 1, 2] };
    let near = |z: f64| {
        corners.map(|corner| {
            let [x, y, _] = WEDGE[corner];
            let of = |x: f64| if x == 1. { 2. / 3. } else { 1. / 6. };
            Point {
                at: [of(x), of(y), z],
                weight: 1. / 6.,
            }
        })
    };
    [near(-far), near(far)].concat()
}
