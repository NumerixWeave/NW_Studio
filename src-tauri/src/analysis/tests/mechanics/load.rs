use super::*;
use crate::analysis::load::Loader;
use crate::view::index::Shape;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Two entries of the mesh, regions, and an element that is eroded.
fn run() -> (Run, Vec<f64>) {
    let block = Block::new(12, [5, 1, 1], [5., 1., 1.]);
    let mut run = Run::new(&block, "static");
    let stress = block.at_points(8, |[x, y, z]| vec![x, y, z, x * y, y * z, x * z]);
    run.step().field("stress", "Pa", stress.clone());
    run.erode(vec![false, false, true, false, false]);
    run.regions(vec![1, 1, 1, 2, 2], json!([]));
    // The last three elements in an entry of their own, whose points have another order.
    let nodes = |part: &[Vec<u32>]| {
        let nodes: Vec<_> = part.iter().flatten().map(|node| *node as i32).collect();
        nodes
    };
    let mut first = run.whole("first", &[2, 8], nodes(&block.elements[..2]));
    let mut second = run.whole("second", &[3, 8], nodes(&block.elements[2..]));
    first["vtk_type"] = 12.into();
    second["vtk_type"] = 12.into();
    second["point_order"] = "hex8-gauss-2x2x2-x-first".into();
    run.index["mesh"]["cells"] = json!([first, second]);
    (run, stress)
}

#[test]
fn a_body_has_the_chosen_elements_and_their_values() {
    let (run, stress) = run();
    let opened = run.open();
    let results = &opened.results;
    let Shape::Mesh(mesh) = &results.shape else {
        panic!("a grid")
    };
    let field = &results.steps[0].fields["stress"];
    let rule = |cells: &_| {
        let cells: &crate::view::index::Cells = cells;
        Ok(Rule::of(cells.vtk_type, 8, cells.point_order.as_deref()).unwrap())
    };
    for block in [1, 2, 100] {
        let loader = Loader::new(results, mesh, &|| false).in_blocks_of(block);
        let (body, rows) = loader
            .body(Some(&[1, 2, 3, 4]), Some(0), &[field], &rule)
            .unwrap();
        let numbers: Vec<_> = body.groups.iter().map(|group| &group.numbers[..]).collect();
        assert_eq!(numbers, [&[1][..], &[3, 4]]);
        assert_eq!(body.groups[0].rule.name, "hex8-gauss-2x2x2-z-first");
        assert_eq!(body.groups[1].rule.name, "hex8-gauss-2x2x2-x-first");
        assert_eq!(body.groups[1].nodes.len(), 16);
        assert_eq!(rows.regions, [1, 2, 2]);
        let of = |element: usize| &stress[48 * element..48 * (element + 1)];
        assert_eq!(rows.fields[0], [of(1), of(3), of(4)].concat());
        assert_eq!(body.places.len(), 24);
        assert_eq!(loader.regions(Some(&[0, 1])).unwrap(), [1].into());
        assert_eq!(loader.regions(None).unwrap(), [1, 2].into());
    }
}

#[test]
fn closing_the_results_and_stopping_end_the_work() {
    let (run, _) = run();
    let question = || {
        read(
            json!({"analysis": {"kind": "plane_force", "point": [2.5, 0, 0],
            "normal": [1, 0, 0]}, "steps": [0]}),
        )
    };
    let results = run.open();
    let problem = ask_with(&results, &question(), &|| true, &|_| ()).unwrap_err();
    assert!(problem.contains("Stopped"), "{problem}");
    results.results.close();
    let problem = ask(&results, &question()).unwrap_err();
    assert!(problem.contains("closed"), "{problem}");
}

#[test]
fn an_element_with_a_node_that_is_not_there_is_refused() {
    let (mut run, _) = run();
    let mut cells = run.whole(
        "bad",
        &[5, 8],
        (0..40).map(|n| if n == 9 { 24 } else { n % 24 }),
    );
    cells["vtk_type"] = 12.into();
    run.index["mesh"]["cells"] = json!([cells]);
    // Without the check of the forces, which reads the elements first.
    run.index["analysis"] = Value::Null;
    let problem = run
        .ask(
            json!({"analysis": {"kind": "plane_force", "point": [2.5, 0, 0], "normal": [1, 0, 0]},
            "steps": [0]}),
        )
        .unwrap_err();
    assert!(problem.contains("does not have"), "{problem}");
}

#[test]
fn a_selection_must_be_in_the_mesh() {
    let (run, _) = run();
    let with = |set: Value| {
        let question = json!({"analysis": {"kind": "node_force"}, "set": set, "steps": [0]});
        run.ask(question).unwrap_err()
    };
    assert!(with(json!({"nodes": [3, 24]})).contains("There is no node 24"));
    assert!(with(json!({"nodes": [0], "elements": [5]})).contains("There is no element 5"));
    assert!(with(json!({"nodes": []})).contains("Nothing is selected"));
    assert!(with(json!({"nodes": [0], "elements": []})).contains("Nothing is selected"));
    assert!(with(json!({})).contains("No nodes"));
    let wrong = json!({"analysis": {"kind": "node_force"}, "steps": [0],
        "nodes": {"of": "elements", "changes": ["invert"]}});
    assert!(run.ask(wrong).unwrap_err().contains("Select nodes"));
}

