use super::blender_cache::arrays_of;
use super::*;
use crate::view::blender_cache::{What, Written};
use crate::view::blender_layers::{colours_of, Cutaway, Layers};
use crate::view::deformed::Moving;

type Place = [f64; 3];

/// Blocks of 2 x 2 x 2 elements with an edge of 1. The element n has the damage n, and each node the
/// number x + 2 y + 4 z. The last element is eroded in step 3, and all nodes move along x there.
fn eroding(vtk_type: u8) -> Run {
    let run = Run::new();
    let mesh = block(&run, 2, vtk_type);
    let count = mesh["cells"][0]["shape"][0].as_u64().unwrap() as usize;
    let damage = with(
        run.floats("damage", &[count, 1, 1], (0..count).map(|n| n as f32)),
        json!({"at": "point", "unit": "MPa"}),
    );
    let node = |n: usize| [n % 3, n / 3 % 3, n / 9].map(|x| x as f32 / 2.0);
    let heat = (0..27).map(|n| node(n)[0] + 2.0 * node(n)[1] + 4.0 * node(n)[2]);
    let heat = with(run.floats("heat", &[27], heat), json!({"at": "node"}));
    let moved = (0..27).flat_map(|_| [0.25, 0.0, 0.0]);
    let moved = with(run.floats("u", &[27, 3], moved), json!({"at": "node"}));
    let gone = |file: &str, last: bool| {
        let numbers = (0..count).map(|n| i32::from(last && n + 1 == count));
        let array = run.whole(file, &[count], numbers);
        with(array, json!({"at": "element", "quantity": "eroded"}))
    };
    let steps = json!([
        {"step": 0, "time": 0.5, "fields": {"damage": damage, "heat": heat, "eroded": gone("none", false)}},
        {"step": 3, "fields": {"damage": damage, "heat": heat, "u": moved, "eroded": gone("last", true)}},
    ]);
    run.index(("mesh", mesh), steps).unwrap();
    run
}

fn layers(limits: [(&str, bool, f64); 2], more: Value) -> Layers {
    let limits = limits.map(|(field, is_above, limit)| {
        json!({"field": field, "reduce": {"component": 0}, "is_above": is_above, "limit": limit})
    });
    let about = more["about"].as_str().unwrap_or_default();
    let cutaway: Cutaway =
        serde_json::from_value(json!({"limits": limits, "about": about})).unwrap();
    Layers {
        cutaway,
        cut: serde_json::from_value(more["cut"].clone()).unwrap(),
        without_eroded: more["without_eroded"] == true,
    }
}

struct Made {
    folder: tempfile::TempDir,
    written: Written,
    about: Value,
}

fn made(run: &Run, layers: Layers, moving: Option<Moving>, steps: &[u64]) -> Result<Made, String> {
    let folder = tempfile::tempdir().unwrap();
    let opened = Views::default().open(run.path()).unwrap();
    let what = What::Layers(layers, colours_of(None));
    let written = what.write(&opened, moving.as_ref(), steps, folder.path(), |_| Ok(()))?;
    let text = std::fs::read_to_string(folder.path().join("layers.json")).unwrap();
    let about = serde_json::from_str(&text).unwrap();
    Ok(Made {
        folder,
        written,
        about,
    })
}

impl Made {
    /// The points and the triangles of a layer, in the axes of the files.
    fn layer(&self, step: usize, names: [&str; 2]) -> (Vec<Place>, Vec<[usize; 3]>) {
        let arrays = arrays_of(&self.folder.path().join(format!("{step}.npz")));
        let bytes = |name: &str| {
            let is_it = |(other, ..): &&(String, String, Vec<u8>)| *other == format!("{name}.npy");
            let found = arrays.iter().find(is_it).unwrap();
            let numbers = found.2.chunks_exact(4).map(|x| x.try_into().unwrap());
            numbers.collect::<Vec<[u8; 4]>>()
        };
        let places = bytes(names[0])
            .into_iter()
            .map(|x| f32::from_le_bytes(x).into());
        let places: Vec<f64> = places.collect();
        let corners = bytes(names[1]).into_iter();
        let corners: Vec<usize> = corners.map(|x| i32::from_le_bytes(x) as usize).collect();
        (
            places
                .chunks_exact(3)
                .map(|x| x.try_into().unwrap())
                .collect(),
            corners
                .chunks_exact(3)
                .map(|x| x.try_into().unwrap())
                .collect(),
        )
    }

