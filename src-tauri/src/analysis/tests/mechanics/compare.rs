//! Differences of fields that are known at every place, on the same mesh and on others.

use super::*;
use crate::analysis::body::{length, minus};
use crate::analysis::compare::{
    at, curve, facts, numbers, partners, series, step, Asked, Found, Matching,
};
use crate::analysis::curves::Of;
use crate::view::index::Step;
use crate::view::open::Wanted;

type OfPlace = fn(Vector) -> f64;

/// Moves the nodes inside of a cube with the edge 1 and leaves its sides flat.
fn uneven([x, y, z]: Vector) -> Vector {
    let inner = 2.5 * x * (1. - x) * y * (1. - y) * z * (1. - z);
    [x + inner, y - 0.8 * inner, z + 0.6 * inner]
}

fn turned([x, y, z]: Vector) -> Vector {
    let [y, z, x] = uneven([y, z, x]);
    [x, y, z]
}

fn cube(kind: u8, n: usize) -> Block {
    Block::new(kind, [n; 3], [1.; 3]).moved(uneven)
}

/// xx of the stress and x of the displacement are the field, with as many points as the kind has.
fn run_of(block: &Block, points: usize, field: OfPlace) -> Run {
    let mut run = Run::new(block, "static");
    run.step()
        .field(
            "stress",
            "Pa",
            block.at_points(points, |x| vec![field(x), 0., 0., 0., 0., 0.]),
        )
        .field("displacement", "m", block.at_nodes(|x| [field(x), 0., 0.]));
    run
}

fn asked(change: Value) -> Asked {
    let mut asked = json!({"field": "stress", "reduce": {"component": 0}, "matching": "number",
        "other_name": "B"});
    let more = change.as_object().unwrap().clone();
    asked.as_object_mut().unwrap().extend(more);
    serde_json::from_value(asked).unwrap()
}

fn compared(run: &Run, other: &Run, change: Value) -> Result<Found, String> {
    step(&run.open(), &other.open(), &asked(change), 0)
}

fn root(found: &Found) -> f64 {
    found.summary.mean_square.unwrap()
}

fn linear([x, y, z]: Vector) -> f64 {
    3. + 2. * x - y + 0.5 * z
}

fn square([x, y, z]: Vector) -> f64 {
    1. + x * x - 0.5 * y * y + x * z
}

const ALL: [(u8, usize); 7] = KINDS;

#[test]
fn a_linear_field_is_the_same_on_every_pair_of_meshes() {
    for (kind, points) in ALL {
        let run = run_of(&cube(kind, 2), points, linear);
        for (other_kind, other_points) in ALL {
            // The other way round the pair comes too.
            if (kind + other_kind) % 2 == 1 && kind > other_kind {
                continue;
            }
            let block = Block::new(other_kind, [3, 2, 3], [1.; 3]).moved(turned);
            let other = run_of(&block, other_points, linear);
            for ask in [
                json!({}),
                json!({"recovered": true}),
                json!({"field": "displacement"}),
            ] {
                let found = compared(&run, &other, ask.clone()).unwrap();
                let words = format!(
                    "{kind} {points} {other_kind} {other_points} {ask}: {:?}",
                    found.summary
                );
                assert!(!found.is_same_mesh && found.summary.compared > 0, "{words}");
                assert_eq!(
                    (found.summary.outside, found.summary.empty),
                    (0, 0),
                    "{words}"
                );
                // The mean over 27 points of a bent element is that over 8 points only nearly.
                let most = if points == 27 { 1e-4 } else { 2e-6 };
                assert!(
                    found.summary.ends.unwrap().iter().all(|x| x.abs() < most),
                    "{words}"
                );
            }
        }
    }
}

/// How much smaller the difference is with half the size of the elements of the other mesh.
#[test]
fn a_quadratic_field_differs_less_on_finer_meshes() {
    for (kind, points, ask, order) in [
        (12, 8, json!({}), 2.),
        (10, 1, json!({}), 1.5),
        (12, 8, json!({"field": "displacement"}), 2.),
        (10, 1, json!({"field": "displacement"}), 2.),
        (12, 8, json!({"recovered": true}), 1.7),
    ] {
        // The own field is exact at the places of a mesh that stays.
        let run = run_of(&cube(12, 3), 8, square);
        let of = |n: usize| {
            let block = Block::new(kind, [n; 3], [1.; 3]).moved(turned);
            root(&compared(&run, &run_of(&block, points, square), ask.clone()).unwrap())
        };
        let recovers = ask.get("recovered").is_some();
        let own = if recovers { root_of_recovery(&run) } else { 0. };
        let [coarse, fine] = [of(4), of(8)];
        println!("{kind} {points} {ask}: {coarse:e} {fine:e} {own:e}");
        if recovers {
            // The error of this run stays, so only a bound holds.
            assert!(
                fine < 2. * own && fine < coarse + own,
                "{coarse} {fine} {own}"
            );
        } else {
            assert!(
                (coarse / fine).log2() > order - 0.2,
                "{kind} {ask}: {coarse} {fine}"
            );
        }
    }
    // A mesh with quadratic elements has this field exactly.
    let run = run_of(&cube(12, 2), 8, square);
    // Raw values against recovered ones are no fair comparison near a crack tip, and it says so.
    let other = run_of(&Block::new(12, [4; 3], [1.; 3]), 8, square);
    let says = |ask: Value| {
        let found = compared(&run, &other, ask).unwrap();
        found
            .doubts
            .iter()
            .any(|text| text.contains("like with like"))
    };
    assert!(says(json!({})));
    assert!(!says(json!({"recovered": true})) && !says(json!({"field": "displacement"})));
    for (kind, points) in [(24, 4), (25, 8), (25, 27)] {
        let other = run_of(&Block::new(kind, [4, 3, 4], [1.; 3]), points, square);
        for ask in [json!({}), json!({"field": "displacement"})] {
            let found = compared(&run, &other, ask).unwrap();
            assert!(root(&found) < 1e-6, "{kind} {points}: {:?}", found.summary);
        }
    }
}

/// How far the recovered values of a run are from the field, by comparison with an exact one.
fn root_of_recovery(run: &Run) -> f64 {
    let exact = run_of(&Block::new(25, [4; 3], [1.; 3]), 27, square);
    root(&compared(run, &exact, json!({"recovered": true})).unwrap())
}

