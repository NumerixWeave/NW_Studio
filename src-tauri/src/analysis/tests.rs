use serde_json::{json, Value};
use std::sync::Arc;

use super::commands::{read_table, selected, Seen};
use super::curves::{curve, size, Asked};
use super::job::{over_steps, Jobs, Progress};
use super::selection::{Change, Kind, Rule, Selection};
use super::series::{Column, Series, Status};
use super::values::{for_each_value, Which};
use crate::elements::Element;
use crate::view::field::{Over, Reduce};
use crate::view::index::{Results, INDEX};
use crate::view::open::{Opened, Views};
use crate::view::tests::{block, with, Run};

mod cracks;
mod mechanics;

fn open(run: &Run) -> Arc<Opened> {
    Views::default().open(run.path()).unwrap()
}

fn add(of: Kind, rule: Rule) -> Selection {
    Selection {
        of,
        changes: vec![Change::Add(rule)],
    }
}

/// How many nodes, and how many elements a rule chooses.
fn counts(run: &Opened, rule: &Rule) -> (usize, usize) {
    let count = |of| add(of, rule.clone()).find(run).unwrap().count();
    (count(Kind::Nodes), count(Kind::Elements))
}

trait Numbers {
    /// The numbers of what is marked.
    fn numbers(&self) -> Vec<usize>;
}

impl Numbers for Vec<bool> {
    fn numbers(&self) -> Vec<usize> {
        (0..self.len()).filter(|n| self[*n]).collect()
    }
}

fn problem(run: &Opened, of: Kind, rule: Rule) -> String {
    add(of, rule).find(run).unwrap_err()
}

/// 4 x 4 x 4 cubes with the edge 1 in all. Region 7 is the lower half, and 9 the upper one.
fn cubes(run: &Run) -> Arc<Opened> {
    let mut mesh = block(run, 4, 12);
    let regions = (0..64).map(|element| if element < 32 { 7 } else { 9 });
    mesh["element_region"] = run.whole("regions", &[64], regions);
    mesh["node_sets"] = json!({"corner": run.whole("set", &[2], [0, 1])});
    let heights = (0..64).map(|element| match element {
        5 => f32::NAN,
        _ => element as f32,
    });
    let height = with(
        run.floats("height", &[64], heights),
        json!({"at": "element"}),
    );
    let along = with(
        run.floats("along", &[125], (0..125).map(|node| (node % 5) as f32)),
        json!({"at": "node"}),
    );
    let steps = json!([{"step": 3, "fields": {"height": height, "along": along}}]);
    run.index(("mesh", mesh), steps).unwrap();
    open(run)
}

#[test]
fn rules_choose_the_nodes_and_elements_that_one_can_count() {
    let run = Run::new();
    let run = cubes(&run);
    let end = |axis, is_high| Rule::End { axis, is_high };
    assert_eq!(counts(&run, &end(2, true)), (25, 16));
    assert_eq!(counts(&run, &Rule::Plane { axis: 0, at: 0.5 }), (25, 32));
    assert_eq!(counts(&run, &Rule::Plane { axis: 0, at: 0.4 }), (0, 0));
    let cube = |low, high| Rule::Box {
        low: [low; 3],
        high: [high; 3],
    };
    // The edges of a box belong to it, also with places that are rounded.
    assert_eq!(counts(&run, &cube(0.0, 0.5)), (27, 8));
    assert_eq!(counts(&run, &cube(0.5 + 1e-7, 0.75 - 1e-7)), (8, 1));
    let sphere = |radius| Rule::Sphere {
        middle: [0.5; 3],
        radius,
    };
    // The middles of the eight elements around are 0.125 √3 = 0.217 away.
    assert_eq!(counts(&run, &sphere(0.25)), (7, 8));
    assert_eq!(counts(&run, &sphere(0.2)), (1, 0));
    assert_eq!(counts(&run, &Rule::Region(7)), (75, 32));
    assert_eq!(counts(&run, &Rule::NodeSet("corner".into())), (2, 2));
    assert_eq!(counts(&run, &Rule::Nodes(vec![62])), (1, 8));
    assert_eq!(counts(&run, &Rule::Elements(vec![0, 63])), (16, 2));

    let above = |field: &str, is_above, limit| Rule::Value {
        step: 3,
        field: field.into(),
        reduce: Reduce::Component(0),
        over: Over::Mean,
        is_above,
        limit,
        without_eroded: false,
    };
    assert_eq!(counts(&run, &above("height", true, 59.0)).1, 4);
    // Element 5 has no number, so it is not below 10 either.
    assert_eq!(counts(&run, &above("height", false, 10.0)).1, 9);
    assert_eq!(counts(&run, &above("along", true, 3.0)), (25, 16));
    let numbers = add(Kind::Elements, above("height", true, 59.0));
    assert_eq!(
        numbers.find(&run).unwrap().marks.numbers(),
        [60, 61, 62, 63]
    );
}

#[test]
fn a_selection_is_written_as_the_window_sends_it() {
    let sent = json!({"of": "elements", "changes": [
        {"add": {"nodes": [1, 2]}},
        {"add": {"elements": [3]}},
        {"add": {"node_set": "top"}},
        {"remove": {"region": 4}},
        {"add": {"box": {"low": [0.0, 0.0, 0.0], "high": [1.0, 1.0, 1.0]}}},
        {"add": {"sphere": {"middle": [0.0, 0.0, 0.0], "radius": 2.0}}},
        {"add": {"plane": {"axis": 1, "at": 0.5}}},
        {"add": {"end": {"axis": 2, "is_high": true}}},
        {"add": {"face": {"element": 7, "nodes": [1, 2, 3, 3], "angle": 20.0, "is_flat": true}}},
        {"add": {"value": {"step": 5, "field": "stress", "reduce": {"invariant": "triaxiality"},
            "over": "largest", "is_above": true, "limit": 0.5, "without_eroded": true}}},
        "invert",
    ]});
    let selection: Selection = serde_json::from_value(sent.clone()).unwrap();
    assert_eq!(serde_json::to_value(selection).unwrap(), sent);
}

