//! Recovered values and volumes for every kind of element.

use super::recovery::{answer, at, doubles, first, linear, near, open, Point};
use super::*;
use crate::elements::Rule;
use crate::view::field::Reducer;
use crate::view::open::Opened;
use crate::view::recovery::{Patches, Recovered, Regions, Source};
use crate::view::volumes::MOST_SHARES;

/// Cubes in rows along three directions, each cut into elements of one type. The nodes are counted
/// in steps of half a cube, so some numbers belong to no element.
pub(super) struct Solid {
    pub(super) count: [usize; 3],
    /// Integration points in each element.
    pub(super) points: usize,
    /// VTK's number for the elements of a cube.
    pub(super) kind: fn([usize; 3]) -> u8,
    /// Where a corner goes. The nodes between corners are in the middle of a straight edge.
    pub(super) place: fn(Point) -> Point,
}

struct Part {
    vtk_type: u8,
    nodes: Vec<usize>,
}

fn straight(x: Point) -> Point {
    x
}

/// Moves every corner a little, also those on the outside.
fn moved(x: Point) -> Point {
    let off = |k: f64| 0.03 * (k * 12.9 * x[0] + 78.2 * x[1] + 37.7 * x[2] + k).sin();
    [x[0] + off(1.), x[1] + off(2.), x[2] + off(3.)]
}

/// A smooth change of the whole body, whose elements become straight when they are small.
fn bent(x: Point) -> Point {
    [
        x[0] + 0.1 * x[1] * x[2],
        x[1] + 0.08 * (2. * x[0]).sin(),
        x[2] + 0.1 * x[0] * x[1],
    ]
}

fn square(x: Point) -> f64 {
    let [x, y, z] = x;
    1. + x - 2. * y + 3. * x * x - y * y + 2. * z * z + x * y - 3. * y * z + 0.5 * x * z
}

impl Solid {
    pub(super) fn of(vtk_type: u8, points: usize, n: usize) -> Self {
        let kind = match vtk_type {
            10 => |_| 10,
            12 => |_| 12,
            13 => |_| 13,
            24 => |_| 24,
            _ => |_: [usize; 3]| 25,
        };
        Self {
            count: [n; 3],
            points,
            kind,
            place: moved,
        }
    }

    pub(super) fn bent(vtk_type: u8, points: usize, n: usize) -> Self {
        Self {
            place: bent,
            ..Self::of(vtk_type, points, n)
        }
    }

    fn row(&self, axis: usize) -> usize {
        2 * self.count[axis] + 1
    }

    pub(super) fn node(&self, halves: [usize; 3]) -> usize {
        halves[0] + self.row(0) * (halves[1] + self.row(1) * halves[2])
    }

    fn halves(&self, node: usize) -> [usize; 3] {
        let (x, y) = (self.row(0), self.row(1));
        [node % x, node / x % y, node / x / y]
    }

    pub(super) fn places(&self) -> Vec<Point> {
        let nodes = 0..(0..3).map(|axis| self.row(axis)).product();
        let of_corner = |halves: [usize; 3]| {
            (self.place)([0, 1, 2].map(|i| halves[i] as f64 / 2. / self.count[i] as f64))
        };
        let of_node = |node| {
            // Every edge goes up along each axis that it follows.
            let halves = self.halves(node);
            let low = of_corner(halves.map(|x| x - x % 2));
            let high = of_corner(halves.map(|x| x + x % 2));
            [0, 1, 2].map(|i| 0.5 * (low[i] + high[i]))
        };
        nodes.map(of_node).collect()
    }

    /// Those of the lowest type first, each type in the order of the cubes.
    fn parts(&self) -> Vec<Part> {
        let [nx, ny, nz] = self.count;
        let mut parts = Vec::new();
        for number in 0..nx * ny * nz {
            let cube = [number % nx, number / nx % ny, number / nx / ny];
            let vtk_type = (self.kind)(cube);
            let element = Element::of(vtk_type).unwrap();
            let tetrahedra = [
                [0, 1, 2, 6],
                [0, 2, 3, 6],
                [0, 3, 7, 6],
                [0, 7, 4, 6],
                [0, 4, 5, 6],
                [0, 5, 1, 6],
            ];
            let wedges = [[0, 1, 2, 4, 5, 6], [0, 2, 3, 4, 6, 7]];
            let of_cube = |at: Point| [0, 1, 2].map(|i| 2 * cube[i] + (at[i] + 1.) as usize);
            let corners = &Element::of(12).unwrap().nodes;
            if element.corners == 8 {
                let nodes = element.nodes.iter().map(|at| self.node(of_cube(*at)));
                let nodes = nodes.collect();
                parts.push(Part { vtk_type, nodes });
                continue;
            }
            if element.corners == 6 {
                for own in wedges {
                    let nodes = own.map(|corner: usize| self.node(of_cube(corners[corner])));
                    let nodes = nodes.to_vec();
                    parts.push(Part { vtk_type, nodes });
                }
                continue;
            }
            for own in tetrahedra {
                let place = |at: &Point| {
                    let shares = [1. - at[0] - at[1] - at[2], at[0], at[1], at[2]];
                    let along = |i| (0..4).map(|n| shares[n] * corners[own[n]][i]).sum::<f64>();
                    self.node(of_cube([0, 1, 2].map(along)))
                };
                let nodes = element.nodes.iter().map(place).collect();
                parts.push(Part { vtk_type, nodes });
            }
        }
        parts.sort_by_key(|part| part.vtk_type);
        parts
    }