#[test]
fn the_same_mesh_is_compared_directly_and_in_one_unit() {
    let block = cube(12, 3);
    let run = run_of(&block, 8, |[x, ..]| 2. + x);
    let mut other = run_of(&block, 8, |[x, ..]| 1. + x);
    other.change("stress", "unit", "kPa".into());
    let lower = |found: &Found| found.summary.ends.unwrap();
    let found = compared(&run, &other, json!({})).unwrap();
    assert!(found.is_same_mesh);
    // x + 2 less 1000 (x + 1).
    let [low, high] = lower(&found);
    assert!(low < -1800. && high > -1200., "{low} {high}");

    other.change("stress", "unit", "Pa".into());
    for ask in [
        json!({}),
        json!({"recovered": true}),
        json!({"over": "largest"}),
    ] {
        let found = compared(&run, &other, ask.clone()).unwrap();
        near(&lower(&found), &[1., 1.], 1e-9);
        near(
            &[root(&found), found.summary.mean.unwrap()],
            &[1., 1.],
            1e-9,
        );
        let (own, there) = (
            found.summary.own_mean.unwrap(),
            found.summary.other_mean.unwrap(),
        );
        // The largest number of an element lies above its mean.
        let more = if ask.get("over").is_some() { 0.1 } else { 0. };
        near(&[own, there], &[2.5 + more, 1.5 + more], 0.01);
        assert!(found.doubts.is_empty(), "{:?}", found.doubts);
    }
    // The mean and the root mean square follow the volumes, so a finer end does not count more.
    let graded = block.moved(|[x, y, z]| [x * x, y, z]);
    let found = compared(
        &run_of(&graded, 8, |[x, ..]| x),
        &run_of(&graded, 8, |_| 0.),
        json!({}),
    )
    .unwrap();
    near(&[found.summary.mean.unwrap()], &[0.5], 1e-7);
}

#[test]
fn units_of_length_are_converted_and_places_outside_are_counted() {
    let run = run_of(&cube(12, 4), 8, linear);
    // The same body in mm, and one that ends at x = 0.5.
    let whole = Block::new(10, [3; 3], [1.; 3]);
    let mut other = run_of(&whole, 1, linear);
    let scaled = Block::new(10, [3; 3], [1000.; 3]);
    let of_mm = run_of(&scaled, 1, |x| linear(x.map(|x| x / 1000.)));
    other.index = of_mm.index.clone();
    other.folder = of_mm.folder;
    other.index["mesh"]["length_unit"] = "mm".into();
    let found = compared(&run, &other, json!({})).unwrap();
    assert_eq!(found.summary.outside, 0);
    assert!(root(&found) < 2e-6);

    let half = run_of(&Block::new(12, [2; 3], [0.5, 1., 1.]), 8, linear);
    let found = compared(
        &run_of(&Block::new(12, [4; 3], [1.; 3]), 8, linear),
        &half,
        json!({}),
    )
    .unwrap();
    assert_eq!((found.summary.compared, found.summary.outside), (32, 32));
    assert!(root(&found) < 1e-9);
}

/// A crack from x = 0 to 0.5 at y = 0.5, as two rows of nodes at the same places.
pub(super) fn cracked(kind: u8, n: usize) -> Block {
    let mut block = Block::new(kind, [n, n, 1], [1.; 3]);
    let is_on = |x: Vector| (x[1] - 0.5).abs() < 1e-9 && x[0] < 0.5 - 1e-9;
    let mut twin: HashMap<u32, u32> = HashMap::new();
    for element in 0..block.elements.len() {
        if block.middle(element)[1] < 0.5 {
            continue;
        }
        for place in 0..block.elements[element].len() {
            let node = block.elements[element][place];
            if is_on(block.places[node as usize]) {
                let count = block.places.len() as u32;
                let own = *twin.entry(node).or_insert(count);
                if own == count {
                    block.places.push(block.places[node as usize]);
                }
                block.elements[element][place] = own;
            }
        }
    }
    block
}

/// The faces of a crack open, so that the two nodes at one place have other values.
fn opened(block: &Block) -> Run {
    let mut side = vec![0_f64; block.places.len()];
    for (element, nodes) in block.elements.iter().enumerate() {
        let up = if block.middle(element)[1] > 0.5 {
            1.
        } else {
            -1.
        };
        nodes.iter().for_each(|node| side[*node as usize] += up);
    }
    let opening = |n: usize| {
        let [x, y, _] = block.places[n];
        let up = if (y - 0.5).abs() > 1e-9 {
            (y - 0.5).signum()
        } else {
            side[n].signum()
        };
        up * (0.5 - x).max(0.)
    };
    let mut run = Run::new(block, "static");
    let numbers = (0..block.places.len())
        .flat_map(|n| [opening(n), 0., 0.])
        .collect();
    run.step()
        .field(
            "stress",
            "Pa",
            block.at_points(1, |[_, y, _]| vec![y - 0.5, 0., 0., 0., 0., 0.]),
        )
        .field("displacement", "m", numbers);
    run
}

fn is_nothing(found: &Found) -> bool {
    found.summary.ends.unwrap().iter().all(|x| x.abs() < 1e-6)
}

#[test]
fn each_face_of_a_crack_gets_the_value_of_its_own_side() {
    let flat = |block: Block| block.moved(|[x, y, z]| [x, 0.5 + 0.02 * (y - 0.5), z]);
    for n in [4, 16] {
        for kind in [10, 12] {
            for [run, other] in [
                [cracked(12, n), cracked(kind, 8)],
                [flat(cracked(12, n)), flat(cracked(kind, 8))],
            ] {
                let ask = json!({"field": "displacement"});
                let found = compared(&opened(&run), &opened(&other), ask).unwrap();
                assert!(!found.is_same_mesh);
                assert!(is_nothing(&found), "{:?}", found.summary);
                assert_eq!((found.summary.crack, found.summary.outside), (0, 0));
            }
        }
    }
}

#[test]
fn a_place_on_a_crack_of_the_other_run_has_no_difference() {
    // The nodes at x = 0 and 0.25, in front and behind. At the tip both sides have one value.
    let block = Block::new(12, [4, 4, 1], [1.; 3]);
    let run = opened(&block);
    for kind in [10, 12] {
        let other = opened(&cracked(kind, 8));
        let ask = json!({"field": "displacement"});
        let found = compared(&run, &other, ask.clone()).unwrap();
        assert_eq!((found.summary.crack, found.summary.compared), (4, 46));
        assert!(is_nothing(&found), "{:?}", found.summary);
        let node = block.nodes_where(|x| x == [0.25, 0.5, 0.])[0] as usize;
        let here = at(&run.open(), &other.open(), &asked(ask), 0, &[node]).unwrap();
        assert!(here[0].gap.unwrap().contains("crack of the other run") && here[0].other.is_none());
    }
    // The point in the middle of an element lies on the crack for two of the twelve.
    let run = opened(&Block::new(12, [4, 3, 1], [1.; 3]));
    let found = compared(&run, &opened(&cracked(12, 8)), json!({})).unwrap();
    assert_eq!((found.summary.crack, found.summary.compared), (2, 10));
}

