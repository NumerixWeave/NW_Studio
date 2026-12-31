//! J and K of runs on disk, with solutions that are known.

use super::*;
use crate::analysis::fracture::tests::mesh::{around_tip, Block as Cut, Model, HEXAHEDRA};
use crate::analysis::fracture::tests::{collapsed, plate, STEEL};
use crate::analysis::fracture::{fracture, Fracture};

const J: &str = "J, mean along the front";
const KI: &str = "KI, mean along the front";

/// The block of a model with one kind of elements.
fn block_of(model: &Model) -> Block {
    let group = &model.body.groups[0];
    let nodes = group.nodes.chunks(group.element.nodes.len());
    Block {
        kind: group.element.vtk_type,
        places: model.body.places.clone(),
        elements: nodes.map(<[u32]>::to_vec).collect(),
    }
}

/// A run with a step for each load, as a part of that of the model.
fn run_of(model: &Model, loads: &[f64]) -> Run {
    let mut run = Run::new(&block_of(model), "static");
    run.index["mesh"]["materials"] = json!([{"law": "elastic", "youngs_modulus": 200.0,
        "modulus_unit": "Pa", "poissons_ratio": 0.3, "density": 2.0, "density_unit": "kg/m3"}]);
    for load in loads {
        let scaled = |all: Vec<f64>| all.into_iter().map(|x| load * x).collect();
        let stress = model.stress.iter().copied().flatten().collect();
        let moved = model.displacement.iter().copied().flatten().collect();
        run.step()
            .field("stress", "Pa", scaled(stress))
            .field("displacement", "m", scaled(moved));
    }
    run
}

fn about(front: &[u32]) -> Value {
    json!({"analysis": {"kind": "sharp_crack", "of": "front", "is_plane_stress": false, "rings": 6},
        "set": {"nodes": front}})
}

fn with(mut question: Value, key: &str, value: Value) -> Value {
    question["analysis"][key] = value;
    question
}

fn numbers(table: &Series, name: &str) -> Vec<Option<f64>> {
    let place = table.columns.iter().position(|column| column.name == name);
    let place = place.unwrap_or_else(|| panic!("no column {name}: {:?}", table.columns));
    table.rows.iter().map(|row| row.values[place]).collect()
}

fn missing(facts: &Facts) -> String {
    let all = facts.analyses.iter().flat_map(|one| &one.missing);
    all.cloned().collect::<Vec<_>>().join(" ")
}

fn truth(model: &Model) -> Fracture {
    fracture(&model.body, &model.step(), &model.crack, Some(&STEEL), 6).unwrap()
}

/// The plate with an edge crack, whose J and K are compared with the handbook beside `fracture`.
#[test]
fn a_solved_plate_on_disk_has_its_j_and_k() {
    let model = plate();
    let mut run = run_of(&model, &[0., 0.5, 1.]);
    let known = truth(&model);
    let handbook = 2.826 * (0.5 * std::f64::consts::PI).sqrt();
    let table = run.ask(about(&model.crack.front)).unwrap();
    let j = numbers(&table, J).map_all();
    near(
        &j,
        &[0., 0.25e-3 * known.value.j, 1e-3 * known.value.j],
        1e-9,
    );
    let k = numbers(&table, KI).map_all();
    let own = 1e-6 * known.value.k.unwrap()[0];
    near(&k, &[0., 0.5 * own, own], 1e-9);
    near(&k[2..], &[0.942e-6 * handbook], 0.003);
    let units: Vec<_> = [J, KI, "T-stress, mean along the front"]
        .iter()
        .map(|name| table.columns.iter().find(|column| column.name == *name))
        .map(|column| column.unwrap().unit.clone().unwrap())
        .collect();
    assert_eq!(units, ["kJ/m²", "MPa√m", "MPa"]);
    assert_eq!(table.status, Status::Estimate, "{:?}", table.reasons);
    let reasons = table.reasons.join(" ");
    for words in [
        // The handbook says 9.6 %. This plate had no part in the numbers of the estimate.
        "J is too low by about 8.7 %",
        "J from K differs by 2.0 %",
        "Checked: nodes",
    ] {
        assert!(reasons.contains(words), "{words}: {reasons}");
    }
    assert!(table.csv().contains("# status: estimate\n"));

    // The same body in millimetres, with a stress in MPa and a modulus in GPa.
    let places = model
        .body
        .places
        .iter()
        .flatten()
        .map(|x| 1e3 * x)
        .collect();
    let points = run.floats("points", &[model.body.places.len(), 3], places);
    run.index["mesh"]["points"] = points;
    run.index["mesh"]["length_unit"] = "mm".into();
    run.change("stress", "unit", "MPa".into());
    run.index["mesh"]["materials"][0]["youngs_modulus"] = 0.2.into();
    run.index["mesh"]["materials"][0]["modulus_unit"] = "GPa".into();
    let other = run.ask(about(&model.crack.front)).unwrap();
    near(&numbers(&other, J).map_all(), &j.map(|j| 1e6 * j), 1e-9);
    near(
        &numbers(&other, KI).map_all(),
        &k.iter().map(|k| 1e6 * k).collect::<Vec<_>>(),
        1e-9,
    );

    // Without a unit of the mesh nothing is converted, and the table says so.
    run.index["mesh"]["length_unit"] = Value::Null;
    let raw = run.ask(about(&model.crack.front)).unwrap();
    assert!(raw
        .columns
        .iter()
        .all(|column| column.name != J || column.unit.is_none()));
    assert!(raw
        .reasons
        .iter()
        .any(|text| text.contains("Name all units")));
}

