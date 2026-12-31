use serde_json::{json, Value};
use std::f64::consts::PI;
use std::sync::Arc;

use super::super::body::{dot, Vector};
use super::super::body::{length, minus};
use super::super::commands::{crack_faces, cracks_of};
use super::super::crack_tables::{in_step, Totals};
use super::super::cracks::{find, separating, Asked, Crack, Cracks};
use super::super::follow::{follow, Along, Followed, Following};
use super::super::solid::{By, Solid};
use super::{are_near, column, has_note, open};
use crate::view::open::Opened;
use crate::view::tests::{with, Run};

/// Elements between planes across x, y and z: cubes of hexahedra, or each of them as six tetrahedra.
#[derive(Clone)]
struct Mesh {
    planes: [Vec<f64>; 3],
    is_cut: bool,
    /// Cubes with their middle here are not there.
    is_out: fn(Vector) -> bool,
}

/// `n` elements of the size `h` along each axis.
fn even(n: [usize; 3], h: f64) -> Mesh {
    Mesh {
        planes: n.map(|n| (0..=n).map(|x| x as f64 * h).collect()),
        is_cut: false,
        is_out: |_| false,
    }
}

const SIX: [[usize; 4]; 6] = [
    [0, 1, 2, 6],
    [0, 2, 3, 6],
    [0, 3, 7, 6],
    [0, 7, 4, 6],
    [0, 4, 5, 6],
    [0, 5, 1, 6],
];

impl Mesh {
    fn tetrahedra(mut self) -> Self {
        self.is_cut = true;
        self
    }

    fn sizes(&self) -> [usize; 3] {
        [0, 1, 2].map(|i| self.planes[i].len() - 1)
    }

    /// The nodes of all elements. x changes fastest, then y.
    fn elements(&self) -> Vec<Vec<usize>> {
        let [nx, ny, nz] = self.sizes();
        let id = |x, y, z| x + (nx + 1) * (y + (ny + 1) * z);
        let mut all = Vec::new();
        for (z, y, x) in
            (0..nz).flat_map(|z| (0..ny).flat_map(move |y| (0..nx).map(move |x| (z, y, x))))
        {
            let lower = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
            let middle = [(0, x), (1, y), (2, z)]
                .map(|(i, n)| (self.planes[i][n] + self.planes[i][n + 1]) / 2.0);
            if (self.is_out)(middle) {
                continue;
            }
            let corners: Vec<usize> = [z, z + 1]
                .into_iter()
                .flat_map(|z| lower.map(|(x, y)| id(x, y, z)))
                .collect();
            match self.is_cut {
                false => all.push(corners),
                true => all.extend(SIX.map(|own| own.iter().map(|n| corners[*n]).collect())),
            }
        }
        all
    }

    fn places(&self) -> Vec<Vector> {
        let [px, py, pz] = &self.planes;
        let line = |z: f64| {
            py.iter()
                .flat_map(move |y| px.iter().map(move |x| [*x, *y, z]))
        };
        pz.iter().flat_map(|z| line(*z)).collect()
    }

    fn index(&self, run: &Run) -> Value {
        let (places, elements) = (self.places(), self.elements());
        let points = places.iter().flatten().map(|x| *x as f32);
        let points = run.floats("points", &[places.len(), 3], points);
        let shape = [elements.len(), elements[0].len()];
        let kind = if self.is_cut { 10 } else { 12 };
        let nodes = elements.iter().flatten().map(|node| *node as i32);
        let cells = with(run.whole("cells", &shape, nodes), json!({"vtk_type": kind}));
        json!({"points": points, "cells": [cells], "length_unit": "mm"})
    }

    fn middles(&self) -> Vec<Vector> {
        let places = self.places();
        let middle = |own: &Vec<usize>| {
            [0, 1, 2].map(|i| own.iter().map(|n| places[*n][i]).sum::<f64>() / own.len() as f64)
        };
        self.elements().iter().map(middle).collect()
    }

    fn solid(&self) -> Solid {
        let run = Run::new();
        run.index(("mesh", self.index(&run)), json!([])).unwrap();
        Solid::read(&open(&run).results).unwrap()
    }
}

fn asked(more: Value) -> Asked {
    let mut asked = json!({"damage": "eroded", "least": 5});
    asked
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    serde_json::from_value(asked).unwrap()
}

/// Nobody stops the work.
fn on() -> Result<(), String> {
    Ok(())
}

fn cracks(solid: &Solid, middles: &[Vector], is_in: impl Fn(Vector) -> bool) -> Cracks {
    let marks: Vec<bool> = middles.iter().map(|x| is_in(*x)).collect();
    find(
        solid,
        &asked(json!({})),
        &marks,
        &vec![false; marks.len()],
        &on,
    )
    .unwrap()
}

fn only(found: Cracks) -> Crack {
    assert_eq!(found.cracks.len(), 1);
    found.cracks.into_iter().next().unwrap()
}

/// A flat rectangle as thick as `t`: its middle, two directions with half extents, and its normal.
fn plate(
    middle: Vector,
    u: (Vector, f64),
    v: (Vector, f64),
    n: Vector,
    t: f64,
) -> impl Fn(Vector) -> bool {
    move |x| {
        let way = minus(x, middle);
        dot(way, u.0).abs() < u.1 && dot(way, v.0).abs() < v.1 && dot(way, n).abs() < t / 2.0
    }
}

fn degrees(angle: f64) -> (f64, f64) {
    angle.to_radians().sin_cos()
}

struct Truth {
    name: String,
    length: f64,
    area: f64,
}

/// Prints one line of a table, and checks the errors: of the length in elements, of the area as a
/// share.
fn compare(truth: Truth, h: f64, crack: &Crack, most: (f64, f64)) {
    let length = crack.length.unwrap();
    let long = (length - truth.length) / h;
    let wide = crack.area / truth.area - 1.0;
    println!(
        "{:44} length {:8.3} of {:8.3} ({long:+.2} h, {:+.1} %)  area {:9.3} of {:9.3} ({:+.1} %)  length/thickness {:.1}",
        truth.name,
        length,
        truth.length,
        100.0 * (length / truth.length - 1.0),
        crack.area,
        truth.area,
        100.0 * wide,
        crack.slenderness().unwrap(),
    );
    assert!(
        long.abs() <= most.0,
        "{}: length off by {long} elements",
        truth.name
    );
    assert!(wide.abs() <= most.1, "{}: area off by {wide}", truth.name);
}

#[test]
fn a_straight_crack_has_its_length_and_area() {
    // One element thick, through the thickness of 4, from the edge.
    let mesh = even([60, 21, 4], 1.0);
    let (solid, middles) = (mesh.solid(), mesh.middles());
    let crack = only(cracks(&solid, &middles, |[x, y, _]| {
        x < 40.0 && (y - 10.5).abs() < 0.5
    }));
    assert_eq!((crack.elements, crack.along), (160, 40));
    // From corner to corner of the middles, and half an element along the way at each end.
    let across = (39.0_f64.powi(2) + 9.0).sqrt();
    let end = (0.5 * 39.0 + 0.5 * 3.0) / across;
    assert!(
        (crack.length.unwrap() - (across + 2.0 * end)).abs() < 1e-3,
        "{:?}",
        crack.length
    );
    assert!((crack.area - 160.0).abs() < 1.5, "{}", crack.area);
    assert_eq!(crack.volume, Some(160.0));
    assert_eq!(crack.normal.map(|n| n.map(f64::round)), Some([0., 1., 0.]));
    assert_eq!(
        crack.direction.map(|n| n.map(f64::round)),
        Some([1., 0., 0.])
    );
    assert!(crack.off_plane.unwrap() < 1e-6);
    assert_eq!(crack.ends, [[0., 10., 0.], [40., 11., 4.]]);
    assert_eq!(crack.touches, ["lowest x", "lowest z", "highest z"]);
    assert!(!crack.cuts);
}

