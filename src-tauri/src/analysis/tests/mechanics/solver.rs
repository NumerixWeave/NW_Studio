//! Indexes as the solvers of NumerixWeave write them. The files in `view/tests/solver` come from the
//! writer of the raw results itself: a beam of 4 x 1 x 2 cubes that is pulled along x, 2 m long, with the
//! regions 1 "steel" (elastic), 2 "rim" (elastic-plastic) and 3 (elastic with damage) and an element
//! without a region; and a grid of 2 x 2 x 1 voxels.

use super::*;
use crate::analysis::asks::{Ask, What};
use crate::analysis::selection::Selection;
use crate::view::facts::{Analysis, Law, DISPLACEMENT, PLASTIC_STRAIN};
use crate::view::index::{Results, Shape};
use crate::view::older;
use crate::view::open::while_valid;

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &to),
            // A plain copy could keep the time of the file.
            false => std::fs::write(to, std::fs::read(entry.path()).unwrap()).unwrap(),
        }
    }
}

pub(super) fn run_of(name: &str) -> Run {
    let folder = tempfile::tempdir().unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/view/tests/solver");
    copy(&from.join(name), folder.path());
    let text = std::fs::read_to_string(folder.path().join(INDEX)).unwrap();
    let index = serde_json::from_str(&text).unwrap();
    Run { folder, index }
}

const STEEL: [u32; 4] = [0, 1, 2, 3];

fn energies(elements: &[u32], given: Value) -> Value {
    json!({"analysis": {"kind": "energies", "starts_unloaded": true},
        "set": {"elements": elements}, "given": given})
}

pub(super) fn labels(asks: &[Ask]) -> Vec<&str> {
    asks.iter().map(|ask| ask.label.as_str()).collect()
}

#[test]
fn an_index_of_a_solver_says_what_an_analysis_needs() {
    let run = run_of("beam").open();
    let results = &run.results;
    let Shape::Mesh(mesh) = &results.shape else {
        panic!("this is a mesh")
    };
    assert_eq!(results.analysis, Some(Ok(Analysis::Static)));
    let formulation = mesh.cells[0].formulation.clone().unwrap().unwrap();
    assert_eq!(formulation.f_bar, Some(false));
    assert_eq!(formulation.hourglass_control, Some(false));
    let materials: Vec<_> = mesh.materials.iter().flatten().collect();
    assert_eq!(materials[0].law, Some(Law::Elastic));
    assert_eq!(materials[0].youngs_modulus, Some(200e9));
    // An equation of state would be another law, and the solver does not say that there is none.
    assert_eq!(materials[1].law, None);
    assert_eq!(
        materials[1].kind.as_deref(),
        Some("elastic-plastic, JohnsonCook")
    );
    assert_eq!(materials[2].has_damage, Some(true));
    let quantity = |name: &str| results.field(20, name).unwrap().quantity.as_deref();
    assert_eq!(quantity("displacement"), Some(DISPLACEMENT));
    assert_eq!(quantity("strain"), Some("strain"));
    assert_eq!(quantity("peeq"), Some(PLASTIC_STRAIN));
    let overview = run.overview();
    let regions = [
        (1, "region 1 \"steel\"".to_string()),
        (2, "region 2 \"rim\"".into()),
        (3, "region 3".into()),
    ];
    assert_eq!(overview.regions, regions);
    assert_eq!(overview.element_sets, ["3", "rim", "steel"]);
    assert_eq!(overview.face_sets, ["right face"]);

    let grid = run_of("grid").open();
    assert!(matches!(grid.results.shape, Shape::Grid(_)));
    assert_eq!(grid.results.field(1, "stress").unwrap().width(), 9);
}