/// Elements around an edge at which one of their faces has no width, as around the front of a crack.
fn fan(counts: [usize; 3], has_one_front: bool) -> Block {
    let mut block = Block::new(12, counts, [1.; 3]).moved(|[r, turn, z]| {
        let (sine, cosine) = (3. * turn).sin_cos();
        [r * cosine, r * sine, z]
    });
    if has_one_front {
        let places = block.places.clone();
        for node in block.elements.iter_mut().flatten() {
            let here = places[*node as usize];
            let is_same = |place: &Vector| length(minus(*place, here)) < 1e-12;
            *node = places.iter().position(is_same).unwrap() as u32;
        }
    }
    block
}

#[test]
fn a_front_without_width_is_inside_of_the_body() {
    let by_place = |block: &Block, scale: f64| {
        let mut run = Run::new(&block.clone().moved(|x| x.map(|x| scale * x)), "static");
        let numbers = block.at_nodes(|x| [linear(x), 0., 0.]);
        run.step().field("displacement", "m", numbers);
        run
    };
    for has_one_front in [false, true] {
        let run = by_place(&fan([3, 6, 2], has_one_front), 0.0123);
        for scale in [0.0123, 12.3] {
            let mut other = by_place(&fan([2, 6, 1], has_one_front), scale);
            if scale > 1. {
                other.index["mesh"]["length_unit"] = "mm".into();
            }
            let found = compared(&run, &other, json!({"field": "displacement"})).unwrap();
            assert_eq!(
                (found.summary.outside, found.summary.crack),
                (0, 0),
                "{has_one_front} {scale}"
            );
            // The nodes of the second ring lie on chords of the other mesh.
            assert!(found.summary.ends.unwrap().iter().all(|x| x.abs() < 1e-5));
        }
    }
}

#[test]
fn a_coarse_mesh_does_not_reach_into_a_body_that_ends_before() {
    let run = run_of(&Block::new(12, [1; 3], [1.; 3]), 8, linear);
    // The end is a fifth of an element away.
    let other = run_of(&Block::new(12, [50, 1, 1], [0.996, 1., 1.]), 8, linear);
    let found = compared(&run, &other, json!({"field": "displacement"})).unwrap();
    assert_eq!((found.summary.compared, found.summary.outside), (4, 4));
}

#[test]
fn bodies_in_two_units_of_length_are_not_compared() {
    let without = |size: f64| {
        let mut run = run_of(&Block::new(12, [2; 3], [size; 3]), 8, linear);
        let mesh = run.index["mesh"].as_object_mut().unwrap();
        mesh.remove("length_unit").unwrap();
        run
    };
    let agreed = json!({"is_agreed": true});
    for (run, other) in [(1., 1000.), (1000., 1.), (1., 10.)] {
        let why = compared(&without(run), &without(other), agreed.clone()).unwrap_err();
        assert!(why.contains("probably two units"), "{why}");
        let named = run_of(&Block::new(12, [2; 3], [run; 3]), 8, linear);
        assert!(compared(&named, &without(other), agreed.clone()).is_err());
    }
    let says = |found: &Found, text: &str| found.doubts.iter().any(|doubt| doubt.contains(text));
    let found = compared(&without(1.), &without(1.25), agreed.clone()).unwrap();
    assert!(says(&found, "1 x 1 x 1 here and 1.25 x 1.25 x 1.25"));
    assert!(says(&found, "check that it is the same"));
    let found = compared(&without(1.), &without(1.), agreed).unwrap();
    assert!(!says(&found, "same size"));
    // Named units are believed.
    let far = run_of(&Block::new(12, [2; 3], [20.; 3]), 8, linear);
    let found = compared(&run_of(&cube(12, 2), 8, linear), &far, json!({})).unwrap();
    assert!(says(&found, "same size") && !says(&found, "check that"));
}

#[test]
fn recovered_values_that_are_only_means_are_named_for_their_run() {
    let few = run_of(&Block::new(12, [1; 3], [1.; 3]), 1, linear);
    let many = run_of(&cube(12, 3), 8, linear);
    let ask = json!({"recovered": true});
    let says = |doubts: &[String], run: &str| {
        let start = format!("Recovered values of {run} are only the mean");
        doubts.iter().any(|text| text.starts_with(&start))
    };
    for (own, other, is_own) in [(&few, &many, true), (&many, &few, false)] {
        let doubts = compared(own, other, ask.clone()).unwrap().doubts;
        assert_eq!(says(&doubts, "this run"), is_own, "{doubts:?}");
        assert_eq!(says(&doubts, "the other run"), !is_own);
        let (own, other) = (own.open(), other.open());
        let table = series(&own, &other, &asked(ask.clone()), || false, |_| ()).unwrap();
        assert_eq!(says(&table.reasons, "this run"), is_own);
    }
}

#[test]
fn eroded_elements_of_either_run_have_no_difference() {
    let block = Block::new(12, [4, 1, 1], [4., 1., 1.]);
    let gone = |which: usize| (0..4).map(|n| n == which).collect::<Vec<_>>();
    let mut run = run_of(&block, 8, |[x, ..]| x);
    run.erode(gone(0));
    let mut other = run_of(&block, 8, |[x, ..]| x - 1.);
    other.erode(gone(3));
    let found = compared(&run, &other, json!({})).unwrap();
    assert_eq!((found.summary.compared, found.summary.eroded), (2, 2));
    // At other places too: the lower quarter of x belongs to an element that is gone there.
    let fine = Block::new(12, [8, 1, 1], [4., 1., 1.]);
    let found = compared(&run_of(&fine, 8, |[x, ..]| x), &other, json!({})).unwrap();
    assert_eq!((found.summary.compared, found.summary.eroded), (6, 2));
    near(&[found.summary.mean.unwrap()], &[1.], 1e-6);
}