#[test]
fn changes_are_made_in_their_order() {
    let run = Run::new();
    let run = cubes(&run);
    let (low, high) = (Rule::Region(7), Rule::Region(9));
    let of = |changes: Vec<Change>| {
        let selection = Selection {
            of: Kind::Elements,
            changes,
        };
        selection.find(&run).unwrap().marks.numbers()
    };
    assert!(of(vec![]).is_empty());
    assert_eq!(of(vec![Change::Invert]).len(), 64);
    let some = Rule::Elements(vec![1, 40]);
    let left = of(vec![Change::Add(low.clone()), Change::Remove(some.clone())]);
    assert!(left.len() == 31 && !left.contains(&1));
    let back = of(vec![
        Change::Add(low),
        Change::Remove(some.clone()),
        Change::Add(some),
        Change::Invert,
    ]);
    assert!(back.len() == 31 && back[0] == 32 && !back.contains(&40));
    assert!(of(vec![Change::Add(high.clone()), Change::Remove(high)]).is_empty());
}

#[test]
fn what_cannot_be_selected_has_a_reason() {
    let run = Run::new();
    let run = cubes(&run);
    let nodes = |rule| problem(&run, Kind::Nodes, rule);
    assert!(nodes(Rule::Region(8)).contains("has the regions 7, 9."));
    assert!(nodes(Rule::NodeSet("top".into())).contains("no node set \"top\""));
    assert!(nodes(Rule::Nodes(vec![125])).contains("no node 125"));
    assert!(nodes(Rule::Plane { axis: 3, at: 0.0 }).contains("axes"));
    let middle = [0.0; 3];
    let radius = f64::NAN;
    assert!(nodes(Rule::Sphere { middle, radius }).contains("radius"));
    let (low, high) = ([1.0; 3], [0.0; 3]);
    assert!(nodes(Rule::Box { low, high }).contains("lower corner"));
    let inside = Rule::Face {
        element: 21,
        nodes: [31, 32, 37, 36],
        angle: 20.0,
        is_flat: true,
    };
    assert!(nodes(inside).contains("inside of the part"));
}

/// The rule for a face of the outer surface.
fn face(run: &Opened, number: usize, angle: f64) -> Rule {
    let surface = run.outer_surface().unwrap();
    Rule::Face {
        element: surface.owner[number],
        nodes: crate::view::field::own(&surface.corners[number]),
        angle,
        is_flat: false,
    }
}

#[test]
fn one_click_chooses_a_flat_face() {
    let run = Run::new();
    let run = cubes(&run);
    for number in [0, 40, 95] {
        assert_eq!(counts(&run, &face(&run, number, 20.0)), (25, 16));
        assert_eq!(counts(&run, &face(&run, number, 0.0)), (25, 16));
        // Around the edges to the whole outside.
        assert_eq!(counts(&run, &face(&run, number, 90.0)), (98, 56));
    }
}

#[test]
fn a_face_goes_round_a_bend_that_is_less_than_the_angle() {
    // Three blocks along a quarter of a ring, so that the outside bends by 30 degrees.
    let run = Run::new();
    let at = |n: usize, radius: f32, z: f32| {
        let angle = (n as f32 * 30.0).to_radians();
        [radius * angle.cos(), radius * angle.sin(), z]
    };
    let ring = |n: usize| [at(n, 1., 0.), at(n, 2., 0.), at(n, 1., 1.), at(n, 2., 1.)];
    let points = run.floats("p", &[16, 3], (0..4).flat_map(ring).flatten());
    let element = |n: i32| [0, 1, 5, 4, 2, 3, 7, 6].map(|corner| 4 * n + corner);
    let cells = run.whole("c", &[3, 8], (0..3).flat_map(element));
    let cells = with(cells, json!({"vtk_type": 12}));
    run.index(
        ("mesh", json!({"points": points, "cells": [cells]})),
        json!([]),
    )
    .unwrap();
    let run = open(&run);
    let surface = run.outer_surface().unwrap();
    // The face of the first block with both nodes 1 and 5, at the radius 2.
    let outside = surface
        .corners
        .iter()
        .position(|c| [1, 3, 5, 7].iter().all(|n| c.contains(n)));
    let outside = outside.unwrap();
    assert_eq!(counts(&run, &face(&run, outside, 29.0)), (4, 1));
    assert_eq!(counts(&run, &face(&run, outside, 31.0)), (8, 3));
    // The third face bends by 60 degrees against the first.
    let flat = |angle| match face(&run, outside, angle) {
        Rule::Face { element, nodes, .. } => Rule::Face {
            element,
            nodes,
            angle,
            is_flat: true,
        },
        other => other,
    };
    assert_eq!(counts(&run, &flat(31.0)), (6, 2));
    assert_eq!(counts(&run, &flat(61.0)), (8, 3));
}

#[test]
fn nodes_between_the_corners_belong_to_a_face() {
    let run = Run::new();
    let (cube, pyramid) = (Element::of(25).unwrap(), Element::of(24).unwrap());
    let places = cube.nodes.iter().copied();
    // Beside the cube, and touching nothing.
    let others = pyramid.nodes.iter().map(|[x, y, z]| [x + 5.0, *y, *z]);
    let places = places.chain(others).flatten().map(|x| x as f32);
    let points = run.floats("p", &[30, 3], places);
    let cells = json!([
        with(run.whole("a", &[1, 20], 0..20), json!({"vtk_type": 25})),
        with(run.whole("b", &[1, 10], 20..30), json!({"vtk_type": 24})),
    ]);
    run.index(
        ("mesh", json!({"points": points, "cells": cells})),
        json!([]),
    )
    .unwrap();
    let run = open(&run);
    let surface = run.outer_surface().unwrap();
    for (number, owner) in surface.owner.iter().enumerate() {
        let truth = if *owner == 0 { 8 } else { 6 };
        assert_eq!(counts(&run, &face(&run, number, 10.0)), (truth, 1));
    }
    let top = Rule::End {
        axis: 2,
        is_high: true,
    };
    let found = add(Kind::Nodes, top).find(&run).unwrap().marks.numbers();
    // Of the cube the four corners and four middles; the tip of the other at the same height.
    assert_eq!(found, [4, 5, 6, 7, 12, 13, 14, 15, 23]);
    assert_eq!(counts(&run, &Rule::Elements(vec![0])).0, 20);
}

/// 2 x 3 x 4 cells of size 1, 2 and 3 from the origin (10, 0, 0). A cell has its number as value.
fn grid(run: &Run) -> Arc<Opened> {
    let shape = json!({"shape": [2, 3, 4], "spacing": [1.0, 2.0, 3.0], "origin": [10.0, 0.0, 0.0]});
    let values = run.floats("v", &[2, 3, 4], (0..24).map(|n| n as f32));
    let steps = json!([{"step": 0, "fields": {"v": with(values, json!({"at": "cell"}))}}]);
    run.index(("grid", shape), steps).unwrap();
    open(run)
}

