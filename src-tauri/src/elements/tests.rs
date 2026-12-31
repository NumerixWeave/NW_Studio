use super::{Element, Faces, Rule, ELEMENTS, RULES};

const PLACES: [[f64; 3]; 3] = [[0.2, 0.3, 0.1], [0.05, 0.6, 0.25], [0.7, 0.1, 0.15]];

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-12
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] - b[i])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn middle(places: &[[f64; 3]]) -> [f64; 3] {
    [0, 1, 2].map(|i| places.iter().map(|p| p[i]).sum::<f64>() / places.len() as f64)
}

#[test]
fn a_shape_function_is_one_at_its_node_and_zero_at_the_others() {
    for element in &ELEMENTS {
        for (place, at) in element.nodes.iter().enumerate() {
            for (node, shape) in element.shape(*at).into_iter().enumerate() {
                assert!(near(shape, f64::from(u8::from(node == place))));
            }
        }
        for at in PLACES {
            assert!(near(element.shape(at).iter().sum(), 1.));
        }
    }
}

#[test]
fn shape_functions_give_back_a_place_and_what_is_linear_or_square() {
    for element in &ELEMENTS {
        let square = |p: [f64; 3]| p[0] * p[0] - 2. * p[1] * p[2] + p[2] * p[2];
        for at in PLACES {
            let shape = element.shape(at);
            let sum = |of: &dyn Fn([f64; 3]) -> f64| -> f64 {
                let all = shape.iter().zip(element.nodes);
                all.map(|(shape, node)| shape * of(*node)).sum()
            };
            assert!((0..3).all(|axis| near(sum(&|p| p[axis]), at[axis])));
            if element.nodes.len() > element.corners {
                assert!(near(sum(&square), square(at)));
            }
        }
    }
}

#[test]
fn derivatives_agree_with_differences() {
    let step = 1e-5;
    for element in &ELEMENTS {
        for at in PLACES {
            let slopes = element.slopes(at);
            for axis in 0..3 {
                let moved = |by: f64| {
                    let mut at = at;
                    at[axis] += by;
                    element.shape(at)
                };
                let (more, less) = (moved(step), moved(-step));
                for (node, slope) in slopes.iter().enumerate() {
                    let difference = (more[node] - less[node]) / (2. * step);
                    assert!((slope[axis] - difference).abs() < 1e-9);
                }
            }
        }
    }
}

#[test]
fn faces_look_outward_and_close_the_volume() {
    for element in &ELEMENTS {
        let corners = &element.nodes[..element.corners];
        let mut volume = 0.;
        for face in element.faces {
            let at: Vec<[f64; 3]> = face
                .iter()
                .map(|corner| corners[*corner as usize])
                .collect();
            for two in at[1..].windows(2) {
                let normal = cross(minus(two[0], at[0]), minus(two[1], at[0]));
                assert!(dot(normal, minus(middle(&at), middle(corners))) > 0.);
                // The other corners are behind the face, none in front or on it.
                for (place, corner) in corners.iter().enumerate() {
                    let height = dot(normal, minus(*corner, at[0]));
                    let is_own = face.contains(&(place as u8));
                    assert!(if is_own {
                        near(height, 0.)
                    } else {
                        height < 0.
                    });
                }
                volume += dot(at[0], normal) / 6.;
            }
        }
        assert!(near(volume, element.volume));
    }
}

/// The two ends of the edge of each further node, as VTK's file formats list them.
#[test]
fn nodes_between_corners_are_in_the_order_of_vtk() {
    let tetrahedron = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
    let hexahedron = [
        [0, 1],
        [1, 2],
        [2, 3],
        [3, 0],
        [4, 5],
        [5, 6],
        [6, 7],
        [7, 4],
        [0, 4],
        [1, 5],
        [2, 6],
        [3, 7],
    ];
    for (vtk_type, edges) in [(24, &tetrahedron[..]), (25, &hexahedron[..])] {
        let element = Element::of(vtk_type).unwrap();
        assert_eq!(element.nodes.len(), element.corners + edges.len());
        for (node, ends) in element.nodes[element.corners..].iter().zip(edges) {
            assert_eq!(*node, middle(&ends.map(|end| element.nodes[end])));
        }
    }
}