const PLANE: &str = r#"{"kind": "plane_force", "point": [2.5, 0, 0], "normal": [1, 0, 0]}"#;

/// Four steps of a bar, with everything that forces and energies need.
fn four_steps() -> Run {
    let block = Block::new(12, [5, 1, 1], [5., 1., 1.]);
    let mut run = Run::new(&block, "dynamic");
    let steel = |region: i32| {
        json!({"region": region, "density": 1.0, "youngs_modulus": 1.0, "modulus_unit": "Pa",
        "poissons_ratio": 0.0, "law": "elastic"})
    };
    run.regions(vec![1; 5], json!([steel(1)]));
    for step in 0..4 {
        let size = 1. + f64::from(step);
        run.step()
            .field(
                "stress",
                "Pa",
                block.at_points(8, |_| vec![size, 0., 0., 0., 0., 0.]),
            )
            .field(
                "displacement",
                "m",
                block.at_nodes(|[x, ..]| [size * x, 0., 0.]),
            )
            .field("velocity", "m/s", block.at_nodes(|_| [size, 0., 0.]));
    }
    run
}

fn both() -> [(Value, &'static str); 2] {
    [
        (serde_json::from_str(PLANE).unwrap(), "force_x"),
        (json!({"kind": "energies"}), "internal_work"),
    ]
}

#[test]
fn a_step_that_cannot_be_read_leaves_the_others() {
    let run = four_steps();
    let file = run.folder.path().join("stress-3");
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(&file, &bytes[..bytes.len() - 8]).unwrap();
    for (analysis, key) in both() {
        let question = json!({"analysis": analysis, "steps": [0, 1, 2, 3]});
        let table = run.ask(question.clone()).unwrap();
        let is_there: Vec<_> = table.values(key).iter().map(Option::is_some).collect();
        assert_eq!(is_there, [true, true, true, false]);
        assert!(table.says("no numbers for step 3") && table.says("stress-3 is not complete"));
        let only = json!({"analysis": question["analysis"], "steps": [3]});
        assert!(run.ask(only).unwrap_err().contains("not complete"));
    }
}

#[test]
fn a_stop_keeps_the_finished_steps() {
    let run = four_steps();
    let results = run.open();
    for (analysis, key) in both() {
        let done = AtomicUsize::new(0);
        let tell = |news| {
            let is_row = matches!(news, Progress::Row { .. });
            done.fetch_add(usize::from(is_row), Ordering::Relaxed);
        };
        let is_stopped = || done.load(Ordering::Relaxed) == 2;
        let question = json!({"analysis": analysis, "steps": [0, 1, 2, 3]});
        let table = ask_with(&results, &read(question), &is_stopped, &tell).unwrap();
        let is_there: Vec<_> = table.values(key).iter().map(Option::is_some).collect();
        assert_eq!(is_there, [true, true]);
        assert!(table.says("Stopped after 2 of 4 steps"));
    }
}

#[test]
fn regions_that_change_during_the_work_end_it() {
    for (without, from) in [("velocity", "the stress"), ("stress", "the masses")] {
        let mut run = four_steps();
        for step in run.index["steps"].as_array_mut().unwrap() {
            step["fields"].as_object_mut().unwrap().remove(without);
        }
        let results = run.open();
        let tell = |_| drop(run.whole("regions", &[5], vec![2; 5]));
        let question = json!({"analysis": {"kind": "energies"}, "steps": [0, 1, 2, 3]});
        let problem = ask_with(&results, &read(question), &|| false, &tell);
        assert!(problem.unwrap_err().contains("have changed"), "{from}");
    }
}

#[test]
fn some_steps_are_named_as_chosen_and_the_size_is_theirs() {
    let run = four_steps();
    let plane: Value = serde_json::from_str(PLANE).unwrap();
    let question = |steps: Value| json!({"analysis": plane, "steps": steps});
    let table = run.ask(question(json!([0, 2]))).unwrap();
    assert!(table.says("Only the 2 chosen steps are seen"));
    assert!(run
        .ask(question(Value::Null))
        .unwrap()
        .says("the 4 saved steps"));
    let size =
        |steps| crate::analysis::question::size(&run.open(), &read(question(steps))).unwrap();
    // 24 places, 5 elements with 8 nodes, and in each step the elements again with their stress.
    let (once, each) = (24 * 24 + 160, 160 + 5 * 8 * 6 * 8);
    assert_eq!(size(json!([1])), once + each);
    assert_eq!(size(Value::Null), once + 4 * each);
}
