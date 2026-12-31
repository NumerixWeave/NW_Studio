use super::super::open::Opened;
use super::super::recovery::{Patch, Recovered, Source};
use super::kinds::Solid;
use super::*;
use crate::elements::Rule;
use std::sync::Arc;

pub(super) type Point = [f64; 3];

/// Hexahedra in rows along three directions. `place` says where the corners go.
struct Body {
    count: [usize; 3],
    points: usize,
    place: Box<dyn Fn(Point) -> Point>,
}

impl Body {
    /// A block with an edge of 1, whose nodes are moved a little, also those on its faces.
    fn moved(n: usize) -> Self {
        let off = move |x: Point, k: f64| {
            0.12 / n as f64 * (k * 12.9 * x[0] + 78.2 * x[1] + 37.7 * x[2] + k).sin()
        };
        Self {
            count: [n; 3],
            points: 8,
            place: Box::new(move |x| [1., 2., 3.].map(|k| x[k as usize - 1] + off(x, k))),
        }
    }

    fn straight(count: [usize; 3], points: usize) -> Self {
        Self {
            count,
            points,
            place: Box::new(|x| x),
        }
    }

    fn node(&self, x: [usize; 3]) -> usize {
        x[0] + (self.count[0] + 1) * (x[1] + (self.count[1] + 1) * x[2])
    }

    fn places(&self) -> Vec<Point> {
        let [nx, ny, nz] = self.count;
        let along = |i: usize, n: usize| i as f64 / n as f64;
        let nodes = (0..=nz).flat_map(|z| (0..=ny).map(move |y| (y, z)));
        let nodes = nodes.flat_map(|(y, z)| (0..=nx).map(move |x| (x, y, z)));
        nodes
            .map(|(x, y, z)| (self.place)([along(x, nx), along(y, ny), along(z, nz)]))
            .collect()
    }

    fn elements(&self) -> Vec<[usize; 8]> {
        let [nx, ny, nz] = self.count;
        let corners = Element::of(12).unwrap().nodes;
        let of = |number: usize| {
            let first = [number % nx, number / nx % ny, number / nx / ny];
            std::array::from_fn(|corner| {
                self.node([0, 1, 2].map(|i| first[i] + usize::from(corners[corner][i] > 0.)))
            })
        };
        (0..nx * ny * nz).map(of).collect()
    }

    /// Where the values of the file belong, element by element.
    fn integration_points(&self) -> Vec<Point> {
        let places = self.places();
        let rule = Rule::of(12, self.points, None).unwrap();
        let element = Element::of(12).unwrap();
        let shapes: Vec<Vec<f64>> = rule.points.iter().map(|p| element.shape(p.at)).collect();
        let of_element = |nodes: [usize; 8]| {
            let at = |shape: &Vec<f64>| {
                [0, 1, 2].map(|i| (0..8).map(|n| shape[n] * places[nodes[n]][i]).sum::<f64>())
            };
            shapes.iter().map(at).collect::<Vec<_>>()
        };
        self.elements().into_iter().flat_map(of_element).collect()
    }

    fn mesh(&self, run: &Run) -> Value {
        let places = self.places();
        let elements = self.elements();
        let nodes = elements.iter().flatten().map(|node| *node as i32);
        let cells = run.whole("cells", &[elements.len(), 8], nodes);
        json!({
            "points": doubles(run, "points", &[places.len(), 3], places.into_iter().flatten()),
            "cells": [with(cells, json!({"vtk_type": 12}))],
        })
    }

    /// One number or more at each integration point, by its number and its place.
    fn field<const N: usize>(
        &self,
        run: &Run,
        name: &str,
        of: impl Fn(usize, Point) -> [f64; N],
    ) -> Value {
        let points = self.integration_points();
        let shape = [points.len() / self.points, self.points, N];
        let rows = points.into_iter().enumerate().flat_map(|(n, x)| of(n, x));
        with(doubles(run, name, &shape, rows), json!({"at": "point"}))
    }
}

pub(super) fn doubles(
    run: &Run,
    file: &str,
    shape: &[usize],
    numbers: impl IntoIterator<Item = f64>,
) -> Value {
    let bytes: Vec<u8> = numbers.into_iter().flat_map(f64::to_le_bytes).collect();
    std::fs::write(run.path().join(file), bytes).unwrap();
    json!({"file": file, "dtype": "float64", "shape": shape})
}

pub(super) fn open(run: &Run, mesh: Value, fields: Value) -> Arc<Opened> {
    let steps = json!([{"step": 0, "fields": fields}]);
    run.index(("mesh", mesh), steps).unwrap();
    Views::default().open(run.path()).unwrap()
}

