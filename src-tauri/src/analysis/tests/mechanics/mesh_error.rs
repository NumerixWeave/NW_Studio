//! The estimated error against that of solutions whose truth is known.

use super::*;
use crate::analysis::body::{AtPoint, Inner};
use crate::analysis::mesh_error::{at, numbers, step, Asked, Found, Shown};
use crate::view::field::{Over, Reduce};
use crate::view::open::Wanted;

const YOUNG: f64 = 200.;
const RATIO: f64 = 0.3;

fn stress_of(gradient: [Vector; 3]) -> [f64; 6] {
    let shear = YOUNG / (2. * (1. + RATIO));
    let first = YOUNG * RATIO / ((1. + RATIO) * (1. - 2. * RATIO));
    let trace = gradient[0][0] + gradient[1][1] + gradient[2][2];
    let part = |i: usize, j: usize| {
        let same = if i == j { first * trace } else { 0. };
        shear * (gradient[i][j] + gradient[j][i]) + same
    };
    [
        part(0, 0),
        part(1, 1),
        part(2, 2),
        part(0, 1),
        part(0, 2),
        part(1, 2),
    ]
}

/// `s : C⁻¹ : s`.
fn energy([xx, yy, zz, xy, xz, yz]: [f64; 6]) -> f64 {
    let normal = xx * xx + yy * yy + zz * zz - 2. * RATIO * (xx * yy + yy * zz + zz * xx);
    (normal + 2. * (1. + RATIO) * (xy * xy + xz * xz + yz * yz)) / YOUNG
}

/// A smooth displacement and its gradient.
fn truth([x, y, z]: Vector) -> (Vector, [Vector; 3]) {
    let (a, b, c) = (1.3 * x + 0.4 * y, 0.9 * y - 0.5 * z, 1.1 * z + 0.6 * x);
    let place = [a.sin() + 0.3 * y * y, b.cos() * x, c.sin() * y];
    let gradient = [
        [1.3 * a.cos(), 0.4 * a.cos() + 0.6 * y, 0.],
        [b.cos(), -0.9 * b.sin() * x, 0.5 * b.sin() * x],
        [0.6 * c.cos() * y, c.sin(), 1.1 * c.cos() * y],
    ];
    (place, gradient)
}

/// The force for each volume that belongs to it, from differences of the stress.
fn load(place: Vector) -> Vector {
    let near = 1e-4;
    let stress = |axis: usize, way: f64| {
        let mut place = place;
        place[axis] += way;
        stress_of(truth(place).1)
    };
    let places = [[0, 3, 4], [3, 1, 5], [4, 5, 2]];
    [0, 1, 2].map(|i| {
        let along = |j: usize| stress(j, near)[places[i][j]] - stress(j, -near)[places[i][j]];
        -(0..3).map(along).sum::<f64>() / (2. * near)
    })
}

