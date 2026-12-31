use serde_json::{json, Value};
use std::path::Path;

use super::deformed::{Displacement, Of};
use super::field::{choices, Mean, Reduce};
use super::index::{Mesh, Results, Shape, INDEX};
use super::open::{Views, Wanted};
use super::surface::{Cut, Elements, Surface, MOST_FACES, NONE};
use crate::elements::Element;

mod blender_cache;
mod blender_layers;
mod deformed;
mod facts;
mod kinds;
mod recovery;
mod tensor;

pub(crate) struct Run(tempfile::TempDir);

impl Run {
    pub(crate) fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }

    pub(crate) fn floats(
        &self,
        file: &str,
        shape: &[usize],
        numbers: impl IntoIterator<Item = f32>,
    ) -> Value {
        let bytes: Vec<u8> = numbers.into_iter().flat_map(f32::to_le_bytes).collect();
        std::fs::write(self.path().join(file), bytes).unwrap();
        json!({"file": file, "dtype": "float32", "shape": shape})
    }

    pub(crate) fn whole(
        &self,
        file: &str,
        shape: &[usize],
        numbers: impl IntoIterator<Item = i32>,
    ) -> Value {
        let bytes: Vec<u8> = numbers.into_iter().flat_map(i32::to_le_bytes).collect();
        std::fs::write(self.path().join(file), bytes).unwrap();
        json!({"file": file, "dtype": "int32", "shape": shape})
    }

    pub(crate) fn index(&self, shape: (&str, Value), steps: Value) -> Result<Results, String> {
        let mut index = json!({"format": "numerixweave.view", "version": 1, "steps": steps});
        index[shape.0] = shape.1;
        std::fs::write(self.path().join(INDEX), index.to_string()).unwrap();
        Results::open(self.path())
    }
}

pub(crate) fn with(mut array: Value, more: Value) -> Value {
    let more = more.as_object().unwrap().clone();
    array.as_object_mut().unwrap().extend(more);
    array
}

/// A block of n x n x n cubes, each cut into elements of one type. The edge of the block is 1.
pub(crate) fn block(run: &Run, n: usize, vtk_type: u8) -> Value {
    let row = n + 1;
    let id = |x: usize, y: usize, z: usize| (x + row * (y + row * z)) as i32;
    let points = (0..row.pow(3)).flat_map(|i| [i % row, i / row % row, i / row / row]);
    let points = run.floats(
        "points",
        &[row.pow(3), 3],
        points.map(|x| x as f32 / n as f32),
    );
    let parts: &[&[usize]] = match vtk_type {
        12 => &[&[0, 1, 2, 3, 4, 5, 6, 7]],
        13 => &[&[0, 1, 2, 4, 5, 6], &[0, 2, 3, 4, 6, 7]],
        // The same cut in every cube, so that the triangles of two neighbours meet.
        10 => &[
            &[0, 1, 2, 6],
            &[0, 2, 3, 6],
            &[0, 3, 7, 6],
            &[0, 7, 4, 6],
            &[0, 4, 5, 6],
            &[0, 5, 1, 6],
        ],
        _ => unreachable!(),
    };
    let mut nodes = Vec::new();
    for cube in 0..n.pow(3) {
        let (x, y, z) = (cube % n, cube / n % n, cube / n / n);
        let corners = [
            id(x, y, z),
            id(x + 1, y, z),
            id(x + 1, y + 1, z),
            id(x, y + 1, z),
            id(x, y, z + 1),
            id(x + 1, y, z + 1),
            id(x + 1, y + 1, z + 1),
            id(x, y + 1, z + 1),
        ];
        nodes.extend(
            parts
                .iter()
                .flat_map(|part| part.iter().map(|corner| corners[*corner])),
        );
    }
    let shape = [n.pow(3) * parts.len(), parts[0].len()];
    let cells = with(
        run.whole("cells", &shape, nodes),
        json!({"vtk_type": vtk_type}),
    );
    json!({"points": points, "cells": [cells]})
}

fn mesh(results: &Results) -> &Mesh {
    match &results.shape {
        Shape::Mesh(mesh) => mesh,
        Shape::Grid(_) => panic!("a grid"),
    }
}

fn surface(results: &Results) -> (Surface, Vec<[f32; 3]>) {
    let points = results.points(mesh(results)).unwrap();
    (
        Surface::find(results, mesh(results), &points).unwrap(),
        points,
    )
}

fn cut_of(
    whole: &Surface,
    results: &Results,
    mesh: &Mesh,
    points: &[[f32; 3]],
    cut: Cut,
) -> Result<Surface, String> {
    let elements = Elements::read(results, mesh)?;
    let mut is_shown = vec![true; mesh.element_count()];
    elements.cut(points, cut, &mut is_shown)?;
    whole.of_shown(results, &elements, points, &is_shown)
}

/// Volume inside of a surface whose faces all look outward, else less.
fn volume(surface: &Surface, points: &[[f32; 3]]) -> f64 {
    let at = |node: u32| points[node as usize].map(|x| f64::from(x) - 0.5);
    let part = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
        (a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.0
    };
    let of_face = |corners: &[u32; 4]| {
        let [a, b, c, d] = *corners;
        let first = part(at(a), at(b), at(c));
        first
            + if d == NONE {
                0.0
            } else {
                part(at(a), at(c), at(d))
            }
    };
    surface.corners.iter().map(of_face).sum()
}

#[test]
fn finds_the_outer_faces_of_every_kind_of_element() {
    for (vtk_type, faces, triangles) in [
        (12, 6 * 9, 12 * 9),
        (13, 8 * 9, 12 * 9),
        (10, 12 * 9, 12 * 9),
    ] {
        let run = Run::new();
        let results = run
            .index(("mesh", block(&run, 3, vtk_type)), json!([]))
            .unwrap();
        let (surface, points) = surface(&results);
        assert_eq!(surface.corners.len(), faces, "type {vtk_type}");
        assert_eq!(surface.triangles(), triangles);
        assert!(
            (volume(&surface, &points) - 1.0).abs() < 1e-6,
            "type {vtk_type}"
        );
        // Every corner is on the outside, and belongs to the element behind the face.
        for (corners, owner) in surface.corners.iter().zip(&surface.owner) {
            let places = corners
                .iter()
                .filter(|c| **c != NONE)
                .map(|c| points[*c as usize]);
            let is_side = |axis: usize, side: f32| places.clone().all(|p| p[axis] == side);
            assert!((0..3).any(|axis| is_side(axis, 0.0) || is_side(axis, 1.0)));
            assert!((*owner as usize) < mesh(&results).element_count());
        }
    }
}