    fn rule(&self, part: &Part) -> (Vec<crate::elements::Point>, &'static Element) {
        let rule = Rule::of_shape(part.vtk_type, self.points).unwrap();
        (rule.points, Element::of(part.vtk_type).unwrap())
    }

    pub(super) fn mesh(&self, run: &Run) -> Value {
        let places = self.places();
        let parts = self.parts();
        let entries = parts.chunk_by(|a, b| a.vtk_type == b.vtk_type);
        let entries: Vec<Value> = entries
            .map(|own| {
                let nodes = own.iter().flat_map(|part| &part.nodes).map(|n| *n as i32);
                let vtk_type = own[0].vtk_type;
                let shape = [own.len(), own[0].nodes.len()];
                let cells = run.whole(&format!("cells{vtk_type}"), &shape, nodes);
                // Wedges have no usual order.
                let order = Rule::names(vtk_type, self.points).next();
                let order = order.filter(|_| vtk_type == 13);
                with(cells, json!({"vtk_type": vtk_type, "point_order": order}))
            })
            .collect();
        let points = doubles(
            run,
            "points",
            &[places.len(), 3],
            places.into_iter().flatten(),
        );
        json!({"points": points, "cells": entries})
    }

    /// One number at each integration point, by its element and its place.
    pub(super) fn field(&self, run: &Run, of: impl Fn(usize, Point) -> f64) -> Value {
        let places = self.places();
        let mut numbers = Vec::new();
        for (n, part) in self.parts().iter().enumerate() {
            let (points, element) = self.rule(part);
            for point in points {
                let shape = element.shape(point.at);
                let along = |i: usize| {
                    let all = shape.iter().zip(&part.nodes);
                    all.map(|(share, node)| share * places[*node][i])
                        .sum::<f64>()
                };
                numbers.push(of(n, [0, 1, 2].map(along)));
            }
        }
        self.numbers(run, numbers)
    }

    pub(super) fn numbers(&self, run: &Run, numbers: Vec<f64>) -> Value {
        let shape = [numbers.len() / self.points, self.points];
        with(
            doubles(run, "field", &shape, numbers),
            json!({"at": "point"}),
        )
    }

    /// The slope along x of a function that is known at the nodes only, as a strain is. It has the
    /// errors that a solution of finite elements has.
    fn slope(&self, run: &Run, of: impl Fn(Point) -> f64) -> Value {
        let places = self.places();
        let mut numbers = Vec::new();
        for part in &self.parts() {
            let (points, element) = self.rule(part);
            for point in points {
                let slopes = element.slopes(point.at);
                let by = |value: &dyn Fn(usize) -> f64| {
                    let all = slopes.iter().zip(&part.nodes);
                    let along = |i: usize| all.clone().map(|(s, n)| s[i] * value(*n)).sum::<f64>();
                    [0, 1, 2].map(along)
                };
                let [x, y, z] = [0, 1, 2].map(|i| by(&|node| places[node][i]));
                let value = by(&|node| of(places[node]));
                let size = |a: Point, b: Point, c: Point| {
                    a[0] * (b[1] * c[2] - b[2] * c[1])
                        + a[1] * (b[2] * c[0] - b[0] * c[2])
                        + a[2] * (b[0] * c[1] - b[1] * c[0])
                };
                numbers.push(size(value, y, z) / size(x, y, z));
            }
        }
        self.numbers(run, numbers)
    }

    /// The nodes of the elements that are corners, and the others.
    pub(super) fn nodes(&self) -> [Vec<usize>; 2] {
        let mut corners = Vec::new();
        let mut middles = Vec::new();
        for part in self.parts() {
            let own = Element::of(part.vtk_type).unwrap().corners;
            corners.extend_from_slice(&part.nodes[..own]);
            middles.extend_from_slice(&part.nodes[own..]);
        }
        for nodes in [&mut corners, &mut middles] {
            nodes.sort_unstable();
            nodes.dedup();
        }
        [corners, middles]
    }

    fn is_outside(&self, node: usize) -> bool {
        let halves = self.halves(node);
        (0..3).any(|i| halves[i] == 0 || halves[i] == 2 * self.count[i])
    }
}

/// Every kind with a rule: VTK's number and the integration points.
const KINDS: [(u8, usize); 7] = [
    (10, 1),
    (12, 1),
    (12, 8),
    (13, 6),
    (24, 4),
    (25, 8),
    (25, 27),
];

fn is_quadratic(vtk_type: u8) -> bool {
    vtk_type > 20
}

/// For many questions about small meshes: waking the other processors takes longer than the work.
fn on_one_processor(work: impl FnOnce() + Send) {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1);
    pool.build().unwrap().install(work);
}