/// The integral of x^i y^j z^k over the reference element.
fn integral(faces: Faces, [i, j, k]: [i32; 3]) -> f64 {
    if faces.len() == 4 {
        let factorial = |n: i32| (1..=n).map(f64::from).product::<f64>();
        return factorial(i) * factorial(j) * factorial(k) / factorial(i + j + k + 3);
    }
    let along = |n: i32| {
        if n % 2 == 0 {
            2. / f64::from(n + 1)
        } else {
            0.
        }
    };
    if faces.len() == 5 {
        let factorial = |n: i32| (1..=n).map(f64::from).product::<f64>();
        return factorial(i) * factorial(j) / factorial(i + j + 2) * along(k);
    }
    along(i) * along(j) * along(k)
}

#[test]
fn rules_integrate_what_they_must() {
    for (vtk_type, count, name) in RULES {
        let element = Element::of(vtk_type).unwrap();
        let rule = Rule::of(vtk_type, count, Some(name)).unwrap();
        assert_eq!((rule.name, rule.points.len()), (name, count));
        let weights: f64 = rule.points.iter().map(|point| point.weight).sum();
        assert!(near(weights, element.volume));
        // The highest power: of each axis for a hexahedron, of all together for a tetrahedron.
        let most = match name {
            "tet4-gauss-1" | "hex8-gauss-1" => 1,
            "tet10-gauss-4" => 2,
            "hex20-gauss-3x3x3-x-first" | "hex20-gauss-3x3x3-z-first" => 5,
            _ => 3,
        };
        let powers = (0..=most).flat_map(|i| (0..=most).map(move |j| [i, j]));
        for [i, j, k] in powers.flat_map(|[i, j]| (0..=most).map(move |k| [i, j, k])) {
            let is_too_high = match element.corners {
                4 => i + j + k > most,
                // Three points in the triangle, two along z.
                6 => i + j > 2,
                _ => false,
            };
            if is_too_high {
                continue;
            }
            let value = |p: [f64; 3]| p[0].powi(i) * p[1].powi(j) * p[2].powi(k);
            let sum: f64 = rule.points.iter().map(|p| p.weight * value(p.at)).sum();
            assert!(near(sum, integral(element.faces, [i, j, k])));
        }
    }
}

#[derive(serde::Deserialize)]
struct OfSolver {
    name: String,
    vtk_type: u8,
    nodes: Vec<[f64; 3]>,
    /// Place and weight.
    points: Vec<[f64; 4]>,
}

/// The nodes, points and weights in the order in which TiFEM has them: those of its own elements, and
/// of two tables for elements that a user can install.
#[test]
fn nodes_and_points_are_those_of_the_solver_line_by_line() {
    let all: Vec<OfSolver> = serde_json::from_str(include_str!("solver.json")).unwrap();
    let is_near = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-11);
    for of_solver in &all {
        let (name, vtk_type) = (&*of_solver.name, of_solver.vtk_type);
        let element = Element::of(vtk_type).unwrap();
        assert_eq!(element.nodes.len(), of_solver.nodes.len(), "{name}");
        for (own, node) in element.nodes.iter().zip(&of_solver.nodes) {
            assert!(is_near(own, node), "{name}: {own:?} and {node:?}");
        }
        let count = of_solver.points.len();
        let rule = Rule::of(vtk_type, count, Some(name)).unwrap();
        assert_eq!(rule.points.len(), count);
        for (number, (own, point)) in rule.points.iter().zip(&of_solver.points).enumerate() {
            let [x, y, z] = own.at;
            let own = [x, y, z, own.weight];
            assert!(
                is_near(&own, point),
                "{name}, {number}: {own:?} and {point:?}"
            );
        }
        // Points of a table never stand for a file that names no order.
        let is_table = vtk_type == 13 || name == "hex8-gauss-2x2x2-x-first";
        let usual = Rule::name_of(vtk_type, count, None);
        assert_eq!(usual == Some(name), !is_table, "{name}");
    }
    let not_there = |(vtk_type, _, _): &(u8, usize, &str)| {
        all.iter().all(|of_solver| of_solver.vtk_type != *vtk_type)
    };
    assert!(!RULES.iter().any(not_there));
}