pub(super) fn wanted(field: &str, reduce: Reduce) -> Wanted {
    Wanted {
        step: 0,
        field: field.into(),
        reduce,
        layer: None,
        cut: None,
        without_eroded: false,
        recovered: true,
        over: Default::default(),
    }
}

pub(super) fn first(field: &str) -> Wanted {
    wanted(field, Reduce::Component(0))
}

/// The only value at a node.
pub(super) fn at(opened: &Opened, wanted: &Wanted, node: usize) -> Recovered {
    let mut sides = opened.probe_recovered(wanted, node).unwrap();
    assert_eq!(sides.len(), 1, "node {node}");
    sides.pop().unwrap()
}

/// An answer with recovered values, taken apart.
pub(super) struct Answer {
    pub(super) marks: u32,
    pub(super) raw: [(f32, u32); 2],
    pub(super) range: [(f32, u32); 2],
    /// Drawn nodes with a mean, with the fits of neighbours, and with a linear fit instead.
    pub(super) counts: [u32; 3],
    /// The number, the node and the element at each corner of each face.
    pub(super) corners: Vec<(f32, u32, u32)>,
}

pub(super) fn answer(opened: &Opened, wanted: &Wanted) -> Answer {
    let whole =
        |bytes: &[u8], n: usize| u32::from_le_bytes(bytes[4 * n..][..4].try_into().unwrap());
    let bytes = opened.numbers(wanted).unwrap();
    let real = |n: usize| f32::from_bits(whole(&bytes, n));
    let hidden = wanted.without_eroded.then_some(wanted.step);
    let picture = opened.picture(wanted.cut, hidden).unwrap();
    let faces = whole(&picture, 0) as usize;
    assert_eq!(bytes.len(), 48 + 16 * faces);
    let corner = |n: usize| {
        let owner = whole(&picture, 7 + 12 * faces + n / 4);
        (real(12 + n), whole(&picture, 7 + 13 * faces + n), owner)
    };
    Answer {
        marks: whole(&bytes, 0),
        raw: [1, 3].map(|n| (real(n), whole(&bytes, n + 1))),
        range: [5, 7].map(|n| (real(n), whole(&bytes, n + 1))),
        counts: [9, 10, 11].map(|n| whole(&bytes, n)),
        corners: (0..4 * faces).map(corner).collect(),
    }
}

pub(super) fn near(found: f64, truth: f64) {
    assert!((found - truth).abs() < 1e-10, "{found} is not {truth}");
}

pub(super) fn linear(x: Point) -> [f64; 2] {
    [3. + 2. * x[0] - 5. * x[1] + 7. * x[2], x[0] - x[2]]
}

#[test]
fn a_linear_field_is_exact_at_every_node() {
    let run = Run::new();
    let body = Body::moved(4);
    let field = body.field(&run, "f", |_, x| linear(x));
    let opened = open(&run, body.mesh(&run), json!({"f": field}));
    let places = body.places();
    let truth = |node: u32| linear(places[node as usize]);
    for node in 0..places.len() as u32 {
        let found = at(&opened, &first("f"), node as usize);
        near(found.components[0], truth(node)[0]);
        near(found.components[1], truth(node)[1]);
        assert!(found.source == Source::Fit && found.region.is_none());
    }
    // In a cut the faces have inner nodes, and the elements beyond it still count.
    let cut = Cut {
        axis: 1,
        at: 0.5,
        above: true,
    };
    for cut in [None, Some(cut)] {
        let wanted = Wanted { cut, ..first("f") };
        let found = answer(&opened, &wanted);
        assert_eq!((found.marks, found.counts), (1 + 4 + 8, [0; 3]));
        for (number, node, _) in &found.corners {
            assert!((f64::from(*number) - truth(*node)[0]).abs() < 1e-5);
            let probe = at(&opened, &wanted, *node as usize);
            assert_eq!(probe.value as f32, *number);
        }
        let numbers = found.corners.iter().map(|corner| corner.0);
        assert_eq!(found.range[0].0, numbers.clone().fold(f32::MAX, f32::min));
        assert_eq!(found.range[1].0, numbers.fold(f32::MIN, f32::max));
        for (number, node) in found.range {
            assert_eq!(number, truth(node)[0] as f32);
        }
        // The raw ones are means and lie within, but are those of the whole part, also in a cut.
        let is_within = found.raw[0].0 > found.range[0].0 && found.raw[1].0 < found.range[1].0;
        assert_eq!(is_within, cut.is_none());
    }
}