/// Solves for the displacement of the nodes. `known` has the parts of each that are given, and `start`
/// their values.
fn solve(
    block: &Block,
    known: &[[bool; 3]],
    start: Vec<Vector>,
    load: impl Fn(Vector) -> Vector,
    points: usize,
) -> Vec<Vector> {
    let element = Element::of(block.kind).unwrap();
    let rule = Rule::of_shape(block.kind, points).unwrap();
    let inner: Vec<Inner> = rule.points.iter().map(|p| Inner::new(element, p)).collect();
    let places = |nodes: &[u32]| -> Vec<Vector> {
        nodes.iter().map(|n| block.places[*n as usize]).collect()
    };
    let free = |all: &mut [Vector]| {
        let parts = all.iter_mut().flatten().zip(known.iter().flatten());
        parts
            .filter(|(_, known)| **known)
            .for_each(|(x, _)| *x = 0.);
    };
    // The forces of a displacement, without those at the known nodes.
    let forces = |by: &[Vector]| {
        let mut all = vec![[0.; 3]; by.len()];
        let mut slopes = Vec::new();
        for nodes in &block.elements {
            let corners = places(nodes);
            for point in &inner {
                let volume = point.place(&corners, &mut slopes).unwrap();
                let mut gradient = [[0.; 3]; 3];
                for (node, slope) in nodes.iter().zip(&slopes) {
                    for i in 0..3 {
                        gradient[i] = plus(gradient[i], times(by[*node as usize][i], *slope));
                    }
                }
                let [xx, yy, zz, xy, xz, yz] = stress_of(gradient);
                for (node, [x, y, z]) in nodes.iter().zip(&slopes) {
                    let force = [
                        xx * x + xy * y + xz * z,
                        xy * x + yy * y + yz * z,
                        xz * x + yz * y + zz * z,
                    ];
                    let own = &mut all[*node as usize];
                    *own = plus(*own, times(volume, force));
                }
            }
        }
        free(&mut all);
        all
    };
    let mut by = start;
    let mut left = vec![[0.; 3]; by.len()];
    let mut slopes = Vec::new();
    for nodes in &block.elements {
        let corners = places(nodes);
        for point in &inner {
            let volume = point.place(&corners, &mut slopes).unwrap();
            let shares = point.shape.iter().zip(&corners);
            let here = shares.fold([0.; 3], |sum, (share, x)| plus(sum, times(*share, *x)));
            let force = load(here);
            for (node, share) in nodes.iter().zip(&point.shape) {
                let own = &mut left[*node as usize];
                *own = plus(*own, times(volume * share, force));
            }
        }
    }
    for (left, force) in left.iter_mut().zip(forces(&by)) {
        *left = plus(*left, times(-1., force));
    }
    free(&mut left);
    let product = |a: &[Vector], b: &[Vector]| -> f64 {
        a.iter()
            .flatten()
            .zip(b.iter().flatten())
            .map(|(a, b)| a * b)
            .sum()
    };
    let mut way = left.clone();
    let mut size = product(&left, &left);
    let first = size;
    while size > 1e-18 * first {
        let force = forces(&way);
        let step = size / product(&way, &force);
        for n in 0..by.len() {
            by[n] = plus(by[n], times(step, way[n]));
            left[n] = plus(left[n], times(-step, force[n]));
        }
        let next = product(&left, &left);
        for n in 0..by.len() {
            way[n] = plus(left[n], times(next / size, way[n]));
        }
        size = next;
    }
    by
}

/// The gradient of a displacement at a point of an element.
fn gradient(at: &AtPoint, nodes: &[u32], by: &[Vector]) -> [Vector; 3] {
    [0, 1, 2].map(|i| at.gradient(nodes.iter().map(|node| by[*node as usize][i])))
}

/// The stress of a solution at its integration points, and the energy norm of its true error. The truth
/// is integrated over `parts` times `parts` pieces of a hexahedron across x and y.
fn solution(
    block: &Block,
    by: &[Vector],
    stored: usize,
    truth: impl Fn(Vector) -> [f64; 6],
    parts: usize,
) -> (Vec<f64>, f64) {
    let element = Element::of(block.kind).unwrap();
    let rule = Rule::of_shape(block.kind, stored).unwrap();
    // More points than the element has, so that the truth is well integrated.
    let fine: Vec<crate::elements::Point> = match element.is_tetrahedron() {
        // A cube with one side drawn together to an edge.
        false if block.kind == 13 => {
            let all = Rule::of(25, 27, None).unwrap().points.into_iter();
            all.map(|mut point| {
                let [x, y, z] = point.at;
                point.at = [0.5 * (1. + x), 0.25 * (1. - x) * (1. + y), z];
                point.weight *= 0.125 * (1. - x);
                point
            })
            .collect()
        }
        false => {
            let size = 1. / parts as f64;
            let of_part = |part: usize| {
                let first = [part % parts, part / parts].map(|n| (2 * n + 1) as f64 * size - 1.);
                let all = Rule::of(25, 27, None).unwrap().points.into_iter();
                all.map(move |mut point| {
                    (0..2).for_each(|i| point.at[i] = first[i] + size * point.at[i]);
                    point.weight *= size * size;
                    point
                })
            };
            (0..parts * parts).flat_map(of_part).collect()
        }
        true => {
            // Eight tetrahedra of half the size, with four points each.
            let four = Rule::of(24, 4, None).unwrap().points;
            let nodes = &Element::of(24).unwrap().nodes;
            let parts = [
                [0, 4, 6, 7],
                [4, 1, 5, 8],
                [6, 5, 2, 9],
                [7, 8, 9, 3],
                [4, 5, 6, 8],
                [6, 8, 9, 5],
                [4, 6, 7, 8],
                [6, 7, 8, 9],
            ];
            let of_part = |part: [usize; 4]| {
                four.iter().map(move |point| {
                    let [x, y, z] = point.at;
                    let shares = [1. - x - y - z, x, y, z];
                    let along = |i: usize| (0..4).map(|n| shares[n] * nodes[part[n]][i]).sum();
                    let at = [along(0), along(1), along(2)];
                    crate::elements::Point {
                        at,
                        weight: point.weight / 8.,
                    }
                })
            };
            parts.into_iter().flat_map(of_part).collect()
        }
    };
    let (mut stress, mut error) = (Vec::new(), 0.);
    for nodes in &block.elements {
        let places: Vec<Vector> = nodes.iter().map(|n| block.places[*n as usize]).collect();
        for point in &rule.points {
            let at = AtPoint::new(element, point, &places).unwrap();
            stress.extend(stress_of(gradient(&at, nodes, by)));
        }
        for point in &fine {
            let at = AtPoint::new(element, point, &places).unwrap();
            let shares = at.shape.iter().zip(&places);
            let here = shares.fold([0.; 3], |sum, (share, x)| plus(sum, times(*share, *x)));
            // One point stands for the whole element, whatever the solution does beside it.
            let own = match stored {
                1 => stress[stress.len() - 6..].try_into().unwrap(),
                _ => stress_of(gradient(&at, nodes, by)),
            };
            let right = truth(here);
            error += at.volume * energy([0, 1, 2, 3, 4, 5].map(|i| own[i] - right[i]));
        }
    }
    (stress, error.sqrt())
}