    /// The volume inside of a layer, in the size of the run. Below zero when it is mirrored.
    fn volume(&self, step: usize, names: [&str; 2]) -> f64 {
        let (places, triangles) = self.layer(step, names);
        let of = |corners: &[usize; 3]| {
            let [a, b, c] = corners.map(|corner| places[corner]);
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        };
        triangles.iter().map(of).sum::<f64>() * self.written.size.powi(3)
    }

    /// The ends of the lines of the outline, in the coordinates of the run.
    fn outline(&self, step: usize) -> Vec<Place> {
        let arrays = arrays_of(&self.folder.path().join(format!("{step}.npz")));
        let found = |name: &str| arrays.iter().find(|(other, ..)| other == name).unwrap();
        let (_, about, lines) = found("outline_lines.npy");
        let count = lines.len() / 8;
        assert!(about.contains(&format!(
            "'<i4', 'fortran_order': False, 'shape': ({count}, 2)"
        )));
        let four = |bytes: &[u8]| -> Vec<[u8; 4]> {
            bytes
                .chunks_exact(4)
                .map(|x| x.try_into().unwrap())
                .collect()
        };
        let points: Vec<f64> = four(&found("outline_points.npy").2)
            .into_iter()
            .map(|x| f32::from_le_bytes(x).into())
            .collect();
        let of = |n: usize, axis: usize| {
            points[3 * n + axis] * self.written.size + self.written.middle[axis]
        };
        let ends = four(lines)
            .into_iter()
            .map(|x| i32::from_le_bytes(x) as usize);
        ends.map(|n| [0, 1, 2].map(|axis| of(n, axis))).collect()
    }

    fn caption(&self, step: usize) -> Vec<&str> {
        let text = self.about["frames"][step]["caption"].as_str().unwrap();
        text.split('\n').collect()
    }
}

const LAYERS: [[&str; 2]; 3] = [
    ["points0", "faces0"],
    ["points1", "faces1"],
    ["overlap_points", "overlap_faces"],
];

#[test]
fn each_layer_is_the_outside_of_the_elements_beyond_its_limit() {
    for (vtk_type, parts) in [(12, 1.0), (13, 2.0), (10, 6.0)] {
        let run = eroding(vtk_type);
        let last = 8.0 * parts - 1.0;
        // The last three elements, and all without the last two; one is in both.
        let limits = [("damage", true, last - 3.0), ("damage", false, last - 1.0)];
        let one = 1.0 / 8.0 / parts;
        for (without_eroded, of_first) in [(false, 3.0), (true, 2.0)] {
            let more = json!({"without_eroded": without_eroded});
            let made = made(&run, layers(limits, more), None, &[0, 3]).unwrap();
            let volumes = [[3.0, last - 1.0, 1.0], [of_first, last - 1.0, 1.0]];
            for (step, wanted) in volumes.iter().enumerate() {
                for (names, count) in LAYERS.into_iter().zip(wanted) {
                    let volume = made.volume(step, names);
                    assert!((volume - count * one).abs() < 1e-5, "{vtk_type}: {volume}");
                }
                let about = &made.about["frames"][step];
                assert_eq!(about["frame"], step + 1);
                assert_eq!(about["counts"], json!([wanted[0] as u32, wanted[1] as u32]));
                assert_eq!(about["overlap"], 1);
            }
            assert_eq!(made.about["frames"][0]["time"], 0.5);
            // Of each edge of the block, two lines, also where the last element is gone.
            for step in 0..2 {
                let ends = made.outline(step);
                assert_eq!(ends.len(), 2 * 24);
                assert!(ends
                    .iter()
                    .any(|x| x.iter().all(|x| (x - 1.0).abs() < 1e-6)));
            }
        }
    }
}

#[test]
fn a_field_at_nodes_counts_with_its_mean_and_a_limit_is_not_beyond_itself() {
    let run = eroding(12);
    // The middles of the elements have 1.75, 2.25, 2.75 and so on.
    let limits = [("heat", true, 4.75), ("heat", false, 2.25)];
    let made = made(&run, layers(limits, json!({})), None, &[0]).unwrap();
    assert_eq!(made.about["frames"][0]["counts"], json!([1, 1]));
    assert_eq!(made.about["frames"][0]["overlap"], 0);
    let (places, triangles) = made.layer(0, LAYERS[2]);
    assert!(places.is_empty() && triangles.is_empty());
}