#[test]
fn inclined_curved_and_thick_cracks_on_all_kinds_of_elements() {
    for (kind, h) in [("hexahedra", 1.0), ("hexahedra", 0.5), ("tetrahedra", 1.0)] {
        let n = |x: f64| (x / h) as usize;
        // One element thick in z, so that the length is that of the line.
        let mut mesh = even([n(60.0), n(60.0), 1], h);
        if kind == "tetrahedra" {
            mesh = mesh.tetrahedra();
        }
        let (solid, middles) = (mesh.solid(), mesh.middles());
        for angle in [0.0, 10.0, 22.5, 30.0, 45.0, 70.0] {
            for thick in [1.0, 3.0] {
                let (s, c) = degrees(angle);
                // Enough that the elements are connected over faces.
                let t = h * (s + c) * 1.01 * thick;
                let is_in = plate(
                    [30.0, 30.0, 0.5 * h],
                    ([c, s, 0.], 20.0),
                    ([0., 0., 1.], h),
                    [-s, c, 0.],
                    t,
                );
                let name = format!("{kind} {h}, {angle} degrees, {thick} thick");
                let truth = Truth {
                    name,
                    length: 40.0,
                    area: 40.0 * h,
                };
                compare(
                    truth,
                    h,
                    &only(cracks(&solid, &middles, is_in)),
                    (1.8, 0.15),
                );
            }
        }
        for (radius, turn) in [(10.0, 180.0), (20.0, 180.0), (25.0, 270.0)] {
            let is_in = |[x, y, _]: Vector| {
                let (x, y) = (x - 30.0, y - 30.0);
                let angle = y.atan2(x).to_degrees().rem_euclid(360.0);
                (x.hypot(y) - radius).abs() < 0.72 * h && angle < turn
            };
            let long = radius * f64::to_radians(turn);
            let name = format!("{kind} {h}, {turn} degrees of a circle of {radius}");
            let truth = Truth {
                name,
                length: long,
                area: long * h,
            };
            compare(
                truth,
                h,
                &only(cracks(&solid, &middles, is_in)),
                (2.5, 0.08),
            );
        }
    }
}

/// A grid of voxels of the size `h`, with a number for each cell.
fn voxels(run: &Run, n: [usize; 3], h: f64, value: impl Fn(Vector) -> f32) -> Arc<Opened> {
    let cells =
        (0..n[0]).flat_map(|x| (0..n[1]).flat_map(move |y| (0..n[2]).map(move |z| [x, y, z])));
    let values = cells.map(|cell| value(cell.map(|x| (x as f64 + 0.5) * h)));
    let field = with(run.floats("d", &n, values), json!({"at": "cell"}));
    let grid = json!({"shape": n, "spacing": [h, h, h], "origin": [0, 0, 0], "length_unit": "mm"});
    run.index(("grid", grid), json!([{"step": 0, "fields": {"d": field}}]))
        .unwrap();
    open(run)
}

fn damage(field: &str, limit: f64, points: &str) -> Value {
    let value = json!({
        "field": field, "reduce": {"component": 0}, "is_above": true, "limit": limit, "points": points
    });
    json!({"damage": {"value": value}})
}

#[test]
fn a_penny_inside_the_part_has_the_diameter_and_the_area_of_the_circle() {
    for angle in [0.0, 30.0] {
        let (s, c) = degrees(angle);
        let normal = [-s, 0.0, c];
        let t = |h: f64| h * (s + c) * 1.01;
        let penny = |h: f64| {
            move |x: Vector| {
                let way = minus(x, [15.0; 3]);
                let up = dot(way, normal);
                up.abs() < t(h) / 2.0 && (dot(way, way) - up * up).sqrt() < 10.0
            }
        };
        let truth = |name: &str| Truth {
            name: format!("penny of radius 10, {angle} degrees, {name}"),
            length: 20.0,
            area: 100.0 * PI,
        };
        let mesh = even([30; 3], 1.0);
        let crack = only(cracks(&mesh.solid(), &mesh.middles(), penny(1.0)));
        compare(truth("hexahedra"), 1.0, &crack, (2.0, 0.08));
        assert!(crack.touches.is_empty() && !crack.cuts);
        assert!(crack.direction.is_none());
        assert!(dot(crack.normal.unwrap(), normal).abs() > 0.999);
        let mesh = mesh.tetrahedra();
        let crack = only(cracks(&mesh.solid(), &mesh.middles(), penny(1.0)));
        compare(truth("tetrahedra"), 1.0, &crack, (2.0, 0.15));

        let run = Run::new();
        let opened = voxels(&run, [60; 3], 0.5, |x| f32::from(u8::from(penny(0.5)(x))));
        let solid = opened.solid().unwrap();
        let found = in_step(
            &opened.results,
            &solid,
            &asked(damage("d", 0.5, "mean")),
            0,
            &on,
        )
        .unwrap();
        assert_eq!(found.cracks.len(), 1);
        compare(truth("voxels of 0.5"), 0.5, &found.cracks[0], (2.0, 0.05));
        assert!(has_note(&found.list, "ends at its borders"));
    }
}

#[test]
fn a_graded_mesh_gives_the_same_crack() {
    // From elements of 0.25 to such of 2 along x, and from 0.5 to 1.5 along y.
    let planes = |steps: Vec<f64>| {
        let mut at = 0.0;
        let next = |step: f64| {
            at += step;
            at
        };
        std::iter::once(0.0)
            .chain(steps.into_iter().map(next))
            .collect::<Vec<f64>>()
    };
    let x = planes((0..40).map(|n| 0.25 + 1.75 * n as f64 / 39.0).collect());
    let y = planes(
        (0..40)
            .map(|n| 0.5 + (n as f64 - 19.5).abs() / 19.5)
            .collect(),
    );
    let (long, high) = (x[40], y[40]);
    let mesh = Mesh {
        planes: [x, y, vec![0.0, 1.0]],
        is_cut: false,
        is_out: |_| false,
    };
    let (solid, middles) = (mesh.solid(), mesh.middles());
    for (angle, t) in [(0.0, 0.7), (15.0, 1.6)] {
        let (s, c) = degrees(angle);
        let middle = [long / 2.0, high / 2.0, 0.5];
        let is_in = plate(
            middle,
            ([c, s, 0.], 15.0),
            ([0., 0., 1.], 1.0),
            [-s, c, 0.],
            t,
        );
        let truth = Truth {
            name: format!("graded, {angle} degrees"),
            length: 30.0,
            area: 30.0,
        };
        compare(
            truth,
            1.0,
            &only(cracks(&solid, &middles, is_in)),
            (2.0, 0.08),
        );
    }
}

#[test]
fn a_branched_crack_has_its_branches_and_three_tips() {
    let mesh = even([80, 60, 1], 1.0);
    let (solid, middles) = (mesh.solid(), mesh.middles());
    let (s, c) = degrees(30.0);
    let t = 1.4;
    let fork = [30.0, 30.0, 0.5];
    let is_in = |x: Vector| {
        let arm = |s: f64, long: f64| {
            plate(
                [fork[0] + c * long / 2.0, fork[1] + s * long / 2.0, 0.5],
                ([c, s, 0.], long / 2.0),
                ([0., 0., 1.], 1.0),
                [-s, c, 0.],
                t,
            )(x)
        };
        (x[0] < 30.5 && (x[1] - 30.0).abs() < 0.9) || arm(s, 40.0) || arm(-s, 20.0)
    };
    let crack = only(cracks(&solid, &middles, is_in));
    let (long, all) = (crack.length.unwrap(), crack.with_branches.unwrap());
    println!("branched: length {long} of 70, with branches {all} of 90");
    assert!((long - 70.0).abs() < 2.0, "{long}");
    assert!((all - 90.0).abs() < 4.0, "{all}");
    assert_eq!(crack.tips.len(), 3);
    let ends = [[0., 30.], [30. + 40. * c, 50.], [30. + 20. * c, 20.]];
    for end in ends {
        let near = |tip: Vector| (tip[0] - end[0]).hypot(tip[1] - end[1]) < 2.0;
        assert!(
            crack.tips.iter().any(|tip| near(tip.place)),
            "{end:?} {:?}",
            crack.tips
        );
    }
    // A bump of three elements is no branch.
    let bump = |x: Vector| {
        (x[1] - 30.0).abs() < 0.9 || ((x[0] - 40.5).abs() < 0.1 && (30.0..33.0).contains(&x[1]))
    };
    assert_eq!(only(cracks(&solid, &middles, bump)).tips.len(), 2);
}