/// Only what was compared with known solutions of a solver is not on trial.
#[test]
fn a_crack_of_another_kind_than_those_compared_is_on_trial() {
    let model = plate();
    let about_plate = || about(&model.crack.front);
    let on_trial = |run: &Run, question: Value, words: &str| {
        let table = run.ask(question).unwrap();
        // A Cauchy stress at the large strain of this model does not balance either.
        assert!(
            table.status >= Status::Trial,
            "{words}: {:?}",
            table.reasons
        );
        let reason = table
            .reasons
            .iter()
            .find(|why| why.contains("have been compared"));
        assert!(reason.unwrap().contains(words), "{words}: {reason:?}");
    };
    let run = run_of(&model, &[1.]);
    let plane_stress = with(about_plate(), "is_plane_stress", true.into());
    on_trial(&run, plane_stress, "it is taken as plane stress");

    let mut run = run_of(&model, &[1.]);
    run.change("stress", "measure", "Cauchy".into());
    on_trial(&run, about_plate(), "not that of small strain");

    let points = model.stress.len();
    let mut run = run_of(&model, &[1.]);
    run.index["mesh"]["materials"][0]["law"] = "von_mises".into();
    run.field("equivalent_plastic_strain", "", vec![0.; points]);
    on_trial(&run, about_plate(), "not named as linear elastic");

    let mut run = run_of(&model, &[1.]);
    run.field(
        "acceleration",
        "m/s2",
        vec![0.; 3 * model.body.places.len()],
    );
    run.index["analysis"] = "dynamic".into();
    on_trial(&run, about_plate(), "it is not static");

    // Half as much KII as KI.
    let model = cut(HEXAHEDRA);
    on_trial(
        &run_of(&model, &[1.]),
        about(&model.crack.front),
        "its crack is sheared",
    );
}

trait All {
    /// Not a number where there is none.
    fn map_all(self) -> Vec<f64>;
}

impl All for Vec<Option<f64>> {
    fn map_all(self) -> Vec<f64> {
        self.into_iter().map(|x| x.unwrap_or(f64::NAN)).collect()
    }
}

trait Each {
    fn map(&self, of: impl Fn(f64) -> f64) -> Vec<f64>;
}

impl Each for Vec<f64> {
    fn map(&self, of: impl Fn(f64) -> f64) -> Vec<f64> {
        self.iter().map(|x| of(*x)).collect()
    }
}

/// A block of three elements along the front, under modes I and II.
fn cut(change: Cut) -> Model {
    let block = Cut {
        side: 5,
        ahead: 5,
        behind: 5,
        along: 3,
        ..change
    };
    block.with(&STEEL, |x| (x, around_tip(&STEEL, [1., 0.5, 0.], x)))
}