#[test]
fn the_cut_is_asked_for_in_the_coordinates_of_the_files() {
    let run = eroding(12);
    let limits = [("damage", true, -1.0), ("damage", false, -1.0)];
    let cut_of = |cut: Value| {
        let made = made(&run, layers(limits, json!({"cut": cut})), None, &[0]).unwrap();
        // The files have the whole layer.
        assert!((made.volume(0, LAYERS[0]) - 1.0).abs() < 1e-5);
        made.written.cut.unwrap()
    };
    assert_eq!(cut_of(Value::Null), "none");
    for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
        for (above, keep) in [(false, "below"), (true, "above")] {
            let cut = cut_of(json!({"axis": axis, "at": 0.3, "above": above}));
            assert_eq!((&cut["axis"], &cut["keep"]), (&json!(name), &json!(keep)));
            let at = cut["at"].as_f64().unwrap();
            assert!((at - (0.3 - 0.5) / 0.75_f64.sqrt()).abs() < 1e-12);
        }
    }
}

#[test]
fn each_step_names_itself_its_eroded_elements_and_both_limits() {
    let run = eroding(12);
    let limits = [("damage", true, 6.5), ("heat", false, -300.0)];
    let more = json!({"without_eroded": true, "about": "up to x = 4 mm\u{2028}kept"});
    let made = made(&run, layers(limits, more), None, &[0, 3]).unwrap();
    let last =
        "White outline: both. Gray: edges of the whole part. An element counts with its mean.";
    assert_eq!(
        made.caption(0),
        [
            "Cutaway, step 0, time 0.5",
            "up to x = 4 mm kept",
            "Orange: damage above 6.5 MPa",
            "Blue: heat below -300 (no unit named): no element",
            last
        ]
    );
    // The only element beyond the first limit is gone in this step, which has no time.
    assert_eq!(
        made.caption(1)[0],
        "Cutaway, step 3, 1 eroded element left out"
    );
    assert_eq!(
        made.caption(1)[2],
        "Orange: damage above 6.5 MPa: no element"
    );
    assert_eq!(colours_of(Some("alternate")), ["Green", "Purple"]);
}

#[test]
fn a_long_name_is_cut_and_the_limit_stays() {
    let run = eroding(12);
    let text = std::fs::read_to_string(run.path().join("view.json")).unwrap();
    let long = "d".repeat(200);
    std::fs::write(
        run.path().join("view.json"),
        text.replace("\"damage\":", &format!("\"{long}\":")),
    )
    .unwrap();
    let limits = [(&*long, true, 1.5e-7), (&*long, false, 1.0)];
    let made = made(&run, layers(limits, json!({})), None, &[0]).unwrap();
    let line = made.caption(0)[1];
    assert_eq!(line.chars().count(), 100);
    assert!(
        line.starts_with("Orange: ddd") && line.ends_with("d… above 1.5e-7 MPa"),
        "{line}"
    );
}

#[test]
fn a_deformed_part_is_drawn_deformed_or_not_at_all() {
    let run = eroding(12);
    let limits = [("damage", true, -1.0), ("damage", false, 1.0)];
    let moving = || {
        let moving = json!({"field": "u", "factor": 2.0});
        Some(serde_json::from_value(moving).unwrap())
    };
    let made_in = |steps: &[u64]| made(&run, layers(limits, json!({})), moving(), steps);
    let made = made_in(&[3]).unwrap();
    let (places, _) = made.layer(0, LAYERS[1]);
    let least = places.iter().map(|x| x[0]).fold(f64::INFINITY, f64::min);
    // The first element begins at x = 0 and moves by twice 0.25, to the middle of the part.
    assert!(least.abs() < 1e-6, "{least}");
    // The outline moves too.
    let least = made
        .outline(0)
        .iter()
        .map(|x| x[0])
        .fold(f64::INFINITY, f64::min);
    assert!((least - 0.5).abs() < 1e-6, "{least}");
    let problem = made_in(&[0, 3]).err().unwrap();
    assert!(problem.contains("deformed in step 0"), "{problem}");
}