#[test]
fn one_element_is_enough_also_when_it_is_thin_and_far_away() {
    let run = Run::new();
    let body = Body {
        place: Box::new(|x| [500. + x[0] + 0.3 * x[1], x[1], 0.001 * x[2] + 0.2 * x[0]]),
        ..Body::straight([1; 3], 8)
    };
    let field = body.field(&run, "f", |_, x| linear(x));
    let opened = open(&run, body.mesh(&run), json!({"f": field}));
    for (node, place) in body.places().into_iter().enumerate() {
        let found = at(&opened, &first("f"), node);
        assert!((found.value - linear(place)[0]).abs() < 1e-7);
        assert!(found.source == Source::Fit && found.elements == 1);
    }
}

#[test]
fn a_jump_between_two_regions_stays() {
    let run = Run::new();
    let body = Body::moved(4);
    let region = |element: usize| if element % 4 < 2 { -2 } else { 30 };
    let truth = |region: i64, x: Point| linear(x)[0] + 100. * region as f64;
    let field = body.field(&run, "f", |n, x| [truth(region(n / 8), x)]);
    let mut mesh = body.mesh(&run);
    let regions = (0..64).map(|element| region(element) as i32);
    mesh["element_region"] = run.whole("r", &[64], regions);
    let opened = open(&run, mesh.clone(), json!({"f": field}));
    assert!(opened.overview().has_regions);
    let places = body.places();
    // Without a picture the patch of a node is made for it alone, else it comes from the picture.
    for _ in 0..2 {
        for y in 0..=4 {
            let node = body.node([2, y, 3]);
            let sides = opened.probe_recovered(&first("f"), node).unwrap();
            let regions: Vec<_> = sides.iter().map(|side| side.region).collect();
            assert_eq!(regions, [Some(-2), Some(30)]);
            for side in sides {
                near(side.value, truth(side.region.unwrap(), places[node]));
            }
        }
        for (number, node, owner) in answer(&opened, &first("f")).corners {
            let truth = truth(region(owner as usize), places[node as usize]);
            assert!((f64::from(number) - truth).abs() < 1e-3);
        }
    }
    // Without the regions one value stands for both sides.
    mesh.as_object_mut().unwrap().remove("element_region");
    let opened = open(&run, mesh, json!({"f": field}));
    let side = at(&opened, &first("f"), body.node([2, 2, 2]));
    assert_eq!((side.region, side.elements), (None, 8));
    assert!(side.value > 1000. && side.value < 2000.);
}

#[test]
fn places_in_32_bit_far_from_the_origin_are_exact_enough_or_give_a_mean() {
    let run = Run::new();
    // At 100000 neighbours in 32 bit are 0.0078 apart.
    for (name, size, is_mean) in [("large", 64., false), ("tiny", 0.03125, true)] {
        let body = Body {
            place: Box::new(move |x| x.map(|x| 100_000. + size * x)),
            ..Body::straight([2; 3], 8)
        };
        let places = body.places();
        let field = body.field(&run, name, |_, x| [x[0] - 100_000.]);
        let mut mesh = body.mesh(&run);
        let numbers = places.iter().flatten().map(|x| *x as f32);
        mesh["points"] = run.floats("points32", &[places.len(), 3], numbers);
        let opened = open(&run, mesh, json!({"f": field}));
        for (node, place) in places.iter().enumerate() {
            let found = at(&opened, &first("f"), node);
            assert_eq!(found.source == Source::Mean, is_mean);
            if !is_mean {
                assert!((found.value - (place[0] - 100_000.)).abs() < 1e-6 * size);
            }
        }
    }
}