fn value_above(limit: f64) -> Rule {
    Rule::Value {
        step: 0,
        field: "v".into(),
        reduce: Reduce::Component(0),
        over: Over::Mean,
        is_above: true,
        limit,
        without_eroded: false,
    }
}

#[test]
fn cells_of_a_grid_are_selected_and_seen_in_every_layer() {
    let run = Run::new();
    let run = grid(&run);
    let numbers = |rule| {
        add(Kind::Elements, rule)
            .find(&run)
            .unwrap()
            .marks
            .numbers()
    };
    // The cell (1, 2, 3) is the last, with its middle at (11.5, 5, 10.5).
    let last = Rule::Box {
        low: [11.5, 5.0, 10.5],
        high: [11.6, 9.0, 11.0],
    };
    assert_eq!(numbers(last), [23]);
    assert_eq!(numbers(value_above(20.0)), [21, 22, 23]);
    let selection = add(Kind::Elements, value_above(10.0));
    for (axis, layers) in [2, 3, 4].into_iter().enumerate() {
        for place in 0..layers {
            let seen = Seen {
                step: 0,
                cut: None,
                without_eroded: false,
                layer: Some((axis, place)),
            };
            let bytes = selected(&run, &selection, &seen).unwrap();
            assert_eq!(bytes[..8], [13, 0, 0, 0, 0, 0, 0, 0]);
            let values = run.results.slice(0, "v", Reduce::Component(0), axis, place);
            let truth: Vec<u8> = values
                .unwrap()
                .iter()
                .map(|x| u8::from(*x > 10.0))
                .collect();
            assert_eq!(bytes[8..], truth);
        }
    }
    assert!(problem(&run, Kind::Nodes, value_above(0.0)).contains("no nodes"));
    assert!(problem(&run, Kind::Elements, Rule::Region(1)).contains("only there for a mesh"));
}

fn asked(field: &str, of: Value) -> Asked {
    serde_json::from_value(json!({"field": field, "reduce": {"component": 0}, "of": of})).unwrap()
}

fn made(run: &Opened, asked: &Asked) -> Result<Series, String> {
    curve(run, asked, || false, |_| ())
}

fn column(series: &Series, name: &str) -> Vec<Option<f64>> {
    let place = series.columns.iter().position(|column| column.name == name);
    let place = place.unwrap_or_else(|| panic!("no column {name:?} in {:?}", series.columns));
    series.rows.iter().map(|row| row.values[place]).collect()
}

fn has_note(series: &Series, text: &str) -> bool {
    series.notes.iter().any(|note| note.contains(text))
}

/// Two by two by two elements that are not all of one size: the planes across x lie at 0, 0.25 and 1.
/// The field `s` has two points in each element, and is missing in step 2. In step 3 the element 7 is
/// eroded, and the element 0 has no number.
fn uneven(run: &Run) -> Arc<Opened> {
    let mesh = block(run, 2, 12);
    let place = |i: usize| {
        [
            [0., 0.25, 1.][i % 3],
            [0., 0.5, 1.][i / 3 % 3],
            (i / 9) as f32 / 2.,
        ]
    };
    run.floats("points", &[27, 3], (0..27).flat_map(place));
    let stress = |file: &str, times: f32, first: f32| {
        // Element n has the values 10 n - 1 and 10 n + 1 at its points, so n times ten as mean.
        let numbers = (0..16).map(|p| times * (10. * (p / 2) as f32 + [-1., 1.][p % 2]));
        let mut numbers: Vec<f32> = numbers.collect();
        numbers[0] += first;
        with(
            run.floats(file, &[8, 2, 1], numbers),
            json!({"at": "point", "unit": "MPa"}),
        )
    };
    let gone = |file: &str, last| {
        let numbers = (0..8).map(|n| if n == 7 { last } else { 0 });
        with(
            run.whole(file, &[8], numbers),
            json!({"at": "element", "quantity": "eroded"}),
        )
    };
    let along = |file: &str, times: f32| {
        let numbers = (0..27).map(|n| times * n as f32);
        with(
            run.floats(file, &[27], numbers),
            json!({"at": "node", "unit": "mm"}),
        )
    };
    let steps = json!([
        {"step": 0, "time": 0.0, "fields": {"s": stress("s0", 1., 0.), "eroded": gone("g0", 0), "u": along("u0", 0.)}},
        {"step": 1, "time": 0.5, "fields": {"s": stress("s1", 2., 0.), "eroded": gone("g1", 0), "u": along("u1", 1.)}},
        {"step": 2, "time": 1.0, "fields": {"eroded": gone("g2", 0), "u": along("u2", 2.)}},
        {"step": 3, "time": 1.5, "fields": {"s": stress("s3", 1., f32::NAN), "eroded": gone("g3", 1), "u": along("u3", 3.)}},
    ]);
    run.index(("mesh", mesh), steps).unwrap();
    open(run)
}

#[test]
fn by_a_value_only_what_is_shown_is_chosen() {
    let run = Run::new();
    let run = uneven(&run);
    let above = |field: &str, limit, without_eroded| Rule::Value {
        step: 3,
        field: field.into(),
        reduce: Reduce::Component(0),
        over: Over::Mean,
        is_above: true,
        limit,
        without_eroded,
    };
    // The elements 6 and 7, of which the last is eroded. The node 26 belongs only to it.
    assert_eq!(counts(&run, &above("s", 55.0, false)), (12, 2));
    assert_eq!(counts(&run, &above("s", 55.0, true)), (8, 1));
    assert_eq!(counts(&run, &above("u", 76.0, false)), (1, 1));
    assert_eq!(counts(&run, &above("u", 76.0, true)), (0, 0));
}

fn are_near(found: &[Option<f64>], truth: &[Option<f64>]) {
    assert_eq!(found.len(), truth.len());
    for (found, truth) in found.iter().zip(truth) {
        match (found, truth) {
            (Some(found), Some(truth)) => assert!((found - truth).abs() < 1e-5, "{found} {truth}"),
            _ => assert_eq!(found, truth),
        }
    }
}