#[test]
fn what_cannot_be_drawn_says_why() {
    let run = eroding(12);
    let why = |limits, more| made(&run, layers(limits, more), None, &[0]).err().unwrap();
    let none = [("damage", true, 50.0), ("damage", false, -5.0)];
    assert_eq!(
        why(none, json!({})),
        "There is nothing to draw. No element has damage above 50 MPa in step 0; the highest mean is 7 \
         MPa, the lowest 0 MPa. No element has damage below -5 MPa in step 0; the lowest mean is 0 MPa, \
         the highest 7 MPa."
    );
    let some = [("damage", true, 0.0), ("u", true, 0.0)];
    assert!(why(some, json!({})).contains("no field"));
    let some = [("damage", true, 0.0), ("damage", true, 0.0)];
    let cut = json!({"cut": {"axis": 3, "at": 0.0, "above": true}});
    assert!(why(some, cut).contains("not a cut"));
}

#[test]
fn a_limit_that_is_empty_while_the_other_draws_is_told_with_its_range() {
    let run = eroding(12);
    let notes = |limits, steps: &[u64]| {
        let layers = layers(limits, json!({"without_eroded": true}));
        made(&run, layers, None, steps).unwrap().written.notes
    };
    // The mean over the nodes of an element, which has no unit.
    let limits = [("damage", true, 1.0), ("heat", true, 5.25)];
    assert_eq!(
        notes(limits, &[0]),
        ["No element has heat above 5.25 in step 0; the highest mean is 5.25, the lowest 1.75."]
    );
    // In the second step the only element above the limit is eroded, and does not count.
    let limits = [("damage", true, 6.5), ("heat", true, 0.0)];
    assert_eq!(
        notes(limits, &[0, 3]),
        ["No element has damage above 6.5 MPa in 1 of 2 steps (3); the highest mean is 6 MPa, the lowest 0 MPa."]
    );
    let limits = [("damage", true, 0.5), ("heat", true, 0.0)];
    assert!(notes(limits, &[0, 3]).is_empty());
}

/// 8 cubes, of which the first two have no number in the first step, and none has one in the second.
#[test]
fn elements_without_a_number_are_counted_where_the_limit_stands() {
    let run = eroding(12);
    let mut index: Value =
        serde_json::from_str(&std::fs::read_to_string(run.path().join("view.json")).unwrap())
            .unwrap();
    let some = (0..8).map(|n| if n < 2 { f32::NAN } else { n as f32 });
    let fields = [
        run.floats("some", &[8], some),
        run.floats("nan", &[8], [f32::NAN; 8]),
    ];
    for (step, field) in fields.into_iter().enumerate() {
        index["steps"][step]["fields"]["gap"] = with(field, json!({"at": "element"}));
    }
    std::fs::write(run.path().join("view.json"), index.to_string()).unwrap();
    let heat = ("heat", true, 0.0);
    let of = |limit: f64, more: Value| {
        made(
            &run,
            layers([("gap", true, limit), heat], more),
            None,
            &[0, 3],
        )
        .unwrap()
    };
    let drawn = of(5.5, json!({}));
    assert_eq!(
        drawn.caption(0)[1],
        "Orange: gap above 5.5 (no unit named), 2 without a number"
    );
    assert_eq!(
        drawn.caption(1)[1],
        "Orange: gap above 5.5 (no unit named): no numbers"
    );
    assert!(!drawn.caption(0)[2].contains("without a number"));
    assert_eq!(
        drawn.written.notes,
        [
            "No element has a number for gap in 1 of 2 steps (3).",
            "2 elements have no number for gap in 1 of 2 steps (0), so nobody knows whether it is above \
             5.5 there."
        ]
    );
    let drawn = of(50.0, json!({}));
    let line = "Orange: gap above 50 (no unit named): no element, 2 without a number";
    assert_eq!(drawn.caption(0)[1], line);
    assert!(drawn.written.notes[0].contains("above 50 in 1 of 2 steps (0); the highest mean is 7"));
    // An eroded element without a number does not count.
    let drawn = of(5.5, json!({"without_eroded": true}));
    assert!(drawn.caption(1)[1].contains("no numbers"));

    let both = [("gap", true, 1.0), ("gap", false, 1.0)];
    let problem = made(&run, layers(both, json!({})), None, &[3])
        .err()
        .unwrap();
    assert_eq!(
        problem,
        "There is nothing to draw. No element has a number for gap in step 3."
    );
}