#[test]
fn what_does_not_mean_the_same_is_refused_or_asked() {
    let block = cube(12, 2);
    let run = run_of(&block, 8, linear);
    let with = |key: &str, value: Value| {
        let mut other = run_of(&block, 8, linear);
        other.change("stress", key, value);
        other
    };
    let refused = |other: &Run, ask: Value| compared(&run, other, ask).unwrap_err();
    let of = refused(
        &with("measure", "Cauchy".into()),
        json!({"is_agreed": true}),
    );
    assert!(
        of.contains("different measures") && of.contains("Cauchy"),
        "{of}"
    );
    let of = refused(&with("unit", "mm".into()), json!({"is_agreed": true}));
    assert!(of.contains("cannot convert"), "{of}");
    let of = refused(
        &with("quantity", "strain".into()),
        json!({"is_agreed": true}),
    );
    assert!(of.contains("not the same quantity"), "{of}");
    let of = refused(&run, json!({"reduce": {"invariant": "signed_mises"}}));
    assert!(of.contains("jumps"), "{of}");
    assert!(refused(&run, json!({"other_field": "heat"})).contains("no field \"heat\""));

    let silent = with("unit", Value::Null);
    // This has a question of its own, so nobody is asked in two ways.
    let of = refused(&silent, json!({"is_agreed": true}));
    assert!(of.contains("names the unit of the field. Answer the questions about the other run"));
    let given = json!({"other_given": {"fields": {"stress": {"name": "stress", "unit": "kPa"}}}});
    let found = compared(&run, &silent, given).unwrap();
    assert!(found.doubts[0].starts_with("From the user, not from the other run: the stress is"));
    near(
        &[found.summary.other_mean.unwrap()],
        &[1e3 * found.summary.own_mean.unwrap()],
        1e-9,
    );
    // No question asks for the measure of a strain.
    let strain = |measure: Value| {
        let mut run = with("quantity", "strain".into());
        run.change("stress", "measure", measure);
        run
    };
    let [own, other] = [strain("Green-Lagrange".into()), strain(Value::Null)];
    let of = compared(&own, &other, json!({})).unwrap_err();
    assert!(
        of.contains("measure of the stress or strain. Say that it is the same"),
        "{of}"
    );
    let found = compared(&own, &other, json!({"is_agreed": true})).unwrap();
    assert!(found.doubts[0].contains("From the user"));
    // A ratio has no unit.
    let ratio = compared(
        &run,
        &silent,
        json!({"reduce": {"invariant": "triaxiality"}}),
    );
    assert!(ratio.unwrap().doubts.is_empty());
    let mut quiet = run_of(&block, 8, linear);
    quiet.change("stress", "unit", Value::Null);
    let found = compared(&quiet, &silent, json!({})).unwrap();
    assert!(found.doubts[0].contains("None of the two runs names the unit"));
    // The unit is in J2 twice.
    let other = with("unit", "kPa".into());
    let found = compared(&run, &other, json!({"reduce": {"invariant": "j2"}})).unwrap();
    near(
        &[found.summary.other_mean.unwrap()],
        &[1e6 * found.summary.own_mean.unwrap()],
        1e-6,
    );
}

/// Without a name for any unit, as the solvers of NumerixWeave write their runs.
fn silent(mut run: Run) -> Run {
    for step in run.index["steps"].as_array_mut().unwrap() {
        for field in step["fields"].as_object_mut().unwrap().values_mut() {
            field["unit"] = Value::Null;
        }
    }
    run.index["mesh"]["length_unit"] = Value::Null;
    run
}

#[test]
fn one_answer_for_each_run_names_all_of_its_units() {
    let own = silent(run_of(&cube(12, 2), 8, |x| 1e6 * linear(x)));
    // The same body in mm and MPa, with other elements.
    let other = Block::new(10, [3; 3], [1000.; 3]);
    let other = silent(run_of(&other, 1, |x| linear(x.map(|x| x / 1000.))));
    let named = run_of(&cube(12, 2), 8, |x| 1e6 * linear(x));
    let asks = |run: &Run, other: &Run, change: Value| {
        let found = facts(&run.open(), &other.open(), &asked(change));
        [found.own, found.other].map(|all| {
            let words = |ask: &crate::analysis::asks::Ask| (ask.label.clone(), ask.is_needed);
            all.iter().map(words).collect::<Vec<_>>()
        })
    };
    let units = |is_needed: bool| vec![("Units of the run".to_string(), is_needed)];
    // Nobody has to answer when both are silent, but the sizes show that it is wise.
    assert_eq!(asks(&own, &other, json!({})), [units(false), units(false)]);
    assert!(compared(&own, &other, json!({}))
        .unwrap_err()
        .contains("probably two units"));
    let [si, mm] = [json!({"units": "m, kg, s"}), json!({"units": "mm, t, s"})];
    assert_eq!(
        asks(&own, &other, json!({"given": si})),
        [units(false), units(true)]
    );
    // What the index names is not asked.
    assert_eq!(asks(&named, &other, json!({})), [vec![], units(true)]);
    assert!(compared(&named, &other, json!({}))
        .unwrap_err()
        .contains("the unit of the field and the unit of length. Answer"));

    let both = json!({"given": si, "other_given": mm});
    assert_eq!(
        asks(&own, &other, both.clone()),
        [units(false), units(false)]
    );
    let found = compared(&own, &other, both.clone()).unwrap();
    assert!(root(&found) < 1., "{:?}", found.summary);
    assert_eq!(
        (found.summary.outside, found.unit.as_deref()),
        (0, Some("Pa"))
    );
    let unit = |column: usize| found.largest.columns[column].unit.as_deref();
    assert_eq!((unit(1), unit(4)), (Some("m"), Some("Pa")));
    let says = |text: &str| found.doubts.iter().any(|doubt| doubt.contains(text));
    assert!(says("not from this run: the run uses m, kg, s"));
    assert!(says("not from the other run: the run uses mm, t, s"));
    assert!(!says("None of the two runs"));
    // Another answer is another place in the other mesh, also for a run that is still in memory.
    let (run, there) = (own.open(), other.open());
    assert!(step(&run, &there, &asked(both), 0).is_ok());
    let wrong = json!({"given": mm, "other_given": mm});
    let corner = step(&run, &there, &asked(wrong), 0).unwrap();
    near(
        &[corner.summary.other_mean.unwrap()],
        &[linear([0.; 3])],
        1e-2,
    );
    // An answer against the index is no answer.
    let against = json!({"given": mm, "other_given": mm});
    assert!(compared(&named, &other, against)
        .unwrap_err()
        .contains("The run names the unit"));
    assert!(
        compared(&other, &named, json!({"given": mm, "other_given": mm}))
            .unwrap_err()
            .starts_with("In the other run: The run names the unit")
    );
}

