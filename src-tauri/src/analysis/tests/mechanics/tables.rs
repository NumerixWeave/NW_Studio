//! Numbers that a solver has written itself. `view/tests/solver/block` has the last of 100 steps of an
//! explicit TiFEM run: a block of 4 x 4 x 16 mm of von Mises steel in m, kg, s, held at one end and pulled
//! at the other, with the energies and reactions of every step.

use super::solver::{labels, run_of};
use super::*;
use crate::analysis::series::Compared;

const UNITS: &str = "m, kg, s";

fn given() -> Value {
    json!({"units": UNITS})
}

fn energies() -> Value {
    json!({"analysis": {"kind": "energies", "starts_unloaded": true}, "given": given()})
}

fn on_set(name: &str) -> Value {
    json!({"analysis": {"kind": "node_force"}, "given": given(),
        "nodes": {"of": "nodes", "changes": [{"add": {"node_set": name}}]}})
}

fn plane(point: Vector, normal: Vector) -> Value {
    json!({"analysis": {"kind": "plane_force", "point": point, "normal": normal}, "given": given()})
}

#[track_caller]
fn compared<'a>(table: &'a Series, name: &str) -> &'a Compared {
    let found = table.compared.iter().find(|one| one.name == name);
    let names: Vec<_> = table.compared.iter().map(|one| &one.name).collect();
    found.unwrap_or_else(|| panic!("no {name:?} in {names:?}, {:?}", table.notes))
}

#[test]
fn von_mises_steel_of_the_solver_needs_only_its_units() {
    let run = run_of("block");
    let mut question = energies();
    question["given"] = json!({});
    let facts = run.facts(question);
    assert_eq!(labels(&facts.asks), ["Units of the run"]);
    for one in &facts.analyses {
        assert!(one.missing.is_empty(), "{}: {:?}", one.name, one.missing);
    }
    assert!(facts.found.is_empty(), "{:?}", facts.found);
}

#[test]
fn another_yield_surface_or_an_equation_of_state_is_named() {
    let with = |changes: Value| {
        let mut run = run_of("block");
        let region = run.index["regions"][0].as_object_mut().unwrap();
        for (key, value) in changes.as_object().unwrap() {
            match value.is_null() {
                true => drop(region.remove(key)),
                false => drop(region.insert(key.clone(), value.clone())),
            }
        }
        let facts = run.facts(energies());
        let of = |key: &str| {
            let one = facts.analyses.iter().find(|one| one.key == key).unwrap();
            one.missing.join(" ")
        };
        let asks: Vec<_> = facts.asks.iter().map(|ask| ask.label.clone()).collect();
        (of("elastic_energy"), of("plastic_work"), asks)
    };
    let (elastic, plastic, _) = with(json!({"behaviour": "J2RadialReturn"}));
    assert_eq!((elastic.as_str(), plastic.as_str()), ("", ""));
    // The Mises stress does the plastic work, whatever the pressure follows.
    let (elastic, plastic, _) = with(json!({"eos": true}));
    assert!(elastic.contains("equation of state"), "{elastic}");
    assert_eq!(plastic, "");
    for change in [
        json!({"criterion": "Hill48"}),
        json!({"behaviour": "Hill48"}),
    ] {
        let (elastic, plastic, asks) = with(change);
        assert!(elastic.contains("Hill48"), "{elastic}");
        assert!(plastic.contains("Hill48"), "{plastic}");
        assert_eq!(asks, ["Units of the run"]);
    }
    // A solver of an earlier version says neither.
    for key in ["eos", "criterion"] {
        let (elastic, _, asks) = with(json!({key: null}));
        assert!(elastic.contains("does not name its law"), "{elastic}");
        assert_eq!(asks[1], "Law of region 0 \"block\"");
    }
}

