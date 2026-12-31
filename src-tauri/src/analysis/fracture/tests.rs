pub mod mesh;

use self::mesh::{around_tip, gradients, Block, Model, HEXAHEDRA, KINDS};
use super::*;
use crate::analysis::body::cross;

pub const STEEL: Material = Material {
    young: 200.,
    poisson: 0.3,
    is_plane_stress: false,
};
const MIXED: [f64; 3] = [1., 0.5, 0.3];
/// The sides of the block pull on the ends of the front in mode III, so J holds inside only.
const PLANE: [f64; 3] = [1., 0.5, 0.];

fn around(block: Block, k: [f64; 3]) -> Model {
    block.with(&STEEL, |x| (x, around_tip(&STEEL, k, x)))
}

fn of(model: &Model, rings: usize) -> Fracture {
    fracture(
        &model.body,
        &model.step(),
        &model.crack,
        Some(&STEEL),
        rings,
    )
    .unwrap()
}

fn run(block: Block, k: [f64; 3], rings: usize) -> Fracture {
    of(&around(block, k), rings)
}

fn is_near(found: f64, truth: f64, by: f64) -> bool {
    (found - truth).abs() <= by
}

/// The largest difference between stress intensity factors.
fn off(found: Option<[f64; 3]>, truth: [f64; 3]) -> f64 {
    let found = found.expect("the material is elastic");
    let each = found.iter().zip(truth).map(|(a, b)| (a - b).abs());
    each.fold(0., f64::max)
}

fn doubts(found: &Fracture, text: &str) -> bool {
    found.doubts.iter().any(|doubt| doubt.text.contains(text))
}

fn refusal(model: &Model, change: impl Fn(&mut Crack)) -> String {
    let mut crack = model.crack.clone();
    change(&mut crack);
    fracture(&model.body, &model.step(), &crack, Some(&STEEL), 3).unwrap_err()
}