/// Asks for some nodes alone, then draws the surface, and compares both. Gives the largest error.
fn check(opened: &Opened, body: &Solid, truth: impl Fn(Point) -> f64) -> f64 {
    let places = body.places();
    // Every seventh, which leaves out none of the different places in an element for long.
    let nodes: Vec<usize> = body.nodes().concat().into_iter().step_by(7).collect();
    let probe = |node: &usize| at(opened, &first("f"), *node);
    let alone: Vec<Recovered> = nodes.iter().map(probe).collect();
    let drawn = answer(opened, &first("f"));
    assert_eq!(alone, nodes.iter().map(probe).collect::<Vec<_>>());
    // The picture has numbers of 32 bits.
    let mut off = 0_f64;
    for (found, node) in alone.iter().zip(&nodes) {
        off = off.max((found.value - truth(places[*node])).abs());
    }
    let mut own: Vec<usize> = Vec::new();
    for (number, node, _) in &drawn.corners {
        let node = *node as usize;
        off = off.max((f64::from(*number) - truth(places[node])).abs() - 1e-5);
        own.push(node);
    }
    own.sort_unstable();
    own.dedup();
    let sources: Vec<Source> = own.iter().map(|node| probe(node).source).collect();
    let count = |of: &[Source]| sources.iter().filter(|other| of.contains(other)).count() as u32;
    let counts = [
        count(&[Source::Mean]),
        count(&[Source::Neighbours, Source::LinearNeighbours]),
        count(&[Source::Linear, Source::LinearNeighbours]),
    ];
    assert_eq!(drawn.counts, counts);
    off
}

#[test]
fn linear_and_quadratic_fields_are_exact_at_every_node_of_every_kind() {
    on_one_processor(|| {
        for (vtk_type, points) in KINDS {
            let run = Run::new();
            let body = Solid::of(vtk_type, points, 3);
            let mesh = body.mesh(&run);
            let opened = open(
                &run,
                mesh.clone(),
                json!({"f": body.field(&run, |_, x| linear(x)[0])}),
            );
            let off = check(&opened, &body, |x| linear(x)[0]);
            assert!(off < 1e-9, "{vtk_type} with {points}: {off}");
            let opened = open(&run, mesh, json!({"f": body.field(&run, |_, x| square(x))}));
            let off = check(&opened, &body, square);
            assert_eq!(
                off < 1e-9,
                is_quadratic(vtk_type),
                "{vtk_type} with {points}: {off}"
            );
        }
    });
}

#[test]
fn a_thin_part_far_from_the_origin_is_exact_too() {
    on_one_processor(|| {
        for (vtk_type, points) in KINDS {
            let run = Run::new();
            let place = |x: Point| [500. + x[0] + 0.3 * x[1], x[1], 0.01 * x[2] + 0.2 * x[0]];
            let body = Solid {
                place,
                ..Solid::of(vtk_type, points, 2)
            };
            let truth = |[x, y, z]: Point| {
                let (x, z) = (x - 500., 100. * z);
                2. * x - y
                    + z
                    + if is_quadratic(vtk_type) {
                        x * x - y * z
                    } else {
                        0.
                    }
            };
            let field = body.field(&run, |_, x| truth(x));
            let opened = open(&run, body.mesh(&run), json!({"f": field}));
            let off = check(&opened, &body, truth);
            assert!(off < 1e-6, "{vtk_type} with {points}: {off}");
        }
    });
}

#[test]
fn kinds_can_be_mixed_when_each_has_a_rule_for_the_points() {
    on_one_processor(|| {
        let hexahedra: fn([usize; 3]) -> u8 = |cube| if cube[0] == 1 { 25 } else { 12 };
        let with_tetrahedra: fn([usize; 3]) -> u8 = |cube| if cube[0] == 1 { 10 } else { 12 };
        for (kind, points) in [(hexahedra, 8), (with_tetrahedra, 1)] {
            let run = Run::new();
            let body = Solid {
                kind,
                ..Solid::of(12, points, 3)
            };
            let field = body.field(&run, |_, x| linear(x)[0]);
            let opened = open(&run, body.mesh(&run), json!({"f": field}));
            assert!(opened.overview().fields["f"].can_recover);
            assert!(check(&opened, &body, |x| linear(x)[0]) < 1e-9);
        }
    });
}

#[test]
fn every_entry_can_have_its_own_order_of_the_points() {
    on_one_processor(|| {
        let run = Run::new();
        let body = Solid {
            kind: |cube| if cube[0] == 1 { 25 } else { 12 },
            ..Solid::of(12, 8, 3)
        };
        let mut mesh = body.mesh(&run);
        // The usual order of the first is the other one of the second.
        let field = body.field(&run, |_, x| linear(x)[0]);
        let names = ["hex8-gauss-2x2x2-z-first", "hex20-gauss-2x2x2-x-first"];
        for (entry, name) in names.into_iter().enumerate() {
            mesh["cells"][entry]["point_order"] = json!(name);
        }
        let opened = open(&run, mesh.clone(), json!({"f": field}));
        assert!(check(&opened, &body, |x| linear(x)[0]) < 1e-9);
        mesh["cells"][1]["point_order"] = json!("hex20-gauss-2x2x2-z-first");
        let opened = open(&run, mesh, json!({"f": field}));
        assert!(check(&opened, &body, |x| linear(x)[0]) > 1e-2);
    });
}