#[test]
fn energies_stand_beside_those_of_the_solver() {
    let run = run_of("block");
    let table = run.ask(energies()).unwrap();
    for (name, within) in [
        ("kinetic energy", 1e-7),
        ("internal work, from the solver's work density", 1e-6),
        ("plastic work, from the solver's work density", 1e-6),
        ("total: kinetic energy and internal work", 1e-6),
        (
            "stored elastic energy and the solver's internal less plastic work",
            1e-2,
        ),
    ] {
        let one = compared(&table, name);
        assert_eq!((one.step, one.unit.as_deref()), (99, Some("J")));
        assert!(one.part.unwrap() < within, "{one:?}");
    }
    let kinetic = compared(&table, "kinetic energy");
    near(&[kinetic.own], &table.of("kinetic_energy"), 0.);
    near(&[kinetic.solver], &[0.125_392_853_100_469_96], 1e-12);
    assert_eq!(kinetic.why, "");
    // One step from nothing to the end misses much of the work. The density has it, so it is no doubt.
    let summed = compared(&table, "internal work");
    assert!(summed.part.unwrap() > 0.05 && summed.why.contains("every step between them"));
    assert!(!table.reasons.join(" ").contains("differ by up to"));
    let drawn: Vec<_> = table
        .columns
        .iter()
        .filter(|column| column.is_drawn)
        .collect();
    let drawn: Vec<_> = drawn.iter().map(|column| column.name.as_str()).collect();
    assert!(!drawn.contains(&"internal work") && !drawn.contains(&"plastic work"));
    assert!(table
        .csv()
        .contains("# beside the solver, kinetic energy, step 99: Studio 0.12539"));

    // Without the densities the difference stands beside the status.
    let mut run = run_of("block");
    let fields = run.index["steps"][0]["fields"].as_object_mut().unwrap();
    fields.retain(|name, _| !name.ends_with("work_density"));
    let table = run.ask(energies()).unwrap();
    let said = table.reasons.join(" ");
    assert!(
        said.contains("internal work: Studio and the solver differ by up to"),
        "{said}"
    );
    assert!(table.column("internal_work").is_drawn);

    // A part of the mesh has no other number to stand beside.
    let mut question = energies();
    question["set"] = json!({"elements": [0, 1]});
    let table = run_of("block").ask(question).unwrap();
    assert!(table.compared.is_empty());
}