#[test]
fn exact_fields_give_their_factors_in_all_elements() {
    for (kind, points) in KINDS {
        // For J and K of the mean along the front, and for K at single nodes.
        let (most, at_node) = match kind {
            25 => (0.0003, 0.005),
            24 => (0.0015, 0.005),
            _ => (0.0085, 0.025),
        };
        for uneven in [0., 0.3] {
            for k in [[1., 0., 0.], [0., -1., 0.], [0., 0., 1.], MIXED] {
                let block = Block {
                    kind,
                    points,
                    uneven,
                    side: 5,
                    ahead: 5,
                    behind: 5,
                    along: 3,
                    ..HEXAHEDRA
                };
                let found = run(block, k, 4);
                let (most, at_node) = match uneven > 0. {
                    true => (most + 0.008, at_node + 0.018),
                    false => (most, at_node),
                };
                let j = STEEL.j_of(k);
                assert_eq!(found.trusted, 2..4);
                assert!(
                    is_near(found.value.j / j, 1., most),
                    "{kind} {points} {uneven} {k:?} {:?}",
                    found.value
                );
                assert!(
                    off(found.value.k, k) < most,
                    "{kind} {points} {uneven} {k:?} {:?}",
                    found.value
                );
                assert!(
                    k[2] != 0. || is_near(found.value.j_from_k.unwrap() / j, 1., 4. * most),
                    "{kind} {points} {uneven} {k:?} {:?}",
                    found.value
                );
                assert!(found.ring_dependence.unwrap() < 0.04);
                for node in &found.nodes {
                    assert!(off(node.k_from_opening, k) < 1e-9);
                    if k[2] == 0. {
                        assert!(
                            off(node.value.k, k) < at_node,
                            "{kind} {points} {uneven} {k:?} {:?}",
                            node.value
                        );
                        assert!(
                            is_near(node.value.j / j, 1., 2.5 * at_node),
                            "{kind} {points} {uneven} {k:?} {:?}",
                            node.value
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn the_error_falls_with_smaller_elements() {
    // The field has no length of its own, so twice the rings are elements of half the size.
    let block = Block {
        side: 9,
        ahead: 9,
        behind: 9,
        along: 1,
        ..HEXAHEDRA
    };
    for (kind, points) in [(12, 8), (12, 1), (13, 6)] {
        let found = run(
            Block {
                kind,
                points,
                ..block
            },
            PLANE,
            8,
        );
        let error = |ring: usize| (found.average[ring - 1].j / STEEL.j_of(PLANE) - 1.).abs();
        assert!(
            error(4) < 0.4 * error(2) || error(2) < 0.004,
            "{kind} {points}"
        );
        assert!(
            error(8) < 0.5 * error(4) && error(8) < 0.0015,
            "{kind} {points}"
        );
    }
}

/// One place in the body has one answer, whatever the units, the axes and the origin.
#[test]
fn units_axes_and_origin_do_not_matter() {
    let block = Block {
        uneven: 0.2,
        along: 2,
        ..HEXAHEDRA
    };
    let plain = run(block, MIXED, 4);
    // A turn about (1, 2, 2) / 3 by 90 degrees.
    let turn = |[x, y, z]: Vector| {
        let axis = [1. / 3., 2. / 3., 2. / 3.];
        let along = dot(axis, [x, y, z]);
        let across = cross(axis, [x, y, z]);
        [0, 1, 2].map(|i| along * axis[i] + across[i])
    };
    // From millimetre and gigapascal to metre and pascal.
    let steel = Material {
        young: 200e9,
        ..STEEL
    };
    let moved = block.with(&steel, |x| {
        let place = turn(x.map(|x| 1e-3 * x));
        let displacement = turn(around_tip(&STEEL, MIXED, x).map(|u| 1e-3 * u));
        (
            [place[0] + 40., place[1] - 70., place[2] + 5.],
            displacement,
        )
    });
    let moved = fracture(&moved.body, &moved.step(), &moved.crack, Some(&steel), 4).unwrap();
    assert!(is_near(moved.value.j / (1e6 * plain.value.j), 1., 1e-8));
    let to_metres = 1e9 * 1e-3_f64.sqrt();
    let k = moved.value.k.unwrap().map(|k| k / to_metres);
    assert!(off(plain.value.k, k) < 1e-8);
    for (a, b) in moved.nodes.iter().zip(&plain.nodes) {
        assert!(off(b.value.k, a.value.k.unwrap().map(|k| k / to_metres)) < 1e-8);
        assert!(length(minus(a.axes[0], turn(b.axes[0]))) < 1e-9);
    }
}

#[test]
fn the_other_normal_changes_the_sign_of_mode_two_only() {
    let model = around(
        Block {
            along: 2,
            ..HEXAHEDRA
        },
        MIXED,
    );
    let mut crack = model.crack.clone();
    crack.normal = crack.normal.map(|x| -3. * x);
    crack.front.reverse();
    let one = of(&model, 3).value;
    let other = fracture(&model.body, &model.step(), &crack, Some(&STEEL), 3).unwrap();
    let [first, second, third] = one.k.unwrap();
    assert!(off(other.value.k, [first, -second, third]) < 1e-12);
    assert!(is_near(other.value.j, one.j, 1e-12));
}

#[test]
fn a_half_model_gives_the_same_as_the_whole() {
    for (kind, points) in [(12, 8), (25, 8)] {
        let whole = Block {
            kind,
            points,
            along: 2,
            ..HEXAHEDRA
        };
        let one = run(whole, [2., 0., 0.], 5);
        let model = around(
            Block {
                is_half: true,
                ..whole
            },
            [2., 0., 0.],
        );
        let half = of(&model, 5);
        assert!(is_near(half.value.j / one.value.j, 1., 1e-12));
        assert!(off(half.value.k, one.value.k.unwrap()) < 1e-12);
        assert!(is_near(
            half.value.t_stress.unwrap(),
            one.value.t_stress.unwrap(),
            1e-12
        ));
        assert!(off(half.nodes[1].k_from_opening, [2., 0., 0.]) < 1e-9);
        assert_eq!(half.nodes[1].axes, one.nodes[1].axes);
        // The growth is asked for only where the displacement does not show it.
        let still = vec![[0.; 3]; model.displacement.len()];
        let step = Step {
            displacement: &still,
            ..model.step()
        };
        let ask = |growth| {
            let crack = Crack {
                growth,
                ..model.crack.clone()
            };
            fracture(&model.body, &step, &crack, Some(&STEEL), 3)
        };
        assert!(ask(None).unwrap_err().contains("direction of growth"));
        let told = ask(Some(vec![[1., 0., 0.]; 3])).unwrap();
        assert_eq!(told.nodes[0].axes, one.nodes[0].axes);
    }
}

/// The normal of a half model may point into the body or out of it.
#[test]
fn a_half_model_opens_for_both_signs_of_the_normal() {
    let block = Block {
        is_half: true,
        along: 1,
        ..HEXAHEDRA
    };
    for k in [2., -2.] {
        let mut model = around(block, [k, 0., 0.]);
        for _ in 0..2 {
            let found = of(&model, 4);
            assert!(off(found.nodes[0].k_from_opening, [k, 0., 0.]) < 1e-9);
            assert!(off(found.value.k, [k, 0., 0.]) < 0.02);
            assert_eq!(doubts(&found, "overlap"), k < 0., "{:?}", found.doubts);
            assert_eq!(found.nodes[0].axes[1], [0., 1., 0.]);
            model.crack.normal = [0., -1., 0.];
        }
    }
}

/// In a half model only the displacement shows where the crack ends.
#[test]
fn rings_of_a_half_model_stop_at_another_end_of_the_crack() {
    let block = Block {
        is_half: true,
        along: 1,
        ..HEXAHEDRA
    };
    for (place, up, text) in [
        (-4, 0., "Ring 5 reaches a place where the crack is shut"),
        (
            5,
            0.01,
            "Ring 5 reaches another crack in the symmetry plane",
        ),
    ] {
        let mut model = around(block, [1., 0., 0.]);
        for along in 0..2 {
            let node = model.nodes[&([place, 0, along], false)];
            model.displacement[node as usize][1] = up;
        }
        let found = of(&model, 7);
        assert_eq!(found.average.len(), 4, "{:?}", found.notes);
        assert!(found.notes[0].starts_with(text), "{:?}", found.notes);
    }
}

/// The plane ahead of the crack must hold within one percent of the opening behind it.
#[test]
fn a_symmetry_plane_that_moves_is_refused() {
    let block = Block {
        is_half: true,
        along: 1,
        ..HEXAHEDRA
    };
    for (part, holds) in [(0.009, true), (0.011, false)] {
        let mut model = around(block, [1., 0., 0.]);
        for along in 0..2 {
            let [behind, ahead] = [-1, 1].map(|x| model.nodes[&([x, 0, along], false)] as usize);
            model.displacement[ahead][1] = part * model.displacement[behind][1];
        }
        let found = fracture(&model.body, &model.step(), &model.crack, Some(&STEEL), 3);
        assert_eq!(found.is_ok(), holds, "{part}");
    }
}

/// Around a small tube at a round front, the field is that of a straight one with the factors of the place.
#[test]
fn modes_that_cancel_along_the_front_are_named() {
    let around = 48;
    let block = Block {
        along: around,
        is_closed: true,
        behind: 4,
        ahead: 4,
        side: 4,
        ..HEXAHEDRA
    };
    let factors = |z: f64| {
        let (sin, cos) = (std::f64::consts::TAU * z / f64::from(around)).sin_cos();
        [1.1, 1.3 * cos, 0.9 * sin]
    };
    let ask = |factors: &dyn Fn(f64) -> [f64; 3]| {
        let model = block.with(&STEEL, |[x, y, z]| {
            let h = 0.01;
            let (sin, cos) = (std::f64::consts::TAU * z / f64::from(around)).sin_cos();
            let [u, v, w] = around_tip(&STEEL, factors(z), [h * x, h * y, 0.]);
            // The growth is outward and the normal is up, so the way along the front is clockwise.
            (
                [(1. + h * x) * cos, (1. + h * x) * sin, h * y],
                [u * cos + w * sin, u * sin - w * cos, v],
            )
        });
        of(&model, 4)
    };
    let found = ask(&factors);
    let mean = found.value.k.unwrap();
    assert!(mean[1].abs() < 0.01 && mean[2].abs() < 0.01, "{mean:?}");
    let largest = found.largest_k.unwrap();
    for (largest, truth) in largest.iter().zip([1.1, 1.3, 0.9]) {
        assert!(is_near(largest.value.abs(), truth, 0.05), "{largest:?}");
    }
    let place = found.nodes[largest[1].at].place;
    assert!(is_near(place[0].abs(), 1., 1e-9), "{place:?}");
    let doubt = found
        .doubts
        .iter()
        .find(|doubt| doubt.text.contains("does not stand for all"));
    let doubt = doubt.expect("the mean hides two modes");
    assert!(
        doubt.text.contains("KII is")
            && doubt.text.contains("KIII is")
            && !doubt.text.contains("KI is")
    );
    let even = ask(&|_| [1.1, 0.5, 0.]);
    assert!(
        !doubts(&even, "does not stand for all"),
        "{:?}",
        even.doubts
    );
    assert!(is_near(even.largest_j.value / even.value.j, 1., 0.01));
    // J of KI alone rises to 1.17 and 1.06 of its mean.
    for (part, is_named) in [(0.09, true), (0.03, false)] {
        let found = ask(&|z| [1. + part * factors(z)[1] / 1.3, 0., 0.]);
        assert_eq!(
            doubts(&found, "all of it: J is"),
            is_named,
            "{part} {:?}",
            found.doubts
        );
    }
}

/// Each limit has a case on both of its sides.
#[test]
fn factors_are_given_only_within_their_limits() {
    let block = Block {
        along: 1,
        ..HEXAHEDRA
    };
    // The largest gradient of the displacement, outside of the elements at the front.
    let model = around(block, [1., 0., 0.]);
    let all = gradients(&model.body, &model.displacement);
    let elements = model.body.groups[0].nodes.chunks(8).zip(all.chunks(8));
    let largest = elements
        .filter(|(nodes, _)| !nodes.iter().any(|node| model.crack.front.contains(node)))
        .flat_map(|(_, points)| points)
        .map(|h| h.iter().map(|row| dot(*row, *row)).sum::<f64>().sqrt())
        .fold(0., f64::max);
    for (gradient, has_k) in [(0.0098, true), (0.0102, false)] {
        let model = around(block, [gradient / largest, 0., 0.]);
        let step = Step {
            stress: Stress::Cauchy(&model.stress),
            ..model.step()
        };
        let found = fracture(&model.body, &step, &model.crack, Some(&STEEL), 4).unwrap();
        assert_eq!(found.value.k.is_some(), has_k, "{gradient}");
    }

    // A crack along a parabola. Seen from its end at the front, it leaves its plane by about three times
    // the factor at the fourth ring.
    for (factor, has_k) in [(0.015, true), (0.018, false)] {
        let model = block.with(&STEEL, |[x, y, z]| {
            let up = y + factor * x.min(0.).powi(2);
            // Zero with a sign is the lower face of the crack.
            ([x, up, z], around_tip(&STEEL, PLANE, [x, y, z]))
        });
        let found = of(&model, 4);
        assert_eq!(found.value.k.is_some(), has_k, "{factor}");
        assert!(
            has_k
                || found
                    .notes
                    .iter()
                    .any(|note| note.contains("crack is not plane"))
        );
    }

    // Turns of 9.7 and 10.3 degrees.
    for (steps, is_named) in [(37, false), (35, true)] {
        let block = Block {
            along: steps,
            is_closed: true,
            behind: 3,
            ahead: 3,
            side: 3,
            ..HEXAHEDRA
        };
        let found = of(&block.with(&STEEL, |x| penny_field(x, 0.05, steps)), 3);
        assert_eq!(doubts(&found, "The front turns by up to 10"), is_named);
    }

    // The energy sets J but not K.
    let model = around(block, [1., 0., 0.]);
    let mut sides = [false; 2];
    for part in [1.06, 1.075] {
        let energy = model
            .stress
            .iter()
            .map(|s| part * STEEL.energy(&matrix(*s)));
        let energy: Vec<f64> = energy.collect();
        let step = Step {
            energy: Some(&energy),
            ..model.step()
        };
        let found = fracture(&model.body, &step, &model.crack, Some(&STEEL), 4).unwrap();
        let (j, from_k) = (found.value.j, found.value.j_from_k.unwrap());
        let gap = (j - from_k).abs() / j.max(from_k);
        assert_eq!(doubts(&found, "J from K differs"), gap > 0.01, "{gap}");
        sides[usize::from(gap > 0.01)] |= (0.008..0.012).contains(&gap);
    }
    assert_eq!(sides, [true, true]);
}

/// The elements around a ring that is wider than the radius of the front lie on its other side too.
#[test]
fn rings_stop_at_the_radius_of_the_front() {
    let block = Block {
        along: 24,
        is_closed: true,
        behind: 4,
        ahead: 6,
        side: 6,
        ..HEXAHEDRA
    };
    // The corner of the fourth ring is at 4 sqrt(2) elements.
    for (size, rings) in [(0.17, 4), (0.2, 3)] {
        let found = of(&block.with(&STEEL, |x| penny_field(x, size, 24)), 6);
        assert_eq!(found.average.len(), rings, "{:?}", found.notes);
        assert_eq!(
            found.notes[0].starts_with("Ring 4 reaches beyond the radius"),
            rings == 3
        );
    }
}

/// A solver with the mass at the nodes balances the forces of any movement with that mass. Between the
/// nodes the acceleration is then rough.
#[test]
fn a_run_with_the_mass_at_its_nodes_is_in_balance() {
    let density = 3.;
    let mut model = around(
        Block {
            along: 2,
            ..HEXAHEDRA
        },
        PLANE,
    );
    // A short wave.
    for (at, u) in model.displacement.iter_mut().enumerate() {
        u[1] += 2e-4 * (at as f64 * 1.7).sin();
    }
    let group = &model.body.groups[0];
    let states = gradients(&model.body, &model.displacement);
    let nodes = model.body.places.len();
    let (mut force, mut mass) = (vec![[0.; 3]; nodes], vec![0.; nodes]);
    for (own, gradients) in group.nodes.chunks(8).zip(states.chunks(8)) {
        let places: Vec<Vector> = own.iter().map(|n| model.body.places[*n as usize]).collect();
        for (point, gradient) in group.rule.points.iter().zip(gradients) {
            let at = crate::analysis::body::AtPoint::new(group.element, point, &places).unwrap();
            let stress = STEEL.stress(gradient);
            for (corner, node) in own.iter().enumerate() {
                let push = stress.map(|row| dot(row, at.slopes[corner]));
                let node = *node as usize;
                force[node] = plus_times(force[node], at.volume, push);
                mass[node] += at.volume * density * at.shape[corner];
            }
        }
    }
    let acceleration: Vec<Vector> = force
        .iter()
        .zip(&mass)
        .map(|(force, mass)| force.map(|x| -x / mass))
        .collect();
    model.stress = states
        .iter()
        .map(|gradient| {
            let s = STEEL.stress(gradient);
            [s[0][0], s[1][1], s[2][2], s[0][1], s[0][2], s[1][2]]
        })
        .collect();
    let by = |acceleration: &[Vector]| {
        let step = Step {
            motion: Motion::Dynamic {
                density,
                acceleration,
            },
            ..model.step()
        };
        fracture(&model.body, &step, &model.crack, Some(&STEEL), 5).unwrap()
    };
    let found = by(&acceleration);
    assert!(found.free_force < 1e-9, "{}", found.free_force);
    assert!(!doubts(&found, "free nodes"));
    // The wrong acceleration is still seen, and inertia is not named as missing.
    let wrong = by(&vec![[0.; 3]; nodes]);
    assert!(wrong.free_force > 0.01);
    assert!(doubts(&wrong, "free nodes") && !doubts(&wrong, "inertia"));
    assert!(doubts(&of(&model, 5), "contact, inertia,"));
}

/// Tetrahedra have triangles with all corners on a curved front, which is an edge too many.
#[test]
fn a_half_model_with_a_curved_front_is_put_in_order() {
    for kind in [10, 12] {
        let block = Block {
            kind,
            points: if kind == 10 { 1 } else { 8 },
            along: 24,
            is_closed: true,
            is_half: true,
            ..HEXAHEDRA
        };
        let model = block.with(&STEEL, |x| penny_field(x, 0.05, 24));
        let half = of(&model, 3);
        let whole = Block {
            is_half: false,
            ..block
        }
        .with(&STEEL, |x| penny_field(x, 0.05, 24));
        let whole = of(&whole, 3);
        assert!(half.is_closed && half.nodes.len() == 24);
        assert!(
            is_near(
                half.value.j / whole.value.j,
                1.,
                if kind == 10 { 0.02 } else { 1e-9 }
            ),
            "{kind}"
        );
    }
}

/// Uniform stresses in the direction of growth and along the front.
#[test]
fn the_t_stress_is_found_beside_the_factors() {
    let (t, strain) = (0.7, 0.002);
    for (kind, points) in [(12, 8), (25, 8), (24, 4)] {
        let model = Block {
            kind,
            points,
            along: 2,
            ..HEXAHEDRA
        }
        .with(&STEEL, |x| {
            let along = STEEL.young * strain + STEEL.poisson * t;
            let mut u = around_tip(&STEEL, PLANE, x);
            u[0] += (t - STEEL.poisson * along) / STEEL.young * x[0];
            u[1] -= STEEL.poisson * (t + along) / STEEL.young * x[1];
            u[2] += strain * x[2];
            (x, u)
        });
        let found = of(&model, 5);
        assert!(
            is_near(found.value.t_stress.unwrap(), t, 0.01),
            "{kind} {:?}",
            found.value
        );
        assert!(off(found.value.k, PLANE) < 0.005);
    }
}

#[test]
fn plane_stress_has_its_own_factors() {
    let sheet = Material {
        is_plane_stress: true,
        ..STEEL
    };
    let field = |x| (x, around_tip(&sheet, PLANE, x));
    // In its plane, a sheet is like a thick body of this material.
    let poisson = STEEL.poisson / (1. + STEEL.poisson);
    let young = 2. * STEEL.shear() * (1. + poisson);
    let thick = Material {
        young,
        poisson,
        is_plane_stress: false,
    };
    let mut model = Block {
        along: 1,
        ..HEXAHEDRA
    }
    .with(&thick, field);
    model.stress.iter_mut().for_each(|stress| stress[2] = 0.);
    let by =
        |material| fracture(&model.body, &model.step(), &model.crack, Some(material), 4).unwrap();
    let found = by(&sheet);
    assert!(off(found.value.k, PLANE) < 0.005, "{:?}", found.value);
    assert!(is_near(found.value.j / sheet.j_of(PLANE), 1., 0.005));
    assert!(found.constraint.unwrap().abs() < 1e-9);
    let wrong = by(&STEEL);
    let has = |start: &str| wrong.doubts.iter().any(|doubt| doubt.text.contains(start));
    assert!(
        has("fits plane stress better") && has("J from K differs"),
        "{:?}",
        wrong.doubts
    );
}

/// The body is pressed along the front, which looks like plane stress in all but very small elements.
#[test]
fn a_round_crack_in_plane_strain_is_not_taken_for_a_sheet() {
    for kind in [12, 25] {
        let block = Block {
            kind,
            points: 8,
            along: 48,
            is_closed: true,
            behind: 4,
            ahead: 4,
            side: 4,
            ..HEXAHEDRA
        };
        let found = of(&block.with(&STEEL, |x| penny_field(x, 0.2, 48)), 3);
        assert!(found.constraint.unwrap() < 0.5);
        assert!(!doubts(&found, "fits plane stress"));
    }
}

/// J and K are the same all along the front, and there is no other mode.
#[test]
fn a_round_crack_has_the_factors_of_its_exact_solution() {
    let k = 2. / std::f64::consts::PI.sqrt();
    // Smaller elements bring J closer. The factors need short elements along the front.
    for (kind, points, size, around, j_off, k_off) in [
        (12, 8, 0.1, 48, 0.04, 0.005),
        (12, 8, 0.05, 48, 0.02, 0.003),
        (25, 8, 0.05, 48, 0.013, 0.003),
        (10, 1, 0.05, 48, 0.045, 0.005),
    ] {
        let block = Block {
            kind,
            points,
            along: around,
            is_closed: true,
            behind: 5,
            ahead: 5,
            side: 5,
            ..HEXAHEDRA
        };
        let model = block.with(&STEEL, |x| penny_field(x, size, around));
        let found = of(&model, 4);
        assert!(found.is_closed && found.nodes.len() == around as usize);
        assert!(
            is_near(found.value.j / STEEL.j_of([k, 0., 0.]), 1., j_off),
            "{kind} {size} {:?}",
            found.value
        );
        assert!(
            off(found.value.k, [k, 0., 0.]) < k_off * k,
            "{kind} {size} {:?}",
            found.value
        );
        assert!(
            is_near(
                found.value.t_stress.unwrap(),
                -0.5 * (1. + 2. * STEEL.poisson),
                0.05
            ),
            "{kind} {size} {:?}",
            found.value
        );
        for node in &found.nodes {
            assert!(is_near(node.value.j / found.value.j, 1., 0.01));
            assert!(
                off(node.k_from_opening, [k, 0., 0.]) < 0.02 * k,
                "{kind} {size} {:?}",
                node.k_from_opening
            );
        }
    }
}

/// Elements that are collapsed onto the front, with one node there or many. Those with 20 nodes have the
/// ones in the middle at a quarter of the edge.
pub fn collapsed(kind: u8, is_tied: bool) -> Model {
    let turn = 16;
    let block = Block {
        kind,
        behind: 0,
        ahead: 6,
        side: turn,
        along: 2,
        is_half: true,
        ..HEXAHEDRA
    };
    let mut model = block.with(&STEEL, |[r, y, z]| {
        let angle = std::f64::consts::PI * (2. * y / f64::from(turn) - 1.);
        let r = r * r / 6.;
        let place = [r * angle.cos(), r * angle.sin(), z];
        (place, around_tip(&STEEL, PLANE, place))
    });
    let at_front = model.nodes.iter().filter(|((at, _), _)| at[0] == 0);
    let tie: std::collections::HashMap<u32, u32> = at_front
        .map(|((at, _), node)| (*node, model.nodes[&([0, 0, at[2]], false)]))
        .collect();
    model.crack.is_half = false;
    model.crack.normal = [0., 1., 0.];
    if is_tied {
        for node in &mut model.body.groups[0].nodes {
            *node = *tie.get(node).unwrap_or(node);
        }
    } else {
        model.crack.front = tie.keys().copied().collect();
    }
    model
}

#[test]
fn elements_collapsed_onto_the_front_are_understood() {
    for (kind, is_tied, k_off) in [
        (12, false, 0.02),
        (12, true, 0.02),
        (25, false, 0.005),
        (25, true, 0.005),
    ] {
        let found = of(&collapsed(kind, is_tied), 5);
        assert_eq!(found.nodes.len(), 3);
        assert!(
            off(found.value.k, PLANE) < k_off,
            "{kind} {is_tied} {:?}",
            found.value
        );
        assert!(
            is_near(found.value.j / STEEL.j_of(PLANE), 1., 2.5 * k_off),
            "{kind} {is_tied} {:?}",
            found.value
        );
        assert!(off(found.nodes[1].k_from_opening, PLANE) < 1e-6);
    }
}

/// A smooth field is added that needs an acceleration. It has free crack faces, and no part in the
/// energy release.
#[test]
fn inertia_makes_the_rings_agree() {
    let (density, size) = (3., 1e-5);
    let block = Block {
        kind: 25,
        along: 2,
        ..HEXAHEDRA
    };
    let model = block.with(&STEEL, |x| {
        let mut u = around_tip(&STEEL, PLANE, x);
        u[0] += size * x[0] * x[1] * x[1];
        (x, u)
    });
    let shear = STEEL.shear();
    let both = shear / (1. - 2. * STEEL.poisson);
    let places = model.body.places.iter();
    let acceleration: Vec<Vector> = places
        .map(|[x, y, _]| {
            [
                2. * shear * size * x / density,
                2. * both * size * y / density,
                0.,
            ]
        })
        .collect();
    let by = |motion| {
        let step = Step {
            motion,
            ..model.step()
        };
        fracture(&model.body, &step, &model.crack, Some(&STEEL), 6).unwrap()
    };
    let right = by(Motion::Dynamic {
        density,
        acceleration: &acceleration,
    });
    assert!(
        is_near(right.value.j / STEEL.j_of(PLANE), 1., 0.003),
        "{:?}",
        right.average
    );
    assert!(off(right.value.k, PLANE) < 0.003, "{:?}", right.average);
    assert!(right.ring_dependence.unwrap() < 0.005);
    let without = by(Motion::Static);
    assert!(without.ring_dependence.unwrap() > 0.1);
    assert!(doubts(&without, "from ring to ring"));
    assert!(without.free_force > right.free_force);
}

/// The solved plate turns by 90 degrees. Nothing else happens to the crack.
#[test]
fn a_large_rotation_changes_nothing() {
    let turn = |[x, y, z]: Vector| [-y, x, z];
    let small = 1e-3;
    let mut model = plate();
    let truth = of(&model, 6);
    for (u, x) in model.displacement.iter_mut().zip(&model.body.places) {
        let place = [0, 1, 2].map(|i| x[i] + small * u[i]);
        *u = minus(turn(place), *x);
    }
    let small_stress = model
        .stress
        .iter()
        .map(|s| matrix(*s).map(|row| row.map(|s| small * s)));
    let turned: Vec<[Vector; 3]> = small_stress
        .clone()
        .map(|[x, y, z]| [y.map(|s| -s), x, z])
        .collect();
    let ask = |stress| {
        let step = Step {
            stress,
            ..model.step()
        };
        fracture(&model.body, &step, &model.crack, Some(&STEEL), 6).unwrap()
    };
    let found = ask(Stress::Piola(&turned));
    assert!(found.stress_mismatch.unwrap() < 0.01);
    assert!(found.doubts.is_empty(), "{:?}", found.doubts);
    for (a, b) in found.average.iter().zip(&truth.average) {
        assert!(
            is_near(a.j / (small * small * b.j), 1., 0.01),
            "{a:?} {b:?}"
        );
    }
    assert!(found.value.k.is_none());
    assert!(found
        .notes
        .iter()
        .any(|note| note.contains("rotation near the front is large")));

    // The same state in both measures: F S and F S F^T / det F.
    let states = gradients(&model.body, &model.displacement)
        .into_iter()
        .zip(small_stress);
    let (piola, cauchy): (Vec<[Vector; 3]>, Vec<Symmetric>) = states
        .map(|(h, stress)| {
            let f = [0, 1, 2].map(|i| [0, 1, 2].map(|j| h[i][j] + f64::from(u8::from(i == j))));
            let piola = f.map(|row| stress.map(|column| dot(row, column)));
            let size = dot(f[0], cross(f[1], f[2]));
            let of = |i: usize, j: usize| dot(piola[i], f[j]) / size;
            (
                piola,
                [of(0, 0), of(1, 1), of(2, 2), of(0, 1), of(0, 2), of(1, 2)],
            )
        })
        .unzip();
    let (one, other) = (ask(Stress::Piola(&piola)), ask(Stress::Cauchy(&cauchy)));
    assert!(is_near(other.value.j / one.value.j, 1., 1e-9));
}

/// Where the strain is too large for K, wrong constants and flow that the run does not name still show.
#[test]
fn a_stress_that_does_not_fit_is_named_for_large_deformation_too() {
    let mut model = plate();
    model.displacement = model
        .displacement
        .iter()
        .map(|u| u.map(|x| 0.3 * x))
        .collect();
    model.stress = model.stress.iter().map(|s| s.map(|x| 0.3 * x)).collect();
    let ask = |stress: &[Symmetric], young: f64| {
        let step = Step {
            stress: Stress::Cauchy(stress),
            ..model.step()
        };
        let material = Material { young, ..STEEL };
        fracture(&model.body, &step, &model.crack, Some(&material), 6).unwrap()
    };
    let right = ask(&model.stress, 200.);
    assert!(right.value.k.is_none());
    assert!(!doubts(&right, "The stress differs"), "{:?}", right.doubts);
    assert!(doubts(&ask(&model.stress, 200e3), "The stress differs"));
    // Without hardening. The pressure stays.
    let flowing: Vec<Symmetric> = model
        .stress
        .iter()
        .map(|s| {
            let pressure = (s[0] + s[1] + s[2]) / 3.;
            let mut shear = *s;
            shear[..3].iter_mut().for_each(|x| *x -= pressure);
            let [a, b, c, d, e, f] = shear.map(|x| x * x);
            let mises = (1.5 * (a + b + c) + 3. * (d + e + f)).sqrt();
            let mut flowing = shear.map(|x| x * (0.9 / mises).min(1.));
            flowing[..3].iter_mut().for_each(|x| *x += pressure);
            flowing
        })
        .collect();
    let changed = model.stress.iter().zip(&flowing);
    let changed = changed.filter(|(a, b)| (a[0] - b[0]).abs() > 1e-9).count();
    assert!(changed > 0 && 2 * changed < flowing.len(), "{changed}");
    let found = ask(&flowing, 200.);
    assert!(
        doubts(&found, "The stress differs"),
        "{:?}",
        found.stress_mismatch
    );
    assert!(found
        .notes
        .iter()
        .any(|note| note.contains("does not say whether")));
}

/// A run with large deformation that stays small has its factors.
#[test]
fn a_small_strain_has_factors_with_every_stress() {
    let model = around(
        Block {
            along: 1,
            ..HEXAHEDRA
        },
        PLANE.map(|k| 1e-6 * k),
    );
    let truth = of(&model, 4).value.k.unwrap();
    let step = Step {
        stress: Stress::Cauchy(&model.stress),
        ..model.step()
    };
    let found = fracture(&model.body, &step, &model.crack, Some(&STEEL), 4).unwrap();
    assert!(off(found.value.k, truth) < 1e-12);
}

#[derive(serde::Deserialize)]
struct Solved {
    behind: i32,
    ahead: i32,
    side: i32,
    size: f64,
    /// Row by row. In the row of the crack, the nodes of its lower face come first.
    displacement: Vec<[f64; 2]>,
}

/// The solution of another finite element program near a crack: plane strain, squares with 4 nodes.
fn solved(text: &str) -> Model {
    let solved: Solved = serde_json::from_str(text).unwrap();
    let block = Block {
        behind: solved.behind,
        ahead: solved.ahead,
        side: solved.side,
        along: 1,
        ..HEXAHEDRA
    };
    let wide = solved.behind + solved.ahead + 1;
    block.with(&STEEL, |[x, y, z]| {
        // The upper face of the crack and all that follows comes after the lower face.
        let is_after = y > 0. || (y == 0. && y.is_sign_positive());
        let row = y as i32 + solved.side;
        let at = row * wide + x as i32 + solved.behind * (1 + i32::from(is_after));
        let [u, v] = solved.displacement[at as usize];
        ([x, y, z].map(|x| solved.size * x), [u, v, 0.])
    })
}

/// A long plate in tension with a crack over half its width, and 10 squares along the crack. With
/// smaller squares its error falls in proportion: J was 17.7, 9.5, 5.0 and 2.6 % too low with 5,
/// 10, 20 and 40.
pub fn plate() -> Model {
    solved(include_str!("tests/edge.json"))
}

/// R. S. Rivlin and A. G. Thomas, J. Polym. Sci. 10 (1953): in a long strip that is stretched between
/// two clamps, J is the energy density far ahead of the crack times the height of the strip. Here it is
/// stretched to 1.5 times its height, and follows
/// `W = G/2 (tr C - 3) - G ln J + L/2 (ln J)^2` with G = 1 and L = 4.
#[test]
fn rubber_that_is_stretched_far_gives_the_energy_of_the_strip() {
    let model = solved(include_str!("tests/rubber.json"));
    let (mut energy, mut piola) = (Vec::new(), Vec::new());
    for h in gradients(&model.body, &model.displacement) {
        let f = [0, 1, 2].map(|i| [0, 1, 2].map(|j| h[i][j] + f64::from(u8::from(i == j))));
        let turned = [cross(f[1], f[2]), cross(f[2], f[0]), cross(f[0], f[1])];
        let size = dot(f[0], turned[0]);
        let (log, trace) = (size.ln(), f.iter().map(|row| dot(*row, *row)).sum::<f64>());
        energy.push(0.5 * (trace - 3.) - log + 2. * log * log);
        piola.push([0, 1, 2].map(|i| plus_times(f[i], (4. * log - 1.) / size, turned[i])));
    }
    let step = Step {
        stress: Stress::Piola(&piola),
        energy: Some(&energy),
        ..model.step()
    };
    let found = fracture(&model.body, &step, &model.crack, None, 7).unwrap();
    let far = 0.5 * (1.5_f64.powi(2) - 1.) - 1.5_f64.ln() + 2. * 1.5_f64.ln().powi(2);
    assert!(
        is_near(found.value.j / (2. * far), 1., 0.015),
        "{:?}",
        found.average
    );
    assert!(found.free_force < 1e-6 && found.value.k.is_none());
    assert!(found.doubts.is_empty(), "{:?}", found.doubts);
}

#[derive(serde::Deserialize)]
struct Thick {
    behind: i32,
    ahead: i32,
    side: i32,
    along: i32,
    size: Vector,
    /// Energy release at each node of the front, for the whole body.
    release: Vec<f64>,
    /// Through the thickness, then across the crack, then along it.
    displacement: Vec<Vector>,
}

/// Half of a thick plate with free sides and a load that is not even through the thickness, from another
/// program. It moved one node of the front at a time by a small way, and took the change of the
/// energy. That is J of the first ring by definition, at the free sides too.
#[test]
fn single_nodes_have_the_energy_that_their_movement_releases() {
    let thick: Thick = serde_json::from_str(include_str!("tests/thick.json")).unwrap();
    let block = Block {
        behind: thick.behind,
        ahead: thick.ahead,
        side: thick.side,
        along: thick.along,
        is_half: true,
        ..HEXAHEDRA
    };
    let [wide, high] = [thick.behind + thick.ahead + 1, thick.side + 1];
    let model = block.with(&STEEL, |x| {
        let [i, j, k] = x.map(|x| x as i32);
        let at = (k * high + j) * wide + i + thick.behind;
        (
            [0, 1, 2].map(|axis| thick.size[axis] * x[axis]),
            thick.displacement[at as usize],
        )
    });
    let found = of(&model, 4);
    assert_eq!(found.nodes.len(), thick.release.len());
    for (node, release) in found.nodes.iter().zip(&thick.release) {
        assert!(
            is_near(node.rings[0].j / release, 1., 1e-5),
            "{:?} {release}",
            node.rings
        );
    }
    assert!(found.free_force < 1e-6, "{}", found.free_force);
}

/// H. Tada, P. C. Paris and G. R. Irwin, The Stress Analysis of Cracks Handbook: 2.826 for a crack
/// over half the width.
#[test]
fn a_solved_plate_agrees_with_the_handbook() {
    let model = plate();
    let found = of(&model, 8);
    let k = 2.826 * (0.5 * std::f64::consts::PI).sqrt();
    assert!(
        is_near(found.value.j / STEEL.j_of([k, 0., 0.]), 1. - 0.095, 0.002),
        "{:?}",
        found.value
    );
    assert!(
        off(found.value.k, [0.942 * k, 0., 0.]) < 0.002 * k,
        "{:?}",
        found.value
    );
    assert!(off(found.nodes[0].k_from_opening, [k, 0., 0.]) < 0.04 * k);
    assert!(found.ring_dependence.unwrap() < 0.01);
    assert!(found.free_force < 1e-6, "{}", found.free_force);
    // J is far off, though all rings agree.
    assert_eq!(found.doubts.len(), 1, "{:?}", found.doubts);
    assert!(doubts(&found, "J from K differs by 2.0 %"));
    assert!(found.notes.iter().any(|note| note.contains("finer mesh")));

    // The points of each element in another order.
    let mut stress = model.stress.clone();
    stress.chunks_mut(8).for_each(|points| points.reverse());
    let step = Step {
        stress: Stress::Small(&stress),
        ..model.step()
    };
    let wrong = fracture(&model.body, &step, &model.crack, Some(&STEEL), 8).unwrap();
    assert!(wrong.free_force > 0.02, "{}", wrong.free_force);
    assert!(wrong
        .doubts
        .iter()
        .any(|doubt| doubt.text.contains("free nodes")));

    // Steel taken for aluminium.
    let other = Material {
        young: 70.,
        ..STEEL
    };
    let wrong = fracture(&model.body, &model.step(), &model.crack, Some(&other), 8).unwrap();
    assert!(wrong.stress_mismatch.unwrap() > 0.5);
    assert!(wrong
        .doubts
        .iter()
        .any(|doubt| doubt.text.starts_with("The stress differs")));
}

#[test]
fn a_crack_that_closes_is_named() {
    let found = run(
        Block {
            along: 1,
            ..HEXAHEDRA
        },
        [-1., 0., 0.],
        3,
    );
    assert!(off(found.value.k, [-1., 0., 0.]) < 0.01);
    assert!(found
        .doubts
        .iter()
        .any(|doubt| doubt.text.contains("overlap")));
}

#[test]
fn plastic_flow_needs_the_work_of_the_stress_and_gives_no_factors() {
    let model = around(
        Block {
            along: 1,
            ..HEXAHEDRA
        },
        PLANE,
    );
    let mut strain = vec![0.; model.stress.len()];
    let elastic: Vec<f64> = model
        .stress
        .iter()
        .map(|s| STEEL.energy(&matrix(*s)))
        .collect();
    let ask = |strain: &[f64], energy| {
        let step = Step {
            plastic_strain: Some(strain),
            energy,
            ..model.step()
        };
        fracture(&model.body, &step, &model.crack, Some(&STEEL), 4)
    };
    assert_eq!(ask(&strain, None).unwrap().value, of(&model, 4).value);
    // Far away it does not matter.
    strain[0] = 0.1;
    assert!(ask(&strain, None).unwrap().value.k.is_some());
    let at_front = model.stress.len() / 2;
    strain[at_front + 4 * 8] = 0.1;
    assert!(ask(&strain, None)
        .unwrap_err()
        .contains("work of the stress"));
    let found = ask(&strain, Some(&elastic)).unwrap();
    assert!(is_near(found.value.j, of(&model, 4).value.j, 1e-12));
    assert!(
        found.value.k.is_none()
            && found
                .doubts
                .iter()
                .any(|doubt| doubt.text.contains("unloading"))
    );
    // Next to the plane of the crack, in the third and in the last of four rings.
    for (ahead, is_named) in [(2, false), (3, true)] {
        let mut strain = vec![0.; model.stress.len()];
        strain[8 * (7 * 14 + 7 + ahead)] = 0.1;
        let found = ask(&strain, Some(&elastic)).unwrap();
        assert!(doubts(&found, "unloading"));
        assert_eq!(doubts(&found, "reaches the last ring"), is_named);
    }
}

#[test]
fn rings_stop_at_the_outside_and_at_another_crack_tip() {
    let block = Block {
        along: 1,
        ..HEXAHEDRA
    };
    let found = run(Block { ahead: 3, ..block }, PLANE, 7);
    assert_eq!(found.average.len(), 3);
    assert!(
        found.notes[0].starts_with("Ring 4 reaches the outside"),
        "{:?}",
        found.notes
    );
    assert!(off(found.value.k, PLANE) < 0.01);
    let found = run(Block { open: 4, ..block }, PLANE, 7);
    assert_eq!(found.average.len(), 4);
    assert!(
        found.notes[0].starts_with("Ring 5 reaches another end"),
        "{:?}",
        found.notes
    );
    let found = run(block, PLANE, 2);
    assert!(found
        .doubts
        .iter()
        .any(|doubt| doubt.text.starts_with("There is no ring beyond")));
}

#[test]
fn what_is_not_the_front_of_a_sharp_crack_is_refused() {
    let model = around(
        Block {
            along: 3,
            ..HEXAHEDRA
        },
        PLANE,
    );
    let at = |x, y, z| model.nodes[&([x, y, z], false)];
    let no_crack = "no sharp crack that ends at node";
    assert!(
        refusal(&model, |c| c.front = (0..4).map(|z| at(2, 0, z)).collect()).contains(no_crack)
    );
    assert!(
        refusal(&model, |c| c.front = (0..4).map(|z| at(-2, 0, z)).collect()).contains(no_crack)
    );
    assert!(
        refusal(&model, |c| c.front = (0..4).map(|z| at(7, 7, z)).collect()).contains(no_crack)
    );
    assert!(refusal(&model, |c| c.is_half = true).contains(no_crack));
    assert!(refusal(&model, |c| c.front.truncate(3)).contains("goes on beyond node"));
    assert!(refusal(&model, |c| c.front = vec![at(0, 0, 0), at(0, 0, 2)]).contains(no_crack));
    assert!(refusal(&model, |c| c.front.truncate(1)).contains("two corner nodes"));
    assert!(refusal(&model, |c| c.front.push(9_999_999)).contains("no node 9999999"));
    assert!(refusal(&model, |c| c.normal = [1., 0.1, 0.]).contains("does not fit"));
    assert!(refusal(&model, |c| c.normal = [0.; 3]).contains("no length"));
    assert!(refusal(&model, |c| c.growth = Some(vec![[-1., 0., 0.]; 4]))
        .contains("into the open crack"));
    assert!(refusal(&model, |c| c.growth = Some(vec![[1., 0., 0.]; 3])).contains("one direction"));

    // The front in any order, with all nodes in the middle of edges too.
    let curved = around(
        Block {
            kind: 25,
            along: 3,
            ..HEXAHEDRA
        },
        PLANE,
    );
    let mut crack = curved.crack.clone();
    let places = curved.body.places.iter().enumerate();
    crack.front = places
        .filter(|(_, x)| x[0] == 0. && x[1] == 0.)
        .map(|(n, _)| n as u32)
        .collect();
    assert_eq!(crack.front.len(), 7);
    crack.front.rotate_left(3);
    let found = fracture(&curved.body, &curved.step(), &crack, Some(&STEEL), 3).unwrap();
    assert_eq!(found.value, of(&curved, 3).value);
}

#[test]
fn wrong_input_is_refused() {
    let model = around(
        Block {
            along: 1,
            ..HEXAHEDRA
        },
        PLANE,
    );
    let ask = |step: Step, material: Option<Material>| {
        fracture(&model.body, &step, &model.crack, material.as_ref(), 3).unwrap_err()
    };
    let step = model.step();
    assert!(ask(step, None).starts_with("J needs the energy"));
    assert!(ask(
        step,
        Some(Material {
            poisson: 0.5,
            ..STEEL
        })
    )
    .contains("below 0.5"));
    assert!(ask(
        step,
        Some(Material {
            young: f64::NAN,
            ..STEEL
        })
    )
    .contains("Young"));
    let short = Step {
        displacement: &model.displacement[1..],
        ..step
    };
    assert!(ask(short, Some(STEEL)).contains("for each node"));
    let short = Step {
        stress: Stress::Small(&model.stress[1..]),
        ..step
    };
    assert!(ask(short, Some(STEEL)).contains("each integration point"));
    let holes = vec![[f64::NAN; 6]; model.stress.len()];
    assert!(ask(
        Step {
            stress: Stress::Small(&holes),
            ..step
        },
        Some(STEEL)
    )
    .contains("not a number"));
}

/// Without a load there is no J, and nothing breaks.
#[test]
fn a_body_at_rest_has_no_energy_release() {
    let found = run(
        Block {
            along: 1,
            ..HEXAHEDRA
        },
        [0.; 3],
        3,
    );
    assert_eq!((found.value.j, found.free_force), (0., 0.));
    assert_eq!(found.ring_dependence, None);
    assert!(found.doubts.is_empty(), "{:?}", found.doubts);
}

/// To measure the time: `cargo test --release --lib a_large_mesh_with_a_crack -- --ignored --nocapture`.
#[test]
#[ignore]
fn a_large_mesh_with_a_crack() {
    let block = Block {
        behind: 50,
        ahead: 50,
        side: 50,
        along: 100,
        ..HEXAHEDRA
    };
    let model = around(block, PLANE);
    let start = std::time::Instant::now();
    let found = of(&model, 10);
    println!(
        "{} elements, {} nodes of the front: {:?}",
        model.stress.len() / 8,
        found.nodes.len(),
        start.elapsed()
    );
    assert!(off(found.value.k, PLANE) < 0.01);
}

/// A flat round crack of radius one, square to a tension of one, in an infinite body: place and
/// displacement for a block whose elements have the size `h` and go around in `around` steps.
///
/// With oblate coordinates `y = s m`, `r^2 = (1 + s^2) (1 - m^2)`, the potential
/// `f = -(P2(m) q2(s) + acot s) / 3` has the derivative `f,y = m - y acot s`, which is the elliptic
/// opening on the crack and zero ahead of it. The displacement follows as in I. N. Sneddon, Proc.
/// R. Soc. A 187 (1946).
fn penny_field([x, y, z]: Vector, h: f64, around: i32) -> (Vector, Vector) {
    let r = 1. + h * x;
    let height = (h * y).abs();
    let oblate = |r: f64, y: f64| {
        let part = r * r + y * y - 1.;
        let s = (0.5 * (part + part.hypot(2. * y))).max(0.).sqrt();
        // The root of the other sign gives the sine without a loss of digits.
        let m = (0.5 * (part.hypot(2. * y) - part)).max(0.).sqrt();
        (s, m)
    };
    let acot = |s: f64| std::f64::consts::FRAC_PI_2 - s.atan();
    let lift = |r: f64, y: f64| {
        let (s, m) = oblate(r, y);
        m - y * acot(s)
    };
    let potential = |r: f64, y: f64| {
        let (s, m) = oblate(r, y);
        let q = 0.5 * ((3. * s * s + 1.) * acot(s) - 3. * s);
        -(0.5 * (3. * m * m - 1.) * q + acot(s)) / 3.
    };
    let step = 1e-6;
    let by_r =
        |of: &dyn Fn(f64, f64) -> f64| (of(r + step, height) - of(r - step, height)) / (2. * step);
    let (mut outward, mut up) = (0., 2. * (1. - STEEL.poisson) * lift(r, height));
    outward -= (1. - 2. * STEEL.poisson)
        * if x == 0. && y == 0. {
            std::f64::consts::FRAC_PI_4
        } else {
            by_r(&potential)
        };
    if height > 0. {
        outward -= height * by_r(&lift);
        up -= height * (lift(r, height + step) - lift(r, height - step)) / (2. * step);
    }
    let size = 1. / (std::f64::consts::PI * STEEL.shear());
    // The solution has pressure on the crack. Uniform tension frees it.
    let outward = size * outward - STEEL.poisson / STEEL.young * r;
    let up = size * up + height / STEEL.young;
    let up = if y.is_sign_negative() { -up } else { up };
    let (sin, cos) = (std::f64::consts::TAU * z / f64::from(around)).sin_cos();
    let turn = |r: f64, y: f64| [r * cos, r * sin, y];
    (turn(r, h * y), turn(outward, up))
}

/// The energy of a law after St. Venant and Kirchhoff in a body that is stretched by a tenth, with the
/// stress in both measures.
#[test]
fn a_stretched_body_has_the_energy_of_its_strain() {
    let mut model = Block {
        behind: 0,
        ahead: 1,
        side: 1,
        along: 1,
        is_half: true,
        ..HEXAHEDRA
    }
    .with(&STEEL, |x| (x, [0., 0.1 * x[1], 0.]));
    let strain = 0.5 * (1.1 * 1.1 - 1.);
    let mut across = [[0.; 3]; 3];
    across[1][1] = strain;
    // The second Piola-Kirchhoff stress, times F for the first and over the area for the true one.
    let [side, along] = [0, 1].map(|i| STEEL.stress(&across)[i][i]);
    let points = model.stress.len();
    model.stress = vec![[side / 1.1, 1.1 * along, side / 1.1, 0., 0., 0.]; points];
    let first = vec![[[side, 0., 0.], [0., 1.1 * along, 0.], [0., 0., side]]; points];
    let mut step = model.step();
    for stress in [Stress::Cauchy(&model.stress), Stress::Piola(&first)] {
        step.stress = stress;
        let reader = Reader::new(&model.body, &step, Some(&STEEL));
        for state in reader.states(0, 0) {
            assert!(is_near(state.energy / (0.5 * along * strain), 1., 1e-9));
        }
    }
}