#[test]
fn elements_that_are_numbered_the_other_way_round_look_outward_too() {
    let run = Run::new();
    let points = [
        [0., 0., 0.],
        [1., 0., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [1., 0., 1.],
        [0., 1., 1.],
    ];
    let points = run.floats("p", &[6, 3], points.into_iter().flatten());
    for order in [[0, 1, 2, 3, 4, 5], [0, 2, 1, 3, 5, 4]] {
        let cells = with(run.whole("c", &[1, 6], order), json!({"vtk_type": 13}));
        let results = run.index(
            ("mesh", json!({"points": points, "cells": [cells]})),
            json!([]),
        );
        let results = results.unwrap();
        let (surface, points) = surface(&results);
        assert_eq!((surface.corners.len(), surface.triangles()), (5, 8));
        assert!((volume(&surface, &points) - 0.5).abs() < 1e-6);
    }
}

#[test]
fn a_search_in_rounds_finds_the_same_surface() {
    let run = Run::new();
    let results = run.index(("mesh", block(&run, 4, 10)), json!([])).unwrap();
    let (whole, points) = surface(&results);
    for at_a_time in [1, 100, 1000] {
        let rounds = Surface::find_in_rounds(&results, mesh(&results), &points, at_a_time);
        assert_eq!(rounds.unwrap(), whole);
    }
}

#[test]
fn elements_of_two_types_share_a_face_and_curved_ones_are_shown_straight() {
    let run = Run::new();
    // A cube with a wedge on its side x = 1; both are counted on from each other.
    let corners = [
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [1., 0., 1.],
        [1., 1., 1.],
        [0., 1., 1.],
        [2., 0., 0.],
        [2., 0., 1.],
    ];
    let points = run.floats("p", &[10, 3], corners.into_iter().flatten());
    // The nodes in the middle of the edges do not matter, so any will do.
    let curved = (0..8).chain([0; 12]);
    let cells = json!([
        with(run.whole("a", &[1, 20], curved), json!({"vtk_type": 25})),
        with(
            run.whole("b", &[1, 6], [1, 8, 2, 5, 9, 6]),
            json!({"vtk_type": 13})
        ),
    ]);
    let value = with(run.floats("v", &[2], [3., 7.]), json!({"at": "element"}));
    let steps = json!([{"step": 0, "fields": {"v": value}}]);
    let results = run
        .index(("mesh", json!({"points": points, "cells": cells})), steps)
        .unwrap();
    let (surface, points) = surface(&results);
    assert_eq!(surface.owner, [0, 0, 0, 0, 0, 1, 1, 1, 1]);
    assert!((volume(&surface, &points) - 1.5).abs() < 1e-6);
    let values = results.values(0, "v", Reduce::Component(0)).unwrap();
    let numbers = surface.numbers(&values);
    assert_eq!(numbers.len(), 4 * surface.corners.len());
    assert_eq!((numbers[0], numbers[19], numbers[20]), (3., 3., 7.));
    assert_eq!(surface.places(&points).len(), 3 * numbers.len());
}

#[test]
fn values_come_from_nodes_elements_and_integration_points() {
    let run = Run::new();
    let shape = ("mesh", block(&run, 1, 12));
    let names = ["xx", "yy", "zz", "xy", "xz", "yz"];
    // Two points of one element: the mean is 100 in x, and 10 in xz.
    let stress = [150., 0., 0., 0., 20., 0., 50., 0., 0., 0., 0., 0.];
    let mut fields = json!({
        "move": with(run.floats("move", &[8, 3], (0..24).map(|i| (i % 3) as f32)), json!({"at": "node"})),
        "stress": with(run.floats("stress", &[1, 2, 6], stress),
            json!({"at": "point", "components": names, "unit": "MPa", "quantity": "stress", "measure": "Cauchy"})),
        "plain": with(run.floats("plain", &[1], [f32::NAN]), json!({"at": "element"})),
    });
    fields["strain"] = fields["stress"].clone();
    fields["strain"]["quantity"] = json!("strain");
    let results = run
        .index(shape, json!([{"step": 4, "time": 0.5, "fields": fields}]))
        .unwrap();

    let length = results.values(4, "move", Reduce::Length).unwrap();
    assert!(length.is_at_nodes && length.mean == Mean::None);
    assert_eq!(length.numbers, [5_f32.sqrt(); 8]);
    let mises = results.values(4, "stress", Reduce::Mises).unwrap();
    assert!(!mises.is_at_nodes && mises.mean == Mean::Plain);
    assert_eq!(mises.numbers, [(100_f32.powi(2) + 3. * 100.).sqrt()]);
    assert_eq!(
        results
            .values(4, "stress", Reduce::Component(4))
            .unwrap()
            .numbers,
        [10.]
    );
    assert!(results
        .values(4, "plain", Reduce::Component(0))
        .unwrap()
        .numbers[0]
        .is_nan());

    let fields = &results.steps[0].fields;
    assert_eq!(choices(&fields["plain"]), [Reduce::Component(0)]);
    assert_eq!(choices(&fields["move"])[0], Reduce::Length);
    assert_eq!(choices(&fields["stress"])[0], Reduce::Mises);
    assert_eq!(choices(&fields["strain"])[0], Reduce::Component(0));
    let error = |step, name: &str, reduce| results.values(step, name, reduce).unwrap_err();
    assert!(error(4, "move", Reduce::Component(3)).contains("no number 3"));
    assert!(error(4, "move", Reduce::Mises).contains("no equivalent stress"));
    assert!(error(4, "heat", Reduce::Length).contains("no field"));
    assert!(error(5, "move", Reduce::Length).contains("Step 5"));
}

#[test]
fn a_layer_of_a_grid_is_the_same_along_every_axis() {
    let run = Run::new();
    let [nx, ny, nz] = [3, 4, 5];
    // Two numbers in each cell; the second says where the cell is.
    let cells =
        (0..nx * ny * nz).flat_map(|i| [0, 100 * (i / nz / ny) + 10 * (i / nz % ny) + i % nz]);
    let field = with(
        run.whole("f", &[nx, ny, nz, 2], cells.map(|n| n as i32)),
        json!({"at": "cell"}),
    );
    let grid = json!({"shape": [nx, ny, nz], "spacing": [1, 1, 1], "origin": [0, 0, 0]});
    let results = run
        .index(("grid", grid), json!([{"step": 0, "fields": {"f": field}}]))
        .unwrap();
    let slice = |axis, place| results.slice(0, "f", Reduce::Component(1), axis, place);
    let expected = |cell: &dyn Fn(usize, usize) -> usize, columns: usize, rows: usize| {
        let all = (0..rows).flat_map(|v| (0..columns).map(move |u| (u, v)));
        all.map(|(u, v)| cell(u, v) as f32).collect::<Vec<_>>()
    };
    assert_eq!(
        slice(0, 2).unwrap(),
        expected(&|y, z| 200 + 10 * y + z, ny, nz)
    );
    assert_eq!(
        slice(1, 3).unwrap(),
        expected(&|x, z| 100 * x + 30 + z, nx, nz)
    );
    assert_eq!(
        slice(2, 4).unwrap(),
        expected(&|x, y| 100 * x + 10 * y + 4, nx, ny)
    );
    assert!(slice(1, 4).is_err() && slice(3, 0).is_err());
    assert!(results.values(0, "f", Reduce::Component(0)).is_err());
}

#[test]
fn an_index_that_does_not_fit_is_refused() {
    let run = Run::new();
    let good = block(&run, 1, 12);
    let refused = |change: &dyn Fn(&mut Value)| {
        let mut mesh = good.clone();
        change(&mut mesh);
        run.index(("mesh", mesh), json!([])).unwrap_err()
    };
    assert!(refused(&|mesh| mesh["cells"][0]["vtk_type"] = json!(42)).contains("type 42"));
    assert!(refused(&|mesh| mesh["cells"][0]["shape"] = json!([1, 6])).contains("need 8"));
    assert!(refused(&|mesh| mesh["cells"] = json!([])).contains("no elements"));
    let huge = json!([u64::MAX, 8]);
    assert!(refused(&|mesh| mesh["cells"][0]["shape"] = huge.clone()).contains("too many"));
    assert!(refused(&|mesh| mesh["points"]["shape"] = json!([8, 2])).contains("three numbers"));
    let region = run.whole("r", &[2], [0, 0]);
    assert!(refused(&|mesh| mesh["element_region"] = region.clone()).contains("regions"));
    assert!(refused(&|mesh| mesh["node_sets"] = json!({"a": good["points"]})).contains("\"a\""));

    let at = |step: u64| json!({"step": step, "fields": {}});
    let twice = run
        .index(("mesh", good.clone()), json!([at(1), at(1)]))
        .unwrap_err();
    assert!(twice.contains("step 1 comes after step 1"));
    let field = with(run.floats("v", &[3], [0.; 3]), json!({"at": "node"}));
    let steps = json!([{"step": 0, "fields": {"v": field}}]);
    assert!(run
        .index(("mesh", good.clone()), steps)
        .unwrap_err()
        .contains("does not fit"));
    let both = run.index(
        (
            "grid",
            json!({"shape": [0, 1, 1], "spacing": [1, 1, 1], "origin": [0, 0, 0]}),
        ),
        json!([]),
    );
    assert!(both.unwrap_err().contains("no usable size"));

    std::fs::write(
        run.path().join(INDEX),
        r#"{"format": "numerixweave.view", "version": 2}"#,
    )
    .unwrap();
    assert!(Results::open(run.path())
        .unwrap_err()
        .contains("another version"));
    std::fs::write(run.path().join(INDEX), "{").unwrap();
    assert!(Results::open(run.path()).unwrap_err().contains("damaged"));
    std::fs::remove_file(run.path().join(INDEX)).unwrap();
    assert!(Results::open(run.path()).unwrap_err().contains("no index"));
}

#[test]
fn an_order_of_the_points_that_is_not_known_only_takes_the_points_away() {
    let run = Run::new();
    let mut shape = block(&run, 1, 12);
    let mut order = |name: Option<&str>| {
        if let Some(name) = name {
            shape["cells"][0]["point_order"] = json!(name);
        }
        let results = run.index(("mesh", shape.clone()), json!([])).unwrap();
        assert_eq!(surface(&results).0.corners.len(), 6);
        mesh(&results).cells[0].rule(8)
    };
    let known = "hex8-gauss-2x2x2-z-first";
    assert_eq!(order(None), Some(known));
    assert_eq!(order(Some(known)), Some(known));
    assert_eq!(order(Some("hex20-gauss-2x2x2-x-first")), None);
    assert_eq!(order(Some("of my own")), None);
}

#[test]
fn files_outside_of_the_run_and_files_that_are_not_complete_are_not_read() {
    let run = Run::new();
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(outside.path(), [0; 96]).unwrap();
    let mut mesh = block(&run, 1, 12);
    let mut points = |file: &str| {
        mesh["points"]["file"] = json!(file);
        let results = run.index(("mesh", mesh.clone()), json!([])).unwrap();
        let Shape::Mesh(mesh) = &results.shape else {
            panic!()
        };
        results.points(mesh).map(|points| points.len())
    };
    assert_eq!(points("points"), Ok(8));
    assert!(points(outside.path().to_str().unwrap())
        .unwrap_err()
        .contains("not in the folder"));
    assert!(points("../points").is_err());
    assert!(points("").is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside.path(), run.path().join("link")).unwrap();
        assert!(points("link").unwrap_err().contains("not in the folder"));
    }
    assert!(points("nothing").unwrap_err().contains("missing"));
    std::fs::write(run.path().join("points"), [0; 95]).unwrap();
    assert!(points("points").unwrap_err().contains("not complete"));
}