fn material() -> Value {
    json!([{"youngs_modulus": YOUNG, "modulus_unit": "Pa", "poissons_ratio": RATIO, "law": "elastic"}])
}

fn asked(norm: &str, aim: Option<f64>) -> (Asked, String) {
    let asked = json!({"analysis": {"kind": "mesh_error", "norm": norm}, "aim": aim});
    (
        serde_json::from_value(asked.clone()).unwrap(),
        asked.to_string(),
    )
}

fn found(run: &Opened, norm: &str) -> Found {
    let (asked, text) = asked(norm, None);
    step(run, &asked, &text, 0).unwrap()
}

/// A little uneven inside, with flat sides.
fn uneven([x, y, z]: Vector) -> Vector {
    let inner = 0.35 * x * (1. - x) * y * (1. - y) * z * (1. - z) * 8.;
    [x + inner, y - 0.8 * inner, z + 0.6 * inner]
}

fn is_outside(x: Vector) -> bool {
    x.iter().any(|x| x.abs() < 1e-9 || (x - 1.).abs() < 1e-9)
}

/// For a kind of element, the points at which it is solved and those whose stress is kept.
fn effectivity(kind: u8, solved: usize, stored: usize, n: usize) -> (f64, f64) {
    let block = Block::new(kind, [n; 3], [1.; 3]).moved(uneven);
    let known: Vec<_> = block.places.iter().map(|x| [is_outside(*x); 3]).collect();
    let start = block.places.iter().zip(&known);
    let start = start
        .map(|(x, known)| if known[0] { truth(*x).0 } else { [0.; 3] })
        .collect();
    let by = solve(&block, &known, start, load, solved);
    let (stress, error) = solution(&block, &by, stored, |x| stress_of(truth(x).1), 1);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = material();
    run.step().field("stress", "Pa", stress);
    let estimate = found(&run.open(), "energy");
    (estimate.error / error, error)
}

/// The estimate divided by the true error in the energy norm, with a stress that is smooth.
#[test]
fn the_estimate_is_near_the_true_error() {
    let mut worst: Vec<(u8, usize)> = Vec::new();
    for (kind, solved, stored, n, most) in [
        (12, 8, 8, 4, 0.05),
        (12, 8, 1, 4, 0.05),
        (10, 1, 1, 4, 0.05),
        (25, 27, 27, 2, 0.12),
        // Between these points the stress of the elements is not known, and they are its best ones.
        (25, 27, 8, 3, 0.4),
        (24, 4, 4, 2, 0.08),
        (13, 6, 6, 4, 0.1),
    ] {
        let (found, _) = effectivity(kind, solved, stored, n);
        println!("type {kind}, {stored} points, {n} elements along an edge: {found}");
        worst.extend(((found - 1.).abs() >= most).then_some((kind, stored)));
    }
    assert!(worst.is_empty(), "{worst:?}");
}