#[test]
fn a_crack_on_a_plane_of_symmetry_has_its_whole_area() {
    let mesh = even([60, 12, 5], 1.0);
    let (solid, middles) = (mesh.solid(), mesh.middles());
    for long in [10.0, 14.0, 18.0, 40.0] {
        let crack = only(cracks(&solid, &middles, |[x, y, _]| x < long && y < 1.0));
        println!("symmetry: area {} of {}", crack.area, 5.0 * long);
        assert!((crack.area / (5.0 * long) - 1.0).abs() < 0.03);
        assert!((crack.thickness.unwrap() - 1.0).abs() < 0.03);
    }
}

#[test]
fn the_area_has_all_branches_also_when_they_are_close() {
    let mesh = even([60, 30, 1], 1.0);
    for mesh in [mesh.clone(), mesh.tetrahedra()] {
        let (solid, middles) = (mesh.solid(), mesh.middles());
        let whole = middles.len() as f64 / 1800.0;
        for apart in [2.0, 3.0, 4.0, 6.0] {
            // One element thick, so the area is about the number of the elements.
            let is_in = |[x, y, _]: Vector| {
                x < 48.0 && ((5.0..6.0).contains(&y) || (y > 6.0 && y < 21.0 && x % apart < 1.0))
            };
            let crack = only(cracks(&solid, &middles, is_in));
            let truth = crack.elements as f64 / whole;
            println!("branches each {apart}: area {} of {truth}", crack.area);
            assert!((crack.area / truth - 1.0).abs() < 0.12);
        }
    }
}

#[test]
fn a_crack_that_closes_on_itself_has_no_length_and_says_so() {
    let mesh = even([60, 60, 1], 1.0);
    let (solid, middles) = (mesh.solid(), mesh.middles());
    let arc = |inner: f64, outer: f64, turn: f64| {
        move |[x, y, _]: Vector| {
            let (x, y) = (x - 30.0, y - 30.0);
            let angle = y.atan2(x).to_degrees().rem_euclid(360.0);
            (inner..outer).contains(&x.hypot(y)) && angle < turn
        }
    };
    // Open, with both ends close to each other.
    for turn in [270.0, 330.0] {
        let crack = only(cracks(&solid, &middles, arc(14.3, 15.7, turn)));
        let truth = 15.0 * f64::to_radians(turn);
        assert!(
            (crack.length.unwrap() - truth).abs() < 2.0,
            "{:?}",
            crack.length
        );
        assert_eq!((crack.tips.len(), crack.doubts().len()), (2, 0));
    }
    // A ring, and one that has grown inward from the outside of a bar.
    for (inner, outer) in [(14.3, 15.7), (20.0, 24.0), (12.0, 24.0), (8.0, 24.0)] {
        let found = cracks(&solid, &middles, arc(inner, outer, 360.0));
        let totals = Totals::of(&found.cracks);
        assert_eq!((totals.cracks, totals.closed, totals.longest), (1, 1, None));
        let crack = only(found);
        assert_eq!((crack.length, crack.with_branches), (None, None), "{inner}");
        assert!(crack.tips.is_empty());
        assert!(crack.doubts()[0].contains("closes on itself"));
    }
    // A long crack around a place that is not damaged, and one with a single element left out.
    let long = |y0: f64, x0: f64| {
        move |[x, y, _]: Vector| {
            let is_ring = (x - x0).abs() < 4.0 && (y - 30.0).abs() < y0;
            let is_left_out = (x - x0).abs() < 3.0 && (y - 30.0).abs() < y0 - 1.0;
            (x > 2.0 && (30.0..31.0).contains(&y) || is_ring) && !is_left_out
        }
    };
    let crack = only(cracks(&solid, &middles, long(4.0, 30.0)));
    assert!(crack.length.unwrap() > 57.0 && crack.with_branches.is_none());
    assert!(crack.doubts()[0].contains("has a loop"));
    let pore = |[x, y, _]: Vector| (y - 30.0).abs() < 1.5 && ((x - 30.5).abs() > 0.1 || y != 30.5);
    let crack = only(cracks(&solid, &middles, pore));
    assert_eq!(crack.length, crack.with_branches);
}

#[test]
fn an_inclined_crack_that_is_connected_over_edges_says_so() {
    let mesh = even([30, 30, 6], 1.0);
    let (solid, middles) = (mesh.solid(), mesh.middles());
    let marks: Vec<bool> = middles.iter().map(|x| x[0] == x[1]).collect();
    let search = |by: &str, least: usize| {
        let asked = asked(json!({"by": by, "least": least}));
        find(&solid, &asked, &marks, &vec![false; marks.len()], &on).unwrap()
    };
    let hint = "touch each other over an edge only";
    let faces = search("faces", 5);
    assert_eq!((faces.cracks.len(), faces.parts.list.len()), (30, 2));
    assert!(
        faces.doubts[0].contains(hint) && faces.doubts[1].contains("no crack cuts it by itself")
    );
    // Then all of it counts as spread damage.
    let spots = search("faces", 7);
    assert_eq!((spots.cracks.len(), spots.spread.spots), (0, 30));
    assert!(spots.doubts[0].contains(hint));
    let edges = search("edges", 5);
    assert!(edges.cracks[0].cuts && edges.cracks.len() == 1 && edges.doubts.is_empty());
    assert!((edges.cracks[0].length.unwrap() - 42.4).abs() < 1.0);
}

#[test]
fn a_blob_is_as_thick_as_long() {
    let mesh = even([30; 3], 1.0);
    let (solid, middles) = (mesh.solid(), mesh.middles());
    let ball = |x: Vector| length(minus(x, [15.0; 3])) < 9.0;
    let cube = |x: Vector| x.iter().all(|x| (x - 15.0).abs() < 8.0);
    for (name, crack) in [
        ("ball", only(cracks(&solid, &middles, ball))),
        ("cube", only(cracks(&solid, &middles, cube))),
    ] {
        println!(
            "{name}: length by thickness {}",
            crack.slenderness().unwrap()
        );
        assert!(crack.slenderness().unwrap() < 6.0);
        assert!(
            crack.normal.is_none() && crack.direction.is_none(),
            "{:?}",
            crack.normal
        );
    }
}

#[test]
fn spots_are_no_crack_and_the_connection_can_be_chosen() {
    let mesh = even([20, 20, 3], 1.0);
    let (solid, middles) = (mesh.solid(), mesh.middles());
    // Every third element along each axis: nothing touches.
    let marks: Vec<bool> = (middles.iter())
        .map(|x| x.iter().all(|x| x.floor() % 3.0 == 0.0))
        .collect();
    let none = vec![false; marks.len()];
    let found = find(&solid, &asked(json!({})), &marks, &none, &on).unwrap();
    assert!(found.cracks.is_empty());
    assert_eq!(
        (
            found.spread.spots,
            found.spread.elements,
            found.spread.largest
        ),
        (49, 49, 1)
    );
    assert_eq!(found.spread.volume, Some(49.0));
    assert!((found.spread.share.unwrap() - 49.0 / 1200.0).abs() < 1e-12);
    // A row over edges, and one over corners.
    for (is_in, by, spots) in [
        (
            (|[x, y, z]: Vector| x.floor() == y.floor() && z < 1.0) as fn(Vector) -> bool,
            By::Edges,
            20,
        ),
        (
            |[x, y, z]| x.floor() == y.floor() && x.floor() == z.floor(),
            By::Corners,
            3,
        ),
    ] {
        let marks: Vec<bool> = middles.iter().map(|x| is_in(*x)).collect();
        let count = |by: By| {
            let asked = Asked {
                by,
                least: 3,
                ..asked(json!({}))
            };
            let found = find(&solid, &asked, &marks, &none, &on).unwrap();
            (found.cracks.len(), found.spread.spots)
        };
        assert_eq!(count(By::Faces), (0, spots));
        assert_eq!(
            count(By::Edges),
            if by == By::Edges { (1, 0) } else { (0, spots) }
        );
        assert_eq!(count(By::Corners), (1, 0));
    }
    // Long enough is counted along the way, not in elements.
    let block = |[x, y, z]: Vector| x < 4.0 && y < 4.0 && z < 3.0;
    assert_eq!(cracks(&solid, &middles, block).cracks.len(), 0);
}