#[test]
fn a_work_density_is_summed_for_each_region() {
    let block = Block::new(12, [2, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.regions(vec![1, 2], json!([])).step().field(
        "work_density",
        "kJ/m3",
        block.at_points(8, |[x, ..]| vec![if x < 1. { 1. } else { 3. }]),
    );
    let table = run
        .ask(json!({"analysis": {"kind": "energies", "by_region": true}}))
        .unwrap();
    let of = |name: &str| {
        let name = format!("internal work, from the solver's work density{name}");
        let place = table.columns.iter().position(|column| column.name == name);
        table.rows[0].values[place.unwrap()].unwrap()
    };
    near(
        &[of(""), of(", region 1"), of(", region 2")],
        &[4e3, 1e3, 3e3],
        1e-12,
    );
    // A density of the deformed body would need another volume.
    run.change("work_density", "frame", "deformed".into());
    let problem = run
        .ask(json!({"analysis": {"kind": "energies"}}))
        .unwrap_err();
    assert!(problem.contains("volume of the deformed body"), "{problem}");
}

#[test]
fn forces_stand_beside_those_of_the_solver() {
    let run = run_of("block");
    let table = run.ask(on_set("moving_end")).unwrap();
    near(
        &table.vector("force", 0),
        &[0., 0., 9_815.966_466_889_35],
        1e-9,
    );
    // The force of the solver holds the inertia of the nodes, as this one does, and nothing else acts here.
    let reaction = "force on the node set \"moving_end\" and that of its supports, z";
    assert!(compared(&table, reaction).part.unwrap() < 1e-12);
    let stress = "force from the stress and nodal forces of the solver, z";
    assert!(compared(&table, stress).part.unwrap() < 1e-6);
    assert_eq!(table.status("force_z"), Status::Checked);

    let table = run.ask(plane([0., 0., 0.0085], [0., 0., 1.])).unwrap();
    let on_side = "force from the stress and nodal forces of the solver on that side, z";
    assert!(compared(&table, on_side).part.unwrap() < 1e-6);
    // Mass is accelerated between the section and the ends.
    assert!(!table
        .compared
        .iter()
        .any(|one| one.name.starts_with("normal force")));

    // Forces that the stress does not have, as those of cohesive elements.
    let file = run.folder.path().join("step_000099/internal_force.bin");
    let numbers = std::fs::read(&file).unwrap();
    let numbers = numbers
        .chunks_exact(8)
        .map(|x| f64::from_le_bytes(x.try_into().unwrap()));
    let more: Vec<u8> = numbers.flat_map(|x| (1.1 * x).to_le_bytes()).collect();
    std::fs::write(file, more).unwrap();
    let table = run.ask(on_set("held_end")).unwrap();
    assert_eq!(table.status("force_z"), Status::Unchecked);
    let said = table.reasons.join(" ");
    assert!(
        said.contains("solver, z: Studio and the solver differ by up to"),
        "{said}"
    );
}

/// Two cubes that are pulled along x, with tables written by hand.
fn pulled_run(energies: &str, reactions: &str) -> Run {
    let block = Block::new(12, [2, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    for load in [1., 2.] {
        run.step()
            .field(
                "stress",
                "Pa",
                block.at_points(8, |_| vec![100. * load, 0., 0., 0., 0., 0.]),
            )
            .field(
                "displacement",
                "m",
                block.at_nodes(|[x, ..]| [1e-3 * load * x, 0., 0.]),
            );
    }
    let set = |run: &Run, name: &str, at: f64| {
        let nodes = block.nodes_where(|[x, ..]| x == at);
        run.whole(name, &[nodes.len()], nodes.iter().map(|node| *node as i32))
    };
    run.index["mesh"]["node_sets"] =
        json!({"left": set(&run, "left", 0.), "right": set(&run, "right", 2.)});
    // The solver names no unit.
    run.index["mesh"]
        .as_object_mut()
        .unwrap()
        .remove("length_unit");
    for step in run.index["steps"].as_array_mut().unwrap() {
        for field in step["fields"].as_object_mut().unwrap().values_mut() {
            field.as_object_mut().unwrap().remove("unit");
        }
    }
    run.index["tables"] = json!({"energies": {"file": "e.csv"}, "reactions": {"file": "r.csv"}});
    std::fs::write(run.folder.path().join("e.csv"), energies).unwrap();
    std::fs::write(run.folder.path().join("r.csv"), reactions).unwrap();
    run
}

/// Studio keeps the work in elements that erode later, and the solver takes it out of its internal work.
#[test]
fn internal_work_is_compared_until_an_element_erodes() {
    let table = |eroded: &str| {
        let energies = format!(
            "step,time,kinetic,internal,eroded,external_work,balance_error\n\
             0,0.0,0,0.1,0,0.1,0\n1,0.5,0,0.1,{eroded},0.4,0\n"
        );
        pulled_run(&energies, REACTIONS)
            .ask(json!({"analysis": {"kind": "energies",
            "starts_unloaded": true}}))
            .unwrap()
    };
    let doubt = "internal work: Studio and the solver differ by up to";
    assert!(table("0").says(doubt));
    let table = table("0.3");
    assert!(!table.says(doubt), "{:?}", table.reasons);
    assert_eq!(compared(&table, "internal work").step, 0);
    assert!(table.says("Of eroded elements it has nothing any more"));
    // A solver without that column can keep the work in its sum.
    let table = pulled_run(ENERGIES, REACTIONS).ask(energies()).unwrap();
    assert!(!table.says("Of eroded elements"));
}

const ENERGIES: &str = "step,time,internal,external_work,balance_error\r\n\
    0,0.0,0.1,0.1,0.0\r\n1,0.5,0.4,0.4,0.0\r\n";
const REACTIONS: &str = "step,time,left_Rx,left_Ry,left_Rz,left_ux,left_uy,left_uz,\
    right_Rx,right_Ry,right_Rz,right_ux,right_uy,right_uz\r\n\
    0,0.0,-100,0,0,0,0,0,100,0,0,0.002,0,0\r\n1,0.5,-200,0,0,0,0,0,200,0,0,0.004,0,0\r\n";

#[test]
fn a_section_of_a_static_run_holds_the_reactions_of_both_sides() {
    let run = pulled_run(ENERGIES, REACTIONS);
    for normal in [1., -1.] {
        let table = run.ask(plane([1., 0., 0.], [normal, 0., 0.])).unwrap();
        for set in ["left", "right"] {
            let name = format!("normal force and the solver's force on the node set {set:?}");
            let one = compared(&table, &name);
            near(&[one.own, one.solver], &[200., 200.], 1e-9);
        }
    }
    // Other loads can act there, so this alone is no sign of an error.
    let other = pulled_run(ENERGIES, &REACTIONS.replace("0.5,-200", "0.5,-300"));
    let table = other.ask(plane([1., 0., 0.], [1., 0., 0.])).unwrap();
    let one = compared(
        &table,
        "normal force and the solver's force on the node set \"left\"",
    );
    near(&[one.part.unwrap()], &[0.5], 1e-9);
    assert!(one.why.contains("nothing else acts"));
    assert!(!table.reasons.join(" ").contains("differ"));
}

#[test]
fn work_from_a_later_step_is_compared_from_there() {
    let run = pulled_run(ENERGIES, REACTIONS);
    let mut question = energies();
    for (is_from_start, wanted) in [(true, 0.4), (false, 0.3)] {
        question["analysis"]["starts_unloaded"] = is_from_start.into();
        let table = run.ask(question.clone()).unwrap();
        let one = compared(&table, "internal work");
        near(&[one.own, one.solver], &[wanted; 2], 1e-9);
    }
    // A table with other times belongs to another run.
    let other = pulled_run(
        &ENERGIES.replace("0.5,", "0.7,").replace("0,0.0,", "0,0.1,"),
        REACTIONS,
    );
    let table = other.ask(energies()).unwrap();
    assert!(table.compared.is_empty() && table.says("no row for these steps"));
    // The units of the index tell those of the tables.
    let mut run = pulled_run(ENERGIES, REACTIONS);
    run.index["mesh"]["length_unit"] = "m".into();
    run.change("displacement", "unit", "m".into());
    question["given"] = json!({});
    run.change("stress", "unit", "Pa".into());
    let table = run.ask(question.clone()).unwrap();
    assert_eq!(compared(&table, "internal work").unit.as_deref(), Some("J"));
    // No program computes in m and MPa, so its tables can be in N or in MN.
    run.change("stress", "unit", "MPa".into());
    let table = run.ask(question).unwrap();
    assert!(table.compared.is_empty() && table.says("tables of the solver are not compared"));
}

#[test]
fn the_tables_of_the_solver_are_curves() {
    let run = run_of("block");
    let of_energies = |units: &str| {
        run.ask(json!({"analysis": {"kind": "solver_energies"}, "given": {"units": units}}))
            .unwrap()
    };
    let table = of_energies(UNITS);
    assert_eq!((table.rows.len(), table.status), (100, Status::FromFile));
    let last = |table: &Series, name: &str| {
        let place = table
            .columns
            .iter()
            .position(|column| column.name == name)
            .unwrap();
        table.rows.last().unwrap().values[place].unwrap()
    };
    let total = "total: kinetic energy and internal work, solver";
    near(
        &[last(&table, total)],
        &[0.125_392_853 + 1.609_460_252],
        1e-8,
    );
    assert_eq!(table.columns[0].unit.as_deref(), Some("J"));
    // In mm, t and s the same numbers are mJ.
    near(
        &[last(&of_energies("mm, t, s"), total)],
        &[1.734_853_105e-3],
        1e-8,
    );

    // Units that are named one by one tell the same, and a displacement in another unit speaks against them.
    let each = |moved: &str| {
        let stress = json!({"name": "stress", "unit": "MPa"});
        let moved = json!({"name": "displacement", "unit": moved});
        let given = json!({"units": "each", "length_unit": "mm", "fields": {"stress": stress, "displacement": moved}});
        let table = run
            .ask(json!({"analysis": {"kind": "solver_energies"}, "given": given}))
            .unwrap();
        (last(&table, total), table.columns[0].unit.clone())
    };
    near(&[each("mm").0], &[1.734_853_105e-3], 1e-8);
    assert_eq!((each("mm").1.as_deref(), each("m").1), (Some("J"), None));

    let force = |along: Value| json!({"analysis": {"kind": "solver_force", "set": "moving_end", "along": along}, "given": given()});
    let table = run.ask(force(Value::Null)).unwrap();
    assert_eq!((table.across, table.columns.len()), (None, 7));
    let table = run.ask(force(2.into())).unwrap();
    assert_eq!(table.across, Some(0));
    // Only this end does work, so it is that of all forces from outside.
    near(
        &[last(&table, "work of this force along z")],
        &[1.722_248_448_704_343_5],
        1e-12,
    );
    assert!(run.ask(force(3.into())).is_err());
    let mut question = force(Value::Null);
    question["analysis"]["set"] = "top".into();
    assert!(run.ask(question).unwrap_err().contains("\"top\""));
    assert_eq!(
        labels(
            &run.facts(json!({"analysis": {"kind": "solver_energies"}}))
                .asks
        ),
        ["Units of the run"]
    );
}

#[test]
fn a_table_that_cannot_be_read_stops_only_itself() {
    let mut run = run_of("block");
    let overview = run.open().overview();
    assert!(overview.has_energies);
    assert_eq!(overview.reactions, ["held_end", "moving_end"]);
    let question = json!({"analysis": {"kind": "solver_energies"}, "given": given()});
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(outside.path(), ENERGIES).unwrap();
    for (entry, words) in [
        (json!({"file": outside.path()}), "not in the folder"),
        (json!({"file": "../energies.csv"}), "not in the folder"),
        (json!({"file": "gone.csv"}), "not in the folder"),
        (json!({"file": 3}), "names no file"),
        (
            json!({"file": "reactions.csv"}),
            "no column that Studio knows",
        ),
    ] {
        run.index["tables"]["energies"] = entry;
        let missing = run.facts(question.clone()).analyses[0].missing.join(" ");
        assert!(missing.contains(words), "{missing}");
        assert!(run.ask(question.clone()).is_err());
        let table = run.ask(energies()).unwrap();
        assert!(table.compared.is_empty() && table.says("Not all is compared"));
    }
    for tables in [Value::Null, json!([1]), json!("none")] {
        run.index["tables"] = tables;
        let overview = run.open().overview();
        assert!(!overview.has_energies && overview.reactions.is_empty());
    }
}

#[test]
fn a_run_without_numbers_of_its_solver_says_how_to_get_them() {
    let mut run = run_of("beam");
    let force = json!({"analysis": {"kind": "node_force"}, "set": {"nodes": [4, 9]}});
    let found = |run: &Run, question: Value| run.facts(question).found.join(" ");
    assert!(found(&run, energies()).contains("\"output.energies: true\""));
    assert!(found(&run, force.clone()).contains("\"output.reactions\""));
    run.index["made_by"] = "somebody".into();
    for question in [energies(), force] {
        let words = found(&run, question);
        assert!(
            words.contains("on request") && !words.contains("output."),
            "{words}"
        );
    }
}

/// The left side is a support. The right one is free and has a load, which the solver does not write.
const LOADED: &str = "step,time,left_Rx,left_Ry,left_Rz,left_ux,left_uy,left_uz,\
    right_Rx,right_Ry,right_Rz,right_ux,right_uy,right_uz\r\n\
    0,0.0,-100,0,0,0,0,0,1e-6,0,0,0.002,0,0\r\n1,0.5,-200,0,0,0,0,0,-2e-6,0,0,0.004,0,0\r\n";

#[test]
fn the_solver_has_the_force_of_supports_and_not_of_loads() {
    let run = pulled_run(ENERGIES, LOADED);
    let force = |set: &str, along: Value| {
        run.ask(json!({"analysis": {"kind": "solver_force", "set": set, "along": along}, "given": given()}))
            .unwrap()
    };
    let is_about_zero = |table: &Series| {
        let found = table
            .reasons
            .iter()
            .find(|why| why.contains("is about zero"));
        found.is_some_and(|why| {
            why.contains("loads on these nodes are not in it")
                && why.contains("force on the selected nodes")
        })
    };
    for along in [Value::Null, 0.into()] {
        assert!(is_about_zero(&force("right", along.clone())));
        let held = force("left", along);
        assert!(!is_about_zero(&held), "{:?}", held.reasons);
        assert!(held.says("that of supports only"));
    }
    // It does not move across, so no force is needed there either.
    assert!(!is_about_zero(&force("right", 1.into())));

    // The load itself comes from the stress, and is no difference to the solver.
    let table = run.ask(on_set("right")).unwrap();
    near(&table.of("force_x"), &[100., 200.], 1e-9);
    let one = compared(
        &table,
        "force on the node set \"right\" and that of its supports, x",
    );
    assert!(
        one.why.contains("loads on these nodes are not in it"),
        "{one:?}"
    );
    assert!(!one.is_same && table.csv().contains("not the same number"));
    let reasons = table.reasons.join(" ");
    assert!(
        !reasons.contains("Studio and the solver differ"),
        "{reasons}"
    );
}

#[test]
fn answers_that_decide_a_unit_stand_beside_the_tables() {
    let run = run_of("block");
    let given = json!({"units": "each", "length_unit": "mm",
        "fields": {"stress": {"name": "stress", "unit": "MPa"}, "displacement": {"name": "displacement", "unit": "mm"}}});
    for analysis in [
        json!({"kind": "solver_energies"}),
        json!({"kind": "solver_force", "set": "moving_end"}),
    ] {
        let table = run
            .ask(json!({"analysis": analysis, "given": given}))
            .unwrap();
        let said = table.reasons.join(" ");
        for words in [
            "in MPa",
            "the displacement is \"displacement\", in mm",
            "the mesh is in mm",
        ] {
            assert!(said.contains(words), "{words}: {said}");
        }
    }
}

/// The nodal forces of the solver for the stress of [`pulled_run`].
fn with_nodal_forces(run: &mut Run) {
    let block = Block::new(12, [2, 1, 1], [2., 1., 1.]);
    for step in run.index["steps"].as_array().unwrap().clone() {
        let number = step["step"].as_u64().unwrap();
        let load = 100. * (number + 1) as f64;
        let force = block.at_nodes(|[x, ..]| [0.25 * load * (x - 1.), 0., 0.]);
        let name = format!("internal_force-{number}");
        let mut field = run.floats(&name, &[block.places.len(), 3], force);
        field["at"] = "node".into();
        field["quantity"] = "internal_force".into();
        run.index["steps"][number as usize]["fields"]["internal_force"] = field;
    }
}

#[test]
fn forces_are_checked_only_when_each_step_is_compared() {
    let mut run = pulled_run(ENERGIES, REACTIONS);
    with_nodal_forces(&mut run);
    let table = run.ask(on_set("right")).unwrap();
    near(&table.of("force_x"), &[100., 200.], 1e-9);
    assert_eq!(
        table.status("force_x"),
        Status::Checked,
        "{:?}",
        table.reasons
    );

    let fields = run.index["steps"][1]["fields"].as_object_mut().unwrap();
    fields.remove("stress");
    let table = run.ask(on_set("right")).unwrap();
    near(&table.of("force_x"), &[100., 200.], 1e-9);
    assert!(table.status("force_x") > Status::Checked);
    let said = table.reasons.join(" ");
    assert!(
        said.contains("but in step 1 there is nothing to compare with"),
        "{said}"
    );
}

#[test]
fn a_work_density_that_is_not_whole_gives_no_work_in_any_region() {
    let block = Block::new(12, [2, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.regions(vec![1, 2], json!([]));
    for _ in 0..3 {
        let ones = block.at_points(8, |_| vec![1.]);
        run.step().field("work_density", "J/m3", ones);
    }
    let fields = run.index["steps"][1]["fields"].as_object_mut().unwrap();
    fields.remove("work_density");
    // Half of the numbers of the last step.
    let file = run.folder.path().join("work_density-2");
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(file, &bytes[..64]).unwrap();
    let table = run
        .ask(json!({"analysis": {"kind": "energies", "by_region": true}}))
        .unwrap();
    for (of, wanted) in [("", 2.), (", region 1", 1.), (", region 2", 1.)] {
        let name = format!("internal work, from the solver's work density{of}");
        let place = table.columns.iter().position(|column| column.name == name);
        let numbers: Vec<_> = table
            .rows
            .iter()
            .map(|row| row.values[place.unwrap()])
            .collect();
        assert_eq!(numbers, [Some(wanted), None, None], "{name}");
    }
    let said = table.reasons.join(" ");
    assert!(said.contains("not numbers in steps 1, 2"), "{said}");
    assert!(table.status >= Status::Estimate);
}

#[test]
fn an_elastic_run_stores_the_internal_work_of_the_solver() {
    let mut run = pulled_run(ENERGIES, REACTIONS);
    run.index["mesh"]["materials"] =
        json!([{"law": "elastic", "youngs_modulus": 1e5, "poissons_ratio": 0.}]);
    let what = "stored elastic energy and the solver's internal work";
    let one = compared(&run.ask(energies()).unwrap(), what).clone();
    near(&[one.own, one.solver], &[0.4; 2], 1e-9);
    assert!(one.is_same);
    // Another modulus stores another energy, which stands beside the status.
    run.index["mesh"]["materials"][0]["youngs_modulus"] = json!(2e5);
    let table = run.ask(energies()).unwrap();
    assert!(table.reasons.iter().any(|why| why.starts_with(what)));
}