/// The largest errors at the corners inside and outside, for a slope with the errors of finite
/// elements, and that of the means of the elements at the outside.
fn errors(vtk_type: u8, points: usize, n: usize) -> [f64; 3] {
    let run = Run::new();
    let body = Solid::bent(vtk_type, points, n);
    let along = |x: Point| 1.3 * x[0] + 0.7 * x[1];
    let grown = |x: Point| (0.9 * x[2] + 0.2 * x[0]).exp();
    let field = body.slope(&run, |x| along(x).sin() * grown(x));
    let truth = |x: Point| (1.3 * along(x).cos() + 0.2 * along(x).sin()) * grown(x);
    let opened = open(&run, body.mesh(&run), json!({"f": field}));
    let places = body.places();
    let mut worst = [0_f64; 3];
    let off = |number: f64, node: usize| (number - truth(places[node])).abs();
    for (number, node, _) in answer(&opened, &first("f")).corners {
        worst[1] = worst[1].max(off(f64::from(number), node as usize));
    }
    let [corners, _] = body.nodes();
    for node in corners.into_iter().filter(|node| !body.is_outside(*node)) {
        worst[0] = worst[0].max(off(at(&opened, &first("f"), node).value, node));
    }
    let raw = Wanted {
        recovered: false,
        ..first("f")
    };
    let picture = opened.picture(None, None).unwrap();
    let whole = |n: usize| u32::from_le_bytes(picture[4 * n..][..4].try_into().unwrap()) as usize;
    let raw = opened.numbers(&raw).unwrap();
    for (n, bytes) in raw[20..].chunks_exact(4).enumerate() {
        let number = f32::from_le_bytes(bytes.try_into().unwrap());
        worst[2] = worst[2].max(off(f64::from(number), whole(7 + 13 * whole(0) + n)));
    }
    worst
}

#[test]
fn errors_shrink_with_the_elements_inside_and_outside() {
    on_one_processor(|| {
        // How many times smaller the errors must be with elements of half the size. Recovery keeps the
        // order of the points: hexahedra with 8 nodes and 8 points, wedges, and tetrahedra with 4
        // nodes are only of the first order at the outside.
        for (vtk_type, points, inside, outside) in [
            (10, 1, 3., 1.3),
            (12, 1, 3., 3.),
            (12, 8, 3., 2.),
            (13, 6, 3., 1.9),
            (24, 4, 10., 3.),
            (25, 8, 10., 6.),
            (25, 27, 10., 4.),
        ] {
            let (coarse, fine) = (errors(vtk_type, points, 3), errors(vtk_type, points, 6));
            let what = format!("{vtk_type} with {points}: {coarse:?}, {fine:?}");
            assert!(coarse[0] > inside * fine[0], "{what}");
            assert!(coarse[1] > outside * fine[1], "{what}");
            // Never further from the truth than what the raw picture shows there.
            assert!(coarse[1] < coarse[2] && fine[1] < fine[2], "{what}");
        }
    });
}

#[test]
fn regions_and_eroded_elements_keep_apart_what_neighbours_lend() {
    on_one_processor(|| {
        for (vtk_type, points) in KINDS {
            let run = Run::new();
            let body = Solid {
                count: [4, 2, 2],
                ..Solid::of(vtk_type, points, 2)
            };
            let count = body.parts().len();
            let each = count / 16;
            let region = |element: usize| i32::from(element / each % 4 > 1);
            let gone = |element: usize| element / each == 5;
            let truth = |region: i32, x: Point| linear(x)[0] + 1000. * f64::from(region);
            let field = body.field(&run, |n, x| if gone(n) { 1e9 } else { truth(region(n), x) });
            let mut mesh = body.mesh(&run);
            mesh["element_region"] = run.whole("r", &[count], (0..count).map(region));
            let marks = run.whole("e", &[count], (0..count).map(|n| i32::from(gone(n))));
            let marks = with(marks, json!({"at": "element", "quantity": "eroded"}));
            let opened = open(&run, mesh, json!({"f": field, "e": marks}));
            let places = body.places();
            let [nodes, _] = body.nodes();
            let probes = || {
                nodes
                    .iter()
                    .map(|node| opened.probe_recovered(&first("f"), *node).unwrap())
            };
            let alone: Vec<_> = probes().collect();
            let wanted = Wanted {
                without_eroded: true,
                ..first("f")
            };
            let mut exact = 0;
            for (number, node, owner) in answer(&opened, &wanted).corners {
                let place = nodes
                    .iter()
                    .position(|other| *other == node as usize)
                    .unwrap();
                let region = region(owner as usize);
                let mut sides = alone[place].iter();
                let side = sides
                    .find(|side| side.region == Some(i64::from(region)))
                    .unwrap();
                assert_eq!(side.value as f32, number);
                // A mean stays between the values of its own region.
                assert!((number - 1000. * region as f32).abs() < 20., "{number}");
                if side.source != Source::Mean {
                    assert!(
                        (f64::from(number) - truth(region, places[node as usize])).abs() < 1e-3
                    );
                    exact += 1;
                }
            }
            assert!(exact > 0);
            assert!(alone == probes().collect::<Vec<_>>());
        }
    });
}