#[test]
fn sides_have_names_and_a_crack_cuts_the_part() {
    let mut mesh = even([20, 20, 2], 1.0);
    // A notch from the left, a hole through the thickness, and a void.
    mesh.planes[2] = (0..=5).map(f64::from).collect();
    mesh.is_out = |[x, y, z]| {
        (x < 5.0 && (y - 10.0).abs() < 1.0)
            || ((x - 14.0).abs() < 1.0 && (y - 10.0).abs() < 1.0)
            || (x > 9.0 && x < 10.0 && y < 4.0 && y > 3.0 && z > 2.0 && z < 3.0)
    };
    let (solid, middles) = (mesh.solid(), mesh.middles());
    assert_eq!(solid.sides[6..], ["notch 1", "hole 1", "void 1"]);
    let row = |from: f64, to: f64| {
        move |[x, y, _]: Vector| (9.0..10.0).contains(&y) && x > from && x < to
    };
    let crack = only(cracks(&solid, &middles, row(5.0, 13.0)));
    assert_eq!(
        crack.touches,
        ["lowest z", "highest z", "notch 1", "hole 1"]
    );
    assert!(!crack.cuts);
    // Both ligaments together cut it, but none of them alone does.
    let both = cracks(&solid, &middles, |x| {
        row(5.0, 13.0)(x) || row(15.0, 20.0)(x)
    });
    assert_eq!(both.cracks.len(), 2);
    assert_eq!(both.parts.list.len(), 2);
    assert!(both.cracks.iter().all(|crack| !crack.cuts));
    let whole = cracks(&solid, &middles, |[_, y, _]| (5.0..6.0).contains(&y));
    assert!(whole.cracks[0].cuts);
    assert_eq!(
        whole.parts.list.iter().map(|part| part.1).sum::<usize>(),
        middles.len() - 100
    );
    // One element that is enclosed is no half of the part.
    let ring = |[x, y, _]: Vector| {
        (x - 9.5).abs() < 2.0
            && (y - 15.5).abs() < 2.0
            && !((x - 9.5).abs() < 0.1 && (y - 15.5).abs() < 0.1)
    };
    let ring = only(cracks(&solid, &middles, ring));
    assert!(!ring.cuts);
}

#[test]
fn a_crack_separates_parts_that_only_it_connects() {
    // By healing all other cracks, for one crack after the other.
    let healed = |sizes: &[f64], cracks: usize, touching: &[(u32, u32)]| -> Vec<bool> {
        let count = sizes.len();
        let cuts = |crack: usize| {
            let mut group: Vec<usize> = (0..count + cracks).collect();
            for _ in 0..count {
                for (other, part) in touching.iter().filter(|(c, _)| *c as usize != crack) {
                    let (a, b) = (count + *other as usize, *part as usize);
                    let low = group[a].min(group[b]);
                    (group[a], group[b]) = (low, low);
                }
            }
            let own = touching.iter().filter(|(c, _)| *c as usize == crack);
            let mut sides: Vec<usize> = own.map(|(_, part)| group[*part as usize]).collect();
            sides.sort_unstable();
            sides.dedup();
            let size = |side: &usize| -> f64 {
                (0..count)
                    .filter(|part| group[*part] == *side)
                    .map(|part| sizes[part])
                    .sum()
            };
            let least = 0.01 * sizes.iter().sum::<f64>();
            sides.iter().filter(|side| size(side) >= least).count() > 1
        };
        (0..cracks).map(cuts).collect()
    };
    let mut seed = 1_u64;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % below
    };
    let mut has = [0; 2];
    for _ in 0..300 {
        let (parts, cracks) = (2 + next(9), 1 + next(9));
        let sizes: Vec<f64> = (0..parts).map(|_| [0.01, 1.0, 5.0][next(3)]).collect();
        let mut touching: Vec<(u32, u32)> = (0..next(20))
            .map(|_| (next(cracks) as u32, next(parts) as u32))
            .collect();
        touching.sort_unstable();
        touching.dedup();
        let found = separating(&sizes, cracks, &touching);
        assert_eq!(
            found,
            healed(&sizes, cracks, &touching),
            "{sizes:?} {touching:?}"
        );
        found.iter().for_each(|cuts| has[usize::from(*cuts)] += 1);
    }
    assert!(has[0] > 100 && has[1] > 100, "{has:?}");
    // A row of parts with a crack between any two. This takes minutes one by one.
    let count = 100_000_u32;
    let touching: Vec<(u32, u32)> = (0..count).flat_map(|n| [(n, n), (n, n + 1)]).collect();
    let cuts = separating(&vec![1.0; count as usize + 1], count as usize, &touching);
    // The first and the last ones cut off less than 1 %.
    assert_eq!(cuts.iter().filter(|cuts| **cuts).count(), 98_000);
}

#[test]
fn a_search_ends_within_a_step_when_nobody_waits_for_it() {
    let mesh = even([60, 60, 10], 1.0);
    let (solid, middles) = (mesh.solid(), mesh.middles());
    let marks = vec![true; middles.len()];
    let looks = std::sync::atomic::AtomicUsize::new(0);
    let look = |most: usize| {
        let count = 1 + looks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if count > most {
            return Err("Stopped.".to_string());
        }
        Ok(())
    };
    let none = vec![false; marks.len()];
    let search = |most: usize| {
        looks.store(0, std::sync::atomic::Ordering::SeqCst);
        find(&solid, &asked(json!({})), &marks, &none, &|| look(most)).map(|_| ())
    };
    search(usize::MAX).unwrap();
    // The one group has 36000 elements, and each search through it looks several times.
    let all = looks.load(std::sync::atomic::Ordering::SeqCst);
    assert!(all > 20, "{all}");
    assert_eq!(search(5).unwrap_err(), "Stopped.");
    assert_eq!(looks.load(std::sync::atomic::Ordering::SeqCst), 6);
}

/// What is eroded in a step, and the field there.
type Moment<'a> = (&'a dyn Fn(Vector) -> bool, &'a dyn Fn(Vector) -> f32);

/// A run with one step for each entry, with the elements that are gone by then, and a field `d` at two
/// integration points: 1 in the elements of the second list at the first point, and nothing where an
/// element is gone.
fn steps(run: &Run, mesh: &Mesh, all: &[Moment]) -> Arc<Opened> {
    let middles = mesh.middles();
    let count = middles.len();
    let mut steps = Vec::new();
    for (step, (is_gone, amount)) in all.iter().enumerate() {
        let gone = middles.iter().map(|x| i32::from(is_gone(*x)));
        let gone = with(
            run.whole(&format!("gone{step}"), &[count], gone),
            json!({"at": "element", "quantity": "eroded"}),
        );
        let amounts = middles.iter().flat_map(|x| match is_gone(*x) {
            true => [f32::NAN; 2],
            false => [amount(*x), 0.0],
        });
        let d = with(
            run.floats(&format!("d{step}"), &[count, 2], amounts),
            json!({"at": "point"}),
        );
        steps.push(
            json!({"step": 10 * step, "time": 0.5 * step as f64, "fields": {"gone": gone, "d": d}}),
        );
    }
    run.index(("mesh", mesh.index(run)), Value::Array(steps))
        .unwrap();
    open(run)
}