#[test]
fn eroded_elements_take_no_part_in_the_fit() {
    let run = Run::new();
    let body = Body::moved(3);
    let gone = [0, 13];
    let field = body.field(&run, "f", |n, x| match gone.contains(&(n / 8)) {
        true => [1e9],
        false => [linear(x)[0]],
    });
    let marks = |gone: &[usize]| {
        (0..27)
            .map(|n| i32::from(gone.contains(&n)))
            .collect::<Vec<_>>()
    };
    let erosion = |file: &str, gone: &[usize]| {
        let more = json!({"at": "element", "quantity": "eroded"});
        with(run.whole(file, &[27], marks(gone)), more)
    };
    let steps = json!([
        {"step": 0, "fields": {"f": field, "e": erosion("e0", &gone)}},
        {"step": 1, "fields": {"f": field, "e": erosion("e1", &[])}},
    ]);
    run.index(("mesh", body.mesh(&run)), steps).unwrap();
    let opened = Views::default().open(run.path()).unwrap();
    let places = body.places();
    for without_eroded in [true, false, true] {
        let wanted = Wanted {
            without_eroded,
            ..first("f")
        };
        let found = answer(&opened, &wanted);
        for (number, node, owner) in &found.corners {
            // An element that is gone shows no value, also at corners that others share with it.
            if gone.contains(&(*owner as usize)) {
                assert!(number.is_nan() && !without_eroded);
                continue;
            }
            assert_ne!(*node, 0);
            let truth = linear(places[*node as usize])[0];
            assert!((f64::from(*number) - truth).abs() < 1e-5);
            assert_eq!(at(&opened, &wanted, *node as usize).value as f32, *number);
        }
        assert_eq!(found.marks & 16 != 0, !without_eroded);
        assert!(opened.probe_recovered(&wanted, 0).unwrap().is_empty());
        // The fits belong to the eroded elements of their own step.
        let later = Wanted {
            step: 1,
            ..first("f")
        };
        assert!(at(&opened, &later, 0).value > 1e8);
        assert_eq!(at(&opened, &wanted, 1).elements, 1);
        assert_eq!(at(&opened, &later, 1).elements, 2);
        assert!(answer(&opened, &later).range[1].0 > 1e8);
    }
}

#[test]
fn a_missing_number_leaves_its_nodes_without_a_value() {
    for missing in [f64::NAN, f64::INFINITY] {
        let run = Run::new();
        let body = Body::moved(3);
        let field = body.field(&run, "f", |n, x| match n {
            5 => [missing],
            _ => [linear(x)[0]],
        });
        let opened = open(&run, body.mesh(&run), json!({"f": field}));
        let found = answer(&opened, &first("f"));
        assert_eq!(found.marks, 1 + 2 + 4 + 8 + 16);
        let places = body.places();
        let touched = body.elements()[0];
        for (number, node, _) in found.corners {
            let node = node as usize;
            assert_eq!(number.is_nan(), touched.contains(&node));
            assert_eq!(
                number.is_nan(),
                !at(&opened, &first("f"), node).value.is_finite()
            );
            if number.is_finite() {
                assert!((f64::from(number) - linear(places[node])[0]).abs() < 1e-5);
            }
        }
        assert!(found.range.iter().all(|(number, _)| number.is_finite()));
    }
}

#[test]
fn points_in_a_plane_give_their_mean() {
    // The second body is bent a little: its points are not quite in a plane.
    let bent = |x: Point| [x[0], x[1], x[2] + 0.02 * (x[0] * x[0] + x[1] * x[1])];
    for place in [
        Box::new(|x| x) as Box<dyn Fn(Point) -> Point>,
        Box::new(bent),
    ] {
        let run = Run::new();
        let body = Body {
            place,
            ..Body::straight([3, 3, 1], 1)
        };
        let field = body.field(&run, "f", |_, x| [linear(x)[0]]);
        let opened = open(&run, body.mesh(&run), json!({"f": field}));
        let points = body.integration_points();
        let found = answer(&opened, &first("f"));
        assert_eq!((found.marks, found.counts), (8, [32, 0, 0]));
        for node in 0..32 {
            let value = at(&opened, &first("f"), node);
            assert_eq!(value.source, Source::Mean);
            let around = body.elements().into_iter().zip(&points);
            let around = around.filter(|(nodes, _)| nodes.contains(&node));
            let own: Vec<f64> = around.map(|(_, x)| linear(*x)[0]).collect();
            near(value.value, own.iter().sum::<f64>() / own.len() as f64);
        }
    }
}

#[test]
fn a_fit_needs_points_that_are_not_nearly_in_a_plane() {
    // Four points around the node, up and down by turns, all lifted by the same height.
    let fit = |up: f64, height: f64, rounding: f64| {
        let mut patch = Patch::default();
        for (x, y) in [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)] {
            patch.add([x, y, height + up * x * y]);
        }
        patch.fit(rounding)
    };
    let (a, b) = fit(0.01, 0., 1e-9).unwrap();
    near(a, 0.25);
    assert!(b.iter().all(|b| b.abs() < 1e-12));
    // Thinner than can be told, or than the coordinates are exact.
    assert_eq!(fit(1e-6, 0., 0.), None);
    assert_eq!(fit(0.01, 0., 0.01), None);
    // The node is far from the points, measured by their thickness.
    assert!(fit(0.5, 0.5, 0.).is_some());
    assert_eq!(fit(0.01, 0.5, 0.), None);
}