#[test]
fn outside_nodes_of_a_run_with_one_point_take_the_fits_of_their_neighbours() {
    let run = Run::new();
    let body = Solid::of(12, 1, 3);
    let field = body.field(&run, |_, x| linear(x)[0]);
    let mut opened = open(&run, body.mesh(&run), json!({"f": field}));
    assert_eq!(answer(&opened, &first("f")).counts, [0, 56, 0]);
    // The mean of what several fits give, for a field that is not linear.
    let field = body.field(&run, |n, _| if n == 0 { 27. } else { 0. });
    opened = open(&run, body.mesh(&run), json!({"f": field}));
    let corner = at(&opened, &first("f"), 0);
    assert_eq!((corner.source, corner.elements), (Source::Neighbours, 1));
    // Only the node inside that shares the element lends to a corner of the block. Its fit has
    // eight points, and the first of them is the nearest to the corner.
    let straight = Solid {
        place: straight,
        ..Solid::of(12, 1, 3)
    };
    let field = straight.field(&run, |n, _| if n == 0 { 8. } else { 0. });
    let opened = open(&run, straight.mesh(&run), json!({"f": field}));
    near(at(&opened, &first("f"), 0).value, 1. + 3. * 2.);
    // Two of them lend to the next node along the edge of the block: this one shares the first
    // element with only one, whose fit gives 1 + 2 + 2 there.
    let next = straight.node([2, 0, 0]);
    near(at(&opened, &first("f"), next).value, (1. + 2. + 2.) / 2.);
}

#[test]
fn a_fit_is_not_lent_to_a_node_that_is_too_far_from_its_points() {
    let run = Run::new();
    // A thin plate with one corner that is pulled out, to three times its thickness.
    let place = |x: Point| match x {
        [1., 1., 1.] => [1., 1., 0.6],
        [x, y, z] => [x, y, 0.2 * z],
    };
    let body = Solid {
        place,
        ..Solid::of(12, 1, 2)
    };
    let field = body.field(&run, |_, x| linear(x)[0]);
    let opened = open(&run, body.mesh(&run), json!({"f": field}));
    let far = body.node([4, 4, 4]);
    for node in body.nodes()[0].iter() {
        let found = at(&opened, &first("f"), *node);
        assert_eq!(found.source == Source::Mean, *node == far);
        if *node != far {
            assert!((found.value - linear(body.places()[*node])[0]).abs() < 1e-9);
        }
    }
}

#[test]
fn without_room_for_the_neighbours_the_nodes_have_their_own_values() {
    // A quadratic fit keeps more numbers for each element. Its corner has a linear one of its own.
    for (vtk_type, points, terms, own) in [(12, 1, 4, Source::Mean), (25, 8, 10, Source::Linear)] {
        let run = Run::new();
        let body = Solid::of(vtk_type, points, 3);
        let field = body.field(&run, |_, x| linear(x)[0]);
        let steps = json!([{"step": 0, "fields": {"f": field}}]);
        let results = run.index(("mesh", body.mesh(&run)), steps).unwrap();
        let mesh = mesh(&results);
        let regions = Regions::read(&results, mesh).unwrap();
        let mut wanted = vec![false; mesh.node_count()];
        wanted[0] = true;
        let source = |most: usize| {
            let patches = Patches::new(&results, mesh, points, &regions, None, &wanted, most)?;
            let field = &results.steps[0].fields["f"];
            let sides = patches.at(&results, field, Reducer::Component(0), 0)?;
            Ok::<_, String>(sides[0].source)
        };
        // The node has 1 element, and its neighbours have 8.
        assert_eq!(source(8 * terms), Ok(Source::Neighbours));
        assert_eq!(source(8 * terms - 1), Ok(own));
        assert!(source(terms - 1).unwrap_err().contains("Too many elements"));
    }
}

#[test]
fn a_plate_of_one_layer_has_linear_fits_where_quadratic_ones_do_not_hold() {
    let run = Run::new();
    let body = Solid {
        count: [2, 2, 1],
        ..Solid::of(25, 8, 2)
    };
    let field = body.field(&run, |_, x| linear(x)[0]);
    let opened = open(&run, body.mesh(&run), json!({"f": field}));
    assert!(check(&opened, &body, |x| linear(x)[0]) < 1e-9);
    assert_eq!(answer(&opened, &first("f")).counts, [0, 0, 18]);
}

/// The mean of z in a block whose size along x grows with z from 1 to 2.
const MIDDLE_OF_TAPERED: f64 = 5. / 9.;

fn tapered(x: Point) -> Point {
    [x[0] * (1. + x[2]), x[1], x[2]]
}

fn mirrored(x: Point) -> Point {
    [-x[0] * (1. + x[2]), x[1], x[2]]
}

fn raw(opened: &Opened) -> (u32, f32) {
    let bytes = opened
        .numbers(&Wanted {
            recovered: false,
            ..first("f")
        })
        .unwrap();
    let whole = |n: usize| u32::from_le_bytes(bytes[4 * n..][..4].try_into().unwrap());
    (whole(0), f32::from_bits(whole(5)))
}