/// Names and laws that an index of another program uses in its own way.
#[test]
fn nothing_is_taken_from_a_name_that_can_mean_something_else() {
    let mut run = run_of("beam");
    run.index["made_by"] = "somebody".into();
    let field =
        |run: &Run, name: &str| run.open().results.field(20, name).unwrap().quantity.clone();
    assert_eq!(field(&run, "displacement"), None);
    let mut run = run_of("beam");
    for kind in ["porous plastic (GTN)", "user law"] {
        run.index["regions"][1]["kind"] = kind.into();
        assert_eq!(field(&run, "peeq"), None, "{kind}");
    }
    let law = |region: Value| {
        let mut run = run_of("beam");
        run.index["regions"] = json!([region]);
        let run = run.open();
        let Shape::Mesh(mesh) = &run.results.shape else {
            panic!("this is a mesh")
        };
        mesh.materials[0].as_ref().unwrap().law.clone()
    };
    // Without the constants it is not isotropic, or nobody knows.
    assert_eq!(
        law(json!({"id": 1, "kind": "elastic", "model": "Elastic"})),
        None
    );
    assert_eq!(
        law(json!({"id": 1, "kind": "user law", "model": "Elastic", "E": 1, "nu": 0})),
        None
    );
    assert_eq!(
        law(json!({"id": 1, "kind": "hyperelastic"})),
        Some(Law::Hyperelastic)
    );
}

#[test]
fn one_answer_names_the_units_of_a_whole_run() {
    let run = run_of("beam");
    let facts = run.facts(energies(&STEEL, json!({})));
    assert_eq!(labels(&facts.asks), ["Units of the run"]);
    assert!(facts.asks[0].about.contains("200000000000"));
    assert!(
        facts.analyses[1].missing.is_empty(),
        "{:?}",
        facts.analyses[1].missing
    );

    // 1 m³ of steel under 200 MPa: the square of the stress by twice the modulus.
    let energy = |units: Value| {
        let table = run.ask(energies(&STEEL, units)).unwrap();
        let column = table.column("elastic_energy").clone();
        (table.of("elastic_energy")[2], column.unit, table)
    };
    let (own, unit, _) = energy(json!({}));
    assert_eq!(unit, None);
    near(&[own], &[1e5], 1e-6);
    let (found, unit, table) = energy(json!({"units": "m, kg, s"}));
    assert_eq!(unit.as_deref(), Some("J"));
    near(&[found], &[1e5], 1e-6);
    assert!(table
        .reasons
        .iter()
        .any(|why| why.contains("the run uses m, kg, s")));
    // The same numbers in N and mm are a thousandth.
    let (found, unit, _) = energy(json!({"units": "mm, t, s"}));
    assert_eq!(unit.as_deref(), Some("J"));
    near(&[found], &[1e2], 1e-6);
    let answered = run.facts(energies(&STEEL, json!({"units": "m, kg, s"})));
    assert_eq!(labels(&answered.asks), ["Units of the run"]);

    let each = run.facts(energies(&STEEL, json!({"units": "each"})));
    assert!(labels(&each.asks).contains(&"Unit of length of the mesh"));
    assert!(labels(&each.asks).contains(&"Young's modulus of region 1 \"steel\""));
    // An answer that was given alone stays in sight, because it goes first.
    let one = run.facts(energies(
        &STEEL,
        json!({"units": "m, kg, s", "length_unit": "mm"}),
    ));
    assert_eq!(
        labels(&one.asks),
        ["Units of the run", "Unit of length of the mesh"]
    );
}

#[test]
fn units_of_the_run_are_not_replaced() {
    let mut run = run_of("beam");
    run.index["mesh"]["length_unit"] = "mm".into();
    let facts = run.facts(energies(&STEEL, json!({})));
    assert!(!labels(&facts.asks).contains(&"Units of the run"));
    let problem = run
        .ask(energies(&STEEL, json!({"units": "m, kg, s"})))
        .unwrap_err();
    assert!(problem.contains("\"mm\" for a length"), "{problem}");
    let table = run
        .ask(energies(&STEEL, json!({"units": "mm, t, s"})))
        .unwrap();
    near(&table.of("elastic_energy")[2..], &[1e2], 1e-6);
    assert!(run.ask(energies(&STEEL, json!({"units": "ells"}))).is_err());
}