fn followed(run: &Opened, asked: Asked, window: usize, width: Option<f64>) -> Followed {
    followed_along(run, asked, window, width, None)
}

fn followed_along(
    run: &Opened,
    asked: Asked,
    window: usize,
    width: Option<f64>,
    along: Option<Along>,
) -> Followed {
    let asked = Following {
        cracks: asked,
        window,
        width,
        along,
    };
    follow(
        &run.results,
        &run.solid().unwrap(),
        &asked,
        || false,
        |_| (),
    )
    .unwrap()
}

fn events(found: &Followed) -> Vec<String> {
    let text = |event: &crate::analysis::follow::Event| {
        format!("{} {} {}", event.step, event.crack, event.text)
    };
    found.events.iter().map(text).collect()
}

#[test]
fn a_speed_above_that_of_shear_waves_is_no_speed_of_a_crack() {
    let run = Run::new();
    let mesh = even([40, 21, 5], 1.0);
    let none = |_: Vector| 0.0_f32;
    let rows = [6.0, 8.0, 10.0, 34.0].map(|tip| row(10.5, 0.0, tip));
    let all: Vec<Moment> = rows
        .iter()
        .map(|row| (row as &dyn Fn(Vector) -> bool, &none as _))
        .collect();
    drop(steps(&run, &mesh, &all));
    // The shear modulus is 100, in the units of the run, and the slowest speed 4.
    let said = |analysis: &str, modulus: Value| {
        let file = run.path().join(crate::view::index::INDEX);
        let text = std::fs::read_to_string(&file).unwrap();
        let mut index: Value = serde_json::from_str(&text).unwrap();
        index["mesh"]["length_unit"] = Value::Null;
        index["analysis"] = analysis.into();
        index["mesh"]["materials"] =
            json!([{"youngs_modulus": modulus, "poissons_ratio": 0.25, "density": 1}]);
        std::fs::write(&file, index.to_string()).unwrap();
        let found = followed(&open(&run), asked(json!({})), 2, None);
        let crack = &found.cracks[0].1;
        let all = crack
            .reasons
            .iter()
            .find(|why| why.contains("no speed of a crack"));
        all.cloned()
    };
    let text = said("dynamic", json!(250)).unwrap();
    assert!(
        text.contains("The speed in step 20 is above") && text.contains("10.0000"),
        "{text}"
    );
    for (analysis, modulus) in [
        ("dynamic", json!(1e6)),
        ("dynamic", Value::Null),
        ("static", json!(250)),
    ] {
        assert_eq!(said(analysis, modulus), None);
    }
}

/// A row of elements through the thickness at the height `y`.
fn row(y: f64, from: f64, to: f64) -> impl Fn(Vector) -> bool {
    move |x| (x[1] - y).abs() < 0.5 && x[0] > from && x[0] < to
}

#[test]
fn a_crack_through_the_thickness_grows_with_a_known_speed_until_it_cuts() {
    let run = Run::new();
    let mesh = even([40, 21, 5], 1.0);
    let none = |_: Vector| 0.0_f32;
    // Two elements in each step of 0.5, from the left edge.
    let tips = [6.0, 8.0, 10.0, 12.0, 14.0, 40.0];
    let rows = tips.map(|tip| row(10.5, 0.0, tip));
    let all: Vec<Moment> = rows
        .iter()
        .map(|row| (row as &dyn Fn(Vector) -> bool, &none as _))
        .collect();
    let opened = steps(&run, &mesh, &all);
    let found = followed(&opened, asked(json!({})), 3, Some(5.0));
    let (name, crack) = &found.cracks[0];
    assert_eq!((*name, found.cracks.len()), (1, 1));
    let grown = tips.map(|tip| Some(tip - 6.0));
    are_near(&column(crack, "extension to any side"), &grown);
    are_near(&column(crack, "speed to any side")[..4], &[Some(4.0); 4]);
    are_near(&column(crack, "tip x")[1..], &tips.map(Some)[1..]);
    are_near(&column(crack, "volume"), &tips.map(|tip| Some(5.0 * tip)));
    // The mean over the front is the length of the crack, within a little at the tip.
    for (found, truth) in column(crack, "mean length over a front of 5.0")
        .iter()
        .zip(tips)
    {
        assert!((found.unwrap() - truth).abs() < 0.3, "{found:?} {truth}");
    }
    assert_eq!(
        events(&found),
        [
            "0 1 starts at lowest x, lowest z, highest z",
            "50 1 reaches highest x",
            "50 1 cuts the part"
        ]
    );
    are_near(&column(&found.all, "number of cracks"), &[Some(1.0); 6]);
    assert_eq!(
        column(&found.all, "parts that are left")[4..],
        [Some(1.0), Some(2.0)]
    );
    let units: Vec<_> = crack
        .columns
        .iter()
        .map(|one| one.unit.as_deref())
        .collect();
    assert_eq!(units[..2], [Some("mm"); 2]);
    assert_eq!(units[5], Some("mm per unit of time"));
    assert_eq!(units[7..9], [Some("mm²"), Some("mm³")]);
    assert_eq!(found.names.len(), 6);
    assert!(has_note(crack, "Step 50: crack 1 cuts the part."));

    // Around 6 x 1 x 5 elements: the faces that are drawn, each with its crack and four corners.
    let bytes = crack_faces(&opened, &asked(json!({})), 0, &on).unwrap();
    let numbers: Vec<[u8; 4]> = bytes
        .chunks_exact(4)
        .map(|x| x.try_into().unwrap())
        .collect();
    let count = u32::from_le_bytes(numbers[0]) as usize;
    assert_eq!((count, numbers.len()), (2 * (6 + 30 + 5), 1 + 13 * count));
    assert!(numbers[1..=count].iter().all(|x| *x == [0; 4]));
    let highest = |axis: usize| {
        let along = numbers[1 + count..].iter().skip(axis).step_by(3);
        along.map(|x| f32::from_le_bytes(*x)).fold(0.0, f32::max)
    };
    assert_eq!([0, 1, 2].map(highest), [6.0, 11.0, 5.0]);
    // They come from the search that made the list, without another one.
    let stopped = || Err("Stopped.".to_string());
    assert!(crack_faces(&opened, &asked(json!({})), 0, &stopped).is_err());
    cracks_of(&opened, asked(json!({})), 0, &on).unwrap();
    assert_eq!(
        crack_faces(&opened, &asked(json!({})), 0, &stopped).unwrap(),
        bytes
    );
    assert!(crack_faces(&opened, &asked(json!({})), 10, &stopped).is_err());
}

/// Along x, to its high end.
const AHEAD: Option<Along> = Some(Along {
    axis: 0,
    is_high: true,
});

/// Follows what is eroded in each step.
fn grown(
    mesh: &Mesh,
    all: &[Box<dyn Fn(Vector) -> bool>],
    width: Option<f64>,
    along: Option<Along>,
) -> Followed {
    let run = Run::new();
    let none = |_: Vector| 0.0_f32;
    let all: Vec<Moment> = all.iter().map(|is_in| (&**is_in, &none as _)).collect();
    followed_along(&steps(&run, mesh, &all), asked(json!({})), 2, width, along)
}