/// `cargo test --release --lib the_estimate_on_finer_meshes -- --ignored --nocapture` prints how the
/// estimate goes to the true error.
#[test]
#[ignore = "takes long and measures only"]
fn the_estimate_on_finer_meshes() {
    for (kind, solved, stored, ns) in [
        (12, 8, 8, [4, 8, 16]),
        (12, 8, 1, [4, 8, 16]),
        (10, 1, 1, [4, 8, 16]),
        (25, 27, 27, [2, 4, 8]),
        (25, 27, 8, [2, 4, 8]),
        (25, 8, 8, [2, 4, 8]),
        (24, 4, 4, [2, 4, 8]),
        (13, 6, 6, [4, 8, 16]),
    ] {
        let all = ns.map(|n| effectivity(kind, solved, stored, n));
        println!("type {kind}, {stored} points, {ns:?} elements along an edge: {all:?}");
    }
}

/// The displacement and the stress around the tip of a crack in plane strain, for K = 1. The crack goes
/// from the tip at x = y = 0.5 to x = 0; `side` tells its two faces apart.
fn around_a_tip([x, y, _]: Vector, side: f64) -> (Vector, [f64; 6]) {
    let (x, y) = (x - 0.5, y - 0.5);
    let r = x.hypot(y);
    let angle = if y.abs() < 1e-12 && x < 0. {
        side * std::f64::consts::PI
    } else {
        y.atan2(x)
    };
    let (sine, cosine) = (0.5 * angle).sin_cos();
    let first = (r / std::f64::consts::TAU).sqrt() * (1. + RATIO) / YOUNG;
    let kappa = 3. - 4. * RATIO;
    let by = [
        first * cosine * (kappa - 1. + 2. * sine * sine),
        first * sine * (kappa + 1. - 2. * cosine * cosine),
        0.,
    ];
    let size = cosine / (std::f64::consts::TAU * r).sqrt();
    let (more, shear) = (1.5 * angle).sin_cos();
    let (xx, yy) = (size * (1. - sine * more), size * (1. + sine * more));
    (by, [xx, yy, RATIO * (xx + yy), size * sine * shear, 0., 0.])
}

/// `cargo test --release --lib the_estimate_at_a_crack_tip -- --ignored --nocapture`: the estimate by the
/// true error where the stress has no limit.
#[test]
#[ignore = "takes long and measures only"]
fn the_estimate_at_a_crack_tip() {
    for (kind, points) in [(12, 8), (25, 27)] {
        for n in [10, 20, 40] {
            let block = super::compare::cracked(kind, n);
            let mut side = vec![0_f64; block.places.len()];
            for (element, nodes) in block.elements.iter().enumerate() {
                let up = (block.middle(element)[1] - 0.5).signum();
                nodes.iter().for_each(|node| side[*node as usize] += up);
            }
            let is_end = |x: f64| x.abs() < 1e-9 || (x - 1.).abs() < 1e-9;
            let of_node = |node: usize| {
                let place = block.places[node];
                let given = is_end(place[0]) || is_end(place[1]);
                let by = around_a_tip(place, side[node].signum()).0;
                ([given, given, true], if given { by } else { [0.; 3] })
            };
            let (known, start): (Vec<_>, Vec<_>) = (0..block.places.len()).map(of_node).unzip();
            let by = solve(&block, &known, start, |_| [0.; 3], points);
            let truth = |x| around_a_tip(x, 1.).1;
            let (stress, error) = solution(&block, &by, points, truth, 6);
            let mut run = Run::new(&block, "static");
            run.index["mesh"]["materials"] = material();
            run.step().field("stress", "Pa", stress);
            let own = found(&run.open(), "energy");
            println!(
                "type {kind}, {n} elements along an edge: {} of the true error, which is {} % of the stress; the \
                 estimate says {} %",
                own.error / error,
                100. * error / own.stress,
                own.relative.unwrap()
            );
        }
    }
}