#[test]
fn a_curve_of_the_whole_part_weighs_with_the_volume_and_leaves_out_what_is_gone() {
    let run = Run::new();
    let run = uneven(&run);
    let mut wanted = asked("s", json!("whole"));
    wanted.limit = Some(35.0);
    let series = made(&run, &wanted).unwrap();
    // Even elements have a quarter of the edge along x: the volumes are 1/16 and 3/16.
    let mean = |values: [f64; 8], some: &[usize]| {
        let volume = |n: usize| [1., 3.][n % 2] / 16.;
        let whole: f64 = some.iter().map(|n| volume(*n)).sum();
        some.iter().map(|n| volume(*n) * values[*n]).sum::<f64>() / whole
    };
    let tens = std::array::from_fn(|n| 10. * n as f64);
    let all: Vec<usize> = (0..8).collect();
    let first = mean(tens, &all);
    assert_eq!(first, 37.5);
    let last = mean(tens, &all[1..7]);
    are_near(
        &column(&series, "mean"),
        &[Some(first), Some(2. * first), None, Some(last)],
    );
    are_near(
        &column(&series, "sum"),
        &[Some(280.), Some(560.), None, Some(210.)],
    );
    are_near(
        &column(&series, "least"),
        &[Some(0.), Some(0.), None, Some(10.)],
    );
    are_near(
        &column(&series, "element with the least"),
        &[Some(0.), Some(0.), None, Some(1.)],
    );
    are_near(
        &column(&series, "greatest"),
        &[Some(70.), Some(140.), None, Some(60.)],
    );
    are_near(
        &column(&series, "element with the greatest"),
        &[Some(7.), Some(7.), None, Some(6.)],
    );
    // Above 35: the elements 4 to 7, then 2 to 7, and at last 4 to 6 of 1 to 6 (12 sixteenths).
    are_near(
        &column(&series, "share of the volume above 35.0 MPa"),
        &[Some(50.), Some(75.), None, Some(100. * 5. / 12.)],
    );
    assert_eq!(series.status, Status::Estimate);
    assert!(has_note(&series, "1 of 4 steps do not have this field"));
    assert!(has_note(
        &series,
        "Eroded elements are left out from the step in which they go, at most 1 of 8"
    ));
    assert!(has_note(
        &series,
        "without a number are left out, at most 1 of 8"
    ));
    assert!(has_note(&series, "weighted by the volume"));
    assert!(has_note(
        &series,
        "Only the 4 saved steps are seen, 0.5 apart in time"
    ));
    assert_eq!(series.columns[0].unit.as_deref(), Some("MPa"));
    // The greatest value of all steps, and when.
    let most = series
        .columns
        .iter()
        .find(|column| column.name == "greatest")
        .unwrap();
    assert_eq!(most.ends, Some([3, 1]));
    assert_eq!(series.rows[1].time, Some(0.5));
}

#[test]
fn volumes_come_from_the_run_or_the_mean_is_plain() {
    let run = Run::new();
    let field = with(
        run.floats("v", &[8], (0..8).map(|n| n as f32)),
        json!({"at": "element"}),
    );
    let steps = json!([{"step": 0, "time": 0.0, "fields": {"v": field}}]);
    let mut mesh = block(&run, 2, 12);
    let volumes = (0..8).flat_map(|n| if n == 7 { [2., 3.] } else { [0.5, 0.5] });
    mesh["point_volumes"] = run.floats("w", &[8, 2], volumes);
    run.index(("mesh", mesh), steps).unwrap();
    let series = made(&open(&run), &asked("v", json!("whole"))).unwrap();
    are_near(&column(&series, "mean"), &[Some((21. + 5. * 7.) / 12.)]);
    assert_eq!(series.status, Status::Checked);

    // An element without a volume, of no height.
    let field = with(run.floats("v", &[2], [1., 2.]), json!({"at": "element"}));
    let steps = json!([{"step": 0, "time": 0.0, "fields": {"v": field}}]);
    let mut mesh = block(&run, 1, 13);
    let wedges = mesh.clone();
    let corner = |n: usize| [n % 2, n / 2 % 2, 0].map(|x| x as f32);
    mesh["points"] = run.floats("flat", &[8, 3], (0..8).flat_map(corner));
    run.index(("mesh", mesh), steps.clone()).unwrap();
    let mut wanted = asked("v", json!("whole"));
    wanted.limit = Some(1.5);
    let series = made(&open(&run), &wanted).unwrap();
    are_near(&column(&series, "mean"), &[Some(1.5)]);
    assert_eq!(series.status, Status::Estimate);
    assert!(has_note(&series, "plain mean of the elements"));
    assert!(has_note(&series, "no share of the volume"));
    assert_eq!(series.columns.len(), 6);

    // Two wedges of which the second is twice as high. The volume needs no order of the points.
    let place = |n: usize| {
        let [x, y, z] = [n % 2, n / 2 % 2, n / 4].map(|x| x as f32);
        [x, y, if n == 6 { 4. } else { z }]
    };
    let mut mesh = wedges;
    mesh["points"] = run.floats("high", &[8, 3], (0..8).flat_map(place));
    run.index(("mesh", mesh), steps).unwrap();
    let series = made(&open(&run), &asked("v", json!("whole"))).unwrap();
    are_near(&column(&series, "mean"), &[Some((0.5 + 2. * 1.) / 1.5)]);
}

#[test]
fn the_curve_of_a_place_has_the_numbers_of_the_probe() {
    let run = Run::new();
    let run = uneven(&run);
    let at_element = made(&run, &asked("s", json!({"place": [7]}))).unwrap();
    are_near(
        &column(&at_element, "value"),
        &[Some(70.), Some(140.), None, None],
    );
    assert!(has_note(&at_element, "eroded in 1 of the steps"));
    let mut largest = asked("s", json!({"place": [3]}));
    largest.over = Over::Largest;
    let largest = made(&run, &largest).unwrap();
    are_near(
        &column(&largest, "value"),
        &[Some(31.), Some(62.), None, Some(31.)],
    );
    assert!(largest.title.contains("largest at a point, at element 3"));
    let at_node = made(&run, &asked("u", json!({"place": [5]}))).unwrap();
    are_near(
        &column(&at_node, "value"),
        &[Some(0.), Some(5.), Some(10.), Some(15.)],
    );
    assert_eq!(at_node.status, Status::Checked);
    // The corner node belongs only to the element that is eroded.
    let corner = made(&run, &asked("u", json!({"place": [26]}))).unwrap();
    assert_eq!(column(&corner, "value")[3], None);
    assert!(made(&run, &asked("u", json!({"place": [27]}))).is_err());
    assert!(made(&run, &asked("heat", json!({"place": [0]}))).is_err());
}