#[test]
fn the_equivalent_stress_comes_after_the_fit() {
    let run = Run::new();
    let body = Body::moved(3);
    let stress = |x: Point| {
        [
            x[0] - 0.5,
            2. * x[1],
            0.3,
            x[2] - 0.4,
            0.1 * x[0],
            x[1] - x[2],
        ]
    };
    let more = json!({"quantity": "stress", "components": ["xx", "yy", "zz", "xy", "xz", "yz"]});
    let field = with(body.field(&run, "s", |_, x| stress(x)), more);
    let way = body.field(&run, "w", |_, x| [x[0], -x[1], x[2] - 1.]);
    let opened = open(&run, body.mesh(&run), json!({"s": field, "w": way}));
    let mises = |[xx, yy, zz, xy, xz, yz]: [f64; 6]| {
        let normal = (xx - yy).powi(2) + (yy - zz).powi(2) + (zz - xx).powi(2);
        (normal / 2. + 3. * (xy * xy + xz * xz + yz * yz)).sqrt()
    };
    let places = body.places();
    for (number, node, _) in answer(&opened, &wanted("s", Reduce::Mises)).corners {
        let truth = mises(stress(places[node as usize]));
        assert!((f64::from(number) - truth).abs() < 1e-5);
        let probe = at(&opened, &wanted("s", Reduce::Mises), node as usize);
        near(probe.value, truth);
        assert_eq!(probe.components.len(), 6);
    }
    for (number, node, _) in answer(&opened, &wanted("w", Reduce::Length)).corners {
        let [x, y, z] = places[node as usize];
        assert!((f64::from(number) - x.hypot(y).hypot(z - 1.)).abs() < 1e-5);
    }
    for component in 0..6 {
        let wanted = wanted("s", Reduce::Component(component));
        let (number, node, _) = answer(&opened, &wanted).corners[7];
        let truth = stress(places[node as usize])[component];
        assert!((f64::from(number) - truth).abs() < 1e-5);
    }
}

/// Stress along x of a wide plate with a round hole that is pulled along x with 1, after Kirsch.
fn beside_a_hole([x, y, _]: Point) -> f64 {
    let (square, angle) = (1. / (x * x + y * y), y.atan2(x));
    let (two, four) = ((2. * angle).cos(), (4. * angle).cos());
    1. - square * (1.5 * two + four) + 1.5 * square * square * four
}

#[test]
fn beside_a_hole_recovered_values_are_nearer_to_the_truth_than_means() {
    let mut last = f64::MAX;
    for n in [8, 16] {
        let run = Run::new();
        let body = Body {
            place: Box::new(|[r, angle, z]| {
                let (r, angle) = (4_f64.powf(r), angle * std::f64::consts::FRAC_PI_2);
                [r * angle.cos(), r * angle.sin(), 0.2 * z]
            }),
            ..Body::straight([n, n, 2], 8)
        };
        let field = body.field(&run, "s", |_, x| [beside_a_hole(x)]);
        let opened = open(&run, body.mesh(&run), json!({"s": field}));
        let places = body.places();
        let found = answer(&opened, &first("s"));
        let raw = Wanted {
            recovered: false,
            ..first("s")
        };
        let raw = opened.numbers(&raw).unwrap();
        let raw = raw[20..].chunks_exact(4);
        let raw = raw.map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        let (mut of_fit, mut of_mean) = (0_f64, 0_f64);
        for ((number, node, _), raw) in found.corners.iter().zip(raw) {
            let truth = beside_a_hole(places[*node as usize]);
            of_fit = of_fit.max((f64::from(*number) - truth).abs());
            of_mean = of_mean.max((f64::from(raw) - truth).abs());
        }
        assert!(of_fit < 0.5 * of_mean, "{n}: {of_fit} and {of_mean}");
        assert!(of_fit < 0.5 * last, "{n}: {of_fit} after {last}");
        last = of_fit;
        // The highest stress is 3, at the hole.
        assert!((3. - found.range[1].0).abs() < 0.5 * (3. - found.raw[1].0));
        near(places[found.range[1].1 as usize][0], 0.);
    }
}