#[test]
fn a_law_that_the_solver_does_not_settle_stays_a_question() {
    let run = run_of("beam");
    let given = json!({"units": "m, kg, s"});
    let facts = run.facts(energies(&[4, 5], given.clone()));
    let law = facts
        .asks
        .iter()
        .find(|ask| ask.label == "Law of region 2 \"rim\"");
    let law = law.unwrap();
    assert!(law.is_needed && law.about.contains("elastic-plastic, JohnsonCook"));
    let missing = facts.analyses[1].missing.join(" ");
    assert!(
        missing.contains("region 2 \"rim\" does not name its law"),
        "{missing}"
    );
    // No answer helps for one with damage, but for its plastic work.
    let facts = run.facts(energies(&[6], given.clone()));
    assert!(facts.analyses[1].missing[0].contains("region 3 has damage"));
    // The element without a region is in none of them.
    let facts = run.facts(energies(&[7], given));
    let missing = facts.analyses[1].missing.join(" ");
    assert!(missing.contains("The material of the elements without a region is not known."));
    let what = What::Material {
        region: Some(-1),
        key: "law",
    };
    assert!(facts
        .asks
        .iter()
        .any(|ask| ask.what == what && ask.is_needed));
}

#[test]
fn a_table_has_the_names_of_the_regions() {
    let run = run_of("beam");
    let law = |region: i64| {
        json!({"region": region, "law": "elastic", "youngs_modulus": 200e9,
            "modulus_unit": "Pa", "poissons_ratio": 0.3})
    };
    let given = json!({"units": "m, kg, s", "materials": [law(2), law(-1)]});
    let mut question = energies(&[0, 1, 2, 3, 4, 5, 7], given);
    question["analysis"]["by_region"] = true.into();
    let table = run.ask(question).unwrap();
    let names: Vec<_> = table
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    for (name, energy) in [
        ("region 1 \"steel\"", 1e5),
        ("region 2 \"rim\"", 5e4),
        ("the elements without a region", 2.5e4),
    ] {
        let name = format!("stored elastic energy, {name}");
        let place = names.iter().position(|own| *own == name);
        let place = place.unwrap_or_else(|| panic!("no {name} in {names:?}"));
        near(&[table.rows[2].values[place].unwrap()], &[energy], 1e-6);
    }
    assert!(table
        .reasons
        .iter()
        .any(|why| why.contains("law of region 2 \"rim\" linear elastic")));
}

#[test]
fn an_answer_against_the_run_is_marked() {
    let run = run_of("beam");
    let given = json!({"units": "m, kg, s", "analysis": "dynamic",
        "fields": {"stress": {"name": "stress", "measure": "Cauchy"}},
        "materials": [{"region": 1, "youngs_modulus": 100e9, "modulus_unit": "Pa", "law": "von_mises",
            "has_kinematic_hardening": false}]});
    let table = run.ask(energies(&STEEL, given)).unwrap();
    let said = table.reasons.join(" ");
    for words in [
        "Cauchy, although the run says that the deformation is small",
        "the run is dynamic, although the run says static",
        "Young's modulus of region 1 \"steel\" 100000000000 Pa, although the run says 200000000000",
        "law of region 1 \"steel\" von Mises, although the run says linear elastic",
    ] {
        assert!(said.contains(words), "{words}: {said}");
    }
    let given =
        json!({"materials": [{"region": 1, "youngs_modulus": 200e9, "modulus_unit": "Pa"}]});
    let table = run.ask(energies(&STEEL, given)).unwrap();
    assert!(!table.reasons.join(" ").contains("although"));
}

#[test]
fn f_bar_and_hourglass_control_of_the_run_refuse_forces() {
    let force = json!({"analysis": {"kind": "node_force"}, "set": {"nodes": [4, 9]}});
    let with = |key: &str, value: Value| {
        let mut run = run_of("beam");
        run.index["run"][key] = value;
        run.facts(force.clone()).analyses[0].missing.join(" ")
    };
    assert_eq!(with("time_integration", "later".into()), "");
    assert!(with("f_bar", true.into()).contains("F-bar kind"));
    let control = with("hourglass_control", "deviatoric_fluctuation".into());
    assert!(control.contains("hourglass control. Its forces"));
    assert!(with("f_bar", "yes".into()).contains("cannot read"));
}