/// No run with such elements was compared, and the error of the mesh is another one.
#[test]
fn special_elements_at_the_front_are_on_trial_without_an_estimate() {
    let with_quarters = Cut {
        kind: 25,
        side: 5,
        ahead: 5,
        behind: 5,
        along: 3,
        ..HEXAHEDRA
    };
    let mode = |of: fn(Vector) -> Vector| {
        with_quarters.with(&STEEL, |x| {
            let place = of(x);
            (place, around_tip(&STEEL, [1., 0., 0.], place))
        })
    };
    let quarters = mode(|[x, y, z]| [x * x.abs() / 5., y * y.abs() / 5., z]);
    let plain = mode(|x| x);
    let is_turned = "collapsed onto it";
    let is_moved = "near a quarter of their edges";
    for (model, words) in [
        (collapsed(12, true), Some(is_turned)),
        (collapsed(25, true), Some(is_turned)),
        (quarters, Some(is_moved)),
        (plain, None),
    ] {
        let mut question = with(about(&model.crack.front), "rings", 4.into());
        question["analysis"]["normal"] = json!(model.crack.normal);
        let table = run_of(&model, &[0., 1.]).ask(question).unwrap();
        let reasons = table.reasons.join(" ");
        let is_estimated = table.says("J is too low by about");
        match words {
            Some(words) => {
                assert!(table.status >= Status::Trial, "{words}: {reasons}");
                let other = reasons.split("This run is another one: ").nth(1);
                let other = other.unwrap().split(". ").next().unwrap();
                assert!(other.contains(words) && !is_estimated, "{reasons}");
                assert!(reasons.contains("is not estimated"), "{reasons}");
            }
            None => assert!(
                is_estimated && !reasons.contains("have been compared"),
                "{reasons}"
            ),
        }
    }
}

#[test]
fn a_front_in_wedges_has_the_factors_that_were_put_there() {
    let model = cut(Cut {
        kind: 13,
        points: 6,
        ..HEXAHEDRA
    });
    let run = run_of(&model, &[1.]);
    let table = run.ask(about(&model.crack.front)).unwrap();
    near(&numbers(&table, KI).map_all(), &[1e-6], 0.01);
    let j = 1e-3 * STEEL.j_of([1., 0.5, 0.]);
    near(&numbers(&table, J).map_all(), &[j], 0.01);
    // No run of a solver with wedges has been compared.
    assert!(table.status >= Status::Trial);
    let words = "it has other elements";
    assert!(table.reasons.iter().any(|why| why.contains(words)));
    // The order of the points must be known for the stress.
    let mut run = run;
    run.index["mesh"]["cells"][0]["point_order"] = Value::Null;
    assert!(run.ask(about(&model.crack.front)).is_err());
}

#[test]
fn values_along_the_front_are_a_table_of_their_own() {
    let model = cut(HEXAHEDRA);
    let run = run_of(&model, &[1., 2.]);
    let question = with(about(&model.crack.front), "is_along", true.into());
    let problem = run.ask(question.clone()).unwrap_err();
    assert!(problem.contains("those of one step"), "{problem}");
    let mut question = question;
    question["steps"] = json!([1]);
    let table = run.ask(question).unwrap();
    assert_eq!(table.across, Some(0));
    near(
        &numbers(&table, "place along the front").map_all(),
        &[0., 1., 2., 3.],
        1e-12,
    );
    let mut nodes: Vec<u32> = numbers(&table, "node")
        .map_all()
        .iter()
        .map(|x| *x as u32)
        .collect();
    let known = truth(&model);
    let own: Vec<u32> = known.nodes.iter().map(|node| node.node).collect();
    assert_eq!(nodes, own);
    nodes.sort_unstable();
    let j: Vec<f64> = known.nodes.iter().map(|node| 4e-3 * node.value.j).collect();
    near(&numbers(&table, "J").map_all(), &j, 1e-9);
    let opened = numbers(&table, "KII from the opening of the crack").map_all();
    near(&opened, &[1e-6; 4], 1e-9);
    // It can be read again as a curve along the front.
    let read = Series::from_csv("a.csv", &table.csv()).unwrap();
    assert_eq!((read.across, read.rows.len()), (Some(0), 4));
}

#[test]
fn the_front_is_the_end_of_a_chosen_face() {
    let model = cut(HEXAHEDRA);
    let run = run_of(&model, &[1.]);
    let block = block_of(&model);
    let by_front = run.ask(about(&model.crack.front)).unwrap();
    let is_below = |x: &f64| *x == 0. && x.is_sign_negative();
    for nodes in [
        block.nodes_where(|[_, y, _]| y == 0.),
        block.nodes_where(|[x, y, _]| y == 0. && x <= 0.),
        block.nodes_where(|[x, y, _]| x == 0. && y == 0. || (x < 0. && is_below(&y))),
    ] {
        let question = with(about(&nodes), "of", "face".into());
        assert_eq!(run.ask(question).unwrap().rows, by_front.rows);
    }
    let ahead = block.nodes_where(|[x, y, _]| y == 0. && x > 0.);
    let facts = run.facts(with(about(&ahead), "of", "face".into()));
    assert!(missing(&facts).contains("No sharp crack ends in the chosen face"));

    // A crack inside has two ends.
    let inner = cut(Cut {
        open: 3,
        ..HEXAHEDRA
    });
    let nodes = block_of(&inner).nodes_where(|[_, y, _]| y == 0.);
    let facts = run_of(&inner, &[1.]).facts(with(about(&nodes), "of", "face".into()));
    assert!(
        missing(&facts).contains("more than one crack front"),
        "{}",
        missing(&facts)
    );
}

