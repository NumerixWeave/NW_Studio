//! What the user says about a run, and what Studio asks for.

use super::*;
use crate::analysis::asks::Ask;

/// A bar of 2 x 1 x 1, pulled with 10 Pa to a strain of 0.05, and moving.
fn bar(materials: Value) -> (Run, Block) {
    let block = Block::new(12, [10, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "dynamic");
    run.index["mesh"]["materials"] = materials;
    let stress = block.at_points(8, |_| vec![10., 0., 0., 0., 0., 0.]);
    run.step()
        .field("stress", "Pa", stress)
        .field(
            "displacement",
            "m",
            block.at_nodes(|[x, ..]| [0.05 * x, 0., 0.]),
        )
        .field("velocity", "m/s", block.at_nodes(|_| [1., 0., 0.]));
    (run, block)
}

fn energies(materials: Value) -> Value {
    json!({"analysis": {"kind": "energies", "starts_unloaded": true}, "given": {"materials": materials}})
}

fn steel() -> Value {
    json!({"law": "elastic", "density": 3.0, "density_unit": "kg/m3", "youngs_modulus": 200.0,
        "modulus_unit": "Pa", "poissons_ratio": 0.25})
}

fn find<'a>(facts: &'a Facts, label: &str) -> Option<&'a Ask> {
    facts.asks.iter().find(|ask| ask.label == label)
}

fn missing(facts: &Facts, key: &str) -> String {
    let mut all = facts.analyses.iter();
    all.find(|one| one.key == key).unwrap().missing.join(" ")
}

#[test]
fn stored_energy_needs_the_unit_of_the_stress_when_the_modulus_has_one() {
    let (mut run, _) = bar(Value::Null);
    run.change("stress", "unit", Value::Null);
    let mut material = steel();
    material["youngs_modulus"] = json!(0.2);
    material["modulus_unit"] = "kPa".into();
    let mut question = energies(json!([material]));
    let facts = run.facts(question.clone());
    assert!(missing(&facts, "elastic_energy").contains("needs the unit of the stress"));
    let unit = "Unit of \"stress\" (stress)";
    assert!(find(&facts, unit).unwrap().is_needed);
    let table = run.ask(question.clone()).unwrap();
    assert!(!table.has("elastic_energy") && !table.has("not_recoverable"));
    question["given"]["fields"] = json!({"stress": {"name": "stress", "unit": "Pa"}});
    assert!(!find(&run.facts(question.clone()), unit).unwrap().is_needed);
    near(
        &run.ask(question).unwrap().of("elastic_energy"),
        &[0.5],
        1e-12,
    );
}

#[test]
fn a_constant_that_cannot_be_used_is_asked_again() {
    let (run, _) = bar(Value::Null);
    let with = |key: &str, value: f64| {
        let mut material = steel();
        material[key] = value.into();
        energies(json!([material]))
    };
    for (key, value, label, energy, other) in [
        (
            "poissons_ratio",
            0.5,
            "Poisson's ratio",
            "elastic_energy",
            "kinetic_energy",
        ),
        (
            "youngs_modulus",
            -1.,
            "Young's modulus",
            "elastic_energy",
            "kinetic_energy",
        ),
        ("density", 0., "Density", "kinetic_energy", "elastic_energy"),
    ] {
        let facts = run.facts(with(key, value));
        assert!(find(&facts, label).unwrap().is_needed, "{key}");
        assert!(missing(&facts, energy).contains("which Studio cannot use"));
        assert_eq!(missing(&facts, other), "");
        let table = run.ask(with(key, value)).unwrap();
        assert!(!table.has(energy) && table.has(other));
    }
}

#[test]
fn materials_that_do_not_fit_the_mesh_can_be_answered() {
    for materials in [
        json!([{"region": 1, "density": 9.0, "law": "elastic"}]),
        json!([{"density": 9.0}, {"density": 8.0, "has_damage": true}]),
    ] {
        let (run, _) = bar(materials);
        let facts = run.facts(energies(json!([])));
        assert!(missing(&facts, "kinetic_energy").contains("material of the mesh is not known"));
        for label in ["Density", "Law"] {
            assert!(find(&facts, label).unwrap().is_needed);
        }
        let question = energies(json!([steel()]));
        assert!(run
            .facts(question.clone())
            .asks
            .iter()
            .all(|ask| !ask.is_needed));
        let table = run.ask(question).unwrap();
        near(&table.of("elastic_energy"), &[0.5], 1e-12);
        near(&table.of("kinetic_energy"), &[3.], 1e-12);
    }
    // Two materials for one region.
    let (mut run, _) = bar(Value::Null);
    run.regions(
        vec![1; 10],
        json!([{"region": 1, "density": 9.0}, {"region": 1, "density": 8.0}]),
    );
    let facts = run.facts(energies(json!([])));
    assert!(missing(&facts, "kinetic_energy").contains("do not say clearly"));
    let mut material = steel();
    material["region"] = 1.into();
    let table = run.ask(energies(json!([material]))).unwrap();
    near(&table.of("kinetic_energy"), &[3.], 1e-12);
}

