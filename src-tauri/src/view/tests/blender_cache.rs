use super::*;
use crate::view::blender_cache::{write, Written};

/// The arrays of an NPZ file: name, header and numbers.
pub(super) fn arrays_of(file: &Path) -> Vec<(String, String, Vec<u8>)> {
    let bytes = std::fs::read(file).unwrap();
    let whole = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let mut found = Vec::new();
    let mut at = 0;
    while bytes[at..].starts_with(b"PK\x03\x04") {
        let (size, name) = (whole(at + 18), usize::from(bytes[at + 26]));
        let content = at + 30 + name;
        let array = &bytes[content..content + size];
        assert_eq!(crc32fast::hash(array) as usize, whole(at + 14));
        assert!(array.starts_with(b"\x93NUMPY\x01\x00"));
        let start = 10 + usize::from(u16::from_le_bytes([array[8], array[9]]));
        assert_eq!(start % 64, 0);
        found.push((
            String::from_utf8(bytes[at + 30..content].to_vec()).unwrap(),
            String::from_utf8(array[10..start].to_vec()).unwrap(),
            array[start..].to_vec(),
        ));
        at = content + size;
    }
    assert!(bytes[at..].starts_with(b"PK\x01\x02"));
    found
}

fn write_folder(run: &Path, wanted: &Wanted, steps: &[u64], folder: &Path) -> Written {
    let run = Views::default().open(run).unwrap();
    write(&run, wanted, None, steps, true, folder, |_| Ok(())).unwrap()
}

