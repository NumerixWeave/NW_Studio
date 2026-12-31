use super::*;
use crate::analysis::commands::crack_corners;
use crate::view::blender_cache;
use crate::view::deformed::{Moving, Of};

/// Eight cubes. In step 0 each node moves by twice its own place, in millimetres on a mesh in metres.
/// In step 1 the last element is eroded, and the node in the middle has no number. Step 2 has no
/// displacement, and in step 3 a corner of the part has no number.
fn moving() -> Run {
    let run = Run::new();
    let mesh = with(block(&run, 2, 12), json!({"length_unit": "m"}));
    let places = || (0..27).flat_map(|i| [i % 3, i / 3 % 3, i / 9].map(|x| x as f32 / 2.0));
    let moved = |file: &str, without: Option<usize>| {
        let numbers = places().enumerate().map(|(n, x)| match without {
            Some(node) if node == n / 3 => f32::NAN,
            _ => 2000.0 * x,
        });
        let more = json!({"at": "node", "quantity": "displacement", "unit": "mm"});
        with(run.floats(file, &[27, 3], numbers), more)
    };
    let gone = |file: &str, last: i32| {
        let numbers = (0..8).map(|x| if x == 7 { last } else { 0 });
        let more = json!({"at": "element", "quantity": "eroded"});
        with(run.whole(file, &[8], numbers), more)
    };
    let value = with(
        run.floats("v", &[8], [1.0; 8]),
        json!({"at": "element", "unit": "MPa"}),
    );
    let steps = json!([
        {"step": 0, "time": 0.0, "fields": {"u": moved("u0", None), "v": value, "gone": gone("g0", 0)}},
        {"step": 1, "time": 1.0, "fields": {"u": moved("u1", Some(13)), "v": value, "gone": gone("g1", 1)}},
        {"step": 2, "time": 2.0, "fields": {"v": value, "gone": gone("g2", 0)}},
        {"step": 3, "time": 3.0, "fields": {"u": moved("u3", Some(0)), "v": value, "gone": gone("g3", 0)}},
    ]);
    run.index(("mesh", mesh), steps).unwrap();
    run
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    let numbers = bytes.chunks_exact(4);
    numbers
        .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
        .collect()
}

#[test]
fn drawn_corners_move_in_the_unit_of_the_mesh() {
    let run = moving();
    let views = Views::default();
    let opened = views.open(run.path()).unwrap();
    let cut = serde_json::from_value(json!({"axis": 0, "at": 0.5, "above": true})).unwrap();
    for (cut, step) in [(None, 0), (Some(cut), 0)] {
        let (surface, points) = opened.faces(cut, Some(step)).unwrap();
        let across = cut.map(|_| json!({"axis": 0, "at": 0.5, "above": true}));
        let of = json!({"drawn": {"cut": across, "eroded_in": step}});
        let of: Of = serde_json::from_value(of).unwrap();
        let found = floats(&opened.shift_bytes(step, "u", &of).unwrap());
        assert_eq!(found[0], 12.0_f32.sqrt());
        let wanted: Vec<f32> = surface.places(&points).iter().map(|x| 2.0 * x).collect();
        assert_eq!(found[1..], wanted);
    }
}

#[test]
fn a_shape_is_not_drawn_where_a_corner_has_no_number() {
    let run = moving();
    let views = Views::default();
    let opened = views.open(run.path()).unwrap();
    let count = |step, eroded_in| {
        let of = Of::Drawn {
            cut: None,
            eroded_in,
        };
        floats(&opened.shift_bytes(step, "u", &of).unwrap()).len()
    };
    // The middle node is inside until the element beside it is left out.
    assert_eq!(count(1, None), 1 + 24 * 12);
    assert_eq!(count(1, Some(1)), 1);
    assert_eq!(count(2, None), 1);
    assert_eq!(count(3, None), 1);
    let of = Of::Drawn {
        cut: None,
        eroded_in: None,
    };
    assert!(opened.shift_bytes(0, "v", &of).is_err());
}

#[test]
fn faces_of_cracks_move_with_the_part() {
    let run = moving();
    let views = Views::default();
    let opened = views.open(run.path()).unwrap();
    let asked = || {
        serde_json::from_value(
            json!({"damage": "eroded", "least": 1, "by": "faces", "without": "cracks"}),
        )
        .unwrap()
    };
    let corners = crack_corners(&opened, &asked(), 1).unwrap();
    assert_eq!(corners.len(), 6);
    let (_, points) = opened.faces(None, None).unwrap();
    let places = corners.iter().flatten().flat_map(|n| points[*n as usize]);
    let wanted: Vec<f32> = places.map(|x| 2.0 * x).collect();
    let of: Of = serde_json::from_value(json!({"cracks": {
        "asked": {"damage": "eroded", "least": 1, "by": "faces", "without": "cracks"}, "step": 1,
    }}))
    .unwrap();
    // Of the step on the screen, which need not be that of the cracks.
    assert_eq!(
        floats(&opened.shift_bytes(0, "u", &of).unwrap())[1..],
        wanted
    );
}