#[test]
fn growth_along_the_front_is_not_growth_ahead() {
    // A crack that begins in the middle of a front of 31, spreads along it and tunnels.
    let mesh = even([12, 3, 31], 1.0);
    let half = [3.5, 9.5, 15.5, 15.5, 15.5];
    let shape = |n: usize| -> Box<dyn Fn(Vector) -> bool> {
        Box::new(move |[x, y, z]| {
            let from = ((z - 15.5) / half[n]).abs();
            (y - 1.5).abs() < 0.5 && from < 1.0 && x < (n + 1) as f64 * (1.0 - 0.5 * from * from)
        })
    };
    let all: Vec<_> = (0..5).map(shape).collect();
    let crack = &grown(&mesh, &all, Some(31.0), AHEAD).cracks[0].1;
    let ahead = [0.0, 1.0, 2.0, 3.0, 4.0].map(Some);
    are_near(&column(crack, "extension along +x"), &ahead);
    assert_eq!(column(crack, "speed along +x")[2], Some(2.0));
    are_near(
        &column(crack, "tip x"),
        &[1.0, 2.0, 3.0, 4.0, 5.0].map(Some),
    );
    // The mean extension is that of the area.
    let count = |n: usize| mesh.middles().into_iter().filter(|x| all[n](*x)).count() as f64;
    let mean = column(crack, "mean extension over a front of 31.0");
    assert_eq!(mean[0], Some(0.0));
    for (n, mean) in mean.iter().enumerate() {
        let truth = (count(n) - count(0)) / 31.0;
        assert!((mean.unwrap() - truth).abs() < 0.25, "{mean:?} {truth}");
    }
    // Without a direction the numbers say that they are something else.
    let crack = &grown(&mesh, &all, None, None).cracks[0].1;
    assert!(column(crack, "extension to any side")[2].unwrap() > 10.0);
    assert!(has_note(crack, "it is not for a resistance curve"));
}

#[test]
fn a_band_that_only_gets_thicker_does_not_grow_ahead() {
    let mesh = even([30, 21, 1], 1.0);
    let thick = |half: f64| -> Box<dyn Fn(Vector) -> bool> {
        Box::new(move |[x, y, _]| x < 20.0 && (y - 10.5).abs() < half)
    };
    let all: Vec<_> = [0.5, 2.5, 4.5, 6.5].map(thick).into();
    let crack = &grown(&mesh, &all, None, AHEAD).cracks[0].1;
    are_near(&column(crack, "extension along +x"), &[Some(0.0); 4]);
    are_near(&column(crack, "speed along +x")[..3], &[Some(0.0); 3]);
}

#[test]
fn the_front_is_followed_after_another_crack_has_joined() {
    let mesh = even([50, 5, 1], 1.0);
    let rows = |all: &'static [(f64, f64)]| -> Box<dyn Fn(Vector) -> bool> {
        Box::new(move |x| all.iter().any(|(from, to)| row(2.5, *from, *to)(x)))
    };
    // A larger zone ahead keeps its name when the crack from the edge reaches it.
    let all = [
        rows(&[(0.0, 10.0), (20.0, 30.0)]),
        rows(&[(0.0, 12.0), (18.0, 36.0)]),
        rows(&[(0.0, 38.0)]),
        rows(&[(0.0, 41.0)]),
    ];
    let of = |found: &Followed, name: usize| {
        let own = found.cracks.iter().find(|(number, _)| *number == name);
        own.unwrap().1.clone()
    };
    let found = grown(&mesh, &all, None, AHEAD);
    let joined = events(&found)
        .into_iter()
        .find(|text| text.contains("joins"));
    let ahead = match joined.unwrap().as_str() {
        "20 1 joins crack 2" => 2,
        "20 2 joins crack 1" => 1,
        other => panic!("{other}"),
    };
    let crack = of(&found, ahead);
    let grown_by = [0.0, 6.0, 8.0, 11.0].map(Some);
    are_near(&column(&crack, "extension along +x"), &grown_by);
    are_near(
        &column(&crack, "tip x"),
        &[30.0, 36.0, 38.0, 41.0].map(Some),
    );
    assert_eq!(column(&crack, "speed along +x")[2], Some(6.0));
    // Without a direction there is no number rather than one that stands still.
    let crack = of(&grown(&mesh, &all, None, None), ahead);
    assert_eq!(column(&crack, "speed to any side")[2..], [None, None]);
    for name in ["extension to any side", "tip x"] {
        let is_there: Vec<bool> = column(&crack, name).iter().map(Option::is_some).collect();
        assert_eq!(is_there, [true, true, false, false], "{name}");
    }
    assert!(has_note(
        &crack,
        "from the step on in which another crack joins"
    ));
}

#[test]
fn a_crack_that_closes_has_no_length_from_then_on() {
    let mesh = even([40, 40, 1], 1.0);
    let arc = |turn: f64| -> Box<dyn Fn(Vector) -> bool> {
        Box::new(move |[x, y, _]| {
            let (x, y) = (x - 20.0, y - 20.0);
            let angle = y.atan2(x).to_degrees().rem_euclid(360.0);
            (x.hypot(y) - 15.0).abs() < 0.72 && angle < turn
        })
    };
    let found = grown(&mesh, &[arc(270.0), arc(330.0), arc(360.0)], None, None);
    let crack = &found.cracks[0].1;
    let length = column(crack, "length");
    assert!(length[0].unwrap() < length[1].unwrap() && length[2].is_none());
    assert!(has_note(
        crack,
        "First in step 20: A crack closes on itself"
    ));
    assert!(has_note(
        &found.all,
        "First in step 20: A crack closes on itself"
    ));
    assert_eq!(column(&found.all, "longest crack")[2], None);
}

#[test]
fn cracks_keep_their_names_when_they_join_and_split() {
    let run = Run::new();
    let mesh = even([40, 21, 1], 1.0);
    let not = |_: Vector| false;
    let at = |rows: Vec<(f64, f64, f64)>| {
        move |x: Vector| {
            f32::from(u8::from(
                rows.iter().any(|(y, from, to)| row(*y, *from, *to)(x)),
            ))
        }
    };
    let all = [
        at(vec![(10.5, 0.0, 12.0), (10.5, 20.0, 28.0), (3.5, 5.0, 8.0)]),
        at(vec![
            (10.5, 0.0, 14.0),
            (10.5, 18.0, 30.0),
            (3.5, 5.0, 12.0),
        ]),
        at(vec![(10.5, 0.0, 32.0), (3.5, 5.0, 12.0)]),
        // As the field of a load can do, not damage: a gap, and one that is gone for a while.
        at(vec![(10.5, 0.0, 20.0), (10.5, 22.0, 32.0)]),
        at(vec![
            (10.5, 0.0, 20.0),
            (10.5, 22.0, 32.0),
            (3.5, 5.0, 12.0),
        ]),
    ];
    let all: Vec<Moment> = all.iter().map(|amount| (&not as _, amount as _)).collect();
    let opened = steps(&run, &mesh, &all);
    let found = followed(&opened, asked(damage("d", 0.5, "any")), 5, None);
    assert_eq!(
        events(&found),
        [
            "0 1 starts at lowest x, lowest z, highest z",
            "0 2 starts at lowest z, highest z",
            "10 3 starts at lowest z, highest z",
            "20 2 joins crack 1",
            "30 4 splits off from crack 1 at lowest z, highest z",
            "30 3 is no longer there, or too short",
            "40 3 is there again",
        ]
    );
    are_near(
        &column(&found.all, "number of cracks"),
        &[2., 3., 2., 2., 3.].map(Some),
    );
    are_near(
        &column(&found.all, "spots of spread damage"),
        &[1., 0., 0., 0., 0.].map(Some),
    );
    are_near(
        &column(&found.all, "volume of spread damage"),
        &[3., 0., 0., 0., 0.].map(Some),
    );
    let three = &found.cracks.iter().find(|(name, _)| *name == 3).unwrap().1;
    let there: Vec<bool> = column(three, "length")
        .iter()
        .map(Option::is_some)
        .collect();
    assert_eq!(there, [false, true, true, false, true]);
    let one = &found.cracks[0].1;
    assert!(has_note(one, "Step 20: crack 2 joins crack 1."));
    assert!(has_note(one, "Step 30: crack 4 splits off from crack 1"));
    are_near(&column(one, "length"), &[12., 14., 32., 20., 20.].map(Some));
    // The mean of the two points is half of it, and all points never have it.
    let count = |points: &str, limit: f64| {
        let asked = Asked {
            least: 5,
            ..asked(damage("d", limit, points))
        };
        let solid = opened.solid().unwrap();
        in_step(&opened.results, &solid, &asked, 0, &on)
            .unwrap()
            .totals
            .cracks
    };
    assert_eq!(
        [count("mean", 0.4), count("mean", 0.6), count("all", 0.4)],
        [2, 0, 0]
    );
}