#[test]
fn a_selection_must_fit_the_field_and_have_something_in_it() {
    let run = Run::new();
    let run = uneven(&run);
    let of = |kind, rule| {
        let selection = add(kind, rule);
        json!({"selection": serde_json::to_value(selection).unwrap()})
    };
    let end = Rule::End {
        axis: 0,
        is_high: true,
    };
    let series = made(&run, &asked("s", of(Kind::Elements, end.clone()))).unwrap();
    are_near(
        &column(&series, "mean"),
        &[Some(40.), Some(80.), None, Some(30.)],
    );
    assert!(series.title.contains("of 4 selected elements"));
    let series = made(&run, &asked("u", of(Kind::Nodes, end.clone()))).unwrap();
    // The nodes 2, 5, 8, ... 26, without 26 in the last step.
    are_near(
        &column(&series, "sum"),
        &[Some(0.), Some(126.), Some(252.), Some(300.)],
    );
    assert!(has_note(&series, "plain mean of the nodes"));
    let wrong = made(&run, &asked("s", of(Kind::Nodes, end))).unwrap_err();
    assert!(wrong.contains("Select elements"));
    let none = made(
        &run,
        &asked("s", of(Kind::Elements, Rule::Elements(vec![]))),
    )
    .unwrap_err();
    assert!(none.contains("Nothing is selected"));
}

#[test]
fn a_few_places_have_the_same_numbers_as_all_together() {
    let run = Run::new();
    let some = |results: &Results, step, name: &str, over, count: usize| {
        let how = (Reduce::Component(0), over);
        let numbers: Vec<usize> = (0..count).step_by(3).collect();
        let marks = (0..count).map(|n| n % 3 == 0).collect();
        [Which::Few(numbers), Which::Marked(marks)].map(|which| {
            let mut found = Vec::new();
            for_each_value(results, step, name, how, &which, |n, x| found.push((n, x))).unwrap();
            found
        })
    };
    let opened = grid(&run);
    let [few, marked] = some(&opened.results, 0, "v", Over::Mean, 24);
    assert_eq!(few, marked);
    assert_eq!(few[7], (21, 21.0));
    let run = Run::new();
    let opened = uneven(&run);
    for over in [Over::Mean, Over::Largest, Over::Smallest] {
        let [few, marked] = some(&opened.results, 1, "s", over, 8);
        assert_eq!(few, marked);
        assert_eq!(few.len(), 3);
    }
}

#[test]
fn a_grid_has_equal_volumes_and_a_number_that_jumps_has_no_mean() {
    let run = Run::new();
    let opened = grid(&run);
    let selection = json!({"selection": add(Kind::Elements, value_above(20.0))});
    let mut wanted = asked("v", selection);
    wanted.limit = Some(21.5);
    let series = made(&opened, &wanted).unwrap();
    are_near(&column(&series, "mean"), &[Some(22.)]);
    are_near(
        &column(&series, "share of the volume above 21.5"),
        &[Some(200. / 3.)],
    );
    let place = made(&opened, &asked("v", json!({"place": [1, 0, 2]}))).unwrap();
    are_near(&column(&place, "value"), &[Some(14.)]);
    assert!(place.title.contains("at cell 1, 0, 2"));

    let names = ["xx", "yy", "zz", "xy", "xz", "yz"];
    let field = with(
        run.floats("t", &[8, 1, 6], (0..48).map(|n| n as f32)),
        json!({"at": "point", "components": names, "quantity": "stress"}),
    );
    let steps = json!([{"step": 0, "fields": {"t": field}}]);
    run.index(("mesh", block(&run, 2, 12)), steps).unwrap();
    let mut wanted = asked("t", json!("whole"));
    wanted.reduce = serde_json::from_value(json!({"invariant": "signed_mises"})).unwrap();
    let series = made(&open(&run), &wanted).unwrap();
    assert!(series
        .columns
        .iter()
        .all(|column| column.name != "mean" && column.name != "sum"));
    assert!(has_note(&series, "jumps"));
    wanted.recovered = true;
    assert!(made(&open(&run), &wanted).unwrap_err().contains("jumps"));
}

#[test]
fn the_recovered_curve_of_a_node_has_a_column_for_each_region() {
    let run = Run::new();
    let mut mesh = block(&run, 2, 12);
    mesh["element_region"] = run.whole("r", &[8], (0..8).map(|n| 1 + n / 4));
    let field = |file: &str, times: f32| {
        let numbers = (0..8).map(|n| times * if n < 4 { 10. } else { 50. });
        with(
            run.floats(file, &[8, 1, 1], numbers),
            json!({"at": "point"}),
        )
    };
    let steps = json!([
        {"step": 0, "fields": {"s": field("a", 1.)}},
        {"step": 1, "fields": {"s": field("b", 3.)}},
    ]);
    run.index(("mesh", mesh), steps).unwrap();
    let mut wanted = asked("s", json!({"place": [13]}));
    wanted.recovered = true;
    let opened = open(&run);
    let series = made(&opened, &wanted).unwrap();
    are_near(
        &column(&series, "value in region 1"),
        &[Some(10.), Some(30.)],
    );
    are_near(
        &column(&series, "value in region 2"),
        &[Some(50.), Some(150.)],
    );
    assert_eq!(series.status, Status::Estimate);
    wanted = asked("s", json!("whole"));
    wanted.recovered = true;
    assert!(made(&opened, &wanted).unwrap_err().contains("raw values"));
}

#[test]
fn a_stop_keeps_the_steps_that_are_done_and_a_damaged_step_is_named() {
    let run = Run::new();
    let opened = uneven(&run);
    let table = || Series::new("t", vec![Column::new("n", None)]);
    let heard = std::cell::RefCell::new(Vec::new());
    let is_stopped = || heard.borrow().len() > 2;
    let tell = |news| heard.borrow_mut().push(news);
    let series = over_steps(&opened.results, table(), is_stopped, tell, |step| {
        Ok(Some(vec![step.step as f64]))
    });
    let series = series.unwrap();
    assert_eq!(series.rows.len(), 2);
    assert!(has_note(&series, "Stopped after 2 of 4 steps"));
    assert_eq!(series.status, Status::Estimate);
    assert!(matches!(
        heard.borrow()[0],
        Progress::Start { steps: 4, .. }
    ));
    let at_once = over_steps(&opened.results, table(), || true, |_| (), |_| Ok(None));
    assert_eq!(at_once.unwrap_err(), "Stopped.");

    std::fs::write(run.path().join("s1"), b"cut off").unwrap();
    let series = made(&opened, &asked("s", json!("whole"))).unwrap();
    assert_eq!(column(&series, "sum")[1], None);
    assert!(has_note(
        &series,
        "1 of 4 steps could not be read and are left out. Step 1: The file s1"
    ));
    for file in ["s0", "s3"] {
        std::fs::remove_file(run.path().join(file)).unwrap();
    }
    let nothing = made(&opened, &asked("s", json!("whole"))).unwrap_err();
    assert!(nothing.contains("No step could be read"));
}