#[test]
fn nobody_is_asked_for_what_the_run_does_not_have() {
    let (mut run, _) = bar(Value::Null);
    run.change("stress", "measure", "Cauchy".into());
    let fields = run.index["steps"][0]["fields"].as_object_mut().unwrap();
    fields.remove("displacement");
    let facts = run.facts(energies(json!([])));
    for key in ["elastic_energy", "internal_work"] {
        let reason = missing(&facts, key);
        assert!(
            reason.contains("no field that can be the displacement"),
            "{reason}"
        );
        assert!(!reason.contains("say which"), "{reason}");
    }
    assert!(find(&facts, "Law").is_none());
    assert!(find(&facts, "Density").unwrap().is_needed);
    // Several fields can be it, so the user can say which.
    run.change("velocity", "quantity", Value::Null);
    let reason = missing(&run.facts(energies(json!([]))), "kinetic_energy");
    assert!(reason.contains("say which"), "{reason}");
}

#[test]
fn a_constant_of_the_run_without_a_unit_is_shown() {
    let mut material = steel();
    material["modulus_unit"] = Value::Null;
    material["density_unit"] = "pounds".into();
    let (run, _) = bar(json!([material]));
    let facts = run.facts(energies(json!([])));
    let modulus = find(&facts, "Young's modulus").unwrap();
    assert!(modulus.is_needed && modulus.about.contains("The run says 200, without a unit"));
    let density = find(&facts, "Density").unwrap();
    assert!(density.about.contains("The run says 3, without a unit"));
}

#[test]
fn a_table_names_what_the_user_has_said() {
    let (run, block) = bar(Value::Null);
    let mut question = energies(json!([steel()]));
    question["given"]["analysis"] = "static".into();
    question["given"]["fields"] =
        json!({"stress": {"name": "stress", "measure": "small strain", "unit": "Pa"}});
    let table = run.ask(question.clone()).unwrap();
    let said = "From the user, not from the run: the stress is \"stress\", small strain, in Pa; the run \
        is static, although the run says dynamic; density 3 kg/m3; Young's modulus 200 Pa; Poisson's ratio 0.25; law linear elastic.";
    assert!(table.reasons.iter().any(|why| why == said), "{table:?}");
    assert!(table.csv().contains(said));
    assert!(table.says("stored energy follow from the small strain stress on the undeformed body"));
    // A force does not depend on the constants.
    question["analysis"] = json!({"kind": "node_force"});
    question["set"] = json!({"nodes": block.nodes_where(|[x, ..]| x == 2.)});
    let table = run.ask(question).unwrap();
    assert!(table.says("the run is static,") && !table.says("Young"));
    // Nothing was said.
    assert!(!run.ask(energies(json!([]))).unwrap().says("From the user"));
}

#[test]
fn one_step_has_no_work_and_no_empty_columns() {
    let (run, _) = bar(json!([steel()]));
    let mut question = energies(json!([]));
    question["analysis"]["starts_unloaded"] = false.into();
    let table = run.ask(question.clone()).unwrap();
    assert!(table.has("elastic_energy") && table.has("kinetic_energy"));
    assert_eq!(table.columns.len(), 2);
    assert!(table.reasons.iter().any(|why| why.contains("two steps")));
    question["given"]["materials"] = json!([{"law": "other", "density": -1.0}]);
    let problem = run.ask(question).unwrap_err();
    assert!(problem.contains("two steps") && problem.contains("No kinetic energy"));
}

#[test]
fn the_columns_that_matter_are_drawn_first() {
    let (mut run, block) = bar(json!([steel()]));
    run.index["analysis"] = "static".into();
    let drawn = |question: Value| -> Vec<String> {
        let table = run.ask(question).unwrap();
        let columns = table.columns.into_iter().filter(|column| column.is_drawn);
        columns.map(|column| column.name).collect()
    };
    let nodes = json!({"nodes": block.nodes_where(|[x, ..]| x == 2.)});
    let names = |keys: &[&str]| keys.iter().map(|key| name_of(key)).collect::<Vec<_>>();
    assert_eq!(
        drawn(json!({"analysis": {"kind": "node_force"}, "set": nodes})),
        names(&["force_x", "force_y", "force_z"])
    );
    let plane = json!({"kind": "plane_force", "point": [1, 0, 0], "normal": [1, 0, 0]});
    assert_eq!(
        drawn(json!({"analysis": plane})),
        names(&["normal_force", "shear_force"])
    );
    let mut question = energies(json!([]));
    question["set"] = nodes;
    assert_eq!(
        drawn(question),
        names(&["elastic_energy", "internal_work", "external_work"])
    );
}