#[test]
fn what_is_eroded_stays_and_a_second_limit_shows_what_depends_on_it() {
    let run = Run::new();
    let mesh = even([30, 11, 1], 1.0);
    let tail = |tip: f64| {
        // Falls from 1 to 0 over ten elements ahead of the tip.
        move |x: Vector| {
            if (x[1] - 5.5).abs() < 0.5 {
                (1.0 - (x[0] - tip) / 10.0).clamp(0.0, 1.0) as f32
            } else {
                0.0
            }
        }
    };
    let (a, b) = (row(5.5, 0.0, 6.0), row(5.5, 0.0, 10.0));
    let (c, d) = (tail(10.0), tail(14.0));
    let opened = steps(&run, &mesh, &[(&a, &c), (&b, &d)]);
    let mut wanted = damage("d", 0.8, "any");
    wanted["damage"]["value"]["other"] = json!(0.5);
    let found = followed(&opened, asked(wanted.clone()), 2, None);
    // 0.8 is reached 2 behind the tip of the field, and 0.5 is 5 behind it. The eroded elements
    // have no number in the field.
    let one = &found.cracks[0].1;
    are_near(&column(one, "length"), &[Some(12.0), Some(16.0)]);
    are_near(
        &column(one, "length at the limit 0.5"),
        &[Some(15.0), Some(19.0)],
    );
    are_near(
        &column(&found.all, "longest crack at the limit 0.5"),
        &[Some(15.0), Some(19.0)],
    );
    assert!(!has_note(&found.all, "no number in this field"));
    let solid = opened.solid().unwrap();
    let step = in_step(&opened.results, &solid, &asked(wanted), 10, &on).unwrap();
    assert_eq!(
        (step.totals.longest, step.others.unwrap().longest),
        (Some(16.0), Some(19.0))
    );

    // The run no longer says what is gone, nor has it a number there.
    let file = |step: usize| run.path().join(format!("gone{step}"));
    std::fs::write(file(1), std::fs::read(file(0)).unwrap()).unwrap();
    let mut index: Value =
        serde_json::from_slice(&std::fs::read(run.path().join("view.json")).unwrap()).unwrap();
    index["steps"][1]["fields"]
        .as_object_mut()
        .unwrap()
        .remove("gone");
    std::fs::write(run.path().join("view.json"), index.to_string()).unwrap();
    let opened = open(&run);
    let eroded = followed(&opened, asked(json!({})), 2, None);
    are_near(
        &column(&eroded.cracks[0].1, "length"),
        &[Some(6.0), Some(6.0)],
    );
    let field = followed(&opened, asked(damage("d", 0.8, "any")), 2, None);
    // Elements 6 to 9 are NaN and not known to be gone, so they are missing between two pieces.
    are_near(
        &column(&field.all, "number of cracks"),
        &[Some(1.0), Some(2.0)],
    );
    assert!(has_note(&field.all, "Up to 4 elements have no number"));
}

#[test]
fn a_field_at_nodes_counts_by_the_nodes_of_an_element() {
    let run = Run::new();
    let mesh = even([20, 9, 1], 1.0);
    let places = mesh.places();
    // 1 at the nodes on the line y = 4.
    let phi = places
        .iter()
        .map(|[_, y, _]| f32::from(u8::from(*y == 4.0)));
    let phi = with(
        run.floats("phi", &[places.len()], phi),
        json!({"at": "node"}),
    );
    run.index(
        ("mesh", mesh.index(&run)),
        json!([{"step": 0, "fields": {"phi": phi}}]),
    )
    .unwrap();
    let opened = open(&run);
    let solid = opened.solid().unwrap();
    let at = |points: &str, limit: f64| {
        let found = in_step(
            &opened.results,
            &solid,
            &asked(damage("phi", limit, points)),
            0,
            &on,
        )
        .unwrap();
        found.cracks.first().map(|crack| crack.elements)
    };
    // Both rows beside the line have half of their nodes on it.
    assert_eq!(
        [
            at("any", 0.9),
            at("mean", 0.4),
            at("mean", 0.6),
            at("all", 0.9)
        ],
        [Some(40), Some(40), None, None]
    );
    let problem = |more: Value| in_step(&opened.results, &solid, &asked(more), 0, &on).unwrap_err();
    assert!(problem(json!({})).contains("does not say which elements"));
    assert!(problem(json!({"least": 0, "damage": "eroded"})).contains("shortest length"));
}

#[test]
fn a_value_that_equals_the_limit_is_not_beyond_it() {
    let run = Run::new();
    let mesh = even([10, 10, 1], 1.0);
    for value in [0.1, 0.7, 0.8, 0.9, 0.95, 0.99] {
        let d = run.floats("d", &[100], (0..100).map(|_| value as f32));
        let d = with(d, json!({"at": "element"}));
        run.index(
            ("mesh", mesh.index(&run)),
            json!([{"step": 0, "fields": {"d": d}}]),
        )
        .unwrap();
        let opened = open(&run);
        let solid = opened.solid().unwrap();
        let count = |limit: f64, is_above: bool| {
            let mut wanted = damage("d", limit, "any");
            wanted["damage"]["value"]["is_above"] = json!(is_above);
            let found = in_step(&opened.results, &solid, &asked(wanted), 0, &on).unwrap();
            assert!(has_note(&found.list, "equals the limit in seven digits"));
            found.totals.cracks
        };
        assert_eq!([count(value, true), count(value, false)], [0, 0], "{value}");
        assert_eq!(count(value - 1e-5, true), 1);
        assert_eq!(count(value + 1e-5, false), 1);
    }
}