#[test]
fn a_selection_that_is_no_front_says_why() {
    let model = cut(HEXAHEDRA);
    let run = run_of(&model, &[1.]);
    let block = block_of(&model);
    let why = |nodes: Vec<u32>| missing(&run.facts(about(&nodes)));
    let line = |x: f64, y: f64| block.nodes_where(move |at| at[0] == x && at[1] == y);
    assert!(why(line(2., 0.)).contains("no sharp crack that ends at node"));
    assert!(why(block.nodes_where(|[_, y, _]| y == 5.)).contains("are no line"));
    assert!(why(vec![model.crack.front[0]]).contains("at least two corner nodes"));
    let mut broken = model.crack.front.clone();
    broken.remove(1);
    assert!(why(broken).contains("no sharp crack that ends at node"));
    // Another normal or side than the mesh shows.
    let ask =
        |key: &str, value: Value| missing(&run.facts(with(about(&model.crack.front), key, value)));
    assert!(ask("normal", json!([1, 0, 0])).contains("does not fit"));
    assert!(ask("normal", json!([0, 0, 0])).contains("not zero"));
    assert!(ask("growth", json!({"along": [-1, 0, 0]})).contains("into the open crack"));
    assert!(ask("growth", json!({"away_from": [9, 0, 0]})).contains("into the open crack"));
    assert_eq!(ask("growth", json!({"away_from": [-9, 0, 0]})), "");
    assert!(ask("is_half", true.into()).contains("no half model"));
    assert!(ask("rings", 0.into()).contains("from 1 to 100"));
    assert!(ask("is_plane_stress", Value::Null).contains("plane strain"));
    let facts = run.facts(about(&model.crack.front));
    assert_eq!(missing(&facts), "");
    assert!(
        facts.found[0].contains("4 corner nodes"),
        "{:?}",
        facts.found
    );
    assert!(
        facts.found[0].contains("normal (0, 1, 0)"),
        "{:?}",
        facts.found
    );
    assert!(
        facts.found[0].contains("grows along (1, 0, 0)"),
        "{:?}",
        facts.found
    );
    assert!(facts.found[1].contains("of memory"), "{:?}", facts.found);
}

#[test]
fn a_half_model_is_one_only_when_the_user_says_so() {
    let half = cut(Cut {
        is_half: true,
        ..HEXAHEDRA
    });
    let half = Model {
        displacement: half
            .body
            .places
            .iter()
            .map(|x| around_tip(&STEEL, [1., 0., 0.], *x))
            .collect(),
        ..half
    };
    let run = run_of(&half, &[0., 1.]);
    let question = about(&half.crack.front);
    assert!(missing(&run.facts(question.clone())).contains("Say whether this is a half model"));
    let no = with(question.clone(), "is_half", false.into());
    assert!(missing(&run.facts(no)).contains("No sharp crack ends at these nodes"));
    let question = with(question, "is_half", true.into());
    let table = run.ask(question.clone()).unwrap();
    // Without a load the displacement does not show the growth.
    let j = numbers(&table, J);
    assert!(j[0].is_none() && j[1].is_some());
    assert!(table
        .reasons
        .iter()
        .any(|text| text.contains("In step 0: The symmetry plane is not held")));
    assert!(table
        .columns
        .iter()
        .all(|column| !column.name.starts_with("KII")));
    let known = with(question, "growth", json!({"along": [1, 0, 0]}));
    let table = run.ask(known).unwrap();
    assert_eq!(numbers(&table, J)[1], j[1]);
}

#[test]
fn eroded_elements_near_the_front_leave_the_step_without_numbers() {
    let model = cut(HEXAHEDRA);
    let block = block_of(&model);
    let mut run = run_of(&model, &[1.]);
    let count = block.elements.len();
    let near = block.elements_where(|[x, y, _]| x > 1. && x < 2. && y > 0. && y < 1.);
    let mut again = |eroded: &[u32]| {
        let stress = model.stress.iter().copied().flatten().collect();
        let moved = model.displacement.iter().copied().flatten().collect();
        run.step()
            .field("stress", "Pa", stress)
            .field("displacement", "m", moved);
        run.erode((0..count as u32).map(|n| eroded.contains(&n)).collect());
    };
    again(&[]);
    again(&near);
    let question = |rings: u64| with(about(&model.crack.front), "rings", rings.into());
    let table = run.ask(question(3)).unwrap();
    let j = numbers(&table, J);
    assert!(j[0].is_some() && j[1] == j[0] && j[2].is_none());
    let reasons = table.reasons.join(" ");
    assert!(
        reasons.contains("In step 2: In the rings around the front, elements are eroded"),
        "{reasons}"
    );
    // The first ring does not reach them.
    assert!(numbers(&run.ask(question(1)).unwrap(), J)[2].is_some());
    let mut only = question(3);
    only["steps"] = json!([2]);
    assert!(run.ask(only).unwrap_err().contains("elements are eroded"));
}