#[test]
fn a_node_that_does_not_exist_is_refused() {
    for node in [8, -1] {
        let run = Run::new();
        let shape = block(&run, 1, 12);
        run.whole("cells", &[1, 8], [0, 1, 2, 3, 4, 5, 6, node]);
        let results = run.index(("mesh", shape), json!([])).unwrap();
        let points = results.points(mesh(&results)).unwrap();
        let error = Surface::find(&results, mesh(&results), &points).unwrap_err();
        assert!(error.contains("not possible"));
    }
}

#[test]
fn elements_with_corners_that_are_one_node_leave_no_holes() {
    // Eight blocks around an axis, each closed to a wedge: the nodes 0 and 9 are the axis.
    let run = Run::new();
    let turn = |i: usize| (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
    let ring = |z: f32| {
        let around = (0..8).map(turn).map(move |(y, x)| [x, y, z]);
        std::iter::once([0., 0., z]).chain(around)
    };
    let points = run.floats("p", &[18, 3], ring(0.).chain(ring(1.)).flatten());
    let around = (0..8).flat_map(|i| {
        let (a, b) = (1 + i, 1 + (i + 1) % 8);
        [0, a, b, 0, 9, 9 + a, 9 + b, 9]
    });
    let cells = with(run.whole("c", &[8, 8], around), json!({"vtk_type": 12}));
    let shape = json!({"points": points, "cells": [cells]});
    let results = run.index(("mesh", shape), json!([])).unwrap();
    let (surface, points) = surface(&results);
    assert_eq!((surface.corners.len(), surface.triangles()), (24, 32));
    let octagon = 2.0 * std::f64::consts::SQRT_2;
    assert!((volume(&surface, &points) - octagon).abs() < 1e-6);
}

#[test]
fn a_mesh_that_is_damaged_is_refused_and_not_shown_with_holes() {
    let run = Run::new();
    let refused = |nodes: Vec<i32>| {
        let mut shape = block(&run, 2, 12);
        let count = nodes.len() / 8;
        shape["cells"] = json!([with(
            run.whole("cells", &[count, 8], nodes),
            json!({"vtk_type": 12})
        )]);
        let results = run.index(("mesh", shape), json!([])).unwrap();
        let points = results.points(mesh(&results)).unwrap();
        Surface::find(&results, mesh(&results), &points).unwrap_err()
    };
    let one = [0, 1, 4, 3, 9, 10, 13, 12];
    let beside = [1, 2, 5, 4, 10, 11, 14, 13];
    // Not written yet; there twice; there twice beside another one.
    assert!(refused(vec![0; 64]).contains("damaged"));
    assert!(refused([one, one].concat()).contains("damaged"));
    assert!(refused([one, one, beside].concat()).contains("damaged"));
}

#[test]
fn values_at_nodes_are_drawn_where_the_nodes_are() {
    for vtk_type in [12, 13, 10] {
        let run = Run::new();
        let mesh_shape = block(&run, 2, vtk_type);
        let place = |i: usize| (i % 3) as f32 / 2. + 5. * (i / 3 % 3) as f32 + 50. * (i / 9) as f32;
        let field = with(
            run.floats("v", &[27], (0..27).map(place)),
            json!({"at": "node"}),
        );
        let steps = json!([{"step": 0, "fields": {"v": field}}]);
        let results = run.index(("mesh", mesh_shape), steps).unwrap();
        let (surface, points) = surface(&results);
        let values = results.values(0, "v", Reduce::Component(0)).unwrap();
        let numbers = surface.numbers(&values);
        for (number, p) in numbers.iter().zip(surface.places(&points).chunks_exact(3)) {
            assert_eq!(*number, p[0] + 10. * p[1] + 100. * p[2]);
        }
    }
}

#[test]
fn an_equivalent_stress_goes_by_the_names_of_the_components() {
    // By hand: 0.5 (20^2 + 30^2 + 50^2) + 3 (4^2 + 5^2 + 6^2) = 1900 + 231.
    let expected = 2131_f32.sqrt();
    let six = [
        ("xx", 60.),
        ("yy", 40.),
        ("zz", 10.),
        ("yz", 5.),
        ("xz", 6.),
        ("xy", 4.),
    ];
    let nine = [
        ("xx", 60.),
        ("xy", 4.),
        ("xz", 6.),
        ("yx", 4.),
        ("yy", 40.),
        ("yz", 5.),
        ("zx", 6.),
        ("zy", 5.),
        ("zz", 10.),
    ];
    for stress in [&six[..], &nine[..]] {
        let run = Run::new();
        let (names, numbers): (Vec<&str>, Vec<f32>) = stress.iter().copied().unzip();
        let more = json!({"at": "element", "components": names, "quantity": "stress"});
        let field = with(run.floats("s", &[1, stress.len()], numbers), more);
        let steps = json!([{"step": 0, "fields": {"s": field}}]);
        let results = run.index(("mesh", block(&run, 1, 12)), steps).unwrap();
        assert_eq!(
            results.values(0, "s", Reduce::Mises).unwrap().numbers,
            [expected]
        );
    }
}

#[test]
fn every_face_of_an_element_has_a_number_of_its_own() {
    for element in (0..=u8::MAX).filter_map(Element::of) {
        assert!(element.faces.len() <= MOST_FACES);
    }
}

#[test]
fn a_tetrahedron_with_ten_nodes_has_four_faces() {
    let run = Run::new();
    let corners = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let points = run.floats("p", &[4, 3], corners.into_iter().flatten());
    let nodes = (0..4).chain([0; 6]);
    let cells = with(run.whole("c", &[1, 10], nodes), json!({"vtk_type": 24}));
    let shape = json!({"points": points, "cells": [cells]});
    let results = run.index(("mesh", shape), json!([])).unwrap();
    let (surface, points) = surface(&results);
    assert_eq!(surface.triangles(), 4);
    assert!((volume(&surface, &points) - 1. / 6.).abs() < 1e-6);
}

#[test]
fn a_size_that_no_file_has_reserves_nothing() {
    let run = Run::new();
    let field = |shape: Value, at: &str| {
        let field = json!({"file": "none", "dtype": "float32", "shape": shape, "at": at});
        json!([{"step": 0, "fields": {"f": field}}])
    };
    for shape in [
        json!([8, 1_u64 << 50]),
        json!([8, 1_u64 << 32, 1_u64 << 32]),
        json!([8, 101]),
    ] {
        let refused = run.index(("mesh", block(&run, 1, 12)), field(shape, "node"));
        assert!(refused.unwrap_err().contains("does not fit"));
    }
    let refused = run.index(
        ("mesh", block(&run, 1, 12)),
        field(json!([1, 1_u64 << 40]), "point"),
    );
    assert!(refused.unwrap_err().contains("does not fit"));

    let grid = |shape: [u64; 3]| {
        let grid = json!({"shape": shape, "spacing": [1, 1, 1], "origin": [0, 0, 0]});
        run.index(("grid", grid), field(json!(shape), "cell"))
    };
    assert!(grid([1 << 25, 1 << 25, 1])
        .unwrap_err()
        .contains("no usable size"));
    let slice = |shape, axis| {
        let results = grid(shape).unwrap();
        results
            .slice(0, "f", Reduce::Component(0), axis, 0)
            .unwrap_err()
    };
    assert!(slice([1, 300_000, 300_000], 0).contains("too large"));
    assert!(slice([4000, 4000, 4000], 1).contains("missing"));
}

#[test]
fn the_index_keeps_no_key_that_it_does_not_know() {
    let run = Run::new();
    let mut shape = block(&run, 1, 12);
    shape["later"] = json!({"a": [1, 2]});
    shape["cells"][0]["later"] = json!([1, 2]);
    assert!(run.index(("mesh", shape), json!([])).is_ok());
}

#[cfg(unix)]
#[test]
fn links_out_of_the_run_and_pipes_are_not_opened() {
    let (run, other) = (Run::new(), Run::new());
    other
        .index(("mesh", block(&other, 1, 12)), json!([]))
        .unwrap();
    let index = run.path().join(INDEX);
    std::os::unix::fs::symlink(other.path().join(INDEX), &index).unwrap();
    assert!(Results::open(run.path()).unwrap_err().contains("no index"));
    std::fs::remove_file(&index).unwrap();
    let pipe = |path: &Path| {
        let name = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    };
    pipe(&index);
    assert!(Results::open(run.path()).unwrap_err().contains("no index"));
    std::fs::remove_file(&index).unwrap();
    let shape = block(&run, 1, 12);
    std::fs::remove_file(run.path().join("points")).unwrap();
    pipe(&run.path().join("points"));
    let results = run.index(("mesh", shape), json!([])).unwrap();
    assert!(results
        .points(mesh(&results))
        .unwrap_err()
        .contains("missing"));
}

#[test]
fn a_place_is_read_from_the_file() {
    let run = Run::new();
    let stress = [150., 0., 0., 0., 20., 0., 50., 0., 0., 0., 0., 0.];
    let more = json!({"at": "point", "components": ["xx", "yy", "zz", "xy", "xz", "yz"], "quantity": "stress"});
    let field = with(run.floats("s", &[1, 2, 6], stress), more);
    let steps = json!([{"step": 0, "fields": {"s": field}}]);
    let results = run.index(("mesh", block(&run, 1, 12)), steps).unwrap();
    let probe = results.probe(0, "s", Reduce::Mises, &[0]).unwrap();
    assert_eq!(
        (probe.points, &probe.components[..]),
        (2, &[100., 0., 0., 0., 10., 0.][..])
    );
    assert!((probe.value - 10300_f64.sqrt()).abs() < 1e-9);
    assert!(results.probe(0, "s", Reduce::Mises, &[1]).is_err());
    assert!(results.probe(0, "s", Reduce::Mises, &[0, 0, 0]).is_err());

    let field = with(run.whole("f", &[2, 3, 4], 0..24), json!({"at": "cell"}));
    let grid = json!({"shape": [2, 3, 4], "spacing": [1, 1, 1], "origin": [0, 0, 0]});
    let results = run
        .index(("grid", grid), json!([{"step": 0, "fields": {"f": field}}]))
        .unwrap();
    let at = |place: &[usize]| {
        results
            .probe(0, "f", Reduce::Component(0), place)
            .map(|p| p.value)
    };
    assert_eq!(at(&[1, 2, 3]), Ok(23.));
    assert_eq!(at(&[1, 0, 2]), Ok(14.));
    assert!(at(&[2, 0, 0]).is_err() && at(&[1]).is_err());
}

#[test]
fn the_mean_of_an_element_is_weighted_by_the_volumes_of_its_points() {
    let run = Run::new();
    let volumes =
        |numbers: &[f32], shape: &[usize]| run.floats("w", shape, numbers.iter().copied());
    let named = json!({"at": "point", "components": ["xx", "yy", "zz", "xy", "xz", "yz"], "quantity": "stress"});
    // Eight elements with two points each; the first point has three quarters of the volume.
    let stress = (0..8).flat_map(|e| {
        let first = [100. * e as f32, 0., 0., 0., 0., 0.];
        [first, [0.; 6]].concat()
    });
    let steps = json!([{"step": 0, "fields": {
        "s": with(run.floats("s", &[8, 2, 6], stress), named),
        "other": with(run.floats("o", &[8, 4], (0..32).map(|n| n as f32)), json!({"at": "point"})),
        "e": with(run.floats("e", &[8], (0..8).map(|n| n as f32)), json!({"at": "element"})),
    }}]);
    let open = |array: Value| {
        let mut shape = block(&run, 2, 12);
        shape["point_volumes"] = array;
        run.index(("mesh", shape), steps.clone())
    };
    let results = open(volumes(&[0.3, 0.1].repeat(8), &[8, 2])).unwrap();
    let values = results.values(0, "s", Reduce::Mises).unwrap();
    assert_eq!(values.mean, Mean::Weighted);
    for (element, number) in values.numbers.iter().enumerate() {
        assert!((number - 75. * element as f32).abs() < 1e-3);
        let probe = results.probe(0, "s", Reduce::Mises, &[element]).unwrap();
        assert_eq!(
            (probe.value as f32, probe.mean, probe.points),
            (*number, Mean::Weighted, 2)
        );
    }
    // A field with another number of points, and one without any, do not use them.
    let other = results.values(0, "other", Reduce::Component(0)).unwrap();
    assert_eq!((other.mean, other.numbers[1]), (Mean::Plain, 5.5));
    assert_eq!(
        results.values(0, "e", Reduce::Component(0)).unwrap().mean,
        Mean::None
    );

    for bad in [f32::NAN, -0.3, f32::INFINITY] {
        let mut numbers = [0.3, 0.1].repeat(8);
        numbers[14] = bad;
        let results = open(volumes(&numbers, &[8, 2])).unwrap();
        assert!(results
            .values(0, "s", Reduce::Mises)
            .unwrap_err()
            .contains("damaged"));
        assert!(results
            .probe(0, "s", Reduce::Mises, &[7])
            .unwrap_err()
            .contains("damaged"));
        assert!(results.probe(0, "s", Reduce::Mises, &[0]).is_ok());
    }
    let mut numbers = [0.3, 0.1].repeat(8);
    numbers[2..4].fill(0.);
    let results = open(volumes(&numbers, &[8, 2])).unwrap();
    assert!(results.values(0, "s", Reduce::Mises).is_err());
    assert!(open(volumes(&[1.; 14], &[7, 2]))
        .unwrap_err()
        .contains("volumes"));
    assert!(open(run.whole("w", &[8, 2], [1; 16]))
        .unwrap_err()
        .contains("volumes"));
    // The file is shorter than the index says.
    let long = json!({"file": "w", "dtype": "float64", "shape": [8, 2]});
    volumes(&[1.; 16], &[8, 2]);
    assert!(open(long)
        .unwrap()
        .values(0, "s", Reduce::Mises)
        .unwrap_err()
        .contains("not complete"));
}

#[test]
fn a_cut_leaves_the_surface_of_the_elements_that_are_shown() {
    for vtk_type in [12, 13, 10] {
        let run = Run::new();
        let shape = block(&run, 4, vtk_type);
        let results = run.index(("mesh", shape.clone()), json!([])).unwrap();
        let (whole, points) = surface(&results);
        let width = mesh(&results).cells[0].nodes.shape[1];
        let bytes = std::fs::read(run.path().join("cells")).unwrap();
        let nodes: Vec<i32> = bytes
            .chunks_exact(4)
            .map(|b| i32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        for (axis, at, above) in [
            (0, 0.5, false),
            (1, 0.3, true),
            (2, 0.6, false),
            (0, 0.45, true),
        ] {
            let left = cut_of(
                &whole,
                &results,
                mesh(&results),
                &points,
                Cut { axis, at, above },
            )
            .unwrap();
            // The same elements as a mesh of their own.
            let mut kept = Vec::new();
            let mut numbers = Vec::new();
            for (number, element) in nodes.chunks_exact(width).enumerate() {
                let along = element.iter().map(|n| f64::from(points[*n as usize][axis]));
                if (along.sum::<f64>() / width as f64 > at) == above {
                    kept.extend_from_slice(element);
                    numbers.push(number as u32);
                }
            }
            let mut alone = shape.clone();
            let cells = run.whole("kept", &[numbers.len(), width], kept);
            alone["cells"] = json!([with(cells, json!({"vtk_type": vtk_type}))]);
            let alone = run.index(("mesh", alone), json!([])).unwrap();
            let expected = surface(&alone).0;
            let sorted = |faces: Vec<([u32; 4], u32)>| {
                let mut faces = faces;
                faces.sort_unstable();
                faces
            };
            let owners = expected.owner.iter().map(|o| numbers[*o as usize]);
            assert_eq!(
                sorted(
                    left.corners
                        .iter()
                        .copied()
                        .zip(left.owner.iter().copied())
                        .collect()
                ),
                sorted(expected.corners.iter().copied().zip(owners).collect()),
                "type {vtk_type}, axis {axis} at {at}"
            );
        }
        let cut = |axis, at| {
            cut_of(
                &whole,
                &results,
                mesh(&results),
                &points,
                Cut {
                    axis,
                    at,
                    above: false,
                },
            )
        };
        assert_eq!(cut(0, 2.).unwrap().owner.len(), whole.owner.len());
        assert!(cut(0, -1.).unwrap_err().contains("No element"));
        assert!(cut(3, 0.5).is_err() && cut(0, f64::NAN).is_err());
    }
}

#[test]
fn eroded_elements_are_left_out_of_the_picture_and_of_the_range() {
    let run = Run::new();
    let bytes = |file: &str, numbers: &[i8]| {
        let all: Vec<u8> = numbers.iter().map(|n| *n as u8).collect();
        std::fs::write(run.path().join(file), all).unwrap();
        json!({"file": file, "dtype": "int8", "shape": [27], "at": "element", "quantity": "eroded"})
    };
    // A block of 3 x 3 x 3; the element in a corner goes first, then the one in the middle too.
    let mut gone = [0_i8; 27];
    let whole = bytes("e0", &gone);
    gone[26] = 1;
    let corner = bytes("e1", &gone);
    gone[13] = 2;
    let middle = bytes("e2", &gone);
    let stress = with(
        run.floats("s", &[27], (0..27).map(|n| n as f32)),
        json!({"at": "element"}),
    );
    // The far corner of the block belongs to the element in the corner only.
    let node = with(
        run.floats("n", &[64], (0..64).map(|n| n as f32)),
        json!({"at": "node"}),
    );
    let step = |step: u64, eroded: Value| json!({"step": step, "fields": {"s": stress, "n": node, "eroded": eroded}});
    let steps = json!([step(0, whole), step(1, corner), step(2, middle), {"step": 3, "fields": {"s": stress}}]);
    run.index(("mesh", block(&run, 3, 12)), steps).unwrap();
    let opened = Views::default().open(run.path()).unwrap();
    let faces = |cut, step| {
        let bytes = opened.picture(cut, step).unwrap();
        u32::from_le_bytes(bytes[..4].try_into().unwrap())
    };
    assert_eq!(
        [0, 1, 2, 3].map(|step| faces(None, Some(step))),
        [54, 54, 60, 54]
    );
    assert_eq!(faces(None, None), 54);
    let count = |step| opened.eroded(step).unwrap().count;
    assert_eq!([0, 1, 2, 3].map(count), [0, 1, 2, 0]);
    assert_ne!(opened.eroded(1).unwrap().key, opened.eroded(2).unwrap().key);

    let range = |field: &str, step, without_eroded, cut| {
        let wanted = Wanted {
            step,
            field: field.into(),
            reduce: Reduce::Component(0),
            layer: None,
            cut,
            without_eroded,
            recovered: false,
            over: Default::default(),
        };
        let bytes = opened.numbers(&wanted).unwrap();
        let picture = faces(cut, without_eroded.then_some(step)) as usize;
        assert_eq!(bytes.len(), 20 + 16 * picture);
        assert_eq!(bytes[0] & 2, 0);
        f32::from_le_bytes(bytes[12..16].try_into().unwrap())
    };
    assert_eq!(
        (range("s", 1, false, None), range("s", 1, true, None)),
        (26., 25.)
    );
    assert_eq!(
        (range("n", 1, false, None), range("n", 1, true, None)),
        (63., 62.)
    );
    assert_eq!(
        (range("s", 0, true, None), range("s", 3, true, None)),
        (26., 26.)
    );
    // With a cut that leaves the lower two thirds: the hole in the middle is laid open as well.
    let cut = Some(Cut {
        axis: 2,
        at: 0.6,
        above: false,
    });
    assert_eq!((faces(cut, None), faces(cut, Some(2))), (42, 46));
    assert_eq!(range("s", 2, true, cut), 25.);
    // A field that does not say it in whole numbers for each element is not used.
    let bad = with(
        run.floats("b", &[27], [0.; 27]),
        json!({"at": "element", "quantity": "eroded"}),
    );
    run.index(
        ("mesh", block(&run, 3, 12)),
        json!([{"step": 0, "fields": {"b": bad}}]),
    )
    .unwrap();
    let opened = Views::default().open(run.path()).unwrap();
    assert!(opened.eroded(0).unwrap_err().contains("usable"));
}

#[test]
fn volumes_stay_beside_their_points_in_a_long_file() {
    // More than one piece of the file, and volumes that differ from element to element.
    let run = Run::new();
    let n = 45;
    let count = n * n * n;
    let mut shape = block(&run, n, 12);
    let numbers = (0..count * 8 * 6).map(|i| (i % 1013) as f32);
    let more = json!({"at": "point"});
    let field = with(run.floats("s", &[count, 8, 6], numbers), more);
    let volumes = (0..count * 8).map(|i| 1. + (i % 7) as f32);
    shape["point_volumes"] = run.floats("w", &[count, 8], volumes);
    let steps = json!([{"step": 0, "fields": {"s": field}}]);
    let results = run.index(("mesh", shape), steps).unwrap();
    let values = results.values(0, "s", Reduce::Component(2)).unwrap();
    for element in (0..count).step_by(97) {
        let probe = results
            .probe(0, "s", Reduce::Component(2), &[element])
            .unwrap();
        assert_eq!(
            probe.value as f32, values.numbers[element],
            "element {element}"
        );
    }
}

#[test]
fn a_point_without_a_volume_has_no_say() {
    let run = Run::new();
    let open = |volumes: Value| {
        let mut shape = block(&run, 1, 12);
        shape["point_volumes"] = volumes;
        let field = with(
            run.floats("s", &[1, 2], [5., f32::NAN]),
            json!({"at": "point"}),
        );
        let steps = json!([{"step": 0, "fields": {"s": field}}]);
        run.index(("mesh", shape), steps).unwrap();
        Views::default().open(run.path()).unwrap()
    };
    let wanted = Wanted {
        step: 0,
        field: "s".into(),
        reduce: Reduce::Component(0),
        layer: None,
        cut: None,
        without_eroded: false,
        recovered: false,
        over: Default::default(),
    };
    let bytes = open(run.floats("w", &[1, 2], [1., 0.]))
        .numbers(&wanted)
        .unwrap();
    // A mean, weighted, and no number is missing.
    assert_eq!(bytes[0], 5);
    assert_eq!(f32::from_le_bytes(bytes[4..8].try_into().unwrap()), 5.);
    let huge: Vec<u8> = [1e308_f64; 2]
        .into_iter()
        .flat_map(f64::to_le_bytes)
        .collect();
    std::fs::write(run.path().join("w"), huge).unwrap();
    let huge = json!({"file": "w", "dtype": "float64", "shape": [1, 2]});
    assert!(open(huge).numbers(&wanted).unwrap_err().contains("damaged"));
}

#[test]
fn an_element_is_gone_with_its_last_point() {
    let run = Run::new();
    let points = with(
        run.whole("p", &[8, 2], (0..16).map(|n| i32::from(n < 3))),
        json!({"at": "point", "quantity": "eroded"}),
    );
    let steps = json!([{"step": 0, "fields": {"p": points}}]);
    let results = run.index(("mesh", block(&run, 2, 12)), steps).unwrap();
    let alive = results.alive(0).unwrap().unwrap();
    assert_eq!(alive, [false, true, true, true, true, true, true, true]);
    assert!(results.alive(1).unwrap().is_none());
}

#[test]
fn a_cut_leaves_no_hole_where_a_square_lies_against_triangles() {
    let run = Run::new();
    let points = [
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [1., 0., 1.],
        [1., 1., 1.],
        [0., 1., 1.],
        [0.7, 0.3, 2.],
        [0.3, 0.7, 1.4],
    ];
    let points = run.floats("p", &[10, 3], points.into_iter().flatten());
    let cube = with(run.whole("a", &[1, 8], 0..8), json!({"vtk_type": 12}));
    let two = with(
        run.whole("b", &[2, 4], [4, 5, 6, 8, 4, 6, 7, 9]),
        json!({"vtk_type": 10}),
    );
    let shape = json!({"points": points, "cells": [cube, two]});
    let results = run.index(("mesh", shape), json!([])).unwrap();
    let (whole, points) = surface(&results);
    let cut = Cut {
        axis: 2,
        at: 1.2,
        above: false,
    };
    let left = cut_of(&whole, &results, mesh(&results), &points, cut).unwrap();
    // The first tetrahedron is hidden, so the top of the cube is laid open.
    assert!(left.owner.iter().all(|owner| *owner != 1));
    let is_top = |face: &&[u32; 4]| face.iter().all(|node| (4..8).contains(node));
    assert_eq!(left.corners.iter().filter(is_top).count(), 1);
    // The same when only the other one goes.
    let elements = Elements::read(&results, mesh(&results)).unwrap();
    let left = whole.of_shown(&results, &elements, &points, &[true, true, false]);
    assert_eq!(left.unwrap().corners.iter().filter(is_top).count(), 1);
    let left = whole.of_shown(&results, &elements, &points, &[true, false, false]);
    assert_eq!(left.unwrap().corners.iter().filter(is_top).count(), 1);
}

#[test]
fn nodes_between_the_corners_stay_with_their_element() {
    let run = Run::new();
    let corners = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let places = (0..20).map(|n| {
        let [x, y, z]: [f32; 3] = corners[n % 4];
        [x + (n / 10) as f32 * 5., y + (n % 10 / 4) as f32 * 0.1, z]
    });
    let points = run.floats("p", &[20, 3], places.flatten());
    let two = with(run.whole("c", &[2, 10], 0..20), json!({"vtk_type": 24}));
    let field = with(
        run.floats("n", &[20], (0..20).map(|n| n as f32)),
        json!({"at": "node"}),
    );
    let eroded = json!({"at": "element", "quantity": "eroded"});
    let eroded = with(run.whole("e", &[2], [0, 1]), eroded);
    let steps = json!([{"step": 0, "fields": {"n": field, "e": eroded}}]);
    run.index(("mesh", json!({"points": points, "cells": [two]})), steps)
        .unwrap();
    let opened = Views::default().open(run.path()).unwrap();
    let wanted = |field: &str| Wanted {
        step: 0,
        field: field.into(),
        reduce: Reduce::Component(0),
        layer: None,
        cut: None,
        without_eroded: true,
        recovered: false,
        over: Default::default(),
    };
    // Node 9 lies in the middle of an edge of the element that is left.
    let bytes = opened.numbers(&wanted("n")).unwrap();
    assert_eq!(f32::from_le_bytes(bytes[12..16].try_into().unwrap()), 9.);
    assert_eq!(bytes[0] & 2, 0);
    let is_eroded = |field, place| opened.probe(&wanted(field), &[place]).unwrap().is_eroded;
    assert_eq!(
        [9, 10, 19].map(|node| is_eroded("n", node)),
        [false, true, true]
    );
    assert_eq!([0, 1].map(|element| is_eroded("e", element)), [false, true]);
    // The ends are those of the whole part.
    let picture = opened.picture(None, Some(0)).unwrap();
    assert_eq!(f32::from_le_bytes(picture[16..20].try_into().unwrap()), 6.);
}

#[test]
fn the_numbers_of_a_cut_fit_its_faces() {
    let run = Run::new();
    let shape = block(&run, 4, 12);
    let field = with(run.whole("e", &[64], 0..64), json!({"at": "element"}));
    run.index(
        ("mesh", shape),
        json!([{"step": 0, "fields": {"e": field}}]),
    )
    .unwrap();
    let opened = Views::default().open(run.path()).unwrap();
    let wanted = |at: f64| Wanted {
        step: 0,
        field: "e".into(),
        reduce: Reduce::Component(0),
        layer: None,
        cut: Some(Cut {
            axis: 0,
            at,
            above: false,
        }),
        without_eroded: false,
        recovered: false,
        over: Default::default(),
    };
    for at in [0.5, 0.3, 0.5] {
        let picture = opened.picture(wanted(at).cut, None).unwrap();
        let faces = u32::from_le_bytes(picture[..4].try_into().unwrap()) as usize;
        let numbers = opened.numbers(&wanted(at)).unwrap();
        assert_eq!(numbers.len(), 20 + 16 * faces);
        for face in 0..faces {
            let owner = u32::from_le_bytes(
                picture[28 + 48 * faces + 4 * face..][..4]
                    .try_into()
                    .unwrap(),
            );
            let number = f32::from_le_bytes(numbers[20 + 16 * face..][..4].try_into().unwrap());
            assert_eq!(number, owner as f32);
        }
    }
}

#[test]
fn a_field_means_the_same_in_all_steps() {
    let run = Run::new();
    let field = |unit: &str| {
        let more = json!({"at": "node", "unit": unit});
        json!({"v": with(run.floats("v", &[8], [0.; 8]), more)})
    };
    let steps = json!([{"step": 0, "fields": field("Pa")}, {"step": 1, "fields": field("MPa")}]);
    let refused = run.index(("mesh", block(&run, 1, 12)), steps).unwrap_err();
    assert!(refused.contains("does not mean the same"));
}

#[test]
fn a_missing_number_is_marked_and_two_runs_are_kept() {
    let runs = [Run::new(), Run::new(), Run::new()];
    for run in &runs {
        let numbers = [3., f32::INFINITY, 3., 3., 3., 3., 3., 3.];
        let field = with(run.floats("v", &[8], numbers), json!({"at": "node"}));
        run.index(
            ("mesh", block(run, 1, 12)),
            json!([{"step": 0, "fields": {"v": field}}]),
        )
        .unwrap();
    }
    let views = Views::default();
    let first = views.open(runs[0].path()).unwrap();
    let wanted = Wanted {
        step: 0,
        field: "v".into(),
        reduce: Reduce::Component(0),
        layer: None,
        cut: None,
        without_eroded: false,
        recovered: false,
        over: Default::default(),
    };
    let bytes = first.numbers(&wanted).unwrap();
    assert_eq!(bytes[0], 2);
    let shown = bytes[20..]
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()));
    assert_eq!(shown.filter(|x| x.is_nan()).count(), 3);
    let second = views.open(runs[1].path()).unwrap();
    assert!(first.picture(None, None).is_ok());
    views.open(runs[2].path()).unwrap();
    assert!(first.picture(None, None).is_err() && second.picture(None, None).is_ok());
}