#[test]
fn a_grid_has_the_same_question_about_its_units() {
    let folders = [(); 2].map(|_| crate::view::tests::Run::new());
    let [run, other] = folders
        .each_ref()
        .map(|folder| grid(folder, 0., |n| n as f32));
    let ask = asked(json!({"field": "phase"}));
    let found = facts(&run, &other, &ask);
    assert_eq!(found.own[0].label, "Units of the run");
    let of = asked(json!({"field": "phase", "given": {"units": "m, kg, s"}}));
    assert!(facts(&run, &other, &of).other[0].is_needed);
    let refused = step(&run, &other, &of, 0).unwrap_err();
    assert!(refused.contains("the unit of length. Answer the questions about the other run"));
}

#[test]
fn a_measure_that_only_one_run_names_is_asked_once() {
    let block = cube(12, 2);
    let mut run = run_of(&block, 8, linear);
    run.change("stress", "measure", "Cauchy".into());
    let mut other = run_of(&block, 8, linear);
    other.change("stress", "measure", Value::Null);
    let found = facts(&run.open(), &other.open(), &asked(json!({})));
    assert!(found.own.is_empty() && found.other[0].is_needed);
    assert_eq!(found.other[0].label, "Which stress is \"stress\"?");
    let of = |measure: &str| {
        let field = json!({"stress": {"name": "stress", "measure": measure}});
        compared(&run, &other, json!({"other_given": {"fields": field}}))
    };
    assert!(of("small strain")
        .unwrap_err()
        .contains("different measures"));
    assert!(of("Cauchy").is_ok());
    // The same measure in other words, and an answer against what the run says of its deformation.
    other.change("stress", "measure", "Cauchy stress".into());
    assert!(compared(&run, &other, json!({})).unwrap().doubts.is_empty());
    other.change("stress", "measure", Value::Null);
    other.index["run"] = json!({"deformation": "small"});
    let field = json!({"stress": {"name": "stress", "measure": "Cauchy"}});
    let found = compared(&run, &other, json!({"other_given": {"fields": field}})).unwrap();
    assert!(
        found.doubts[0].contains("although the run says that the deformation is small"),
        "{:?}",
        found.doubts
    );
}

#[test]
fn a_curve_is_of_the_places_that_are_selected_in_the_shown_run() {
    let block = Block::new(12, [4, 1, 1], [4., 1., 1.]);
    let with_set = |elements: [i32; 2], first: f64| {
        let mut run = Run::new(&block, "static");
        let stress = block.at_points(8, |[x, ..]| vec![first + x.floor(), 0., 0., 0., 0., 0.]);
        run.step().field("stress", "Pa", stress);
        run.index["mesh"]["element_sets"]["some"] = run.whole("some", &[2], elements);
        silent(run)
    };
    let (run, other) = (with_set([0, 1], 0.), with_set([2, 3], 10.));
    let set = json!({"of": "elements", "changes": [{"add": {"element_set": "some"}}]});
    let of = Of::Selection(serde_json::from_value(set).unwrap());
    let given = json!({"given": {"units": "m, kg, s"}, "other_given": {"units": "m, kg, s"}});
    let (run, other) = (run.open(), other.open());
    let table = curve(&run, &other, &asked(given), &of, || false, |_| ()).unwrap();
    // Elements 0 and 1 of the other run, and not those of its own set.
    near(&[table.rows[0].values[0].unwrap()], &[10.5], 1e-9);
    // The curve of this run has no unit either, and both belong in one chart.
    assert_eq!(table.columns[0].unit, None);
    let says = |text: &str| table.notes.iter().any(|note| note.contains(text));
    assert!(says("selected in the shown run") && says("The numbers are in Pa"));
}

#[test]
fn components_go_by_their_names() {
    let block = cube(12, 2);
    let field = |order: [usize; 6]| {
        let of = move |[x, ..]: Vector| order.map(|n| n as f64 + x).to_vec();
        let mut run = Run::new(&block, "static");
        run.step().field("stress", "Pa", block.at_points(8, of));
        run
    };
    let run = field([0, 1, 2, 3, 4, 5]);
    let mut other = field([0, 1, 2, 3, 5, 4]);
    other.change(
        "stress",
        "components",
        json!(["xx", "yy", "zz", "yx", "zy", "zx"]),
    );
    for place in 0..6 {
        let found = compared(&run, &other, json!({"reduce": {"component": place}})).unwrap();
        assert!(root(&found) < 1e-12, "{place}");
    }
}

#[test]
fn a_relative_difference_needs_a_value_to_compare_with() {
    let block = Block::new(12, [10, 1, 1], [1.; 3]);
    let run = run_of(&block, 8, |[x, ..]| 1.1 * (x - 0.05));
    let other = run_of(&block, 8, |[x, ..]| x - 0.05);
    let found = compared(&run, &other, json!({"is_relative": true})).unwrap();
    // The first element has zero.
    assert_eq!((found.summary.compared, found.summary.small), (10, 1));
    near(&[found.summary.relative.unwrap()], &[10.], 1e-9);
    let (run, other) = (run.open(), other.open());
    let bytes = numbers(
        &run,
        &other,
        &asked(json!({"is_relative": true})),
        &picture(),
    )
    .unwrap();
    let real: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    assert_eq!(bytes[0], 2);
    assert!((real[1] - 10.).abs() < 1e-4 && (real[3] - 10.).abs() < 1e-4);
    assert!(real[5..]
        .iter()
        .all(|x| x.is_nan() || (x - 10.).abs() < 1e-4));
    let lode = json!({"is_relative": true, "reduce": {"invariant": "lode_parameter"}});
    assert!(step(&run, &other, &asked(lode), 0)
        .unwrap_err()
        .contains("no meaning"));
}

fn picture() -> Wanted {
    serde_json::from_value(
        json!({"step": 0, "field": "stress", "reduce": {"component": 0}, "layer": null}),
    )
    .unwrap()
}

#[test]
fn a_click_and_the_list_have_the_numbers_of_both_runs() {
    let block = Block::new(12, [10, 10, 1], [1., 1., 0.1]);
    let run = run_of(&block, 8, |[x, y, _]| {
        if x > 0.9 && y > 0.9 {
            7.
        } else {
            1. + 0.1 * x
        }
    });
    let other = run_of(&block, 8, |[x, ..]| 1. + 0.1 * x);
    let found = compared(&run, &other, json!({})).unwrap();
    let first = &found.largest.rows[0].values;
    let first: Vec<f64> = first.iter().map(|x| x.unwrap()).collect();
    near(&first[..4], &[99., 0.95, 0.95, 0.05], 1e-9);
    near(&first[4..7], &[7., 1.095, 5.905], 1e-9);
    let [own, there] = [run.open(), other.open()];
    let here = at(&own, &there, &asked(json!({})), 0, &[99]).unwrap();
    near(
        &[here[0].own.unwrap(), here[0].other.unwrap()],
        &[7., 1.095],
        1e-9,
    );
    assert!(at(&own, &there, &asked(json!({})), 0, &[100]).is_err());
}