#[tokio::test]
async fn a_new_work_ends_the_one_before() {
    let jobs = Arc::new(Jobs::default());
    let first = {
        let jobs = jobs.clone();
        let turn = Arc::new(tokio::sync::Notify::new());
        let has_turn = turn.clone();
        let work = tokio::spawn(async move {
            let turn = jobs.begin().await;
            has_turn.notify_one();
            while !jobs.is_stopped(turn.number) {
                tokio::task::yield_now().await;
            }
        });
        turn.notified().await;
        work
    };
    let turn = jobs.begin().await;
    assert!(first.is_finished() || first.await.is_ok());
    assert!(!jobs.is_stopped(turn.number));
    // A stop also ends the work that waits, but none that comes later.
    let no_time = std::time::Duration::ZERO;
    let mut waiting = std::pin::pin!(jobs.begin());
    assert!(tokio::time::timeout(no_time, waiting.as_mut())
        .await
        .is_err());
    let mut stop = std::pin::pin!(jobs.stop());
    assert!(tokio::time::timeout(no_time, stop.as_mut()).await.is_err());
    drop(turn);
    let turn = waiting.await;
    assert!(jobs.is_stopped(turn.number));
    drop(turn);
    stop.await;
    assert!(!jobs.is_stopped(jobs.begin().await.number));
}

#[test]
fn the_size_is_that_of_what_will_be_read() {
    let run = Run::new();
    let opened = uneven(&run);
    // Eight elements with eight nodes, and 27 points.
    let (elements, points) = (8 * 8 * 4, 27 * 3 * 4);
    // Eight elements with two numbers of four bytes and a mark, in three steps.
    assert_eq!(
        size(&opened, &asked("s", json!("whole"))).unwrap(),
        elements + points + 3 * (64 + 32)
    );
    // Nodes that go with their elements.
    assert_eq!(
        size(&opened, &asked("u", json!("whole"))).unwrap(),
        elements + 4 * (27 * 4 + 32 + elements)
    );
    let mut recovered = asked("s", json!({"place": [1]}));
    recovered.recovered = true;
    assert_eq!(
        size(&opened, &recovered).unwrap(),
        3 * (8 + 32 + elements + points)
    );
    assert_eq!(
        size(&opened, &asked("s", json!({"place": [1]}))).unwrap(),
        3 * 8
    );
    assert_eq!(
        size(&opened, &asked("u", json!({"place": [1]}))).unwrap(),
        elements + 4 * 4
    );
}

fn table(name: &str, unit: &str, numbers: &[(u64, Option<f64>)]) -> Series {
    let mut series = Series::new(name, vec![Column::new("value", Some(unit.into()))]);
    for (step, x) in numbers {
        let row = series.row(*step, Some(*step as f64 / 10.), &[x.unwrap_or(f64::NAN)]);
        series.rows.push(row);
    }
    series.finish()
}

#[test]
fn the_area_below_force_against_displacement_is_the_work() {
    // The force of a spring of 4 N/mm, over steps that are not even. Its work is 2 u².
    let ways = [0., 0.5, 2., 3.];
    let of = |factor: f64| -> Vec<_> {
        ways.iter()
            .enumerate()
            .map(|(n, u)| (n as u64, Some(factor * u)))
            .collect()
    };
    let (way, force) = (table("way", "mm", &of(1.)), table("force", "N", &of(4.)));
    let both = Series::against(&force, 0, &way, 0).unwrap();
    let work: Vec<_> = both.rows.iter().map(|row| row.values[2].unwrap()).collect();
    assert_eq!(work, [0., 0.5, 8., 18.]);
    assert_eq!(both.columns[2].unit.as_deref(), Some("N·mm"));
    assert_eq!((both.across, both.status), (Some(0), Status::Checked));

    let part = table(
        "way",
        "mm",
        &[(1, Some(0.5)), (2, None), (3, Some(3.)), (9, Some(4.))],
    );
    let both = Series::against(&force, 0, &part, 0).unwrap();
    assert_eq!(both.rows.len(), 2);
    assert_eq!(both.rows[1].values, [Some(3.), Some(12.), Some(2.5 * 7.)]);
    assert!(both.status == Status::Estimate && has_note(&both, "2 of 4 steps"));
    let other = table("way", "mm", &[(8, Some(1.))]);
    assert!(Series::against(&force, 0, &other, 0).is_err());
}

#[test]
fn a_table_has_its_notes_and_can_be_read_again() {
    let mut series = table(
        "force, at the top",
        "N",
        &[(0, Some(0.1)), (4, None), (5, Some(-2e-12))],
    );
    series.columns[0].name = "force, \"up\"".into();
    series.doubt("Two\nlines.");
    let text = series.csv();
    assert_eq!(
        text,
        "# force, at the top\n# status: estimate\n# Two lines.\n\
         # least of force, \"up\" (N): -2e-12, step 5, time 0.5\n\
         # greatest of force, \"up\" (N): 0.1, step 0, time 0.0\n\
         step,time,\"force, \"\"up\"\" (N)\"\n0,0.0,0.1\n4,0.4,\n5,0.5,-2e-12\n"
    );
    let again = Series::from_csv("a.csv", &text).unwrap();
    assert_eq!(again.columns[0].name, "force, \"up\"");
    assert_eq!(again.columns[0].unit.as_deref(), Some("N"));
    assert_eq!(again.status, Status::Estimate);
    assert_eq!(again.title, "force, at the top (a.csv)");
    assert!(again.notes[0] == "Two lines." && !has_note(&again, "least of"));
    let numbers: Vec<_> = again
        .rows
        .iter()
        .map(|row| (row.time, row.values[0]))
        .collect();
    assert_eq!(
        numbers,
        [
            (Some(0.), Some(0.1)),
            (Some(0.4), None),
            (Some(0.5), Some(-2e-12))
        ]
    );
    assert_eq!(again.across, None);
}