#[test]
fn the_window_gets_a_surface_and_numbers_that_fit_it() {
    let run = Run::new();
    let node = with(
        run.floats("n", &[8], (0..8).map(|n| n as f32)),
        json!({"at": "node", "unit": "mm"}),
    );
    let element = with(run.floats("e", &[1], [f32::NAN]), json!({"at": "element"}));
    let steps = json!([{"step": 0, "fields": {"n": node}}, {"step": 3, "time": 0.5, "fields": {"n": node, "e": element}}]);
    run.index(("mesh", block(&run, 1, 12)), steps).unwrap();
    let views = Views::default();
    let opened = views.open(run.path()).unwrap();
    let overview = opened.overview();
    assert_eq!(
        (overview.elements, overview.nodes, overview.grid.is_none()),
        (1, 8, true)
    );
    assert_eq!(overview.steps[1].fields, ["e", "n"]);
    assert_eq!(overview.fields["n"].unit.as_deref(), Some("mm"));

    let words = |bytes: Vec<u8>| -> Vec<[u8; 4]> {
        bytes
            .chunks_exact(4)
            .map(|b| b.try_into().unwrap())
            .collect()
    };
    let picture = words(opened.picture(None, None).unwrap());
    assert_eq!(
        (u32::from_le_bytes(picture[0]), picture.len()),
        (6, 7 + 6 * 17)
    );
    let nodes = &picture[7 + 6 * 13..];
    let wanted = |field: &str, layer| Wanted {
        step: 3,
        field: field.into(),
        reduce: Reduce::Component(0),
        layer,
        cut: None,
        without_eroded: false,
        recovered: false,
        over: Default::default(),
    };
    let numbers = words(opened.numbers(&wanted("n", None)).unwrap());
    assert_eq!(numbers.len(), 5 + 24);
    assert_eq!(
        (
            f32::from_le_bytes(numbers[3]),
            u32::from_le_bytes(numbers[4])
        ),
        (7., 7)
    );
    for (number, node) in numbers[5..].iter().zip(nodes) {
        assert_eq!(
            f32::from_le_bytes(*number),
            u32::from_le_bytes(*node) as f32
        );
    }
    // Without a single number there is no range.
    let numbers = words(opened.numbers(&wanted("e", None)).unwrap());
    assert!(f32::from_le_bytes(numbers[1]).is_nan() && f32::from_le_bytes(numbers[3]).is_nan());
    assert!(opened.numbers(&wanted("n", Some((0, 0)))).is_err());

    // The same writing comes from memory, another one is told apart.
    assert!(std::sync::Arc::ptr_eq(
        &opened,
        &views.same(run.path(), &overview.version).unwrap()
    ));
    run.index(("mesh", block(&run, 1, 12)), json!([])).unwrap();
    let changed = views.same(run.path(), &overview.version).err().unwrap();
    assert!(changed.contains("have changed"));
    let opened = views.open(run.path()).unwrap();
    views.close();
    // Work that nobody waits for ends.
    assert!(opened
        .picture(None, None)
        .unwrap_err()
        .contains("were closed"));
    assert!(views.open(run.path()).unwrap().picture(None, None).is_ok());

    // A run that was still being read at the closing is not kept.
    let late = Views::default().open(run.path()).unwrap();
    let why = views.keep(late.clone(), 0).err().unwrap();
    assert!(why.contains("were closed"));
    assert!(late.picture(None, None).is_err());
    assert!(!std::sync::Arc::ptr_eq(
        &late,
        &views.open(run.path()).unwrap()
    ));
}