/// Seen from the nodes, both names stand for the same points of a wedge whose triangles are counted
/// the other way round.
#[test]
fn the_two_orders_of_a_wedge_are_one_with_the_nodes_turned() {
    let element = Element::of(13).unwrap();
    let [one, other] = ["012", "021"].map(|corners| {
        let name = format!("wedge6-gauss-3x2-corners-{corners}");
        Rule::of(13, 6, Some(&name)).unwrap().points
    });
    for (one, other) in one.iter().zip(&other) {
        let (one, other) = (element.shape(one.at), element.shape(other.at));
        let turned = [0, 2, 1, 3, 5, 4].map(|node: usize| one[node]);
        assert!(turned.iter().zip(&other).all(|(a, b)| near(*a, *b)));
    }
}

/// The volume of a wedge whose sides are not plane, from its determinant by hand.
#[test]
fn the_points_of_a_distorted_wedge_add_up_to_its_volume() {
    let place = |[x, y, z]: [f64; 3]| [x + 0.2 * x * z, y + 0.1 * y * z, z + 0.3 * x];
    let element = Element::of(13).unwrap();
    let rule = Rule::of_shape(13, 6).unwrap();
    for order in [[0, 1, 2, 3, 4, 5], [0, 2, 1, 3, 5, 4]] {
        let mut volume = 0.;
        for point in &rule.points {
            let slopes = element.slopes(point.at);
            let row = |i: usize| {
                let along = |axis: usize| {
                    let all = slopes.iter().zip(order);
                    all.map(|(s, node)| s[axis] * place(element.nodes[node])[i])
                        .sum()
                };
                [0, 1, 2].map(along)
            };
            volume += point.weight * dot(row(0), cross(row(1), row(2)));
        }
        assert!(near(volume.abs(), 1. + 0.02 / 3. - 0.02), "{volume}");
        assert_eq!(volume < 0., order[1] == 2);
    }
}

#[test]
fn the_points_are_in_the_order_of_tifem() {
    let signs = |vtk_type, count| -> Vec<[i8; 3]> {
        let rule = Rule::of(vtk_type, count, None).unwrap();
        let sign = |x: f64| if x == 0. { 0 } else { x.signum() as i8 };
        rule.points.iter().map(|point| point.at.map(sign)).collect()
    };
    let z_first = [
        [-1, -1, -1],
        [-1, -1, 1],
        [-1, 1, -1],
        [-1, 1, 1],
        [1, -1, -1],
        [1, -1, 1],
        [1, 1, -1],
        [1, 1, 1],
    ];
    assert_eq!(signs(12, 8), z_first);
    assert_eq!(signs(25, 8), z_first.map(|[x, y, z]| [z, y, x]));
    let many = signs(25, 27);
    assert_eq!(
        many[..4],
        [[-1, -1, -1], [0, -1, -1], [1, -1, -1], [-1, 0, -1]]
    );
    assert_eq!((many[9], many[13]), ([-1, -1, 0], [0, 0, 0]));
    let near_corners = Rule::of(24, 4, None).unwrap().points;
    for (corner, point) in near_corners.iter().enumerate() {
        // The linear shape functions are the shares of the corners.
        let shares = Element::of(10).unwrap().shape(point.at);
        assert!(shares[corner] > 0.5);
    }
}