#[test]
fn means_are_weighted_by_the_volumes_that_studio_computes() {
    for place in [tapered as fn(Point) -> Point, mirrored] {
        for (vtk_type, points) in [(12, 8), (25, 8), (25, 27)] {
            let run = Run::new();
            let body = Solid {
                place,
                ..Solid::of(vtk_type, points, 1)
            };
            let field = body.field(&run, |_, x| x[2]);
            let mut mesh = body.mesh(&run);
            let opened = open(&run, mesh.clone(), json!({"f": field}));
            let probe = |opened: &Opened| opened.probe(&first("f"), &[0]).unwrap();
            assert!((probe(&opened).value - MIDDLE_OF_TAPERED).abs() < 1e-6);
            assert_eq!(probe(&opened).mean, Mean::Weighted);
            assert_eq!(raw(&opened), (1 + 4, MIDDLE_OF_TAPERED as f32));
            // The volumes of the run come first, right or not.
            let first_point = |n: usize| f32::from(u8::from(n == 0));
            let volumes = run.floats("v", &[1, points], (0..points).map(first_point));
            mesh["point_volumes"] = volumes;
            let opened = open(&run, mesh.clone(), json!({"f": field}));
            assert!(probe(&opened).value < 0.3 && raw(&opened).1 < 0.3);
            // Without the order of the points nothing is known of their volumes.
            mesh.as_object_mut().unwrap().remove("point_volumes");
            mesh["cells"][0]["point_order"] = json!("of my own");
            let opened = open(&run, mesh, json!({"f": field}));
            assert_eq!(probe(&opened).mean, Mean::Plain);
            assert_eq!(raw(&opened).0, 1);
            near(probe(&opened).value, 0.5);
        }
    }
}

#[test]
fn volumes_belong_to_their_elements_in_every_entry_and_every_piece() {
    let run = Run::new();
    let body = Solid {
        kind: |cube| if cube[0] == 1 { 25 } else { 12 },
        ..Solid::of(12, 8, 3)
    };
    let places = body.places();
    let field = body.field(&run, |_, x| linear(x)[0]);
    let mut opened = open(&run, body.mesh(&run), json!({"f": field}));
    let values = |opened: &Opened| opened.results.values(0, "f", Reduce::Component(0)).unwrap();
    let whole = values(&opened);
    std::sync::Arc::get_mut(&mut opened).unwrap().results.piece = 1000;
    *opened.results.shares.lock().unwrap() = None;
    assert_eq!(values(&opened), whole);
    assert_eq!(whole.mean, Mean::Weighted);
    let (mut of_weighted, mut of_plain) = (0., 0.);
    for (element, part) in body.parts().iter().enumerate() {
        // Many small boxes of the reference element, whose sizes are known from their corners.
        let shapes = Element::of(part.vtk_type).unwrap();
        let place = |at: Point| {
            let shape = shapes.shape(at);
            let along = |i: usize| {
                shape
                    .iter()
                    .zip(&part.nodes)
                    .map(|(s, n)| s * places[*n][i])
                    .sum::<f64>()
            };
            [0, 1, 2].map(along)
        };
        let n = 8;
        let (mut volume, mut sum) = (0., 0.);
        for number in 0..n * n * n {
            let cell = [number % n, number / n % n, number / n / n];
            let at = cell.map(|i| (2. * i as f64 + 1.) / n as f64 - 1.);
            let half = 1. / n as f64;
            let edge = |axis: usize| {
                let (mut low, mut high) = (at, at);
                low[axis] -= half;
                high[axis] += half;
                let (low, high) = (place(low), place(high));
                [0, 1, 2].map(|i| high[i] - low[i])
            };
            let [a, b, c] = [0, 1, 2].map(edge);
            let size = a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]);
            volume += size;
            sum += size * linear(place(at))[0];
        }
        of_weighted += (f64::from(whole.numbers[element]) - sum / volume).abs();
        let rule = Rule::of(part.vtk_type, 8, None).unwrap();
        let points = rule.points.iter().map(|point| linear(place(point.at))[0]);
        of_plain += (points.sum::<f64>() / 8. - sum / volume).abs();
        let probe = opened.probe(&first("f"), &[element]).unwrap();
        assert_eq!(probe.value as f32, whole.numbers[element]);
    }
    assert!(
        of_weighted < 0.05 * of_plain,
        "{of_weighted} and {of_plain}"
    );
}

#[test]
fn an_element_without_a_usable_volume_has_a_plain_mean() {
    // The second element is flat, is folded, or has a corner that is not a number.
    let flat = |x: Point| tapered([2. * x[0].min(0.5), x[1], x[2]]);
    let folded = |x: Point| match x {
        [1., 1., 1.] => [0., 1., -3.],
        _ => tapered(x),
    };
    let missing = |x: Point| match x {
        [1., 1., 1.] => [f64::NAN; 3],
        _ => tapered(x),
    };
    for place in [flat as fn(Point) -> Point, folded, missing] {
        let run = Run::new();
        let body = Solid {
            count: [2, 1, 1],
            place,
            ..Solid::of(12, 8, 1)
        };
        let numbers = (0..16).map(|n| f64::from(n % 8)).collect();
        let opened = open(
            &run,
            body.mesh(&run),
            json!({"f": body.numbers(&run, numbers)}),
        );
        let probe = |element: usize| opened.probe(&first("f"), &[element]).unwrap();
        assert_eq!(
            (probe(0).mean, probe(1).mean),
            (Mean::Weighted, Mean::Plain)
        );
        near(probe(1).value, 3.5);
        assert!((probe(0).value - 3.5).abs() > 0.01);
        let values = opened.results.values(0, "f", Reduce::Component(0)).unwrap();
        assert_eq!(values.mean, Mean::Mixed);
        assert_eq!(values.numbers, [probe(0).value as f32, 3.5]);
        assert_eq!(raw(&opened).0, 1 + 4 + 32);
    }
}