#[test]
fn a_field_that_cannot_be_recovered_says_why() {
    let run = Run::new();
    let body = Body::straight([1; 3], 8);
    let good = body.mesh(&run);
    let field = |points: usize| {
        let numbers = vec![1.; points];
        with(
            doubles(&run, &format!("f{points}"), &[1, points], numbers),
            json!({"at": "point"}),
        )
    };
    let check = |mesh: Value, field: Value, why: Option<&str>| {
        let opened = open(&run, mesh, json!({"f": field}));
        let info = opened.overview().fields.remove("f").unwrap();
        assert!(!info.can_recover);
        match why {
            Some(why) => assert!(info.why_not.unwrap().contains(why)),
            None => assert_eq!(info.why_not, None),
        }
        assert!(opened.numbers(&first("f")).is_err());
        assert!(opened.probe_recovered(&first("f"), 0).is_err());
    };
    check(
        good.clone(),
        field(27),
        Some("where 27 integration points lie"),
    );
    let mut named = good.clone();
    named["cells"][0]["point_order"] = json!("of my own");
    check(named, field(8), Some("does not know the order"));
    let mut named = good.clone();
    named["cells"][0]["point_order"] = json!("hex8-gauss-1");
    check(named, field(8), Some("order for another number"));
    let flags = with(run.whole("w", &[1, 8], [1; 8]), json!({"at": "point"}));
    check(good.clone(), flags, None);
    let of_element = with(run.floats("e", &[1], [1.]), json!({"at": "element"}));
    check(good.clone(), of_element, None);
    let wedges = with(
        doubles(&run, "w6", &[2, 6], [1.; 12]),
        json!({"at": "point"}),
    );
    let mut mesh = block(&run, 1, 13);
    check(mesh.clone(), wedges.clone(), Some("there is no usual one"));
    mesh["cells"][0]["point_order"] = json!("wedge6-gauss-3x2-corners-021");
    let opened = open(&run, mesh, json!({"f": wedges}));
    assert!(opened.overview().fields["f"].can_recover);

    let opened = open(&run, body.mesh(&run), json!({"f": field(8)}));
    assert!(opened.overview().fields["f"].can_recover);
    assert!(opened.probe_recovered(&first("f"), 8).is_err());
}

#[test]
fn every_entry_and_every_piece_of_the_files_gives_its_own_elements() {
    let run = Run::new();
    let body = Body::moved(4);
    let region = |element: usize| (element % 4 / 2) as i32;
    let truth = |region: i32, x: Point| linear(x)[0] + 100. * f64::from(region);
    let field = body.field(&run, "f", |n, x| [truth(region(n / 8), x), x[1]]);
    let mut mesh = body.mesh(&run);
    mesh["element_region"] = run.whole("r", &[64], (0..64).map(region));
    let elements = body.elements();
    let entry = |file: &str, own: &[[usize; 8]]| {
        let nodes = own.as_flattened().iter().map(|node| *node as i32);
        let cells = run.whole(file, &[own.len(), 8], nodes);
        with(cells, json!({"vtk_type": 12}))
    };
    mesh["cells"] = json!([entry("c0", &elements[..23]), entry("c1", &elements[23..])]);
    let places = body.places();
    // The second size cuts all files into pieces, at other elements in each.
    for piece in [None, Some(1000)] {
        let mut opened = open(&run, mesh.clone(), json!({"f": field}));
        if let Some(piece) = piece {
            Arc::get_mut(&mut opened).unwrap().results.piece = piece;
        }
        // Without a picture the patch of a node is made for it alone, else it comes from the picture.
        for _ in 0..2 {
            for (node, place) in places.iter().enumerate() {
                for side in opened.probe_recovered(&first("f"), node).unwrap() {
                    near(side.value, truth(side.region.unwrap() as i32, *place));
                }
            }
            for (number, node, owner) in answer(&opened, &first("f")).corners {
                let truth = truth(region(owner as usize), places[node as usize]);
                assert!((f64::from(number) - truth).abs() < 1e-4);
            }
        }
    }
}

#[test]
fn fields_with_1_and_8_points_can_be_asked_for_in_turn() {
    let run = Run::new();
    let (many, one) = (
        Body::moved(3),
        Body {
            points: 1,
            ..Body::moved(3)
        },
    );
    let fields = json!({
        "many": many.field(&run, "many", |_, x| [linear(x)[0]]),
        "one": one.field(&run, "one", |_, x| [linear(x)[0]]),
    });
    let mut mesh = many.mesh(&run);
    // The name is that of the 8 points. A single point needs none.
    mesh["cells"][0]["point_order"] = json!("hex8-gauss-2x2x2-z-first");
    let opened = open(&run, mesh.clone(), fields.clone());
    let info = opened.overview().fields;
    assert!(info["many"].can_recover && info["one"].can_recover);
    let nodes = 0..many.places().len();
    let probes = |opened: &Opened, name: &str| -> Vec<Recovered> {
        nodes
            .clone()
            .map(|node| at(opened, &first(name), node))
            .collect()
    };
    let truth = ["many", "one"].map(|name| {
        let alone = open(&run, mesh.clone(), fields.clone());
        let probes = probes(&alone, name);
        (name, probes, answer(&alone, &first(name)).corners)
    });
    assert_ne!(truth[0].1, truth[1].1);
    for _ in 0..2 {
        for (name, of_nodes, corners) in &truth {
            // The fits of the last picture are still those of the other field here.
            assert_eq!(probes(&opened, name), *of_nodes);
            assert_eq!(answer(&opened, &first(name)).corners, *corners);
        }
    }
}