#[test]
fn places_in_the_list_are_apart() {
    let block = Block::new(12, [40, 1, 1], [40., 1., 1.]);
    let run = run_of(&block, 8, |[x, ..]| x);
    let found = compared(&run, &run_of(&block, 8, |_| 0.), json!({})).unwrap();
    let place = |row: &crate::analysis::series::Row| [1, 2, 3].map(|n| row.values[n].unwrap());
    let rows = &found.largest.rows;
    assert_eq!(rows.len(), 10);
    for (n, row) in rows.iter().enumerate() {
        assert!(rows[..n]
            .iter()
            .all(|other| length(minus(place(row), place(other))) > 1.9));
    }
}

#[test]
fn a_node_between_regions_has_a_difference_for_each() {
    let block = Block::new(12, [4, 2, 2], [2., 1., 1.]);
    let run_with = |jump: f64, block: &Block| {
        let of = |[x, ..]: Vector| vec![if x < 1. { 1. } else { jump }, 0., 0., 0., 0., 0.];
        let mut run = Run::new(block, "static");
        run.step().field("stress", "Pa", block.at_points(8, of));
        // Elements without a region are a part of their own.
        let regions = (0..block.elements.len()).map(|n| i32::from(block.middle(n)[0] > 1.) - 1);
        run.regions(regions.collect(), json!([]));
        run
    };
    let run = run_with(5., &block);
    for other in [
        run_with(3., &block),
        run_with(3., &Block::new(12, [6, 3, 3], [2., 1., 1.])),
    ] {
        let ask = json!({"recovered": true});
        let found = compared(&run, &other, ask.clone()).unwrap();
        near(&found.summary.ends.unwrap(), &[0., 2.], 1e-6);
        let node = block.nodes_where(|x| (x[0] - 1.).abs() < 1e-9)[0] as usize;
        let sides = at(&run.open(), &other.open(), &asked(ask), 0, &[node]).unwrap();
        let mut all: Vec<f64> = sides
            .iter()
            .map(|side| side.own.unwrap() - side.other.unwrap())
            .collect();
        all.sort_by(f64::total_cmp);
        near(&all, &[0., 2.], 1e-6);
        let mut regions: Vec<_> = sides.iter().map(|side| side.region).collect();
        regions.sort_unstable();
        assert_eq!(regions, [Some(-1), Some(0)]);
    }
}

#[test]
fn steps_go_together_by_time_without_values_between() {
    let steps = |times: &[f64]| -> Vec<Step> {
        let all = times.iter().enumerate();
        all.map(|(n, time)| {
            serde_json::from_value(json!({"step": 10 * n, "time": time, "fields": {}})).unwrap()
        })
        .collect()
    };
    let fine = steps(&[0., 0.5, 1., 1.5, 2., 2.5]);
    let coarse = steps(&[0., 1.1, 2.]);
    // Each step of the coarse run once, and none for those between and after.
    assert_eq!(
        partners(&fine, &coarse, Matching::Time, 1.),
        [Some(0), None, Some(1), None, Some(2), None]
    );
    assert_eq!(
        partners(&coarse, &fine, Matching::Time, 1.),
        [Some(0), Some(2), Some(4)]
    );
    assert_eq!(
        partners(&coarse, &fine, Matching::Number, 1.),
        [Some(0), Some(1), Some(2)]
    );
    assert_eq!(
        partners(&coarse, &fine, Matching::Step(50), 1.),
        [Some(5); 3]
    );
}

/// Two runs over time, the other one with half the steps.
fn over_time() -> [Run; 2] {
    let block = cube(12, 2);
    let make = |times: &[f64], factor: f64| {
        let mut run = Run::new(&block, "static");
        for time in times {
            let of = |_| vec![factor * (1. + time), 0., 0., 0., 0., 0.];
            run.step().field("stress", "Pa", block.at_points(8, of));
            let last = run.index["steps"].as_array().unwrap().len() - 1;
            run.index["steps"][last]["time"] = json!(time);
        }
        run
    };
    [make(&[0., 1., 2., 3.], 1.), make(&[0., 2.1], 2.)]
}