#[test]
fn parts_have_their_volume_and_with_density_and_velocity_their_mass() {
    let run = Run::new();
    let mesh = even([10, 6, 1], 1.0);
    let (count, nodes) = (mesh.middles().len(), mesh.places().len());
    let gone = mesh
        .middles()
        .into_iter()
        .map(|x| i32::from(x[0] > 3.0 && x[0] < 4.0));
    let gone = with(
        run.whole("gone", &[count], gone),
        json!({"at": "element", "quantity": "eroded"}),
    );
    let fields = json!({"gone": gone});
    run.index(
        ("mesh", mesh.index(&run)),
        json!([{"step": 0, "fields": fields}]),
    )
    .unwrap();
    let found = |run: &Run| {
        let opened = open(run);
        in_step(
            &opened.results,
            &opened.solid().unwrap(),
            &asked(json!({})),
            0,
            &on,
        )
        .unwrap()
    };
    let plain = found(&run);
    assert_eq!((plain.part_count, plain.cracks[0].cuts), (2, true));
    are_near(&column(&plain.parts, "volume"), &[Some(36.0), Some(18.0)]);
    are_near(&column(&plain.parts, "middle x"), &[Some(7.0), Some(1.5)]);
    are_near(
        &column(&plain.parts, "share of what is left"),
        &[Some(200. / 3.), Some(100. / 3.)],
    );
    assert!(has_note(&plain.parts, "no mass and no velocity"));

    // The density of the materials does where there is no field.
    let mut index = mesh.index(&run);
    let regions = mesh.middles().into_iter().map(|x| i32::from(x[0] < 3.0));
    index["element_region"] = run.whole("region", &[count], regions);
    let materials =
        |last: Value| json!([{"region": 0, "density": 2, "density_unit": "t/mm^3"}, last]);
    index["materials"] = materials(json!({"region": 1, "density": 8, "density_unit": "t/mm^3"}));
    run.index(
        ("mesh", index.clone()),
        json!([{"step": 0, "fields": fields}]),
    )
    .unwrap();
    let parts = found(&run).parts;
    are_near(&column(&parts, "mass"), &[Some(72.0), Some(144.0)]);
    assert!(has_note(&parts, "names for the material"));
    index["materials"] = materials(json!({"region": 1}));
    run.index(("mesh", index), json!([{"step": 0, "fields": fields}]))
        .unwrap();
    assert!(has_note(&found(&run).parts, "nor for all materials"));

    let mut fields = json!({"gone": gone});
    let density = run.floats(
        "rho",
        &[count],
        mesh.middles()
            .into_iter()
            .map(|x| if x[0] < 3.0 { 8.0 } else { 2.0 }),
    );
    fields["rho"] = with(
        density,
        json!({"at": "element", "quantity": "density", "unit": "t/mm³"}),
    );
    let v = mesh
        .places()
        .into_iter()
        .flat_map(|x| [if x[0] < 3.5 { -4.0 } else { x[0] as f32 }, 0.0, 1.0]);
    fields["v"] = with(
        run.floats("v", &[nodes, 3], v),
        json!({"at": "node", "quantity": "velocity", "unit": "mm/s"}),
    );
    run.index(
        ("mesh", mesh.index(&run)),
        json!([{"step": 0, "fields": fields}]),
    )
    .unwrap();
    let parts = found(&run).parts;
    are_near(&column(&parts, "mass"), &[Some(72.0), Some(144.0)]);
    are_near(&column(&parts, "velocity x"), &[Some(7.0), Some(-4.0)]);
    are_near(&column(&parts, "velocity z"), &[Some(1.0), Some(1.0)]);
    assert_eq!(parts.columns[6].unit.as_deref(), Some("t/mm³·mm³"));
}

#[test]
fn a_crack_that_the_mesh_has_already_is_a_slit() {
    let mesh = even([10, 10, 2], 1.0);
    let (mut places, mut elements, middles) = (mesh.places(), mesh.elements(), mesh.middles());
    // The elements above the plane y = 5 get nodes of their own where x is below 5.
    let own: Vec<usize> = (0..places.len())
        .filter(|n| places[*n][1] == 5.0 && places[*n][0] < 5.0)
        .collect();
    let first = places.len();
    places.extend(own.iter().map(|n| places[*n]).collect::<Vec<_>>());
    for (nodes, _) in elements
        .iter_mut()
        .zip(&middles)
        .filter(|(_, x)| x[1] > 5.0)
    {
        for node in nodes {
            *node = own
                .iter()
                .position(|n| n == node)
                .map_or(*node, |n| first + n);
        }
    }
    let run = Run::new();
    let points = run.floats(
        "points",
        &[places.len(), 3],
        places.iter().flatten().map(|x| *x as f32),
    );
    let nodes = elements.iter().flatten().map(|n| *n as i32);
    let cells = with(
        run.whole("cells", &[elements.len(), 8], nodes),
        json!({"vtk_type": 12}),
    );
    run.index(
        ("mesh", json!({"points": points, "cells": [cells]})),
        json!([]),
    )
    .unwrap();
    let solid = Solid::read(&open(&run).results).unwrap();
    assert_eq!(solid.sides[6..], ["slit 1"]);
    let ahead = |x: Vector| (5.0..6.0).contains(&x[1]) && x[0] > 5.0 && x[0] < 10.0;
    assert_eq!(
        only(cracks(&solid, &middles, ahead)).touches,
        ["highest x", "lowest z", "highest z"]
    );
    // Elements on both sides of a slit do not touch.
    let beside = |x: Vector| (4.0..6.0).contains(&x[1]) && x[0] < 5.0;
    assert_eq!(cracks(&solid, &middles, beside).cracks.len(), 2);
}

/// `NW_VIEW_RUN=<folder> NW_CRACKS='<question>' cargo test --lib cracks_of_a_real_run -- --ignored
/// --nocapture` prints the cracks of the last step and of all steps as tables. The question is the
/// one of the window, such as `{"damage": "eroded", "least": 5, "window": 5}`.
#[test]
#[ignore = "needs the folder of a run"]
fn cracks_of_a_real_run() {
    let folder = std::env::var("NW_VIEW_RUN").unwrap();
    let asked: Following = serde_json::from_str(&std::env::var("NW_CRACKS").unwrap()).unwrap();
    let opened = crate::view::open::Views::default()
        .open(std::path::Path::new(&folder))
        .unwrap();
    let solid = opened.solid().unwrap();
    let last = opened.results.steps.last().unwrap().step;
    let found = in_step(&opened.results, &solid, &asked.cracks, last, &on).unwrap();
    println!(
        "{}\n{}\n{:?}",
        found.list.csv(),
        found.parts.csv(),
        found.spread
    );
    let all = follow(&opened.results, &solid, &asked, || false, |_| ()).unwrap();
    println!("{}", all.all.csv());
    for (_, crack) in &all.cracks {
        println!("{}", crack.csv());
    }
}

/// `cargo test --release --lib cracks_in_a_million_elements -- --ignored --nocapture` measures the
/// time of each part.
#[test]
#[ignore = "takes long without --release"]
fn cracks_in_a_million_elements() {
    let run = Run::new();
    let mesh = even([200, 100, 50], 1.0);
    // An inclined crack through the thickness, three elements thick, and one of 50 elements elsewhere.
    let (s, c) = degrees(20.0);
    let is_crack = plate(
        [90.0, 50.0, 25.0],
        ([c, s, 0.], 70.0),
        ([0., 0., 1.], 30.0),
        [-s, c, 0.],
        3.0,
    );
    let amounts = mesh.middles().into_iter().enumerate();
    let amounts =
        amounts.map(|(n, x)| f32::from(u8::from(is_crack(x) || n * 7919 % 1_000_003 % 50 == 0)));
    let d = with(
        run.floats("d", &[1_000_000], amounts),
        json!({"at": "element"}),
    );
    run.index(
        ("mesh", mesh.index(&run)),
        json!([{"step": 0, "fields": {"d": d}}]),
    )
    .unwrap();
    let opened = open(&run);
    let start = std::time::Instant::now();
    let solid = opened.solid().unwrap();
    println!("which elements touch: {:?}", start.elapsed());
    for by in [By::Faces, By::Edges, By::Corners] {
        let start = std::time::Instant::now();
        let asked = Asked {
            by,
            ..asked(damage("d", 0.5, "mean"))
        };
        let found = in_step(&opened.results, &solid, &asked, 0, &on).unwrap();
        println!(
            "one step, {by:?}: {:?}, {} elements in {} cracks, {} spots",
            start.elapsed(),
            found
                .cracks
                .iter()
                .map(|crack| crack.elements)
                .sum::<usize>(),
            found.totals.cracks,
            found.spread.spots
        );
    }
}

/// The same for damage at random: a layer with thousands of cracks and parts, and a block with one
/// group that has a hole at every other element.
#[test]
#[ignore = "takes long without --release"]
fn random_damage_in_a_million_elements() {
    for (n, share) in [([1000, 1000, 1], 0.5), ([100, 100, 100], 0.6)] {
        let solid = even(n, 1.0).solid();
        let mut seed = 1_u64;
        let marks: Vec<bool> = (0..1_000_000)
            .map(|_| {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                ((seed >> 33) as f64) < share * f64::from(1_u32 << 31)
            })
            .collect();
        let none = vec![false; marks.len()];
        let start = std::time::Instant::now();
        let found = find(&solid, &asked(json!({})), &marks, &none, &on).unwrap();
        println!(
            "{n:?}: {:?}, {} cracks, {} parts, {:?}",
            start.elapsed(),
            found.cracks.len(),
            found.parts.list.len(),
            found.doubts
        );
    }
}