#[test]
fn a_run_can_name_another_order_of_its_points() {
    let run = Run::new();
    let body = Body::moved(3);
    let points = body.integration_points();
    // Point 1 of the file is the one that comes next along x, not along z.
    let turned = |n: usize| 8 * (n / 8) + [0, 4, 2, 6, 1, 5, 3, 7][n % 8];
    let field = body.field(&run, "f", |n, _| [linear(points[turned(n)])[0]]);
    let mut mesh = body.mesh(&run);
    let worst = |mesh: &Value| {
        let opened = open(&run, mesh.clone(), json!({"f": field}));
        let errors = body.places().into_iter().enumerate().map(|(node, x)| {
            let found = at(&opened, &first("f"), node).value;
            (found - linear(x)[0]).abs()
        });
        errors.fold(0., f64::max)
    };
    assert!(worst(&mesh) > 1e-2);
    mesh["cells"][0]["point_order"] = json!("hex8-gauss-2x2x2-x-first");
    assert!(worst(&mesh) < 1e-9);
}

#[test]
fn an_index_with_many_entries_steps_and_fields_opens_at_once() {
    let run = Run::new();
    let count = 3000;
    let mut mesh = block(&run, 1, 12);
    mesh["cells"] = json!(vec![mesh["cells"][0].clone(); count]);
    let field = json!({"file": "f", "dtype": "float32", "shape": [count, 8], "at": "point"});
    let step = |step: usize| {
        let own = format!("f{step}");
        json!({"step": step, "fields": {"f": field, own: field}})
    };
    let steps: Vec<Value> = (0..count).map(step).collect();
    run.index(("mesh", mesh), json!(steps)).unwrap();
    let opened = Views::default().open(run.path()).unwrap();
    let start = std::time::Instant::now();
    let fields = opened.overview().fields;
    // The entries for every field again would take many seconds.
    assert!(start.elapsed().as_secs() < 2);
    assert_eq!(fields.len(), count + 1);
    assert!(fields.values().all(|info| info.can_recover));
}

#[test]
fn an_element_whose_corners_are_one_node_counts_once() {
    let run = Run::new();
    let body = Body::straight([1; 3], 8);
    // Closed to a wedge: the edge from 1 to 5 is that from 0 to 4.
    let cells = run.whole("c", &[1, 8], [0, 0, 3, 2, 4, 4, 7, 6]);
    let mut mesh = body.mesh(&run);
    mesh["cells"] = json!([with(cells, json!({"vtk_type": 12}))]);
    let field = with(doubles(&run, "f", &[1, 8], [4.; 8]), json!({"at": "point"}));
    let opened = open(&run, mesh.clone(), json!({"f": field}));
    let found = answer(&opened, &first("f"));
    assert!(found.corners.iter().all(|corner| corner.0 == 4.));
    let side = at(&opened, &first("f"), 0);
    assert_eq!(side.elements, 1);
    near(side.value, 4.);
    // Node 1 has no element.
    assert!(opened.probe_recovered(&first("f"), 1).unwrap().is_empty());

    // A field that changes across the wedge is met at its own corners.
    let places = body.places();
    let corners = [0, 0, 3, 2, 4, 4, 7, 6].map(|node: usize| places[node]);
    let element = Element::of(12).unwrap();
    let numbers = Rule::of(12, 8, None).unwrap().points.into_iter().map(|p| {
        let shape = element.shape(p.at);
        linear([0, 1, 2].map(|i| (0..8).map(|n| shape[n] * corners[n][i]).sum()))[0]
    });
    let field = with(doubles(&run, "g", &[1, 8], numbers), json!({"at": "point"}));
    let opened = open(&run, mesh, json!({"f": field}));
    for node in [0, 2, 3, 4, 6, 7] {
        let side = at(&opened, &first("f"), node);
        assert_eq!(side.source, Source::Fit);
        near(side.value, linear(places[node])[0]);
    }
}