#[test]
fn a_wrong_order_of_the_points_gives_no_j() {
    let model = plate();
    let mut run = run_of(&model, &[1.]);
    run.index["mesh"]["cells"][0]["point_order"] = "hex8-gauss-2x2x2-x-first".into();
    let problem = run.ask(about(&model.crack.front)).unwrap_err();
    assert!(
        problem.contains("There is no J until the run, or you, name the order"),
        "{problem}"
    );
    let mut question = about(&model.crack.front);
    question["given"] = json!({"corrected_order": "hex8-gauss-2x2x2-z-first"});
    assert!(run.ask(question).is_ok());
}

#[test]
fn what_j_needs_is_said_before_the_start() {
    let model = plate();
    let mut run = run_of(&model, &[1.]);
    let ask = |run: &Run, given: Value| {
        let mut question = about(&model.crack.front);
        question["given"] = given;
        run.facts(question)
    };
    let has = |facts: &Facts, label: &str| facts.asks.iter().any(|ask| ask.label.contains(label));
    // A run that moves.
    run.index["analysis"] = Value::Null;
    let facts = ask(&run, json!({}));
    assert!(missing(&facts).contains("static or dynamic") && has(&facts, "static or dynamic"));
    let facts = ask(&run, json!({"analysis": "dynamic"}));
    assert!(
        missing(&facts).contains("need the accelerations"),
        "{}",
        missing(&facts)
    );
    assert_eq!(missing(&ask(&run, json!({"analysis": "static"}))), "");
    run.index["analysis"] = "static".into();

    // A material that can flow, without the plastic strain.
    run.index["mesh"]["materials"][0]["law"] = "von_mises".into();
    assert!(missing(&ask(&run, json!({}))).contains("The material can flow"));
    let zero = vec![0.; model.stress.len()];
    run.field("equivalent_plastic_strain", "", zero);
    assert_eq!(missing(&ask(&run, json!({}))), "");
    let flown = vec![0.01; model.stress.len()];
    run.field("equivalent_plastic_strain", "", flown);
    let problem = run.ask(about(&model.crack.front)).unwrap_err();
    assert!(
        problem.contains("needs the work of the stress"),
        "{problem}"
    );

    // The work density in place of the constants.
    let energy: Vec<f64> = (model.stress.iter())
        .map(|[xx, yy, zz, xy, xz, yz]| {
            STEEL.energy(&[[*xx, *xy, *xz], [*xy, *yy, *yz], [*xz, *yz, *zz]])
        })
        .collect();
    run.field("work_density", "J/m^3", energy);
    let table = run.ask(about(&model.crack.front)).unwrap();
    near(
        &numbers(&table, J).map_all(),
        &[1e-3 * truth(&model).value.j],
        1e-9,
    );
    assert_eq!(numbers(&table, KI), [None]);
    assert!(table
        .reasons
        .iter()
        .any(|text| text.contains("The material around the front flows")));
    run.index["mesh"]["materials"] = Value::Null;
    let facts = ask(&run, json!({}));
    assert_eq!(
        (facts.analyses[0].missing.len(), facts.analyses[1].key),
        (0, "k")
    );
    assert!(has(&facts, "Law"));
    let table = run.ask(about(&model.crack.front)).unwrap();
    near(
        &numbers(&table, J).map_all(),
        &[1e-3 * truth(&model).value.j],
        1e-9,
    );
    assert!(table
        .columns
        .iter()
        .all(|column| !column.name.starts_with('K')));
    // The unit of one of two numbers that are added up.
    run.change("work_density", "unit", Value::Null);
    assert!(missing(&ask(&run, json!({}))).contains("are added up"));
}