#[test]
fn a_name_chooses_another_order() {
    for (vtk_type, count, usual, other) in [
        (
            12,
            8,
            "hex8-gauss-2x2x2-z-first",
            "hex8-gauss-2x2x2-x-first",
        ),
        (
            25,
            8,
            "hex20-gauss-2x2x2-x-first",
            "hex20-gauss-2x2x2-z-first",
        ),
        (
            25,
            27,
            "hex20-gauss-3x3x3-x-first",
            "hex20-gauss-3x3x3-z-first",
        ),
    ] {
        let [none, usual, other] =
            [None, Some(usual), Some(other)].map(|name| Rule::of(vtk_type, count, name).unwrap());
        assert_eq!(none, usual);
        assert_ne!(other.points, usual.points);
        let turned = other.points.iter().map(|point| {
            let [x, y, z] = point.at;
            [z, y, x]
        });
        assert!(turned.eq(usual.points.iter().map(|point| point.at)));
    }
}

#[test]
fn points_whose_order_is_not_known_are_not_offered() {
    // A wedge has two known orders and no usual one.
    assert_eq!(Rule::of(13, 6, None), None);
    assert_eq!(Rule::names(13, 6).count(), 2);
    assert_eq!(Rule::of_shape(13, 8), None);
    assert_eq!(Rule::of(12, 27, None), None);
    assert_eq!(Rule::of(12, 8, Some("hex8-gauss-1")), None);
    assert_eq!(Rule::of(12, 8, Some("")), None);
    // One point has only one order, but a name that is not known still says nothing.
    let one = Rule::of(12, 1, None);
    assert_eq!(Rule::of(12, 1, Some("hex8-gauss-2x2x2-z-first")), one);
    assert_eq!(Rule::of(12, 1, Some("hex20-gauss-2x2x2-x-first")), None);
    assert_eq!(Rule::of(12, 1, Some("of my own")), None);
}

#[derive(serde::Deserialize)]
struct Solved {
    points: [[f64; 3]; 8],
    displacement: [[f64; 3]; 8],
    /// At each integration point: xx, yy, zz, xy, xz, yz.
    strain: [[f64; 6]; 8],
}

/// The small strain; the shear is half of the change of the angle.
fn strain(element: &Element, solved: &Solved, at: [f64; 3]) -> [f64; 6] {
    let slopes = element.slopes(at);
    // Derivatives of a value at the nodes by the reference coordinates.
    let by_reference = |values: &[[f64; 3]; 8], component: usize| {
        let each = |axis: usize| {
            let all = slopes.iter().zip(values);
            all.map(|(slope, value)| slope[axis] * value[component])
                .sum()
        };
        [0, 1, 2].map(each)
    };
    let [x, y, z] = [0, 1, 2].map(|i| by_reference(&solved.points, i));
    let size = dot(x, cross(y, z));
    let back = [cross(y, z), cross(z, x), cross(x, y)];
    let moved = [0, 1, 2].map(|i| by_reference(&solved.displacement, i));
    let by_place = |i: usize, j: usize| dot(moved[i], back[j]) / size;
    [(0, 0), (1, 1), (2, 2), (0, 1), (0, 2), (1, 2)]
        .map(|(i, j)| 0.5 * (by_place(i, j) + by_place(j, i)))
}

/// Three elements beside the hole of a plate under tension, as TiFEM wrote them for small strain.
/// The strain at each place fits the point with the same number and none of the others, so no other
/// order fits.
#[test]
fn the_strain_that_tifem_wrote_is_at_the_points_with_the_same_number() {
    let plate: Vec<Solved> = serde_json::from_str(include_str!("plate.json")).unwrap();
    assert_eq!(plate.len(), 3);
    let element = Element::of(12).unwrap();
    let rule = Rule::of(12, 8, None).unwrap();
    for solved in &plate {
        for (place, point) in rule.points.iter().enumerate() {
            let found = strain(element, solved, point.at);
            for (number, written) in solved.strain.iter().enumerate() {
                let off = found.iter().zip(written).map(|(a, b)| (a - b).abs());
                let off = off.fold(0., f64::max);
                assert!(if number == place {
                    off < 1e-7
                } else {
                    off > 1e-4
                });
            }
        }
    }
}