/// Volume inside the triangles, and the values at the corners of each.
fn read(folder: &Path, step: usize) -> (f64, Vec<[f32; 3]>) {
    let arrays = arrays_of(&folder.join(format!("{step}.npz")));
    let names: Vec<_> = arrays.iter().map(|(name, ..)| name.as_str()).collect();
    let all = ["vertices", "triangles", "values", "element_edges"];
    assert_eq!(names, all.map(|name| format!("{name}.npy")));
    let four = |n: usize| {
        let numbers = arrays[n].2.chunks_exact(4);
        numbers.map(|x| <[u8; 4]>::try_from(x).unwrap())
    };
    let real = |n: usize| four(n).map(f32::from_le_bytes);
    let places: Vec<f64> = real(0).map(f64::from).collect();
    let values: Vec<f32> = real(2).collect();
    let corners: Vec<usize> = four(1).map(|x| i32::from_le_bytes(x) as usize).collect();
    assert!(arrays[3].1.contains("'|b1'"));
    assert_eq!(arrays[3].2.len(), corners.len());
    assert_eq!(corners.len(), values.len());
    assert!(arrays[0].1.contains(&format!(
        "'<f4', 'fortran_order': False, 'shape': ({}, 3)",
        places.len() / 3
    )));
    assert!(arrays[1].1.contains(&format!(
        "'<i4', 'fortran_order': False, 'shape': ({}, 3)",
        corners.len() / 3
    )));
    let at = |corner: usize| [0, 1, 2].map(|axis| places[3 * corner + axis]);
    let volume = corners.chunks_exact(3).map(|triangle| {
        let [a, b, c] = [at(triangle[0]), at(triangle[1]), at(triangle[2])];
        (a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.0
    });
    let values = values.chunks_exact(3).map(|x| x.try_into().unwrap());
    (volume.sum(), values.collect())
}

fn wanted(field: &str) -> Wanted {
    serde_json::from_value(json!({
        "step": 9, "field": field, "reduce": {"component": 0}, "layer": null, "without_eroded": true,
    }))
    .unwrap()
}

/// Eight cubes with the numbers 1 to 8 at their only point. The last is eroded in step 3.
fn eroding() -> Run {
    let run = Run::new();
    let mesh = block(&run, 2, 12);
    let stress = with(
        run.floats("stress", &[8, 1, 1], (1..9).map(|x| x as f32)),
        json!({"at": "point", "unit": "MPa"}),
    );
    let place = with(
        run.floats("place", &[27, 1], (0..27).map(|x| x as f32)),
        json!({"at": "node"}),
    );
    let gone = |file: &str, last: i32| {
        let numbers = (0..8).map(|x| if x == 7 { last } else { 0 });
        let array = run.whole(file, &[8], numbers);
        with(array, json!({"at": "element", "quantity": "eroded"}))
    };
    let fields = |gone: Value| json!({"stress": stress, "place": place, "eroded": gone});
    let steps = json!([
        {"step": 0, "time": 0.5, "fields": fields(gone("none", 0))},
        {"step": 3, "time": 1.4999999999999998, "fields": fields(gone("last", 1))},
    ]);
    run.index(("mesh", mesh), steps).unwrap();
    run
}

#[test]
fn edges_are_named_only_for_lines_and_a_triangle_has_three() {
    let (run, folder) = (Run::new(), tempfile::tempdir().unwrap());
    let field = with(
        run.floats("v", &[4], [0., 1., 2., 3.]),
        json!({"at": "node"}),
    );
    let points = run.floats(
        "p",
        &[4, 3],
        [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.],
    );
    let cells = with(run.whole("c", &[1, 4], 0..4), json!({"vtk_type": 10}));
    let steps = json!([{"step": 0, "time": 0.0, "fields": {"v": field}}]);
    run.index(("mesh", json!({"points": points, "cells": [cells]})), steps)
        .unwrap();
    let opened = Views::default().open(run.path()).unwrap();
    for with_edges in [true, false] {
        write(
            &opened,
            &wanted("v"),
            None,
            &[0],
            with_edges,
            folder.path(),
            |_| Ok(()),
        )
        .unwrap();
        let arrays = arrays_of(&folder.path().join("0.npz"));
        let edges = arrays.iter().find(|(name, ..)| name == "element_edges.npy");
        assert_eq!(
            edges.map(|(.., bytes)| &bytes[..]),
            with_edges.then_some(&[1; 12][..])
        );
    }
}

#[test]
fn each_step_has_its_own_faces_and_flat_values() {
    let (run, folder) = (eroding(), tempfile::tempdir().unwrap());
    let written = write_folder(run.path(), &wanted("stress"), &[0, 3], folder.path());
    // The eighth element counts, because it is there in the first step.
    assert_eq!(written.range, Some([1.0, 8.0]));
    let half = 0.75_f64.sqrt();
    assert_eq!((written.middle, written.size), ([0.5; 3], half));
    let volume_of_one = half.powi(3);
    for (step, whole, most) in [(0, 1.0, 8.0), (1, 0.875, 7.0)] {
        let (volume, values) = read(folder.path(), step);
        assert!((volume * volume_of_one - whole).abs() < 1e-6, "{volume}");
        assert_eq!(values.len(), 48);
        assert!(values.iter().all(|x| x[0] == x[1] && x[1] == x[2]));
        assert_eq!(values.iter().map(|x| x[0]).fold(0.0, f32::max), most);
        // Of the two triangles of each square, all sides but the common one.
        let edges = &arrays_of(&folder.path().join(format!("{step}.npz")))[3].2;
        assert_eq!(edges.chunks(6).find(|x| *x != [1, 1, 0, 0, 1, 1]), None);
    }
    let text = std::fs::read_to_string(folder.path().join("manifest.json")).unwrap();
    let manifest: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(manifest["association"], "CELL");
    // Every picture says which step it is.
    assert_eq!(
        manifest["times"],
        json!(["of step 0: 0.5", "of step 3: 1.5"])
    );
    let (low, high) = (-0.5 / half, 0.5 / half);
    assert_eq!(manifest["bounds"], json!([low, high, low, high, low, high]));
    assert_eq!(manifest["field_unit"]["label"], "MPa");
    assert_eq!(manifest["frames"][1]["triangles"], 48);
}

#[test]
fn values_at_nodes_a_cut_and_recovered_values_are_those_of_the_window() {
    let (run, folder) = (eroding(), tempfile::tempdir().unwrap());
    let views = Views::default();
    let opened = views.open(run.path()).unwrap();
    let cut = |above| serde_json::from_value(json!({"axis": 0, "at": 0.5, "above": above})).ok();
    let nodes = Wanted {
        cut: cut(false),
        ..wanted("place")
    };
    let recovered = Wanted {
        // The lowest and the highest raw value lie beyond this cut.
        cut: cut(true),
        recovered: true,
        ..wanted("stress")
    };
    let raw = write(
        &opened,
        &wanted("stress"),
        None,
        &[3],
        true,
        folder.path(),
        |_| Ok(()),
    )
    .unwrap();
    for (wanted, volume) in [(nodes, 0.5), (recovered, 0.375)] {
        let is_recovered = wanted.recovered;
        let written = write(
            &opened,
            &wanted,
            None,
            &[3],
            true,
            folder.path(),
            |_| Ok(()),
        )
        .unwrap();
        let (found, values) = read(folder.path(), 0);
        assert!(
            (found * written.size.powi(3) - volume).abs() < 1e-6,
            "{found}"
        );
        let shown = opened.read_numbers(&Wanted { step: 3, ..wanted }).unwrap();
        let faces = shown.numbers.chunks_exact(4);
        let expected: Vec<[f32; 3]> = faces
            .flat_map(|own| [[own[0], own[1], own[2]], [own[0], own[2], own[3]]])
            .collect();
        assert_eq!(values, expected);
        if is_recovered {
            let all = || values.iter().flatten().copied();
            let own = [
                all().fold(f32::INFINITY, f32::min),
                all().fold(f32::NEG_INFINITY, f32::max),
            ];
            assert_eq!(written.range, Some(own));
            assert_ne!(written.range, raw.range);
        }
        assert!(values.iter().any(|x| x[0] != x[1]));
        let text = std::fs::read_to_string(folder.path().join("manifest.json")).unwrap();
        assert!(text.contains(r#""association":"POINT""#));
    }
}

#[test]
fn a_triangle_is_one_and_a_stopped_work_ends() {
    let (run, folder) = (Run::new(), tempfile::tempdir().unwrap());
    let mesh = block(&run, 1, 10);
    let place = with(
        run.floats("place", &[8, 1], [f32::NAN; 8]),
        json!({"at": "node"}),
    );
    run.index(
        ("mesh", mesh),
        json!([{"step": 0, "fields": {"place": place}}]),
    )
    .unwrap();
    let written = write_folder(run.path(), &wanted("place"), &[0], folder.path());
    assert_eq!(written.range, Some([0.0, 1.0]));
    let text = std::fs::read_to_string(folder.path().join("manifest.json")).unwrap();
    assert!(text.contains(r#""times":["of step 0: not named"]"#));
    let (volume, values) = read(folder.path(), 0);
    assert!((volume * written.size.powi(3) - 1.0).abs() < 1e-6);
    assert_eq!(values.len(), 12);
    assert!(values.iter().flatten().all(|x| x.is_nan()));
    let views = Views::default();
    let opened = views.open(run.path()).unwrap();
    let stopped = write(
        &opened,
        &wanted("place"),
        None,
        &[0],
        true,
        folder.path(),
        |_| Err("Stopped.".into()),
    );
    assert_eq!(stopped, Err("Stopped.".into()));
}

#[test]
fn a_tiny_part_and_a_far_one_are_as_large_as_any_other() {
    for (size, away) in [(1e-6_f32, 0.0_f32), (1.0, 500_000.0)] {
        let (run, folder) = (Run::new(), tempfile::tempdir().unwrap());
        let mut mesh = block(&run, 1, 12);
        let points = (0..8).flat_map(|n| [n % 2, n / 2 % 2, n / 4]);
        let points = points.map(|x| x as f32 * size + away);
        mesh["points"] = run.floats("points", &[8, 3], points);
        let place = with(
            run.floats("place", &[8, 1], [0.0; 8]),
            json!({"at": "node"}),
        );
        let steps = json!([{"step": 0, "fields": {"place": place}}]);
        run.index(("mesh", mesh), steps).unwrap();
        let written = write_folder(run.path(), &wanted("place"), &[0], folder.path());
        let arrays = arrays_of(&folder.path().join("0.npz"));
        let corner = 1.0 / 3.0_f32.sqrt();
        for x in arrays[0].2.chunks_exact(4) {
            assert!((f32::from_le_bytes(x.try_into().unwrap()).abs() - corner).abs() < 1e-6);
        }
        // A place of the window goes the same way.
        let end = written.place(0, f64::from(size + away));
        assert!((end - f64::from(corner)).abs() < 1e-6, "{end}");
    }
}