/// Two halves along x with a jump of the stress between them.
fn halves() -> (Block, Run) {
    let block = Block::new(12, [4, 2, 2], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    let stress = |[x, y, _]: Vector| {
        let own = if x < 1. {
            100. + 20. * y
        } else {
            300. - 10. * x
        };
        vec![own, 0., 0., 0., 0., 0.]
    };
    run.step()
        .field("stress", "MPa", block.at_points(8, stress));
    run.index["mesh"]["length_unit"] = "mm".into();
    run.index["mesh"]["materials"] = json!([{"youngs_modulus": 200, "modulus_unit": "GPa", "poissons_ratio": 0.3, "law": "elastic"}]);
    (block, run)
}

#[test]
fn a_jump_between_regions_is_no_error() {
    let (block, mut run) = halves();
    let smooth = found(&run.open(), "energy");
    assert!(smooth.relative.unwrap() > 5., "{:?}", smooth.relative);
    assert!(smooth
        .doubts
        .iter()
        .any(|text| text.contains("names no regions")));
    // Half of the error lies beside the jump.
    let x = smooth.largest.rows[0].values[1].unwrap();
    assert!((x - 1.).abs() < 0.3, "{x}");

    let regions = (0..16)
        .map(|n| i32::from(block.middle(n)[0] > 1.))
        .collect();
    let constants = json!({"youngs_modulus": 200, "modulus_unit": "GPa", "poissons_ratio": 0.3,
        "law": "elastic"});
    let mut all = [constants.clone(), constants];
    (0..2).for_each(|n| all[n]["region"] = n.into());
    run.regions(regions, json!(all));
    let own = found(&run.open(), "energy");
    assert!(own.relative.unwrap() < 1e-6, "{:?}", own.relative);
    assert!(!own
        .doubts
        .iter()
        .any(|text| text.contains("names no regions")));
    assert!(own.doubts.iter().any(|text| text.contains("not a bound")));
}

#[test]
fn the_norms_have_the_units_of_the_si() {
    let block = Block::new(24, [2, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["length_unit"] = "mm".into();
    let stress = block.at_points(4, |_| vec![100., 0., 0., 0., 0., 0.]);
    run.step().field("stress", "MPa", stress);
    // Without constants the plain norm is there all the same.
    let energy = json!({"analysis": {"kind": "mesh_error", "norm": "energy"}});
    let facts = run.facts(energy.clone());
    assert!(facts.analyses[0].missing[0].contains("The plain norm needs no constants"));
    assert!(facts
        .asks
        .iter()
        .any(|ask| ask.label == "Law" && ask.is_needed));
    let plain = found(&run.open(), "plain");
    near(&[plain.stress], &[1e8 * 2e-9_f64.sqrt()], 1e-9);
    assert_eq!(plain.unit.as_deref(), Some("Pa·√(m³)"));
    assert!(plain
        .doubts
        .iter()
        .any(|text| text.contains("not an energy")));

    run.index["mesh"]["materials"] = json!([{"youngs_modulus": 200, "modulus_unit": "GPa", "poissons_ratio": 0.3, "law": "von_mises"}]);
    let own = found(&run.open(), "energy");
    // σ²/E times the volume.
    near(&[own.stress], &[(1e16 / 2e11 * 2e-9_f64).sqrt()], 1e-9);
    assert_eq!(own.unit.as_deref(), Some("√J"));
    assert!(own.error < 1e-9 * own.stress);
    assert!(own
        .doubts
        .iter()
        .any(|text| text.contains("flow plastically")));

    let table = run.ask(energy).unwrap();
    assert_eq!(table.status, Status::Estimate);
    near(&[table.rows[0].values[2].unwrap()], &[own.stress], 1e-12);
    assert!(table.rows[0].values[0].unwrap() < 1e-6);
}

#[test]
fn a_cauchy_stress_counts_over_the_deformed_body() {
    let block = Block::new(12, [2; 3], [1.; 3]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = material();
    let stress = block.at_points(8, |_| vec![10., 0., 0., 0., 0., 0.]);
    run.step().field("stress", "Pa", stress);
    run.change("stress", "measure", "Cauchy".into());
    let question = json!({"analysis": {"kind": "mesh_error", "norm": "energy"}});
    assert!(run.facts(question).analyses[0].missing[0].contains("displacement"));
    run.field("displacement", "m", block.at_nodes(|[x, ..]| [x, 0., 0.]));
    near(
        &[found(&run.open(), "energy").stress],
        &[(100. / YOUNG * 2.).sqrt()],
        1e-12,
    );
}

#[test]
fn eroded_elements_and_damaged_ones_have_no_error() {
    let block = Block::new(12, [4, 1, 1], [4., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = material();
    let mut stress = block.at_points(8, |[x, ..]| vec![x * x, 0., 0., 0., 0., 0.]);
    stress[0] = f64::NAN;
    run.step()
        .field("stress", "Pa", stress)
        .erode(vec![false, false, false, true]);
    let run = run.open();
    let own = found(&run, "energy");
    assert_eq!(own.elements, 1);
    assert!(
        own.doubts
            .iter()
            .any(|text| text.starts_with("2 elements have no number")),
        "{:?}",
        own.doubts
    );
    assert!(own
        .notes
        .iter()
        .any(|text| text == "1 eroded elements take no part."));
}

#[test]
fn the_picture_and_a_click_have_the_error_of_the_element() {
    let (_, run) = halves();
    let run = run.open();
    let (asked, text) = asked("energy", Some(2.));
    let own = step(&run, &asked, &text, 0).unwrap();
    let all: Vec<[f32; 2]> = (0..16)
        .map(|n| at(&run, &asked, &text, 0, n).unwrap().map(Option::unwrap))
        .collect();
    let sum: f64 = all.iter().map(|[error, _]| f64::from(*error).powi(2)).sum();
    near(&[sum.sqrt()], &[own.error], 1e-6);
    // Elements that are divided so have the wanted error together.
    let whole = own.error.powi(2) + own.stress.powi(2);
    let wanted = all
        .iter()
        .map(|[error, finer]| f64::from(error / finer).powi(2))
        .sum::<f64>();
    near(&[(wanted / whole).sqrt()], &[0.02], 1e-6);
    assert_eq!(
        own.too_large,
        all.iter().filter(|[_, finer]| *finer > 1.).count()
    );
    let wanted = Wanted {
        step: 0,
        field: "stress".into(),
        reduce: Reduce::Component(0),
        layer: None,
        cut: None,
        without_eroded: false,
        recovered: false,
        over: Over::Mean,
    };
    for (shown, place) in [(Shown::Error, 0), (Shown::Finer, 1)] {
        let bytes = numbers(&run, &asked, &text, shown, &wanted).unwrap();
        let real: Vec<f32> = bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let owner = &run.outer_surface().unwrap().owner;
        assert_eq!(real.len(), 5 + 4 * owner.len());
        assert!(owner
            .iter()
            .enumerate()
            .all(|(n, e)| real[5 + 4 * n] == all[*e as usize][place]));
        let most = all.iter().map(|one| one[place]).fold(0., f32::max);
        assert_eq!(real[3], most);
    }
    let (wrong, text) = super::mesh_error::asked("energy", Some(0.));
    assert!(step(&run, &wrong, &text, 0)
        .unwrap_err()
        .contains("above 0"));
}

#[test]
fn without_recovery_the_reason_is_named() {
    let block = Block::new(12, [1; 3], [1.; 3]);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, |_| vec![1.; 6]));
    run.index["mesh"]["cells"][0]["point_order"] = "mine".into();
    let question = json!({"analysis": {"kind": "mesh_error", "norm": "plain"}});
    let why = run.facts(question.clone()).analyses[0].missing[0].clone();
    assert!(why.contains("Studio does not know"), "{why}");
    assert!(run.ask(question).is_err());
    let given = json!({"analysis": {"kind": "mesh_error", "norm": "plain"},
        "given": {"corrected_order": "hex8-gauss-2x2x2-x-first"}});
    assert!(run.facts(given.clone()).analyses[0].missing.is_empty());
    assert!(run.ask(given).unwrap().rows[0].values[0].unwrap() < 1e-6);
}

#[test]
fn what_was_typed_and_the_fault_of_eight_points_stand_with_the_doubts() {
    for (kind, points, is_there) in [(25, 8, true), (25, 27, false), (12, 8, false)] {
        let block = Block::new(kind, [2; 3], [1.; 3]);
        let mut run = Run::new(&block, "static");
        run.step()
            .field("stress", "Pa", block.at_points(points, |x| vec![x[0]; 6]));
        let asked = json!({"analysis": {"kind": "mesh_error", "norm": "energy"},
            "given": {"materials": material()}});
        let text = asked.to_string();
        let asked: Asked = serde_json::from_value(asked).unwrap();
        let doubts = step(&run.open(), &asked, &text, 0)
            .unwrap()
            .doubts
            .join(" ");
        assert_eq!(doubts.contains("a fifth to a quarter too large"), is_there);
        assert!(doubts.contains("From the user, not from the run: Young's modulus"));
    }
}

/// The answers that a run needs which names its regions and their constants, but no unit.
#[test]
fn constants_of_the_regions_and_one_answer_give_an_energy() {
    let (block, mut run) = halves();
    for key in ["length_unit", "materials"] {
        run.index["mesh"][key] = Value::Null;
    }
    run.change("stress", "unit", Value::Null);
    let first = (0..16).map(|n| i32::from(block.middle(n)[0] > 1.) + 1);
    run.regions(first.collect(), Value::Null);
    let region = |id: i32, name: &str| json!({"id": id, "name": name, "kind": "elastic", "model": "Elastic", "E": 200e3, "nu": 0.3});
    run.index["regions"] = json!([region(1, "steel"), region(2, "rim")]);
    let question = |given: Value| json!({"analysis": {"kind": "mesh_error", "norm": "energy"}, "given": given});
    let facts = run.facts(question(json!({})));
    let labels: Vec<_> = facts.asks.iter().map(|ask| &*ask.label).collect();
    assert_eq!(
        labels,
        ["Units of the run", "Order of the integration points"]
    );
    assert!(!facts.asks[1].is_needed);
    assert!(facts.analyses[0].missing.is_empty());
    let of = |given: Value| run.ask(question(given)).unwrap();
    let table = of(json!({"units": "mm, t, s"}));
    assert_eq!(table.columns[1].unit.as_deref(), Some("√J"));
    // The same as with every unit in the index.
    let (_, named) = halves();
    let mut all = named;
    let first = (0..16).map(|n| i32::from(block.middle(n)[0] > 1.));
    let constants = json!({"youngs_modulus": 200, "modulus_unit": "GPa", "poissons_ratio": 0.3, "law": "elastic"});
    let mut each = [constants.clone(), constants];
    (0..2).for_each(|n| each[n]["region"] = n.into());
    all.regions(first.collect(), json!(each));
    let wanted = found(&all.open(), "energy");
    near(&[table.rows[0].values[2].unwrap()], &[wanted.stress], 1e-9);
    assert!(table
        .reasons
        .iter()
        .any(|why| why.contains("the run uses mm, t, s")));
    assert_eq!(of(json!({})).columns[1].unit, None);

    // An answer that only another analysis needs is no reason here.
    let more = json!({"units": "mm, t, s", "materials": [{"region": 1, "density": 7.8e-9, "density_unit": "t/mm3"}]});
    assert!(!of(more).reasons.iter().any(|why| why.contains("density")));

    // Elements without a region have no constants, and the question names them so.
    let first = (0..16).map(|n| if block.middle(n)[0] > 1. { 2 } else { -1 });
    run.regions(first.collect(), Value::Null);
    let facts = run.facts(question(json!({})));
    assert!(facts.analyses[0].missing[0].contains("the elements without a region"));
    let labels: Vec<_> = facts.asks.iter().map(|ask| &*ask.label).collect();
    assert!(
        labels.contains(&"Law of the elements without a region"),
        "{labels:?}"
    );
}

#[test]
fn the_question_for_the_measure_speaks_of_the_error() {
    let block = Block::new(12, [1; 3], [1.; 3]);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, |_| vec![1.; 6]));
    run.change("stress", "measure", Value::Null);
    let question = json!({"analysis": {"kind": "mesh_error", "norm": "plain"}});
    let asks = run.facts(question).asks;
    let ask = asks
        .iter()
        .find(|ask| ask.label.starts_with("Which stress is"));
    assert_eq!(
        ask.unwrap().about,
        "With a wrong answer the error is wrong."
    );
}