#[test]
fn measured_curves_are_read_as_other_programs_write_them() {
    let german = "\u{feff}Zeit;Kraft [kN]\r\n0,0;1,5\r\n0,1;2,5\r\n";
    let series = Series::from_csv("m.csv", german).unwrap();
    // The first column is what the others are drawn against.
    assert_eq!(series.across, Some(0));
    let force = &series.columns[1];
    assert_eq!(
        (force.name.as_str(), force.unit.as_deref()),
        ("Kraft", Some("kN"))
    );
    assert_eq!(series.status, Status::FromFile);
    assert!(has_note(&series, "a comma as decimal sign"));
    assert_eq!(series.rows[1].values, [Some(0.1), Some(2.5)]);
    let plain = Series::from_csv("m.txt", "0\t1\n1\t4e3\n").unwrap();
    assert_eq!(
        (plain.columns[1].name.as_str(), plain.rows.len()),
        ("column 2", 2)
    );
    let timed = Series::from_csv("m.csv", "Force,Time (s)\n3,0.5\n").unwrap();
    assert_eq!((timed.columns.len(), timed.rows[0].time), (1, Some(0.5)));
    assert_eq!(timed.time_name, "time (s)");
    assert!(has_note(&timed, "\"time (s)\""));
    for bad in ["", "only text", "a,b\nc,d\n", "1\n2\n"] {
        assert!(Series::from_csv("m.csv", bad).is_err(), "{bad:?}");
    }
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("curve.csv");
    std::fs::write(&file, "time,F\n0,1\n").unwrap();
    assert_eq!(read_table(&file).unwrap().title, "curve.csv");
}

#[test]
fn a_comma_in_a_number_has_one_meaning_in_a_file() {
    let read = |text: &str| Series::from_csv("m.txt", text);
    let values = |text: &str| -> Vec<_> {
        let rows = read(text).unwrap().rows.into_iter();
        rows.map(|row| row.values).collect()
    };
    let both = |a, b| vec![Some(a), Some(b)];
    // 1234 or 1.234: nobody can say.
    assert!(read("x\tF\n1,234\t2\n999\t3\n")
        .unwrap_err()
        .contains("between thousands"));
    assert_eq!(values("1,234\t2.5\n999\t3\n")[0], both(1234., 2.5));
    assert_eq!(values("1,234;0,125\n")[0], both(1.234, 0.125));
    assert_eq!(values("\"1,234.5\",2\n")[0], both(1234.5, 2.));
    assert_eq!(values("1.2.2026;1,5;2\n")[0][1], Some(1.5));
    assert!(read("1.234,5;2\n").unwrap_err().contains("both points"));
    // Spaces between the columns.
    assert_eq!(
        values("0,5 1,2\n1,5   2,4\n"),
        [both(0.5, 1.2), both(1.5, 2.4)]
    );
    assert_eq!(values("x F\n 1 2\n"), [both(1., 2.)]);
    // Decimal commas between commas, and a name with a space.
    assert!(read("time,force\n0,5,1,2\n")
        .unwrap_err()
        .contains("4 columns"));
    assert!(read("time (s) force\n0 1 2 3\n").is_err());
    assert!(has_note(&read("1,5\n2,5\n").unwrap(), "commas between"));
}

#[test]
fn a_file_keeps_its_units_and_names_what_is_left_out() {
    let text = "time,force,note\ns,kN,\n0,1,ok\n,,\nx,2,\n0.2,3,\n";
    let series = Series::from_csv("m.csv", text).unwrap();
    assert_eq!(series.time_name, "time (s)");
    assert_eq!(series.columns[0].unit.as_deref(), Some("kN"));
    let times: Vec<_> = series.rows.iter().map(|row| row.time).collect();
    assert_eq!(times, [Some(0.), None, Some(0.2)]);
    assert!(has_note(&series, "Lines without a number are left out: 1"));
    assert!(has_note(&series, "not a number are left empty: 2."));

    // A run without times goes along its steps, also when its table is read again.
    let columns = vec![
        Column::new("least", Some("MPa".into())),
        Column::place("element with the least"),
    ];
    let mut saved = Series::new("s", columns);
    for step in [0, 5] {
        saved.rows.push(saved.row(step, None, &[step as f64, 3.]));
    }
    let again = Series::from_csv("s.csv", &saved.finish().csv()).unwrap();
    assert_eq!((again.across, again.status), (Some(0), Status::FromFile));
    assert_eq!(again.columns[0].name, "step");
    assert_eq!(again.rows[1].values, [Some(5.), Some(5.), Some(3.)]);
    assert!(again.columns[2].is_place);
}

/// The mean of the whole part of a field with one step.
fn mean_of_whole(run: &Run, mesh: Value, field: Value) -> Series {
    let steps = json!([{"step": 0, "time": 0.0, "fields": {"s": field}}]);
    run.index(("mesh", mesh), steps).unwrap();
    made(&open(run), &asked("s", json!("whole"))).unwrap()
}

#[test]
fn integration_points_count_with_their_volume() {
    // One cube with the edge 2 and 27 points, and x² at each.
    let run = Run::new();
    let cube = Element::of(25).unwrap();
    let places = cube.nodes.iter().flatten().map(|x| *x as f32);
    let cells = with(run.whole("c", &[1, 20], 0..20), json!({"vtk_type": 25}));
    let mesh = json!({"points": run.floats("p", &[20, 3], places), "cells": [cells]});
    let points = &crate::elements::Rule::of(25, 27, None).unwrap().points;
    let squares = points.iter().map(|point| point.at[0].powi(2) as f32);
    let field = with(
        run.floats("s", &[1, 27, 1], squares),
        json!({"at": "point"}),
    );
    let series = mean_of_whole(&run, mesh, field);
    are_near(&column(&series, "mean"), &[Some(1. / 3.)]);
    assert_eq!(series.status, Status::Checked);
    assert!(has_note(
        &series,
        "weighted by their volumes, as in the picture"
    ));

    // A block that is 1 wide at x = -1 and 0.2 at x = 1. The width is 0.6 - 0.4 x, so the mean of x
    // is -0.4 / 3 / 0.6.
    let brick = Element::of(12).unwrap();
    let places = brick.nodes.iter().flat_map(|[x, y, z]| {
        let width = 0.6 - 0.4 * x;
        [*x as f32, (width * y) as f32, *z as f32]
    });
    let cells = with(run.whole("c", &[1, 8], 0..8), json!({"vtk_type": 12}));
    let mesh = json!({"points": run.floats("p", &[8, 3], places), "cells": [cells]});
    let points = &crate::elements::Rule::of(12, 8, None).unwrap().points;
    let field = with(
        run.floats("s", &[1, 8, 1], points.iter().map(|p| p.at[0] as f32)),
        json!({"at": "point"}),
    );
    let series = mean_of_whole(&run, mesh.clone(), field);
    are_near(&column(&series, "mean"), &[Some(-0.4 / 3. / 0.6)]);

    // Studio does not know where three points are.
    let field = with(run.floats("s", &[1, 3, 1], [1.; 3]), json!({"at": "point"}));
    let series = mean_of_whole(&run, mesh, field);
    assert_eq!(series.status, Status::Estimate);
    assert!(has_note(&series, "count the same"));
}