#[test]
fn files_that_do_not_fit_and_a_closed_run_end_the_recovery() {
    let run = Run::new();
    let body = Body::moved(2);
    let field = body.field(&run, "f", |_, x| [x[0]]);
    let mut mesh = body.mesh(&run);
    mesh["element_region"] = run.whole("r", &[8], [0; 8]);
    let opened = open(&run, mesh, json!({"f": field}));
    let refused = |wanted: &Wanted| {
        let why = opened.numbers(wanted).unwrap_err();
        assert_eq!(opened.probe_recovered(wanted, 0).unwrap_err(), why);
        why
    };
    run.whole("r", &[7], [0; 7]);
    assert!(refused(&first("f")).contains("not complete"));
    run.whole("r", &[8], [0; 8]);
    let layer = Wanted {
        layer: Some((0, 0)),
        ..first("f")
    };
    assert!(opened.numbers(&layer).is_err());

    // A coordinate that is not a number spoils only the nodes around it.
    let mut places = body.places();
    places[0][1] = f64::NAN;
    doubles(&run, "points", &[27, 3], places.into_iter().flatten());
    let numbers = opened.numbers(&first("f")).unwrap();
    assert_eq!(numbers[0] & 16, 16);
    assert!(at(&opened, &first("f"), 0).value.is_nan());
    near(at(&opened, &first("f"), 26).value, body.places()[26][0]);

    let views = Views::default();
    let opened = views.open(run.path()).unwrap();
    views.close();
    for why in [
        opened.numbers(&first("f")).unwrap_err(),
        opened.probe_recovered(&first("f"), 0).unwrap_err(),
    ] {
        assert!(why.contains("were closed"));
    }
}

/// `cargo test --release --lib a_large_mesh_is_recovered -- --ignored --nocapture`. `NW_LARGE=300`
/// takes 300 elements along each edge, and 6 GB on the disk. `NW_KIND=25,8` takes elements of the VTK
/// type 25 with 8 points in a bent body, where the volumes of the points differ.
#[test]
#[ignore = "takes a while and 300 MB on the disk"]
fn a_large_mesh_is_recovered() {
    let run = Run::new();
    let n = std::env::var("NW_LARGE").map_or(100, |n| n.parse().unwrap());
    let kind = std::env::var("NW_KIND").ok().map(|kind| {
        let (vtk_type, points) = kind.split_once(',').unwrap();
        (vtk_type.parse().unwrap(), points.parse().unwrap())
    });
    let (mesh, points, nodes) = match kind {
        None => {
            let inside = n / 4 * (1 + (n + 1) + (n + 1) * (n + 1));
            // The last one is on the faces that were drawn, as after a click.
            let drawn = (n + 1) * (n + 1) * (n + 1) - 1;
            (block(&run, n, 12), 8, [0, inside, drawn])
        }
        Some((vtk_type, points)) => {
            let body = Solid::bent(vtk_type, points, n);
            let nodes = [0, n / 4 * 2, 2 * n].map(|halves| body.node([halves; 3]));
            (body.mesh(&run), points, nodes)
        }
    };
    let count = mesh["cells"][0]["shape"][0].as_u64().unwrap() as usize;
    let numbers = (0..count * points * 6).map(|i| (i % 977) as f32);
    let more = json!({"at": "point", "quantity": "stress",
        "components": ["xx", "yy", "zz", "xy", "xz", "yz"]});
    let field = with(run.floats("s", &[count, points, 6], numbers), more);
    let gone = (0..count).map(|i| i32::from(i % 1000 == 500));
    let more = json!({"at": "element", "quantity": "eroded"});
    let gone = with(run.whole("e", &[count], gone), more);
    let fields = json!({"s": field, "e": gone});
    let steps = json!([{"step": 0, "fields": fields}, {"step": 1, "fields": fields}]);
    run.index(("mesh", mesh), steps).unwrap();
    let opened = Views::default().open(run.path()).unwrap();
    let start = std::time::Instant::now();
    let said = |what: &str| println!("{:>7} ms  {what}", start.elapsed().as_millis());
    let middle = Cut {
        axis: 0,
        at: 0.5,
        above: true,
    };
    for cut in [None, Some(middle)] {
        opened.picture(cut, None).unwrap();
        said("surface");
        for (step, recovered) in [(0, false), (0, true), (1, true), (1, false)] {
            let wanted = Wanted {
                step,
                cut,
                recovered,
                ..wanted("s", Reduce::Mises)
            };
            opened.numbers(&wanted).unwrap();
            said(&format!("step {step}, recovered: {recovered}"));
        }
    }
    for node in nodes {
        let side = at(&opened, &wanted("s", Reduce::Mises), node);
        said(&format!("node {node}: {} elements", side.elements));
    }
}