/// Both formats in one index.
#[test]
fn an_index_that_says_two_things_is_not_believed() {
    let mut run = run_of("beam");
    let own = json!({"region": 1, "density": 7850, "density_unit": "kg/m3", "law": "elastic"});
    run.index["mesh"]["materials"] = json!([own]);
    run.index["analysis"] = "static".into();
    run.index["mesh"]["cells"][0]["formulation"] = json!({"integration": "full", "f_bar": false});
    let opened = run.open();
    let Shape::Mesh(mesh) = &opened.results.shape else {
        panic!("this is a mesh")
    };
    let steel = mesh.materials[0].as_ref().unwrap();
    assert_eq!(steel.youngs_modulus, Some(200e9));
    assert_eq!(steel.density_unit.as_deref(), Some("kg/m3"));
    assert_eq!(opened.results.analysis, Some(Ok(Analysis::Static)));

    run.index["mesh"]["materials"][0]["density"] = 2700.into();
    run.index["analysis"] = "dynamic".into();
    run.index["mesh"]["cells"][0]["formulation"]["f_bar"] = true.into();
    let force = json!({"analysis": {"kind": "node_force"}, "set": {"nodes": [4, 9]}});
    let of = |question: Value| run.facts(question).analyses;
    let missing: String = (of(energies(&STEEL, json!({}))).iter())
        .chain(&of(force))
        .flat_map(|one| one.missing.clone())
        .collect();
    for words in [
        "two different things about the density of region 1 \"steel\"",
        "two different things about whether the run is static",
        "two different things about F-bar",
    ] {
        assert!(missing.contains(words), "{words}: {missing}");
    }
}

#[test]
fn an_undeformed_frame_of_a_cauchy_stress_is_refused() {
    let mut run = run_of("beam");
    run.index["run"]["deformation"] = "large".into();
    run.change("stress", "measure", "Cauchy".into());
    run.change("stress", "frame", "deformed".into());
    let force = json!({"analysis": {"kind": "node_force"}, "set": {"nodes": [4, 9]}});
    assert!(run.facts(force.clone()).analyses[0].missing.is_empty());
    run.change("stress", "frame", "undeformed".into());
    assert!(run.facts(force).analyses[0].missing[0].contains("axes of the undeformed body"));
}

#[test]
fn sets_of_elements_and_faces_are_selected() {
    let mut run = run_of("beam");
    let found = |run: &Run, of: &str, rule: Value| {
        let selection: Selection =
            serde_json::from_value(json!({"of": of, "changes": [{"add": rule}]})).unwrap();
        run.open().selected(&selection).map(|found| found.numbers())
    };
    assert_eq!(
        found(&run, "elements", json!({"element_set": "rim"})),
        Ok(vec![4, 5])
    );
    let right = [4, 9, 14, 19, 24, 29];
    assert_eq!(
        found(&run, "nodes", json!({"face_set": "right face"})).unwrap(),
        right
    );
    assert_eq!(
        found(&run, "elements", json!({"face_set": "right face"})),
        Ok(vec![3, 7])
    );
    assert_eq!(found(&run, "elements", json!({"region": -1})), Ok(vec![7]));
    let problem = found(&run, "elements", json!({"region": 9})).unwrap_err();
    assert!(problem.contains("the regions 1, 2, 3."), "{problem}");
    assert!(found(&run, "nodes", json!({"face_set": "left"})).is_err());
    // One node of a face does not make its elements those behind it.
    run.index["mesh"]["face_sets"]["one"] = run.whole("one", &[1, 4], [3, 4, 9, 8]);
    assert_eq!(
        found(&run, "elements", json!({"face_set": "one"})),
        Ok(vec![3])
    );
    run.index["mesh"]["face_sets"]["one"]["shape"] = json!([4]);
    assert!(run.try_open().is_err());
}