/// The root of the mean square of the errors at the outside: of the recovered values, and of the
/// plain means of the elements around each node, which have one point.
fn errors_on_the_outside(body: &Solid) -> [f64; 2] {
    let run = Run::new();
    let truth = |x: Point| 1.3 * (1.3 * x[0]).cos() * (0.9 * x[2]).exp();
    let field = body.slope(&run, |x| (1.3 * x[0]).sin() * (0.9 * x[2]).exp());
    let opened = open(&run, body.mesh(&run), json!({"f": field}));
    let raw = opened.results.values(0, "f", Reduce::Component(0)).unwrap();
    let places = body.places();
    let mut of_node = vec![(0., 0.); places.len()];
    for (part, value) in body.parts().iter().zip(raw.numbers) {
        for node in &part.nodes {
            of_node[*node].0 += f64::from(value);
            of_node[*node].1 += 1.;
        }
    }
    let mut squares = [0., 0.];
    let mut nodes: Vec<_> = answer(&opened, &first("f")).corners;
    nodes.sort_unstable_by_key(|corner| corner.1);
    nodes.dedup_by_key(|corner| corner.1);
    for (number, node, _) in &nodes {
        let (sum, count) = of_node[*node as usize];
        let truth = truth(places[*node as usize]);
        squares[0] += (f64::from(*number) - truth).powi(2);
        squares[1] += (sum / count - truth).powi(2);
    }
    squares.map(|sum| (sum / nodes.len() as f64).sqrt())
}

#[test]
fn on_the_outside_of_small_tetrahedra_recovered_values_are_better_than_means() {
    on_one_processor(|| {
        for place in [straight as fn(Point) -> Point, bent] {
            for n in [6, 8] {
                let body = Solid {
                    place,
                    ..Solid::of(10, 1, n)
                };
                let [recovered, mean] = errors_on_the_outside(&body);
                assert!(recovered < 0.65 * mean, "{n}: {recovered} and {mean}");
            }
        }
    });
}

#[test]
fn on_the_outside_of_wedges_recovered_values_are_better_than_means() {
    on_one_processor(|| {
        for place in [straight as fn(Point) -> Point, bent] {
            for n in [4, 6] {
                let body = Solid {
                    place,
                    ..Solid::of(13, 6, n)
                };
                let [recovered, mean] = errors_on_the_outside(&body);
                assert!(recovered < 0.85 * mean, "{n}: {recovered} and {mean}");
            }
        }
    });
}

#[test]
fn values_stay_when_a_regular_mesh_is_moved_or_scaled() {
    on_one_processor(|| {
        // Cubes with an edge of 1, then moved, and with an edge of 3.
        let moves: [fn(Point) -> Point; 3] = [
            |x| [5. * x[0], 3. * x[1], 2. * x[2]],
            |x| [5. * x[0] + 0.1, 3. * x[1] + 0.7, 2. * x[2] + 0.3],
            |x| [15. * x[0], 9. * x[1], 6. * x[2]],
        ];
        // With these regions some nodes have few points, whose growth is exactly at a limit.
        for (vtk_type, points, turn) in [(10, 1, 35.), (24, 4, 41.)] {
            let values = moves.map(|place| {
                let run = Run::new();
                let body = Solid {
                    count: [5, 3, 2],
                    place,
                    ..Solid::of(vtk_type, points, 1)
                };
                let count = body.parts().len();
                let field = body.field(&run, |n, _| (n as f64 * 37.7).sin());
                let mut mesh = body.mesh(&run);
                let region = |n: usize| i32::from((n as f64 * turn * 1.7).sin() > 0.);
                mesh["element_region"] = run.whole("r", &[count], (0..count).map(region));
                let opened = open(&run, mesh, json!({"f": field}));
                answer(&opened, &first("f")).corners
            });
            for other in &values[1..] {
                for (a, b) in values[0].iter().zip(other) {
                    assert!((a.0 - b.0).abs() < 1e-5, "{vtk_type}: {a:?} and {b:?}");
                }
            }
        }
    });
}

#[test]
fn linear_fits_of_neighbours_count_as_linear_too() {
    let run = Run::new();
    // One cube of six tetrahedra. The first is gone, which leaves two corners with a single one.
    let body = Solid::of(24, 4, 1);
    let field = body.field(&run, |_, x| linear(x)[0]);
    let gone = run.whole("e", &[6], [1, 0, 0, 0, 0, 0]);
    let gone = with(gone, json!({"at": "element", "quantity": "eroded"}));
    let opened = open(&run, body.mesh(&run), json!({"f": field, "e": gone}));
    let source = |node: &usize| at(&opened, &first("f"), *node).source;
    let [corners, _] = body.nodes();
    let sources: Vec<Source> = corners.iter().map(source).collect();
    let count = |source| sources.iter().filter(|other| **other == source).count();
    assert_eq!(count(Source::LinearNeighbours), 2);
    assert_eq!(count(Source::Linear), 6);
    let wanted = Wanted {
        without_eroded: true,
        ..first("f")
    };
    assert_eq!(answer(&opened, &wanted).counts, [0, 2, 8]);
}