/// The stress of an elastic material gives its energy, so a field of the solver changes nothing.
#[test]
fn an_elastic_material_leaves_the_work_of_the_run_aside() {
    let model = plate();
    let mut run = run_of(&model, &[1.]);
    let before = run.ask(about(&model.crack.front)).unwrap();
    run.field("work_density", "J/m^3", vec![1e9; model.stress.len()]);
    let table = run.ask(about(&model.crack.front)).unwrap();
    assert_eq!(table.rows, before.rows);
    assert_eq!(
        (table.status, &table.reasons),
        (before.status, &before.reasons)
    );
    run.change("work_density", "unit", Value::Null);
    let facts = run.facts(about(&model.crack.front));
    let mut asks = facts.asks.iter();
    assert!(!asks.any(|ask| ask.label.contains("work density")));
    assert_eq!(missing(&facts), "");
}

#[test]
fn inertia_has_the_unit_of_the_stress() {
    let model = plate();
    let mut run = run_of(&model, &[1.]);
    run.index["analysis"] = "dynamic".into();
    let count = model.body.places.len();
    run.field("acceleration", "m/s^2", [3., 5., 0.].repeat(count));
    let of = |run: &Run| numbers(&run.ask(about(&model.crack.front)).unwrap(), J).map_all()[0];
    let with_inertia = of(&run);
    let acceleration = vec![[3., 5., 0.]; count];
    let step = crate::analysis::fracture::Step {
        motion: crate::analysis::fracture::Motion::Dynamic {
            density: 2.,
            acceleration: &acceleration,
        },
        ..model.step()
    };
    let known = fracture(&model.body, &step, &model.crack, Some(&STEEL), 6).unwrap();
    near(&[with_inertia], &[1e-3 * known.value.j], 1e-9);
    assert!((with_inertia / (1e-3 * truth(&model).value.j) - 1.).abs() > 1e-3);
    // The same in other units.
    run.index["mesh"]["materials"][0]["density"] = 0.002.into();
    run.index["mesh"]["materials"][0]["density_unit"] = "g/cm3".into();
    run.field("acceleration", "mm/s^2", [3e3, 5e3, 0.].repeat(count));
    near(&[of(&run)], &[with_inertia], 1e-9);
}

#[test]
fn a_border_between_materials_in_the_rings_is_refused() {
    let model = cut(HEXAHEDRA);
    let block = block_of(&model);
    let mut run = run_of(&model, &[1.]);
    let regions = (0..block.elements.len()).map(|n| i32::from(block.middle(n)[1] > 3.) + 1);
    let of = |region: i32, modulus: f64| {
        json!({"region": region, "law": "elastic", "youngs_modulus": modulus, "modulus_unit": "Pa",
            "poissons_ratio": 0.3})
    };
    run.regions(regions.collect(), json!([of(1, 200.), of(2, 70.)]));
    let question = |rings: u64| with(about(&model.crack.front), "rings", rings.into());
    assert!(missing(&run.facts(question(5))).contains("border between two materials"));
    assert_eq!(missing(&run.facts(question(3))), "");
    run.index["mesh"]["materials"] = json!([of(1, 200.), of(2, 200.)]);
    assert_eq!(missing(&run.facts(question(5))), "");
}

#[test]
fn a_stop_keeps_the_steps_that_are_done() {
    let model = plate();
    let run = run_of(&model, &[1., 2., 3.]);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let order = std::sync::atomic::Ordering::SeqCst;
    let tell = |progress| {
        if matches!(progress, Progress::Row { .. }) {
            done.fetch_add(1, order);
        }
    };
    let question = read(about(&model.crack.front));
    let is_stopped = || done.load(order) == 2;
    let table = ask_with(&run.open(), &question, &is_stopped, &tell).unwrap();
    assert_eq!(table.rows.len(), 2);
    assert!(table
        .reasons
        .iter()
        .any(|text| text == "Stopped after 2 of 3 steps."));
    assert!(ask_with(&run.open(), &question, &|| true, &|_| ()).is_err());
}

/// Of several steps the worst one is shown, and not the last.
#[test]
fn a_doubt_has_the_numbers_of_the_worst_step() {
    let model = plate();
    let mut run = run_of(&model, &[]);
    for wrong in [2., 1.06] {
        let stress = model.stress.iter().flatten().map(|x| wrong * x).collect();
        let moved = model.displacement.iter().copied().flatten().collect();
        run.step()
            .field("stress", "Pa", stress)
            .field("displacement", "m", moved);
    }
    let table = run.ask(about(&model.crack.front)).unwrap();
    let reasons = table.reasons.join(" ");
    assert!(
        reasons.contains("In all steps, worst in step 0: The stress differs by 50.0 %"),
        "{reasons}"
    );
    assert!(!reasons.contains("5.7 %"), "{reasons}");
}