/// The solver replaces the whole index after each step.
#[test]
fn a_run_that_goes_on_keeps_its_picture() {
    let run = run_of("beam");
    let file = run.folder.path().join(INDEX);
    let wait = || std::thread::sleep(std::time::Duration::from_millis(20));
    let write = |index: &Value| {
        wait();
        std::fs::write(&file, index.to_string()).unwrap();
        wait();
    };
    let mut short = run.index.clone();
    short["steps"].as_array_mut().unwrap().truncate(2);
    write(&short);
    let views = Views::default();
    let first = views.open(run.folder.path()).unwrap();
    let version = first.overview().version;
    let same = || views.same(run.folder.path(), &version);
    write(&run.index);
    let known = same().unwrap();
    assert!(Arc::ptr_eq(&first, &known) && known.is_valid().unwrap());
    assert_eq!(known.results.steps.len(), 2);
    // A step can also come while a comparison reads two runs.
    let second = run_of("beam");
    let other = second.open();
    let both = while_valid([&known, &other], || {
        write(&short);
        write(&run.index);
        Ok(1)
    });
    assert_eq!(both, Ok(1));

    // A restarted run writes a step again. The index is then the same as before.
    let stress = run.folder.path().join("step_000010/stress.bin");
    let bytes = std::fs::read(&stress).unwrap();
    std::fs::write(&stress, &bytes).unwrap();
    write(&run.index);
    assert!(!known.is_valid().unwrap());
    assert!(while_valid([&other, &known], || Ok(1)).is_err());
    let problem = same().err().unwrap();
    assert!(problem.contains("have changed"), "{problem}");

    // Showing the results again has all steps, until one is taken out.
    let version = views.open(run.folder.path()).unwrap().overview().version;
    let same = || {
        views
            .same(run.folder.path(), &version)
            .map(|run| run.results.steps.len())
    };
    assert_eq!(same(), Ok(3));
    write(&short);
    assert!(same().is_err());
    // The index is gone while a run has no step.
    std::fs::remove_file(&file).unwrap();
    assert!(same().unwrap_err().contains("no index"));
    assert!(Results::open(run.folder.path()).is_err());
}

/// The configuration that a run was started with, in the words of Studio, beside the index of the solver.
#[test]
fn the_configuration_and_the_index_of_a_solver_agree() {
    const CARDS: &str = "mesh: {file: beam.inp, element_type: hex8, scale_factor: 0.001}\noutput: {directory: \
                         results}\nphysics:\n  mechanics: {analysis_type: quasi_static}\nmaterials:\n  - {id: 0, \
                         regions: [1], type: Elastic, Elastic: {E: 200.0e9, nu: 0.3, rho: 7850.0}}\n";
    let mut run = run_of("beam");
    let config = older::said_by(CARDS, &[1, 2, 3]);
    assert_eq!(config["materials"][0]["law"], "elastic");
    run.index["mesh"]["materials"] = config["materials"].clone();
    run.index["analysis"] = config["analysis"].clone();
    let table = run
        .ask(energies(&STEEL, json!({"units": "m, kg, s"})))
        .unwrap();
    near(&table.of("elastic_energy")[2..], &[1e5], 1e-6);
    let both = run.open();
    let Shape::Mesh(mesh) = &both.results.shape else {
        panic!("this is a mesh")
    };
    assert!(mesh.materials.iter().all(Result::is_ok));
    assert_eq!(both.results.analysis, Some(Ok(Analysis::Static)));

    // The solver does not write the factor, but the configuration of its run has it.
    let about = |folder: &Path| {
        let run = Views::default().open(folder).unwrap();
        let known = facts(&run, &read(energies(&STEEL, json!({})))).unwrap();
        known.asks[0].about.clone()
    };
    let start = tempfile::tempdir().unwrap();
    let results = start.path().join("results");
    copy(run_of("beam").folder.path(), &results);
    assert!(!about(&results).contains("multiplied"));
    let config = start.path().join("config.yaml");
    std::fs::write(&config, CARDS).unwrap();
    assert!(about(&results).contains("multiplied the coordinates of its mesh file by 0.001"));
    // That of another run.
    std::fs::write(
        &config,
        CARDS.replace("directory: results", "directory: other"),
    )
    .unwrap();
    assert!(!about(&results).contains("multiplied"));
}