/// What a number of a field is: the first choice can be a single component.
fn name_of(reduce: Reduce, components: &[String]) -> String {
    match reduce {
        Reduce::Component(place) => match components.get(place) {
            Some(name) => format!("component {name}"),
            None => format!("component {place}"),
        },
        _ => format!("{reduce:?}"),
    }
}

/// `NW_VIEW_RUN=<folder> cargo test --release --lib a_real_run -- --ignored --nocapture` reads a
/// run of your own and says how long that takes.
#[test]
#[ignore = "needs the folder of a run"]
fn a_real_run() {
    let folder = std::env::var("NW_VIEW_RUN").unwrap();
    let start = std::time::Instant::now();
    let said = |what: String| println!("{:>7} ms  {what}", start.elapsed().as_millis());
    let results = Results::open(Path::new(&folder)).unwrap();
    said(format!("{} steps", results.steps.len()));
    let Some(last) = results.steps.last() else {
        return;
    };
    if let Shape::Grid(grid) = &results.shape {
        for (name, field) in &last.fields {
            for axis in 0..3 {
                let place = grid.shape[axis] / 2;
                let slice = results
                    .slice(last.step, name, choices(field)[0], axis, place)
                    .unwrap();
                said(format!("{name}, axis {axis}: {} cells", slice.len()));
            }
        }
        return;
    }
    let (surface, points) = surface(&results);
    said(format!(
        "{} faces, volume {}",
        surface.corners.len(),
        volume(&surface, &points)
    ));
    for (name, field) in &last.fields {
        let shown = choices(field)[0];
        let values = results.values(last.step, name, shown).unwrap();
        let most = values.numbers.iter().copied().fold(f32::MIN, f32::max);
        said(format!(
            "{name}, {}: at most {most}, {} corners",
            name_of(shown, &field.components),
            surface.numbers(&values).len()
        ));
    }
    let opened = Views::default().open(Path::new(&folder)).unwrap();
    let outline = opened.outline(None, None).unwrap();
    said(format!("outline of {} edges", outline.len() / 24));
    for Displacement { name, .. } in opened.overview().displacements {
        let of = Of::Drawn {
            cut: None,
            eroded_in: None,
        };
        let bytes = opened.shift_bytes(last.step, &name, &of).unwrap();
        said(format!("{name}, for the shape: {} bytes", bytes.len()));
    }
    for (name, info) in opened.overview().fields {
        let wanted = Wanted {
            step: last.step,
            field: name.clone(),
            reduce: info.choices[0].reduce,
            layer: None,
            cut: None,
            without_eroded: true,
            recovered: true,
            over: Default::default(),
        };
        if !info.can_recover || !last.fields.contains_key(&name) {
            continue;
        }
        let bytes = opened.numbers(&wanted).unwrap();
        let word = |n: usize| -> [u8; 4] { bytes[4 * n..][..4].try_into().unwrap() };
        said(format!(
            "{name}, {}, recovered: at most {} at node {}, mean at {} nodes",
            name_of(wanted.reduce, &info.components),
            f32::from_le_bytes(word(7)),
            u32::from_le_bytes(word(8)),
            u32::from_le_bytes(word(9))
        ));
    }
}