/// Modes that change along the front, so that no column can stand for another.
#[test]
fn every_column_has_its_own_number() {
    let block = Cut {
        side: 5,
        ahead: 5,
        behind: 5,
        along: 4,
        ..HEXAHEDRA
    };
    let model = block.with(&STEEL, |x| {
        (
            x,
            around_tip(
                &STEEL,
                [1. + 0.2 * x[2], 0.5 - 0.3 * x[2], 0.1 + 0.1 * x[2]],
                x,
            ),
        )
    });
    let known = truth(&model);
    let run = run_of(&model, &[1.]);
    let has = |table: &Series, name: &str, truth: &[f64]| {
        near(&numbers(table, name).map_all(), truth, 1e-9);
    };
    let table = run.ask(about(&model.crack.front)).unwrap();
    let (mean, largest) = (known.value, known.largest_k.unwrap());
    has(&table, J, &[1e-3 * mean.j]);
    has(
        &table,
        "J, largest along the front",
        &[1e-3 * known.largest_j.value],
    );
    let node = known.nodes[known.largest_j.at].node;
    has(&table, "node with the largest J", &[f64::from(node)]);
    has(
        &table,
        "J of K, mean along the front",
        &[1e-3 * mean.j_from_k.unwrap()],
    );
    has(
        &table,
        "T-stress, mean along the front",
        &[1e-6 * mean.t_stress.unwrap()],
    );
    let name = "ring dependence: largest less smallest J of the rings, as a part of J";
    has(&table, name, &[known.ring_dependence.unwrap()]);
    let along = run
        .ask(with(about(&model.crack.front), "is_along", true.into()))
        .unwrap();
    let of = |get: &dyn Fn(&crate::analysis::fracture::FrontNode) -> f64| -> Vec<f64> {
        known.nodes.iter().map(get).collect()
    };
    has(&along, "J", &of(&|node| 1e-3 * node.value.j));
    has(
        &along,
        "J of K",
        &of(&|node| 1e-3 * node.value.j_from_k.unwrap()),
    );
    has(
        &along,
        "T-stress",
        &of(&|node| 1e-6 * node.value.t_stress.unwrap()),
    );
    for (mode, name) in ["KI", "KII", "KIII"].into_iter().enumerate() {
        has(
            &table,
            &format!("{name}, mean along the front"),
            &[1e-6 * mean.k.unwrap()[mode]],
        );
        has(
            &table,
            &format!("{name}, largest along the front"),
            &[1e-6 * largest[mode].value],
        );
        has(
            &along,
            name,
            &of(&|node| 1e-6 * node.value.k.unwrap()[mode]),
        );
        let opened = format!("{name} from the opening of the crack");
        has(
            &along,
            &opened,
            &of(&|node| 1e-6 * node.k_from_opening.unwrap()[mode]),
        );
    }
    // The signs of two modes need their directions.
    assert!(table
        .notes
        .iter()
        .any(|text| text.starts_with("KII is positive where")));
}

#[test]
fn a_negative_j_is_named_in_both_tables() {
    let model = cut(HEXAHEDRA);
    let mut run = run_of(&model, &[]);
    let block = block_of(&model);
    let points = model.stress.len() / block.elements.len();
    // The sign of the stress is wrong in the last elements along the front, and then everywhere.
    for from in [2., -1.] {
        let stress = model.stress.iter().enumerate().flat_map(|(at, stress)| {
            let is_wrong = block.middle(at / points)[2] > from;
            stress.map(|x| if is_wrong { -x } else { x })
        });
        let moved = model.displacement.iter().copied().flatten().collect();
        run.step()
            .field("stress", "Pa", stress.collect())
            .field("displacement", "m", moved);
    }
    let table = run.ask(about(&model.crack.front)).unwrap();
    let reasons = table.reasons.join(" ");
    assert!(reasons.contains("J is negative in step 1."), "{reasons}");
    assert!(
        reasons.contains("J is negative in step 0 at some nodes"),
        "{reasons}"
    );
    let mut question = with(about(&model.crack.front), "is_along", true.into());
    question["steps"] = json!([0]);
    let along = run.ask(question.clone()).unwrap();
    let j = numbers(&along, "J").map_all();
    let nodes = numbers(&along, "node").map_all();
    let below: Vec<u64> = (nodes.iter().zip(&j))
        .filter(|(_, j)| **j < 0.)
        .map(|(node, _)| *node as u64)
        .collect();
    assert!(!below.is_empty() && below.len() < 4, "{j:?}");
    let named = crate::analysis::job::listed(&below).replacen("step", "node", 1);
    let reasons = along.reasons.join(" ");
    assert!(
        reasons.contains(&format!("J is negative in {named}.")),
        "{reasons}"
    );
}