#[test]
fn the_outline_has_the_edges_of_a_block_and_not_those_between_flat_faces() {
    for vtk_type in [12, 13, 10] {
        let run = Run::new();
        let results = run
            .index(("mesh", block(&run, 2, vtk_type)), json!([]))
            .unwrap();
        let (surface, points) = surface(&results);
        let edges = surface.sharp_edges(&points);
        assert_eq!(edges.len(), 24, "type {vtk_type}");
        let is_side = |x: f32| x == 0.0 || x == 1.0;
        for node in edges.iter().flatten() {
            let sides = points[*node as usize].into_iter().filter(|x| is_side(*x));
            assert!(sides.count() > 1);
        }
    }
}

#[test]
fn the_window_hears_which_fields_can_move_the_part() {
    let run = Run::new();
    let mesh = with(block(&run, 1, 12), json!({"length_unit": "inch"}));
    let vector = |more: Value| {
        with(
            run.floats("f", &[8, 3], [0.0; 24]),
            with(more, json!({"at": "node"})),
        )
    };
    let fields = json!({
        "a": vector(json!({})),
        "b": vector(json!({"quantity": "velocity"})),
        "c": vector(json!({"quantity": "displacement", "unit": "inch"})),
        "d": vector(json!({"unit": "mm"})),
        "e": vector(json!({"components": ["r", "t", "z"]})),
        "force": vector(json!({"quantity": "reaction_force", "unit": "N"})),
        "f": with(run.floats("g", &[8], [0.0; 8]), json!({"at": "node"})),
    });
    run.index(("mesh", mesh), json!([{"step": 0, "fields": fields}]))
        .unwrap();
    let found = Views::default()
        .open(run.path())
        .unwrap()
        .overview()
        .displacements;
    let found: Vec<_> = found
        .iter()
        .map(|one| (&*one.name, one.is_named, one.has_units))
        .collect();
    assert_eq!(
        found,
        [("a", false, false), ("c", true, true), ("d", false, false)]
    );
}

#[test]
fn blender_gets_the_same_shape_and_says_where_there_is_none() {
    let (run, folder) = (moving(), tempfile::tempdir().unwrap());
    let views = Views::default();
    let opened = views.open(run.path()).unwrap();
    let wanted: Wanted = serde_json::from_value(json!({
        "step": 0, "field": "v", "reduce": {"component": 0}, "layer": null, "without_eroded": true,
    }))
    .unwrap();
    let moving = Moving {
        field: "u".into(),
        factor: 5.0,
    };
    let steps = [0, 1, 2];
    let write = |moving| {
        blender_cache::write(
            &opened,
            &wanted,
            moving,
            &steps,
            false,
            folder.path(),
            |_| Ok(()),
        )
        .unwrap()
    };
    let still = write(None);
    let written = write(Some(&moving));
    // The camera of the window fits both.
    assert_eq!(written, still);
    let highest = |step: usize| {
        let bytes = std::fs::read(folder.path().join(format!("{step}.npz"))).unwrap();
        // The numbers follow the header, which ends at the first line end.
        let start = bytes.iter().position(|x| *x == b'\n').unwrap() + 1;
        let end = start
            + bytes[start..]
                .windows(4)
                .position(|x| x == b"PK\x03\x04")
                .unwrap();
        floats(&bytes[start..end]).into_iter().fold(0.0, f32::max)
    };
    // The corner at 1 moves by 5 times 2.
    let place = |x: f64| written.place(0, x) as f32;
    assert_eq!(
        [0, 1, 2].map(highest),
        [place(11.0), place(1.0), place(1.0)]
    );
    let text = std::fs::read_to_string(folder.path().join("manifest.json")).unwrap();
    let manifest: Value = serde_json::from_str(&text).unwrap();
    let times = [
        "of step 0: 0.0",
        "of step 1, not deformed: 1.0",
        "of step 2, not deformed: 2.0",
    ];
    assert_eq!(manifest["times"], json!(times));
    let bound = manifest["bounds"][1].as_f64().unwrap();
    assert!((bound - written.place(0, 11.0)).abs() < 1e-5);
}