#[test]
fn a_value_that_equals_the_limit_is_not_above_it() {
    let run = Run::new();
    let wide = |name: &str, x: f64| {
        let bytes: Vec<u8> = (0..8).flat_map(|_| x.to_le_bytes()).collect();
        std::fs::write(run.path().join(name), bytes).unwrap();
        json!({"file": name, "dtype": "float64", "shape": [8], "at": "element"})
    };
    let at_element = json!({"at": "element"});
    let whole = (0..8).map(|n| 16_777_216 + n);
    let fields = json!({
        "wide": wide("w", 20.1),
        "narrow": with(run.floats("n", &[8], [20.1; 8]), at_element.clone()),
        "count": with(run.whole("k", &[8], whole), at_element),
    });
    let steps = json!([{"step": 0, "fields": fields}]);
    run.index(("mesh", block(&run, 2, 12)), steps).unwrap();
    let opened = open(&run);
    let share = |field: &str, limit: f64, of: Value| {
        let mut wanted = asked(field, of);
        wanted.limit = Some(limit);
        let series = made(&opened, &wanted).unwrap();
        let place = series.columns.len() - 1;
        series.rows[0].values[place].unwrap()
    };
    let all = json!({"selection": add(Kind::Elements, Rule::Elements((0..8).collect()))});
    for field in ["wide", "narrow"] {
        for of in [json!("whole"), all.clone()] {
            assert_eq!(share(field, 20.1, of.clone()), 0.);
            assert_eq!(share(field, 20.0999, of), 100.);
        }
        for (is_above, limit, count) in [
            (true, 20.1, 0),
            (false, 20.1, 0),
            (true, 20.0999, 8),
            (false, 20.1001, 8),
        ] {
            let rule = Rule::Value {
                step: 0,
                field: field.into(),
                reduce: Reduce::Component(0),
                over: Over::Mean,
                is_above,
                limit,
                without_eroded: false,
            };
            assert_eq!(
                counts(&opened, &rule).1,
                count,
                "{field} {is_above} {limit}"
            );
        }
    }
    // Whole numbers keep all their digits.
    assert_eq!(share("count", 16_777_216., json!("whole")), 87.5);
    let series = made(&opened, &asked("count", json!("whole"))).unwrap();
    assert_eq!(column(&series, "greatest"), [Some(16_777_223.)]);
    let series = made(&opened, &asked("wide", json!("whole"))).unwrap();
    assert_eq!(column(&series, "greatest"), [Some(20.1)]);
}

#[test]
fn a_node_without_an_element_does_not_go_with_the_first_eroded_one() {
    let run = Run::new();
    // Two cubes apart from each other, and the node 16 for itself.
    let cube = Element::of(12).unwrap().nodes;
    let second = cube.iter().map(|[x, y, z]| [x + 5., *y, *z]);
    let places = cube.iter().copied().chain(second).chain([[9.; 3]]);
    let points = run.floats("p", &[17, 3], places.flatten().map(|x| x as f32));
    let cells = with(run.whole("c", &[2, 8], 0..16), json!({"vtk_type": 12}));
    let step = |n: i32| {
        let u = (0..17).map(|node| if node == 16 { 1000. } else { 1. });
        let gone = run.whole(&format!("g{n}"), &[2], [0, n]);
        json!({"step": n, "fields": {
            "u": with(run.floats("u", &[17], u), json!({"at": "node"})),
            "eroded": with(gone, json!({"at": "element", "quantity": "eroded"})),
        }})
    };
    let mesh = json!({"points": points, "cells": [cells]});
    run.index(("mesh", mesh), json!([step(0), step(1)]))
        .unwrap();
    let opened = open(&run);
    let series = made(&opened, &asked("u", json!("whole"))).unwrap();
    assert_eq!(column(&series, "sum"), [Some(16.), Some(8.)]);
    assert_eq!(column(&series, "greatest"), [Some(1.), Some(1.)]);
    assert!(has_note(&series, "to no element are left out: 1."));
    assert!(has_note(&series, "at most 8 of 17"));
    // Chosen by the user it counts, in all steps.
    let some = json!({"selection": add(Kind::Nodes, Rule::Nodes(vec![15, 16]))});
    let series = made(&opened, &asked("u", some)).unwrap();
    assert_eq!(column(&series, "sum"), [Some(1001.), Some(1000.)]);
    let series = made(&opened, &asked("u", json!({"place": [16]}))).unwrap();
    assert_eq!(column(&series, "value"), [Some(1000.), Some(1000.)]);
}

#[test]
fn a_selection_is_looked_up_once() {
    let run = Run::new();
    let opened = cubes(&run);
    let selection = add(Kind::Elements, Rule::Region(7));
    let first = opened.selected(&selection).unwrap();
    assert!(Arc::ptr_eq(&first, &opened.selected(&selection).unwrap()));
    let other = opened.selected(&add(Kind::Nodes, Rule::Region(7))).unwrap();
    assert_eq!((first.count(), other.count()), (32, 75));
}

/// `NW_VIEW_RUN=<folder> cargo test --lib curves_of_a_real_run -- --ignored --nocapture` prints the
/// curves of all fields of a run of your own as tables, to be compared with another program.
#[test]
#[ignore = "needs the folder of a run"]
fn curves_of_a_real_run() {
    let folder = std::env::var("NW_VIEW_RUN").unwrap();
    let folder = std::path::Path::new(&folder);
    assert!(folder.join(INDEX).is_file());
    let opened = Views::default().open(folder).unwrap();
    for (name, field) in &opened.overview().fields {
        for choice in &field.choices {
            let mut wanted = asked(name, json!("whole"));
            wanted.reduce = choice.reduce;
            match made(&opened, &wanted) {
                Ok(series) => println!("{}", series.csv()),
                Err(problem) => println!("# {name}: {problem}\n"),
            }
        }
    }
}