#[test]
fn a_table_has_the_steps_with_a_partner_and_says_what_is_left_out() {
    let both = over_time();
    let [run, other] = both.each_ref().map(Run::open);
    let table = series(
        &run,
        &other,
        &asked(json!({"matching": "time"})),
        || false,
        |_| (),
    )
    .unwrap();
    let column = |start: &str| {
        let place = table
            .columns
            .iter()
            .position(|column| column.name.starts_with(start))
            .unwrap();
        table
            .rows
            .iter()
            .map(|row| row.values[place].unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        table
            .rows
            .iter()
            .map(|row| row.step.unwrap())
            .collect::<Vec<_>>(),
        [0, 2]
    );
    near(&column("mean of this run"), &[1., 3.], 1e-12);
    near(&column("mean of run \"B\""), &[2., 6.2], 1e-12);
    near(
        &column("root mean square of the difference"),
        &[1., 3.2],
        1e-12,
    );
    near(&column("step of run"), &[0., 1.], 1e-12);
    assert!(table.says("times differ, by up to 0.1000"));
    assert!(table.says("2 of 4 steps have no partner"));
    assert_eq!(table.status, Status::Estimate);

    let one = step(&run, &other, &asked(json!({"matching": "time"})), 2).unwrap();
    assert_eq!((one.other_step, one.other_time), (1, Some(2.1)));
    assert_eq!(one.steps, [0, 2]);
    assert!(one
        .doubts
        .iter()
        .any(|text| text.starts_with("The times differ by")));
    let none = step(&run, &other, &asked(json!({"matching": "time"})), 1).unwrap_err();
    assert!(none.contains("Nothing is computed between steps"), "{none}");
}

#[test]
fn a_curve_of_the_other_run_has_the_unit_and_the_steps_of_this_one() {
    let mut both = over_time();
    both[1].change("stress", "unit", "kPa".into());
    let [run, other] = both.each_ref().map(Run::open);
    let of_time = asked(json!({"matching": "time"}));
    let table = curve(&run, &other, &of_time, &Of::Whole, || false, |_| ()).unwrap();
    assert!(table.title.starts_with("run \"B\": "));
    assert_eq!(table.columns[0].unit.as_deref(), Some("Pa"));
    let first: Vec<f64> = table
        .rows
        .iter()
        .map(|row| row.values[0].unwrap())
        .collect();
    near(&first, &[2000., 6200.], 1e-12);
    assert_eq!(
        table.rows.iter().map(|row| row.step).collect::<Vec<_>>(),
        [Some(0), Some(2)]
    );
    assert_eq!(table.rows[1].time, Some(2.1));
    assert_eq!(table.rows[1].values.last().unwrap(), &Some(1.));
    assert!(curve(
        &run,
        &other,
        &of_time,
        &Of::Place(vec![0]),
        || false,
        |_| ()
    )
    .is_ok());
    let fine = run_of(&cube(12, 3), 8, linear);
    let fine = fine.open();
    let by_number = asked(json!({}));
    let refused = curve(
        &run,
        &fine,
        &by_number,
        &Of::Place(vec![0]),
        || false,
        |_| (),
    );
    assert!(refused.unwrap_err().contains("The meshes differ"));
}

/// A grid of 3 x 4 x 5 cells with a number for each.
fn grid(run: &crate::view::tests::Run, origin: f64, of: fn(usize) -> f32) -> Arc<Opened> {
    let mut field = run.floats("phase", &[3, 4, 5], (0..60).map(of));
    field["at"] = "cell".into();
    let shape = json!({"shape": [3, 4, 5], "spacing": [1, 1, 2], "origin": [origin, 0, 0]});
    run.index(
        ("grid", shape),
        json!([{"step": 0, "fields": {"phase": field}}]),
    )
    .unwrap();
    Views::default().open(run.path()).unwrap()
}

#[test]
fn cells_of_the_same_grid_are_compared_and_others_refused() {
    let folders = [(); 3].map(|_| crate::view::tests::Run::new());
    let run = grid(&folders[0], 0., |n| {
        if n == 7 {
            f32::NAN
        } else {
            2. * n as f32
        }
    });
    let other = grid(&folders[1], 0., |n| n as f32);
    let ask = |change: Value| {
        let mut all = json!({"field": "phase"});
        all.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        asked(all)
    };
    let found = step(&run, &other, &ask(json!({})), 0).unwrap();
    assert_eq!((found.summary.compared, found.summary.empty), (59, 1));
    near(&found.summary.ends.unwrap(), &[0., 59.], 1e-12);
    near(&[found.summary.mean.unwrap()], &[(1770. - 7.) / 59.], 1e-12);
    // The last cell, and its middle.
    let first: Vec<f64> = found.largest.rows[0].values[..4]
        .iter()
        .map(|x| x.unwrap())
        .collect();
    near(&first, &[59., 2.5, 3.5, 9.], 1e-12);
    let mut layer = picture();
    layer.field = "phase".into();
    layer.layer = Some((0, 0));
    let real = |ask: &Asked| -> Vec<f32> {
        let bytes = numbers(&run, &other, ask, &layer).unwrap();
        bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect()
    };
    // y runs fastest in a layer across x, and z in the file.
    assert_eq!(real(&ask(json!({})))[5..9], [0., 5., 10., 15.]);
    let relative = real(&ask(json!({"is_relative": true})));
    assert!(relative[5].is_nan());
    assert_eq!(relative[6..9], [100., 100., 100.]);
    let place = at(&run, &other, &ask(json!({})), 0, &[2, 3, 4]).unwrap();
    assert_eq!((place[0].own, place[0].other), (Some(118.), Some(59.)));

    let table = series(&run, &other, &ask(json!({})), || false, |_| ()).unwrap();
    near(&[table.rows[0].values[8].unwrap()], &[59.], 1e-12);
    let moved = grid(&folders[2], 0.5, |n| n as f32);
    assert!(step(&run, &moved, &ask(json!({})), 0)
        .unwrap_err()
        .contains("only when they are the same"));
    let mesh = run_of(&cube(12, 2), 8, linear);
    let mesh = mesh.open();
    let mut to_mesh = ask(json!({}));
    to_mesh.other_field = Some("stress".into());
    to_mesh.is_agreed = true;
    assert!(step(&run, &mesh, &to_mesh, 0).is_err());
}

#[test]
fn cells_too_near_to_zero_are_counted_and_have_no_percent_in_the_list() {
    let folders = [(); 2].map(|_| crate::view::tests::Run::new());
    let run = grid(&folders[0], 0., |n| match n {
        0..=2 => 100. + n as f32,
        59 => 1000.,
        _ => n as f32,
    });
    // The largest number has no difference. A percent of it is 10.
    let other = grid(&folders[1], 0., |n| if n == 59 { 1000. } else { n as f32 });
    let ask = asked(json!({"field": "phase", "is_relative": true}));
    let found = step(&run, &other, &ask, 0).unwrap();
    assert_eq!((found.summary.compared, found.summary.small), (60, 10));
    let rows = &found.largest.rows;
    assert!(rows.len() == 3 && rows.iter().all(|row| row.values[7].is_none()));
    let mut layer = picture();
    layer.field = "phase".into();
    layer.layer = Some((2, 0));
    let bytes = numbers(&run, &other, &ask, &layer).unwrap();
    let real = bytes.chunks_exact(4).skip(5);
    let real: Vec<f32> = real
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    // Cells 0 and 5 of the layer are below 10.
    assert_eq!(real.iter().filter(|x| x.is_nan()).count(), 2);
}

/// `cargo test --release --lib two_meshes_of_a_million -- --ignored --nocapture` says how long a
/// comparison takes. With `NW_GRADED=1` most elements lie around one edge.
#[test]
#[ignore = "takes long and measures only"]
fn two_meshes_of_a_million_elements() {
    let graded = std::env::var("NW_GRADED").is_ok();
    let place = move |[x, y, z]: Vector| match graded {
        true => [x * x * x, y * y * y, z],
        false => [x, y, z],
    };
    let mut both = [[100; 3], [98, 101, 101]]
        .map(|counts| run_of(&Block::new(12, counts, [1.; 3]).moved(place), 8, linear));
    // More steps show how long each takes after the first.
    for run in &mut both {
        for step in 1..4 {
            let mut next = run.index["steps"][0].clone();
            next["step"] = step.into();
            run.index["steps"].as_array_mut().unwrap().push(next);
        }
    }
    let [run, other] = both.each_ref().map(Run::open);
    for ask in [
        json!({}),
        json!({"recovered": true}),
        json!({"field": "displacement"}),
    ] {
        let asked = asked(ask.clone());
        let mut before = std::time::Instant::now();
        let mut took = || {
            let time = before.elapsed().as_millis();
            before = std::time::Instant::now();
            time
        };
        let found = step(&run, &other, &asked, 0).unwrap();
        let first = took();
        numbers(&run, &other, &asked, &picture()).unwrap();
        let drawn = took();
        let table = series(&run, &other, &asked, || false, |_| ()).unwrap();
        println!(
            "{ask}: first {first} ms, picture {drawn} ms, table with 4 steps {} ms, difference {:?}, {} rows",
            took(),
            found.summary.ends,
            table.rows.len()
        );
    }
    let memory = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    println!(
        "{} kB in memory now",
        String::from_utf8_lossy(&memory.stdout).trim()
    );
}

/// `NW_VIEW_RUN=<folder> NW_OTHER_RUN=<folder> NW_COMPARE=<json> cargo test --release --lib
/// two_real_runs -- --ignored --nocapture` compares two runs of your own. `NW_COMPARE` has the keys of
/// the question that differ from xx of the stress, by the number of the step.
#[test]
#[ignore = "needs the folders of two runs"]
fn two_real_runs() {
    let open = |name: &str| {
        Views::default()
            .open(Path::new(&std::env::var(name).unwrap()))
            .unwrap()
    };
    let (run, other) = (open("NW_VIEW_RUN"), open("NW_OTHER_RUN"));
    let change = std::env::var("NW_COMPARE").unwrap_or("{}".into());
    let asked = asked(serde_json::from_str(&change).unwrap());
    let last = run.results.steps.last().unwrap().step;
    let start = std::time::Instant::now();
    let found = step(&run, &other, &asked, last).unwrap();
    println!(
        "{} ms, same mesh: {}",
        start.elapsed().as_millis(),
        found.is_same_mesh
    );
    println!("{:?}\n{:?}\n{:?}", found.summary, found.doubts, found.notes);
    println!("{}", found.largest.csv());
    println!(
        "{}",
        series(&run, &other, &asked, || false, |_| ())
            .unwrap()
            .csv()
    );
}

/// Two runs of one body that is loaded in the same way: in m, kg, s and in mm, g, ms. None names a unit.
fn in_two_systems() -> [Run; 2] {
    let make = |size: f64, unit: f64, times: &[f64], seconds: f64| {
        let block = Block::new(12, [2; 3], [size; 3]);
        let mut run = Run::new(&block, "static");
        for time in times {
            let load = (1. + 1e3 * seconds * time) * 1e6 / unit;
            let of = |_| vec![load, 0., 0., 0., 0., 0.];
            run.step().field("stress", "", block.at_points(8, of));
            let last = run.index["steps"].as_array().unwrap().len() - 1;
            run.index["steps"][last]["time"] = json!(time);
        }
        run.index["mesh"]["length_unit"] = Value::Null;
        run.change("stress", "unit", Value::Null);
        run
    };
    [
        make(1., 1., &[0., 1e-3, 2e-3, 3e-3], 1.),
        make(1e3, 1e6, &[0., 2.], 1e-3),
    ]
}

#[test]
fn times_of_named_units_are_converted() {
    let both = in_two_systems();
    let [run, other] = both.each_ref().map(Run::open);
    let ask = asked(json!({"matching": "time", "given": {"units": "m, kg, s"},
        "other_given": {"units": "mm, g, ms"}}));
    let found = step(&run, &other, &ask, 2).unwrap();
    assert_eq!((found.other_step, &found.steps[..]), (1, &[0, 2][..]));
    near(&[found.other_time.unwrap()], &[2e-3], 1e-12);
    near(
        &found.summary.ends.unwrap().map(|x| 1. + 1e-6 * x),
        &[1.; 2],
        1e-9,
    );
    assert!(!found
        .doubts
        .iter()
        .any(|text| text.contains("times differ")));
    assert!(found
        .notes
        .iter()
        .any(|text| text.contains("are converted")));

    let table = series(&run, &other, &ask, || false, |_| ()).unwrap();
    let steps: Vec<_> = table.rows.iter().map(|row| row.step).collect();
    assert_eq!(steps, [Some(0), Some(2)]);
    assert!(!table.says("times differ") && table.says("times of the other run are converted"));

    let table = curve(&run, &other, &ask, &Of::Whole, || false, |_| ()).unwrap();
    let times: Vec<f64> = table.rows.iter().map(|row| row.time.unwrap()).collect();
    near(&times, &[0., 2e-3], 1e-12);
    let steps: Vec<_> = table.rows.iter().map(|row| row.step).collect();
    assert_eq!(steps, [Some(0), Some(2)]);
}

#[test]
fn steps_do_not_go_together_by_times_in_different_units() {
    let [mut run, mut other] = in_two_systems();
    // Only milliseconds go with GPa and mm.
    run.index["mesh"]["length_unit"] = "m".into();
    run.change("stress", "unit", "Pa".into());
    other.index["mesh"]["length_unit"] = "mm".into();
    other.change("stress", "unit", "GPa".into());
    let (run, other) = (run.open(), other.open());
    let by_time = asked(json!({"matching": "time"}));
    let refusals = [
        step(&run, &other, &by_time, 0).unwrap_err(),
        series(&run, &other, &by_time, || false, |_| ()).unwrap_err(),
        curve(&run, &other, &by_time, &Of::Whole, || false, |_| ()).unwrap_err(),
    ];
    for why in refusals {
        assert!(
            why.contains("in s here and in ms in the other run"),
            "{why}"
        );
    }
    let found = step(&run, &other, &asked(json!({})), 1).unwrap();
    assert!(!found
        .doubts
        .iter()
        .any(|text| text.contains("times differ")));

    // Where one unit is known only, or none, the table says that nothing was converted.
    let both = in_two_systems();
    let [run, other] = both.each_ref().map(Run::open);
    let each = json!({"units": "each", "length_unit": "mm",
        "fields": {"stress": {"name": "stress", "unit": "MPa"}}});
    let ask =
        asked(json!({"matching": "time", "given": {"units": "m, kg, s"}, "other_given": each}));
    let found = step(&run, &other, &ask, 0).unwrap();
    let words = "nothing tells the unit of time of the other run";
    assert!(
        found.doubts.iter().any(|text| text.contains(words)),
        "{:?}",
        found.doubts
    );
    assert!(found
        .notes
        .iter()
        .any(|text| text.contains("compared as they are")));
}