#[test]
fn a_missing_number_below_the_surface_leaves_the_outside_its_values() {
    on_one_processor(|| {
        for (vtk_type, points) in [(10, 1), (12, 1), (25, 8)] {
            let run = Run::new();
            let body = Solid::of(vtk_type, points, 5);
            let in_cube = body.parts().len() / 125;
            // All of the second cube along each axis.
            let missing = |n: usize| n / in_cube == 1 + 5 + 25;
            let truth = |x: Point| linear(x)[0];
            let field = body.field(&run, |n, x| if missing(n) { f64::NAN } else { truth(x) });
            let opened = open(&run, body.mesh(&run), json!({"f": field}));
            let found = answer(&opened, &first("f"));
            assert_eq!(found.marks & 16, 0, "{vtk_type}");
            let places = body.places();
            let is_exact = |(number, node, _): &&(f32, u32, u32)| {
                let node = *node as usize;
                assert_eq!(at(&opened, &first("f"), node).value as f32, *number);
                (f64::from(*number) - truth(places[node])).abs() < 1e-5
            };
            // A few nodes next to it have no neighbour left, and take their own points.
            let exact = found.corners.iter().filter(is_exact).count();
            assert!(exact as f64 > 0.95 * found.corners.len() as f64);
        }
    });
}

#[test]
fn a_middle_node_takes_the_fits_at_the_two_ends_of_its_edge() {
    on_one_processor(|| {
        let run = Run::new();
        let body = Solid {
            place: straight,
            ..Solid::of(25, 27, 4)
        };
        // Between the corners [2, 2, 1] and [2, 2, 2] of the cubes.
        let node = body.node([4, 4, 3]);
        let place = body.places()[node];
        let off_with = |cube: [usize; 3]| {
            let spoilt = cube[0] + 4 * (cube[1] + 4 * cube[2]);
            let field = body.field(&run, |n, x| square(x) + if n == spoilt { 100. } else { 0. });
            let opened = open(&run, body.mesh(&run), json!({"f": field}));
            let found = at(&opened, &first("f"), node);
            assert_eq!((found.source, found.elements), (Source::Neighbours, 4));
            (found.value - square(place)).abs()
        };
        // At another corner of the elements around the edge, and at one end of it.
        assert!(off_with([0, 2, 1]) < 1e-9);
        assert!(off_with([2, 2, 2]) > 1e-2);
    });
}

#[test]
fn the_fit_is_linear_where_a_simpler_kind_takes_part() {
    let run = Run::new();
    let body = Solid {
        kind: |cube| if cube[0] == 1 { 25 } else { 12 },
        place: straight,
        ..Solid::of(12, 8, 2)
    };
    let field = body.field(&run, |_, x| (x[0] - 0.5).powi(2));
    let opened = open(&run, body.mesh(&run), json!({"f": field}));
    let found = at(&opened, &first("f"), body.node([2; 3]));
    assert_eq!((found.source, found.elements), (Source::Fit, 8));
    // The points lie evenly around the node, so a linear fit gives their mean: that of
    // (1 -+ 1 / sqrt(3))^2 / 16. A quadratic one would give 0.
    near(found.value, 1. / 12.);
}

#[test]
fn shares_that_differ_a_little_count() {
    let run = Run::new();
    let body = Solid {
        place: |x| [x[0] * (1. + 0.01 * x[2]), x[1], x[2]],
        ..Solid::of(12, 8, 1)
    };
    let field = body.field(&run, |_, x| x[2]);
    let opened = open(&run, body.mesh(&run), json!({"f": field}));
    let middle = (1. / 2. + 0.01 / 3.) / (1. + 0.01 / 2.);
    assert!((f64::from(raw(&opened).1) - middle).abs() < 1e-7);
}

#[test]
fn a_small_element_far_from_the_origin_has_a_plain_mean() {
    // At 100000 neighbours in 32 bit are 0.0078 apart.
    for (size, mean) in [(64., Mean::Weighted), (0.03125, Mean::Plain)] {
        let run = Run::new();
        let body = Solid::of(12, 8, 1);
        let mut mesh = body.mesh(&run);
        let places = body.places().into_iter().flat_map(|x| {
            // Corners only move by whole steps of these numbers.
            let halves = x.map(|x| x.round());
            tapered(halves).map(|x| (100_000. + size * x) as f32)
        });
        mesh["points"] = run.floats("points32", &[27, 3], places);
        let field = body.field(&run, |_, x| x[2]);
        let opened = open(&run, mesh, json!({"f": field}));
        assert_eq!(opened.probe(&first("f"), &[0]).unwrap().mean, mean);
        let values = opened.results.values(0, "f", Reduce::Component(0)).unwrap();
        assert_eq!(values.mean, mean);
    }
}

#[test]
fn a_very_large_mesh_has_plain_means() {
    let run = Run::new();
    let body = Solid {
        place: tapered,
        ..Solid::of(12, 8, 1)
    };
    let mesh = body.mesh(&run);
    let field = body.field(&run, |_, x| x[2]);
    // Only the first element is written. The rest of the files has no size on the disk.
    let grown = |array: &Value, count: usize| {
        let mut array = array.clone();
        array["shape"][0] = json!(count);
        let length = 8 * count * if array["dtype"] == "int32" { 4 } else { 8 };
        let path = run.path().join(array["file"].as_str().unwrap());
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_len(length as u64).unwrap();
        array
    };
    let most = MOST_SHARES / 8;
    for (count, mean) in [(most, Mean::Weighted), (most + 1, Mean::Plain)] {
        let mut mesh = mesh.clone();
        mesh["cells"][0] = grown(&mesh["cells"][0], count);
        let opened = open(&run, mesh, json!({"f": grown(&field, count)}));
        assert_eq!(opened.probe(&first("f"), &[0]).unwrap().mean, mean);
    }
}