/// The work density makes J possible without the constants, but not across a border.
#[test]
fn regions_that_cannot_be_compared_are_named() {
    let model = cut(HEXAHEDRA);
    let block = block_of(&model);
    let mut run = run_of(&model, &[1.]);
    let energy: Vec<f64> = (model.stress.iter())
        .map(|[xx, yy, zz, xy, xz, yz]| {
            STEEL.energy(&[[*xx, *xy, *xz], [*xy, *yy, *yz], [*xz, *yz, *zz]])
        })
        .collect();
    run.field("work_density", "J/m^3", energy);
    let regions = (0..block.elements.len()).map(|n| i32::from(block.middle(n)[1] > 0.) + 1);
    let known = json!({"region": 1, "law": "elastic", "youngs_modulus": 200.0,
        "modulus_unit": "Pa", "poissons_ratio": 0.3});
    run.regions(
        regions.collect(),
        json!([known, {"region": 2, "law": "elastic"}]),
    );
    let has = |run: &Run| {
        let table = run.ask(about(&model.crack.front)).unwrap();
        let mut reasons = table.reasons.iter();
        reasons.any(|text| text.starts_with("The rings reach over 2 regions"))
    };
    assert!(has(&run));
    let mut same = known.clone();
    same["region"] = 2.into();
    run.index["mesh"]["materials"] = json!([known, same]);
    assert!(!has(&run));
}

#[test]
fn a_whole_part_is_no_front_and_is_refused_at_once() {
    let mut places = vec![[5.; 3]; 100_001];
    let model = cut(HEXAHEDRA);
    places.splice(0..0, model.body.places.iter().copied());
    let count = places.len() as u32;
    let run = Run::new(
        &Block {
            places,
            ..block_of(&model)
        },
        "static",
    );
    let facts = run.facts(about(&(0..count).collect::<Vec<_>>()));
    assert!(
        missing(&facts).contains("too many for a crack front"),
        "{}",
        missing(&facts)
    );
}

#[test]
fn a_run_that_erodes_says_before_the_start_where_j_ends() {
    let model = cut(HEXAHEDRA);
    let mut run = run_of(&model, &[1.]);
    let question = about(&model.crack.front);
    let has = |facts: Facts| {
        facts
            .found
            .iter()
            .any(|text| text.contains("takes out elements"))
    };
    assert!(!has(run.facts(question.clone())));
    run.erode(vec![false; block_of(&model).elements.len()]);
    assert!(has(run.facts(question)));
}

/// Half of stress times strain is the energy of one elastic law only when the deformation is large.
#[test]
fn an_elastic_run_with_large_deformation_takes_its_own_work() {
    let model = plate();
    let mut run = run_of(&model, &[1.]);
    run.change("stress", "measure", "Cauchy".into());
    let table = run.ask(about(&model.crack.front)).unwrap();
    let said = table.reasons.join(" ");
    assert!(
        said.contains("St. Venant") && said.contains("That strain is up to"),
        "{said}"
    );
    let own = numbers(&table, J).map_all();

    // The energy of small strain, which this run does not have.
    let energy = model.stress.iter();
    let energy = energy.map(|s| {
        let [xx, yy, zz, xy, xz, yz] = *s;
        STEEL.energy(&[[xx, xy, xz], [xy, yy, yz], [xz, yz, zz]])
    });
    run.field("work_density", "Pa", energy.map(|x| 1e3 * x).collect());
    let table = run.ask(about(&model.crack.front)).unwrap();
    let said = table.reasons.join(" ");
    assert!(
        said.contains("J takes \"work_density\" as the work"),
        "{said}"
    );
    assert!(
        !said.contains("St. Venant") && !said.contains("does not say whether the material flows"),
        "{said}"
    );
    assert!((numbers(&table, J).map_all()[0] - own[0]).abs() > 0.1 * own[0].abs());

    // With small strain the stress gives the energy.
    run.change("stress", "measure", "small strain".into());
    let table = run.ask(about(&model.crack.front)).unwrap();
    assert!(!table.says("work_density"), "{:?}", table.reasons);
    // Rings in a damaged zone agree only with all of the work.
    for material in run.index["mesh"]["materials"].as_array_mut().unwrap() {
        material["law"] = "elastic_with_damage".into();
    }
    let table = run.ask(about(&model.crack.front)).unwrap();
    assert!(table.says("J takes \"work_density\" as the work"));
}
