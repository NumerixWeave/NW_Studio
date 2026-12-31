use super::*;
use std::fs;

/// A run with a folder for its output, as a solver leaves it.
struct Made {
    folder: tempfile::TempDir,
    output: PathBuf,
}

impl Made {
    fn new(output: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let output = folder.path().join(output);
        fs::create_dir_all(&output).unwrap();
        Self { folder, output }
    }

    fn run(&self) -> &Path {
        self.folder.path()
    }

    fn put(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let path = self.output.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn config(&self, text: &str) {
        fs::write(self.run().join("config.yaml"), text).unwrap();
    }

    fn formulation(&self, name: &str, more: &str) {
        self.config(&format!(
            "mesh:\n  file: plate.inp\n  element_type: tet4\nphysics:\n  mechanics:\n    \
             formulation: {name}\n{more}"
        ));
    }

    /// The offer for the run as Studio started it, and the index that it stands for.
    fn index(&self) -> Result<(Value, Offer), String> {
        let (text, _, offer) = make(&self.run().canonicalize().unwrap(), true, None, WANTED)?;
        let mut index: Value = serde_json::from_str(&text).unwrap();
        assert!(index["check"].is_string() && text.starts_with(CHECK));
        for key in ["check", "seen", "choose_mesh"] {
            index.as_object_mut().unwrap().remove(key);
        }
        Ok((index, offer))
    }

    fn field(&self, name: &str) -> Value {
        let (index, _) = self.index().unwrap();
        index["steps"][0]["fields"][name].clone()
    }

    fn why(&self) -> String {
        self.index().err().unwrap()
    }
}

fn zeros(count: usize) -> Vec<u8> {
    vec![0; count]
}

fn ints(numbers: &[i32]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
}

const CONNECTIVITY: [i32; 8] = [0, 1, 2, 3, 1, 2, 3, 4];

fn floats(numbers: &[f64]) -> Vec<u8> {
    let bytes = numbers.iter().map(|x| *x as f32);
    bytes.flat_map(f32::to_le_bytes).collect()
}

const PLACES: [[f64; 3]; 5] = [
    [0., 0., 0.],
    [1., 0., 0.],
    [0., 1., 0.],
    [0., 0., 1.],
    [1., 1., 1.],
];

/// Displacements that are linear in the places, with the small strain or that of Green and Lagrange
/// `times` over.
fn stretch(run: &Made, by: [[f64; 3]; 3], is_green: bool, times: f64) {
    run.put("X0.bin", floats(PLACES.as_flattened()));
    let moved = PLACES.map(|x| by.map(|row| (0..3).map(|j| row[j] * x[j]).sum::<f64>()));
    let strain = [(0, 0), (1, 1), (2, 2), (0, 1), (0, 2), (1, 2)].map(|(i, j)| {
        let square: f64 = (0..3).map(|k| by[k][i] * by[k][j]).sum();
        times * 0.5 * (by[i][j] + by[j][i] + if is_green { square } else { 0. })
    });
    for step in [0, 5] {
        let put = |name: &str, bytes| run.put(&format!("step_{step:06}/{name}.bin"), bytes);
        put("displacement", floats(moved.as_flattened()));
        put("strain", floats([strain; 2].as_flattened()));
    }
}

const LITTLE: [[f64; 3]; 3] = [[1e-3, 4e-4, 0.], [2e-4, -5e-4, 0.], [0., 3e-4, 0.]];
const MUCH: [[f64; 3]; 3] = [[0.4, 0.3, 0.], [0., -0.2, 0.], [0., 0., 0.1]];

/// Two tetrahedra with five nodes and one integration point each. `location` as newer versions
/// write it.
fn tetrahedra(location: bool) -> Made {
    let run = Made::new("results/out");
    let head = json!({"Np": 5, "Ne": 2, "nverts": 4, "nGP": 1, "mesh_written": true,
        "steps": [0, 5], "format": "raw-f32-le", "version": 1});
    run.put("manifest.json", head.to_string());
    run.put("X0.bin", zeros(60));
    run.put("conn.bin", ints(&CONNECTIVITY));
    run.put("types.bin", [10, 10]);
    for step in [0, 5] {
        let mut fields = json!({
            "displacement": {"shape": [5, 3], "dtype": "float32"},
            "stress": {"shape": [2, 1, 6], "dtype": "float32"},
            "strain": {"shape": [2, 1, 6], "dtype": "float32"},
            "eroded": {"shape": [2], "dtype": "int8"},
        });
        if location {
            let places = [
                ("displacement", "node"),
                ("stress", "point"),
                ("strain", "point"),
                ("eroded", "element"),
            ];
            for (name, place) in places {
                fields[name]["location"] = json!(place);
            }
        }
        let folder = format!("step_{step:06}");
        let head = json!({"fields": fields, "step": step, "time": step as f64, "dt": 1.0});
        run.put(&format!("{folder}/meta.json"), head.to_string());
        run.put(&format!("{folder}/displacement.bin"), zeros(60));
        run.put(&format!("{folder}/stress.bin"), zeros(48));
        run.put(&format!("{folder}/strain.bin"), zeros(48));
        run.put(&format!("{folder}/eroded.bin"), zeros(2));
    }
    run
}

/// Doubles for a grid of 2 x 1 x 1 cells.
fn tensors(diagonal: f64) -> Vec<u8> {
    let one = [diagonal, 0.001, 0., 0.002, diagonal, 0., 0., 0., diagonal];
    [one, one]
        .iter()
        .flatten()
        .flat_map(|x| x.to_le_bytes())
        .collect()
}

fn voxels(folder: &str, format: Option<&str>, fields: &[(&str, f64)]) -> Made {
    let run = Made::new("results");
    let records: Map<String, Value> = (fields.iter())
        .map(|(name, _)| {
            (
                name.to_string(),
                json!({"shape": [2, 1, 1, 3, 3], "dtype": "float64"}),
            )
        })
        .collect();
    let mut head = json!({"step": 3, "time": 0.5, "fields": records});
    if let Some(format) = format {
        head["format"] = json!(format);
        head["codec"] = Value::Null;
    }
    run.put(&format!("{folder}/meta.json"), head.to_string());
    for (name, diagonal) in fields {
        run.put(&format!("{folder}/{name}.bin"), tensors(*diagonal));
    }
    run
}

const PLATE: &str = "*NODE\n1,0,0,0\n2,0,0,0\n3,0,0,0\n4,0,0,0\n5,0,0,0\n*ELEMENT, TYPE=C3D4, \
                     ELSET=A\n1, 1,2,3,4\n*ELEMENT, TYPE=C3D4, ELSET=B\n2, 2,3,4,5\n*NSET, NSET=left\n1, 3\n";

#[test]
fn a_mesh_becomes_the_expected_index() {
    let run = tetrahedra(false);
    run.formulation("small_strain", "");
    stretch(&run, LITTLE, false, 1.);
    fs::write(run.run().join("plate.inp"), with_places(&run, 1., 1.)).unwrap();
    let step = |number: u64| {
        let file = |name: &str| format!("step_{number:06}/{name}.bin");
        let six = json!(["xx", "yy", "zz", "xy", "xz", "yz"]);
        json!({"step": number, "time": number as f64, "fields": {
            "displacement": {"file": file("displacement"), "dtype": "float32", "shape": [5, 3],
                "at": "node", "components": ["x", "y", "z"], "quantity": "displacement"},
            "stress": {"file": file("stress"), "dtype": "float32", "shape": [2, 1, 6], "at": "point",
                "components": six, "quantity": "stress", "measure": "small strain"},
            "strain": {"file": file("strain"), "dtype": "float32", "shape": [2, 1, 6], "at": "point",
                "components": six, "quantity": "strain", "measure": "small strain", "shear": "tensor"},
            "eroded": {"file": file("eroded"), "dtype": "int8", "shape": [2], "at": "element",
                "quantity": "eroded"},
        }})
    };
    let (index, offer) = run.index().unwrap();
    let wanted = json!({
        "format": "numerixweave.view", "version": 1, "made_by": "studio",
        "mesh": {
            "points": {"file": "X0.bin", "dtype": "float32", "shape": [5, 3]},
            "cells": [{"vtk_type": 10, "file": "conn.bin", "dtype": "int32", "shape": [2, 4],
                "point_order": "tet4-gauss-1"}],
            "element_region": {"dtype": "int64", "shape": [2], "numbers": [0, 1]},
            "node_sets": {"left": {"dtype": "int64", "shape": [2], "numbers": [0, 2]}},
        },
        "regions": [{"id": 0, "name": "A"}, {"id": 1, "name": "B"}],
        "steps": [step(0), step(5)],
    });
    assert_eq!(index, wanted);
    assert_eq!(offer.missing, ["Units are not known."]);
    assert!(offer.shown.contains(&"2 steps, 0 to 5".to_string()));
    assert!(offer
        .shown
        .contains(&"strain (small strain, tensor shear)".to_string()));
}

#[test]
fn the_index_is_written_once_and_nothing_else_changes() {
    let run = tetrahedra(true);
    fs::write(run.run().join("plate.inp"), PLATE).unwrap();
    run.formulation("total_lagrangian", "");
    let apart = tempfile::tempdir().unwrap();
    let index = apart.path().join("indexes/one.json");
    write(run.run(), true, &index, None).unwrap();
    assert!(!index.exists());
    let results = Results::open(&run.output).unwrap();
    assert_eq!(results.steps.len(), 2);
    let super::super::index::Shape::Mesh(mesh) = &results.shape else {
        panic!("this is a mesh");
    };
    let regions = mesh.element_region.as_ref().unwrap();
    assert_eq!(results.whole_numbers(regions, 1, 1, 9).unwrap(), [0, 1]);
    assert_eq!(
        results
            .whole_numbers(&mesh.node_sets["left"], 1, 1, 5)
            .unwrap(),
        [0, 2]
    );
    assert!(results
        .whole_numbers(&mesh.node_sets["left"], 1, 1, 2)
        .is_err());
    let text = fs::read(run.output.join(INDEX)).unwrap();
    assert!(write(run.run(), true, &index, None)
        .unwrap_err()
        .contains("already"));
    assert_eq!(fs::read(run.output.join(INDEX)).unwrap(), text);
    // The manifest, four files of the mesh and steps, the index, and no draft.
    assert_eq!(fs::read_dir(&run.output).unwrap().count(), 7);

    write(run.run(), false, &index, None).unwrap();
    let results = Results::open_apart(&index, run.run()).unwrap();
    let field = &results.steps[1].fields["stress"];
    assert_eq!(field.values.file, "results/out/step_000005/stress.bin");
    assert!(results.check(&field.values).is_ok());
}

/// The stress and the strain of a run with this configuration.
fn measures_of(location: bool, formulation: &str, more: &str) -> [Value; 2] {
    let run = tetrahedra(location);
    run.formulation(formulation, more);
    stretch(&run, LITTLE, formulation == "total_lagrangian", 1.);
    ["stress", "strain"].map(|name| {
        let field = run.field(name);
        assert_eq!(field["quantity"], name);
        field["measure"].clone()
    })
}

#[test]
fn a_measure_is_named_only_when_no_version_did_something_else() {
    let small = [json!("small strain"), json!("small strain")];
    let finite = [json!("Cauchy"), json!("Green-Lagrange")];
    let open = [Value::Null, Value::Null];
    assert_eq!(measures_of(false, "small_strain", ""), small);
    assert_eq!(
        measures_of(true, "small_strain", "materials:\n- GTN:\n    q1: 1\n"),
        small
    );
    assert_eq!(
        measures_of(false, "small_strain", "materials:\n- GTN:\n    q1: 1\n"),
        open
    );
    assert_eq!(measures_of(true, "total_lagrangian", ""), finite);
    assert_eq!(
        measures_of(false, "total_lagrangian", "    tl_tangent: symmetric\n"),
        finite
    );
    assert_eq!(measures_of(false, "total_lagrangian", ""), open);
    assert_eq!(measures_of(true, "updated_lagrangian", ""), open);
    assert_eq!(
        measures_of(true, "small_strain", "    formulation: total_lagrangian\n"),
        open
    );
    let run = tetrahedra(true);
    assert_eq!(run.field("stress")["measure"], Value::Null);
    let (_, offer) = run.index().unwrap();
    assert!(offer
        .missing
        .iter()
        .any(|text| text.contains("no saved configuration says")));
    run.config(
        "mesh:\n  volumetric: fbar\nphysics:\n  mechanics:\n    formulation: total_lagrangian\n",
    );
    assert_eq!(run.field("stress")["measure"], "Cauchy");
    assert_eq!(run.field("strain")["measure"], Value::Null);
}

const CARDS: &str = "materials:\n- id: 0\n  regions: [0]\n  type: Elastic\n  Physical:\n    rho: 7.8e-9\n  \
                     Elastic:\n    E: 210000.0\n    nu: 0.3\n    rho: 7.8e-9\n- id: 1\n  regions:\n  - 1\n  \
                     type: JohnsonCook\n  GTN: null\n  Elastic: {E: 1, nu: 0}\n";
const PLASTIC: &str =
    "  Elastic:\n    model: isotropic\n    E: 70000\n    nu: 0.33\n  Plastic:\n    A: 300\n  \
                       Thermal:\n    QT_factor: 0.0\n";

#[test]
fn materials_are_named_only_where_the_whole_card_is_known() {
    let run = tetrahedra(true);
    fs::write(run.run().join("plate.inp"), PLATE).unwrap();
    let of = |cards: &str| {
        run.formulation("small_strain", cards);
        let (index, offer) = run.index().unwrap();
        assert!(offer.missing.contains(&"Units are not known.".to_string()));
        index["mesh"]["materials"].clone()
    };
    let steel = json!({"region": 0, "youngs_modulus": 210000.0, "poissons_ratio": 0.3,
        "law": "elastic", "density": 7.8e-9});
    // The second card is written in a way that is not followed.
    assert_eq!(of(CARDS), json!([steel]));
    let both = CARDS.replace("  Elastic: {E: 1, nu: 0}\n", PLASTIC);
    let aluminium = json!({"region": 1, "youngs_modulus": 70000.0, "poissons_ratio": 0.33,
        "law": "von_mises", "has_kinematic_hardening": false});
    assert_eq!(of(&both), json!([steel, aluminium]));
    for (from, to) in [
        ("GTN: null", "GTN:\n    q1: 1"),
        ("GTN: null", "PF_model:\n    Gc: 1"),
        ("GTN: null", "orientation:\n    palette: 1"),
        ("model: isotropic", "model: field"),
        ("JohnsonCook", "SomeLaw"),
        ("E: 70000", "E: *e"),
    ] {
        assert!(both.contains(from));
        assert_eq!(of(&both.replace(from, to)), json!([steel]), "{to}");
    }
    let mut without = steel.clone();
    without.as_object_mut().unwrap().remove("density");
    let other = both.replacen("rho: 7.8e-9", "rho: 1", 1);
    assert_eq!(of(&other), json!([without, aluminium]));
    // Two cards for one region, and damage that is described elsewhere.
    assert_eq!(of(&both.replace("  - 1\n", "  - 0\n")), Value::Null);
    let damaged = format!("  damage:\n    enabled: true\n{both}");
    assert_eq!(of(&damaged), Value::Null);
    assert_eq!(
        of(&damaged.replace("true", "false")),
        json!([steel, aluminium])
    );

    // Without regions only a single material belongs to the mesh.
    fs::remove_file(run.run().join("plate.inp")).unwrap();
    assert_eq!(of(&both), Value::Null);
    let one = of(CARDS.split("- id: 1").next().unwrap());
    assert_eq!(one[0]["law"], "elastic");
    assert_eq!(one[0]["region"], Value::Null);
}

#[test]
fn static_or_dynamic_and_the_formulation_need_a_key_or_a_version_that_has_it() {
    let of = |location: bool, mesh: &str, mechanics: &str| {
        let run = tetrahedra(location);
        run.config(&format!(
            "mesh:\n  element_type: tet4\n{mesh}physics:\n  mechanics:\n    formulation: small_strain\n{mechanics}"
        ));
        let (index, _) = run.index().unwrap();
        let formulation = index["mesh"]["cells"][0]["formulation"].clone();
        (index["analysis"].clone(), formulation)
    };
    let (open, no_f_bar) = (Value::Null, json!({"f_bar": false}));
    assert_eq!(of(false, "", ""), (open.clone(), open.clone()));
    assert_eq!(of(true, "", ""), (open.clone(), no_f_bar.clone()));
    let quasi = "    analysis_type: quasi_static\n";
    let named = of(false, "  volumetric: standard\n", quasi);
    assert_eq!(named, (json!("static"), no_f_bar.clone()));
    for kind in ["explicit_dynamic", "implicit_dynamic"] {
        let kind = format!("    analysis_type: {kind}\n");
        assert_eq!(of(true, "", &kind).0, "dynamic");
    }
    assert_eq!(of(true, "", "    analysis_type: modal\n").0, open);
    let off = format!("{quasi}    enabled: false\n");
    assert_eq!(of(true, "", &off).0, open);
    assert_eq!(of(true, "  table_element: mine\n", quasi).1, open);

    let brick = |mesh: &str, points, is_late| {
        let config = Config(Some(format!("mesh:\n  element_type: hex8\n{mesh}")));
        facts::formulation(&config, 12, points, is_late).unwrap_or_default()
    };
    let reduced = "  integration: reduced\n  hourglass_control: deviatoric_fluctuation\n";
    assert_eq!(
        brick(reduced, 1, true),
        json!({"integration": "reduced", "hourglass_control": true, "f_bar": false})
    );
    let full = "  integration: full\n  volumetric: fbar\n";
    assert_eq!(
        brick(full, 8, false),
        json!({"integration": "full", "f_bar": true})
    );
    // The files do not fit the configuration.
    assert_eq!(brick("  integration: full\n", 1, false), Value::Null);
}

#[test]
fn fields_of_motion_are_named_and_plastic_strain_only_for_usual_metals() {
    let run = tetrahedra(true);
    let mut head: Value =
        serde_json::from_slice(&fs::read(run.output.join("step_000005/meta.json")).unwrap())
            .unwrap();
    for name in ["velocity", "acceleration", "phis"] {
        head["fields"][name] = json!({"shape": [5, 3], "dtype": "float32", "location": "node"});
        run.put(&format!("step_000005/{name}.bin"), zeros(60));
    }
    head["fields"]["peeq"] = json!({"shape": [2, 1], "dtype": "float32", "location": "point"});
    run.put("step_000005/peeq.bin", zeros(8));
    run.put("step_000005/meta.json", head.to_string());
    let quantity =
        |name: &str| run.index().unwrap().0["steps"][1]["fields"][name]["quantity"].clone();
    for name in ["displacement", "velocity", "acceleration"] {
        assert_eq!(quantity(name), name);
    }
    assert_eq!(
        (quantity("phis"), quantity("peeq")),
        (Value::Null, Value::Null)
    );
    run.formulation("small_strain", CARDS);
    assert_eq!(quantity("peeq"), "equivalent_plastic_strain");
    for other in ["GTN:\n    q1: 1", "Law:\n    name: mine"] {
        run.formulation("small_strain", &CARDS.replace("GTN: null", other));
        assert_eq!(quantity("peeq"), Value::Null);
    }
}

#[test]
fn points_of_an_installed_element_are_not_taken_for_the_usual_ones() {
    let run = tetrahedra(true);
    let order = |run: &Made| {
        let (index, offer) = run.index().unwrap();
        let has_note = offer
            .missing
            .iter()
            .any(|text| text.contains("points of their own"));
        (index["mesh"]["cells"][0]["point_order"].clone(), has_note)
    };
    assert_eq!(order(&run), (json!("tet4-gauss-1"), false));
    let mut head: Value =
        serde_json::from_slice(&fs::read(run.output.join(MANIFEST)).unwrap()).unwrap();
    head["quadrature"] = json!({"points": [[0.25, 0.25, 0.25]]});
    run.put(MANIFEST, head.to_string());
    assert_eq!(order(&run), (json!("tet4-gauss-1"), false));
    head["quadrature"] = json!({"points": [[0.1, 0.25, 0.25]]});
    run.put(MANIFEST, head.to_string());
    assert_eq!(order(&run), (json!("own-table"), true));
    let run = tetrahedra(false);
    let (index, offer) = run.index().unwrap();
    assert_eq!(index["mesh"]["cells"][0]["point_order"], Value::Null);
    assert!(offer.missing.iter().any(|text| text.contains("usual one")));
    run.config("mesh:\n  element_type: tet4\n  table_element: mine\n");
    assert_eq!(order(&run), (json!("own-table"), true));
}

/// One wedge, as TiFEM stored it before and after it changed the order of the nodes.
#[test]
fn a_mesh_file_of_wedges_counts_in_both_orders_of_nodes() {
    let run = tetrahedra(true);
    let head = json!({"Np": 6, "Ne": 1, "nverts": 6, "nGP": 6, "mesh_written": true, "steps": [],
        "format": "raw-f32-le", "version": 1});
    run.put(MANIFEST, head.to_string());
    run.put("types.bin", [13]);
    let places = Element::of(13).unwrap().nodes;
    run.put("X0.bin", floats(places.as_flattened()));
    let nodes = places.iter().zip(1..);
    let nodes = nodes.map(|([x, y, z], n)| format!("{n},{x:?},{y:?},{z:?}\n"));
    let text = format!(
        "*NODE\n{}*ELEMENT, TYPE=C3D6, ELSET=A\n1, 1,2,3,4,5,6\n*NSET, NSET=left\n1, 3\n",
        nodes.collect::<String>()
    );
    let elsewhere = tempfile::tempdir().unwrap();
    let chosen = elsewhere.path().join("wedge.inp");
    fs::write(&chosen, &text).unwrap();
    fs::write(run.run().join("wedge.inp"), &text).unwrap();
    run.config("mesh:\n  file: wedge.inp\n  element_type: wedge6\n");
    let folder = real(run.run()).unwrap();
    let files = Files {
        run: &folder,
        output: "results/out",
        is_wanted: WANTED,
    };
    let config = config_of(&folder, "results/out");
    for (stored, is_same) in [
        ([0, 1, 2, 3, 4, 5], true),
        ([0, 2, 1, 3, 5, 4], true),
        ([0, 1, 2, 3, 5, 4], false),
        ([1, 0, 2, 4, 3, 5], false),
    ] {
        run.put("conn.bin", ints(&stored));
        let size = size_of(&files, &files.json(MANIFEST).unwrap()).unwrap();
        let mesh = Stored::read(&files, &size);
        for found in [
            outside(run.run(), &chosen).map(|found| (found.regions, found.node_sets)),
            sets_of(&files, &config, &size, mesh.as_ref())
                .map(|found| (found.regions, found.node_sets)),
        ] {
            match found {
                Ok((regions, node_sets)) => {
                    assert!(is_same);
                    assert_eq!((regions, &node_sets["left"]), (Some(vec![0]), &vec![0, 2]));
                }
                Err(why) => assert!(!is_same && why.contains("join other nodes"), "{why}"),
            }
        }
    }
}

/// The places of the points of a table, seen from the nodes in the order of the file.
#[test]
fn a_table_for_wedges_has_the_name_that_fits_the_nodes_of_the_file() {
    let element = Element::of(13).unwrap();
    let rule = Rule::of(13, 6, Some("wedge6-gauss-3x2-corners-012")).unwrap();
    // `order` gives the node of the table at each place in the file, as the solver writes it.
    let table = |order: [usize; 6]| {
        let shapes = rule.points.iter().map(|point| {
            let shape = element.shape(point.at);
            order.map(|node| shape[node])
        });
        let points = rule.points.iter().map(|point| point.at);
        json!({
            "points": points.collect::<Vec<_>>(),
            "weights": vec![1. / 6.; 6],
            "N": shapes.collect::<Vec<_>>(),
        })
    };
    let now = table([0, 1, 2, 3, 4, 5]);
    let name = |table: &Value| table_order(13, 6, table);
    assert_eq!(name(&now), Some("wedge6-gauss-3x2-corners-012"));
    // With the order of nodes of VTK before 9.7 the points of the table have the same coordinates.
    let older = table([0, 2, 1, 3, 5, 4]);
    assert_eq!(older["points"], now["points"]);
    assert_eq!(name(&older), Some("wedge6-gauss-3x2-corners-021"));
    // Other weights, another order of the points, and what cannot be read.
    let mut other = now.clone();
    other["weights"] = json!([0.1, 0.2, 0.2, 0.1, 0.2, 0.2]);
    assert_eq!(name(&other), None);
    let mut other = now.clone();
    other["N"].as_array_mut().unwrap().swap(0, 3);
    assert_eq!(name(&other), None);
    let mut other = now;
    other["N"] = json!("none");
    assert_eq!(name(&other), None);
}

#[test]
fn small_strain_on_a_grid_names_the_stress_but_not_the_gradient() {
    let run = voxels(
        "_chunks/step_000003",
        None,
        &[("stress", 5.), ("strain", 0.01)],
    );
    run.config("grid:\n  spacing: [1.0, 2.0, 3.0]\nphysics:\n  mechanics:\n    formulation: small_strain\n");
    let (index, offer) = run.index().unwrap();
    let nine = json!(["xx", "xy", "xz", "yx", "yy", "yz", "zx", "zy", "zz"]);
    let file = |name: &str| format!("_chunks/step_000003/{name}.bin");
    let wanted = json!({
        "format": "numerixweave.view", "version": 1, "made_by": "studio",
        "grid": {"shape": [2, 1, 1], "spacing": [1.0, 2.0, 3.0], "origin": [0.0, 0.0, 0.0]},
        "steps": [{"step": 3, "time": 0.5, "fields": {
            "stress": {"file": file("stress"), "dtype": "float64", "shape": [2, 1, 1, 3, 3],
                "at": "cell", "components": nine, "quantity": "stress", "measure": "small strain"},
            "strain": {"file": file("strain"), "dtype": "float64", "shape": [2, 1, 1, 3, 3],
                "at": "cell", "components": nine},
        }}],
    });
    assert_eq!(index, wanted);
    assert!(offer
        .missing
        .iter()
        .any(|text| text.starts_with("strain is shown by its components")));
    fs::remove_file(run.run().join("config.yaml")).unwrap();
    let stress = run.field("stress");
    assert_eq!(
        (&stress["quantity"], &stress["measure"]),
        (&json!("stress"), &Value::Null)
    );
    // Without the strain nothing says that the stress was computed at all.
    let run = voxels("_chunks/step_000003", None, &[("stress", 0.)]);
    assert_eq!(run.field("stress")["quantity"], Value::Null);
}

#[test]
fn finite_strain_on_a_grid_shows_the_gradient_and_no_zeros() {
    let run = voxels(
        "t000003",
        Some("raw-voxel-v1"),
        &[("stress", 0.), ("strain", 1.02)],
    );
    let (index, offer) = run.index().unwrap();
    let fields = index["steps"][0]["fields"].as_object().unwrap();
    assert_eq!(fields.keys().collect::<Vec<_>>(), ["F"]);
    assert_eq!(fields["F"]["file"], "t000003/strain.bin");
    assert_eq!(fields["F"]["measure"], "deformation gradient");
    assert_eq!(fields["F"]["quantity"], Value::Null);
    let has = |start: &str| offer.missing.iter().any(|text| text.starts_with(start));
    assert!(has("stress is left out") && has("strain is shown as F") && has("The size of a voxel"));

    let run = voxels(
        "t000003",
        Some("raw-voxel-v1"),
        &[("P", 4.), ("F", 1.), ("stress", 0.)],
    );
    // The files count, also against the configuration.
    run.config("physics:\n  mechanics:\n    formulation: small_strain\n");
    assert_eq!(run.field("P")["measure"], "first Piola-Kirchhoff");
    assert_eq!(run.field("F")["measure"], "deformation gradient");
    assert_eq!(run.field("stress"), Value::Null);

    let run = voxels(
        "t000003",
        Some("raw-voxel-v1"),
        &[("stress", 0.), ("strain", 0.)],
    );
    run.config("physics:\n  mechanics:\n    formulation: finite_strain\n");
    assert!(run.why().contains("No step"));
}

#[test]
fn phases_keep_their_size_from_the_file_for_paraview_and_only_listed_steps() {
    let run = Made::new("results/sim");
    for step in [0, 100, 200] {
        let head = json!({"step": step, "time": 1.0, "fields": {"phis": {"shape": [2, 3, 1, 2], "dtype": "float64"}}});
        run.put(
            &format!("_chunks/step_{step:06}/meta.json"),
            head.to_string(),
        );
        run.put(&format!("_chunks/step_{step:06}/phis.bin"), zeros(96));
    }
    run.put(
        "dumps_manifest.json",
        r#"{"steps": [{"step": 0}, {"step": 100}]}"#,
    );
    let vti = |extent: &str| {
        format!("<VTKFile>\n <ImageData WholeExtent=\"{extent}\" Origin=\"1 0 0\" Spacing=\"0.5 0.5 0.5\">")
    };
    run.put("sim_t000000.vti", vti("0 2 0 3 0 1"));
    run.config("grid:\n  dims: 2\n  space_step: 0.25\n");
    let (index, _) = run.index().unwrap();
    let grid = json!({"shape": [2, 3, 1], "spacing": [0.5, 0.5, 0.5], "origin": [1.0, 0.0, 0.0]});
    assert_eq!(index["grid"], grid);
    let steps: Vec<_> = index["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["step"])
        .collect();
    assert_eq!(steps, [0, 100]);
    let phis = json!({"file": "_chunks/step_000000/phis.bin", "dtype": "float64", "shape": [2, 3, 1, 2], "at": "cell"});
    assert_eq!(index["steps"][0]["fields"]["phis"], phis);
    // A picture of another grid does not count.
    run.put("sim_t000000.vti", vti("0 9 0 9 0 9"));
    assert_eq!(
        run.index().unwrap().0["grid"]["spacing"],
        json!([0.25, 0.25, 0.25])
    );
    run.put("dumps_manifest.json", "{");
    assert!(run.why().contains("dumps_manifest.json"));
}

#[test]
fn what_is_not_complete_is_left_out_and_named() {
    let run = tetrahedra(true);
    run.put("step_000005/stress.bin", zeros(47));
    run.put("step_000000/meta.json", "{");
    let (index, offer) = run.index().unwrap();
    assert_eq!(index["steps"].as_array().unwrap().len(), 1);
    assert_eq!(index["steps"][0]["fields"]["stress"], Value::Null);
    let all = offer.missing.join("\n");
    assert!(all.contains("stress is left out: its file is missing or not complete (step 5)."));
    assert!(all.contains("damaged (step 0)."), "{all}");
    run.put("step_000005/meta.json", r#"{"step": 4, "fields": {}}"#);
    assert!(run.why().starts_with("No step"));

    for (file, bytes, why) in [
        ("conn.bin", zeros(4), "files of the mesh"),
        ("types.bin", vec![10, 12], "mixes"),
        ("types.bin", vec![12, 12], "VTK type 12"),
        ("types.bin", vec![10], "types.bin"),
    ] {
        let run = tetrahedra(true);
        run.put(file, bytes);
        assert!(run.why().contains(why), "{file}");
    }
}

#[test]
fn damaged_and_hostile_heads_are_refused_without_a_panic() {
    let good = json!({"Np": 5, "Ne": 2, "nverts": 4, "nGP": 1, "mesh_written": true, "steps": [0, 5],
        "format": "raw-f32-le"});
    let huge = json!(u64::MAX);
    for (key, value) in [
        ("Np", huge.clone()),
        ("Ne", huge.clone()),
        ("Ne", json!(0)),
        ("Ne", json!(-2)),
        ("nverts", json!("4")),
        ("mesh_written", json!(false)),
        ("steps", json!(3)),
        ("steps", json!([0, "../.."])),
        ("steps", json!([huge])),
        ("steps", json!([])),
    ] {
        let run = tetrahedra(true);
        let mut head = good.clone();
        head[key] = value;
        run.put(MANIFEST, head.to_string());
        assert!(run.index().is_err(), "{key}");
    }
    let run = tetrahedra(true);
    fs::write(run.run().join("secret.bin"), zeros(60)).unwrap();
    let shape = json!([5, 3]);
    let fields = json!({
        "../../../secret": {"shape": shape, "dtype": "float32", "location": "node"},
        "": {"shape": shape, "dtype": "float32"},
        "a": {"shape": [5, u64::MAX, u64::MAX], "dtype": "float32", "location": "node"},
        "b": {"shape": [], "dtype": "float32", "location": "point"},
        "c": {"shape": [2], "dtype": "float32", "location": "point"},
        "d": {"shape": [5, 3], "dtype": "object"},
        "e": 7,
        "displacement": {"shape": shape, "dtype": "float32", "location": "node"},
    });
    run.put(
        "step_000005/meta.json",
        json!({"step": 5, "time": "x", "fields": fields}).to_string(),
    );
    let (index, _) = run.index().unwrap();
    let step = &index["steps"][1];
    let left: Vec<_> = step["fields"].as_object().unwrap().keys().collect();
    assert_eq!(left, ["displacement"]);
    assert_eq!(step["time"], Value::Null);

    let run = voxels("_chunks/step_000003", None, &[]);
    let head = json!({"step": 3, "fields": {"x": {"shape": [2], "dtype": "float64"}, "y": {"shape": [0, 0, 0], "dtype": "float64"}}});
    run.put("_chunks/step_000003/meta.json", head.to_string());
    run.put("_chunks/step_99999999999999999999999/meta.json", "{}");
    assert!(run.why().starts_with("No step"));
}

#[test]
fn a_mesh_file_counts_only_inside_the_run_and_with_the_same_elements() {
    let run = tetrahedra(true);
    let why = |run: &Made| {
        let (index, offer) = run.index().unwrap();
        assert_eq!(index["mesh"]["node_sets"], Value::Null);
        offer
            .missing
            .into_iter()
            .find(|text| text.starts_with("Regions and node sets"))
            .unwrap()
    };
    let elsewhere = tempfile::tempdir().unwrap();
    let outside = elsewhere.path().join("other.inp");
    fs::write(&outside, PLATE).unwrap();
    assert!(why(&run).contains("no saved configuration"));
    let name_it = |name: &str| run.config(&format!("mesh:\n  file: {name}\n"));
    name_it(outside.to_str().unwrap());
    assert!(why(&run).contains("not in the folder"));
    name_it("../other.inp");
    assert!(why(&run).contains("not in the folder"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, run.run().join("other.inp")).unwrap();
        assert!(why(&run).contains("not in the folder"));
        fs::remove_file(run.run().join("other.inp")).unwrap();
    }
    fs::write(
        run.run().join("other.inp"),
        PLATE.replace("2, 2,3,4,5", "2, 5,3,4,2"),
    )
    .unwrap();
    assert!(why(&run).contains("another mesh"));
    // The path is that of the cluster, but the file came along.
    name_it("/scratch/me/other.inp");
    fs::write(run.run().join("other.inp"), PLATE).unwrap();
    let (index, _) = run.index().unwrap();
    assert_eq!(index["mesh"]["node_sets"]["left"]["numbers"], json!([0, 2]));
}

/// A case that was started by hand has its output below the folder of its files.
#[test]
fn the_mesh_file_is_found_where_the_run_was_started() {
    let run = tetrahedra(true);
    let output = run.output.strip_prefix(run.run()).unwrap().to_path_buf();
    let start = tempfile::tempdir().unwrap();
    let one = start.path().join("results/one");
    fs::create_dir_all(start.path().join("meshes")).unwrap();
    fs::write(start.path().join("meshes/other.inp"), PLATE).unwrap();
    fs::create_dir_all(one.parent().unwrap()).unwrap();
    fs::rename(run.run().join(&output), &one).unwrap();
    let offered = |directory: &str| {
        let text =
            format!("mesh: {{file: meshes/other.inp}}\noutput: {{directory: {directory}}}\n");
        fs::write(one.join("config.yaml"), text).unwrap();
        offer(&one, true, None, None, WANTED).unwrap()
    };
    for directory in ["results/one", "./results/one"] {
        let shown = offered(directory).shown;
        assert!(
            shown.iter().any(|text| text.contains("node sets, from")),
            "{shown:?}"
        );
    }
    // The output lies elsewhere now, or the name leads out.
    for directory in ["results/two", "../results/one", "/results/one"] {
        let missing = offered(directory).missing;
        assert!(
            missing
                .iter()
                .any(|text| text.contains("other.inp is not in the folder")),
            "{missing:?}"
        );
    }
    fs::write(one.join("config.yaml"), "mesh: &a {file: x.inp}\n").unwrap();
    let missing = offer(&one, true, None, None, WANTED).unwrap().missing;
    assert!(
        missing
            .iter()
            .any(|text| text.contains("config.yaml names no mesh file")),
        "{missing:?}"
    );
}

/// The nodes of [`PLACES`], `side` times as far apart, in a mesh file, and stored as TiFEM does it with a factor.
fn with_places(run: &Made, side: f64, factor: f64) -> String {
    let places = PLACES.map(|place| place.map(|x| side * x));
    run.put(
        "X0.bin",
        floats(
            &places
                .as_flattened()
                .iter()
                .map(|x| x * factor)
                .collect::<Vec<_>>(),
        ),
    );
    let mut text = PLATE.to_string();
    for (row, [x, y, z]) in places.iter().enumerate() {
        let label = row + 1;
        text = text.replace(
            &format!("\n{label},0,0,0\n"),
            &format!("\n{label},{x},{y},{z}\n"),
        );
    }
    text
}

#[test]
fn a_chosen_mesh_file_counts_only_with_the_mesh_of_the_run() {
    let run = tetrahedra(true);
    let text = with_places(&run, 10.1, 0.001);
    let elsewhere = tempfile::tempdir().unwrap();
    let file = elsewhere.path().join("plate.inp");
    let config = |factor: &str| {
        let named = file.display();
        run.config(&format!(
            "mesh:\n  file: {named}\n  scale_factor: {factor}\n"
        ));
    };
    config("1.0e-3");
    fs::write(&file, &text).unwrap();
    // It is named, but not opened unasked.
    let (index, before) = run.index().unwrap();
    assert_eq!(index["mesh"]["node_sets"], Value::Null);
    assert!(before.choose_mesh.unwrap().contains("plate.inp"));

    let found = outside(run.run(), &file).unwrap();
    assert_eq!(found.regions, Some(vec![0, 1]));
    let after = offer(run.run(), true, None, Some(&found), WANTED).unwrap();
    let has = |text: &str| after.shown.iter().any(|shown| shown == text);
    // The unit of the file may not be that of the run, which counts.
    assert_eq!(index["mesh"]["scale_factor"], 0.001);
    let words = "those of the mesh file times 0.001";
    assert!(after.missing.iter().any(|text| text.contains(words)));
    assert!(has("2 regions, from the mesh file plate.inp"));
    assert!(has("1 node sets, from the mesh file plate.inp"));

    let why = |path: &Path| outside(run.run(), path).unwrap_err();
    for (from, to, reason) in [
        (
            "5,10.1,10.1,10.1\n",
            "5,10.1,10.1,10.1\n6,1,1,1\n",
            "6 nodes and 2 elements",
        ),
        ("2, 2,3,4,5", "2, 5,3,4,2", "join other nodes"),
        ("2,10.1,", "2,10.1001,", "at other places"),
        ("*NODE", "*INCLUDE, INPUT=x\n*NODE", "does not follow"),
    ] {
        let other = text.replace(from, to);
        assert_ne!(other, text);
        fs::write(&file, other).unwrap();
        assert!(why(&file).contains(reason), "{}", why(&file));
    }
    // More digits than 32 bits hold make no difference.
    fs::write(&file, text.replace("2,10.1,", "2,10.1000001,")).unwrap();
    assert!(outside(run.run(), &file).is_ok());
    for factor in ["1.0", "x"] {
        config(factor);
        assert!(why(&file).contains("at other places"));
    }
    assert!(why(&elsewhere.path().join("gone.inp")).contains("cannot be read"));
    assert!(why(&elsewhere.path().join("plate.msh")).contains(".inp"));
    assert!(why(elsewhere.path()).contains(".inp"));

    // With another mesh in the run they no longer count.
    run.put("X0.bin", zeros(60));
    let changed = offer(run.run(), true, None, Some(&found), WANTED).unwrap();
    assert!(!changed.shown.iter().any(|text| text.contains("plate.inp")));
}

#[test]
fn the_dialog_starts_only_in_a_folder_of_the_user() {
    let run = tetrahedra(true);
    let home = tempfile::tempdir().unwrap();
    let meshes = home.path().join("meshes");
    fs::create_dir(&meshes).unwrap();
    let start = |name: &str| {
        run.config(&format!("mesh:\n  file: {name}\n"));
        mesh_folder(run.run(), home.path())
    };
    let inside = |name: &str| home.path().join(name).display().to_string();
    let found = start(&inside("meshes/plate.inp"));
    assert_eq!(found, Some(meshes.canonicalize().unwrap()));
    for name in [
        &inside("gone/plate.inp"),
        &inside("meshes/../../plate.inp"),
        "/etc/plate.inp",
        "plate.inp",
        "../plate.inp",
        "//server/share/plate.inp",
    ] {
        assert_eq!(start(name), None, "{name}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/", home.path().join("out")).unwrap();
        assert_eq!(start(&inside("out/plate.inp")), None);
    }
}

#[test]
fn an_index_of_studio_is_made_again_when_there_are_more_steps() {
    let run = tetrahedra(true);
    let text = with_places(&run, 10.1, 0.001);
    run.config("mesh:\n  file: /far/plate.inp\n  scale_factor: 0.001\n");
    let elsewhere = tempfile::tempdir().unwrap();
    let file = elsewhere.path().join("plate.inp");
    fs::write(&file, text).unwrap();
    let found = outside(run.run(), &file).unwrap();
    fs::remove_file(&file).unwrap();
    let apart = elsewhere.path().join("one.json");
    for is_beside in [true, false] {
        write(run.run(), is_beside, &apart, Some(&found)).unwrap();
    }
    let beside = run.output.join(INDEX);
    let places = [(true, &beside), (false, &apart)];
    let head = |steps: Value| {
        let head = json!({"Np": 5, "Ne": 2, "nverts": 4, "nGP": 1, "mesh_written": true,
            "steps": steps, "format": "raw-f32-le"});
        run.put(MANIFEST, head.to_string());
    };
    for (is_beside, index) in places {
        assert!(is_own(index));
        let now = offer(run.run(), is_beside, Some(index), None, WANTED).unwrap();
        assert!(!now.is_news && now.choose_mesh.is_none());
        assert!(replace(run.run(), is_beside, index, None).is_err());
    }
    let meta = fs::read_to_string(run.output.join("step_000005/meta.json")).unwrap();
    run.put(
        "step_000009/meta.json",
        meta.replace("\"step\":5", "\"step\":9"),
    );
    for name in ["displacement", "stress", "strain", "eroded"] {
        let from = run.output.join(format!("step_000005/{name}.bin"));
        run.put(&format!("step_000009/{name}.bin"), fs::read(from).unwrap());
    }
    head(json!([0, 5, 9]));
    for (is_beside, index) in places {
        let now = offer(run.run(), is_beside, Some(index), None, WANTED).unwrap();
        assert!(now.is_news);
        assert_eq!(now.before.as_deref(), Some("2 steps, 0 to 5"));
        assert!(now.shown.contains(&"3 steps, 0 to 9".to_string()));
        replace(run.run(), is_beside, index, None).unwrap();
        let folder = if is_beside { &run.output } else { run.run() };
        let results = Results::open_apart(index, folder).unwrap();
        assert_eq!(results.steps.len(), 3);
        // The sets of the chosen file stay, although that file is gone.
        let super::super::index::Shape::Mesh(mesh) = &results.shape else {
            panic!("this is a mesh");
        };
        assert!(mesh.element_region.is_some() && mesh.node_sets.contains_key("left"));
    }

    // A failure leaves the old index, and no draft.
    let old = fs::read(&beside).unwrap();
    let count = || fs::read_dir(&run.output).unwrap().count();
    let files = count();
    head(json!([]));
    assert!(replace(run.run(), true, &beside, None).is_err());
    assert_eq!((fs::read(&beside).unwrap(), count()), (old, files));
}

#[test]
fn an_index_that_is_not_surely_from_studio_is_never_replaced() {
    let run = tetrahedra(true);
    let index = run.output.join(INDEX);
    write(run.run(), true, &index, None).unwrap();
    let own = fs::read_to_string(&index).unwrap();
    let value: Value = serde_json::from_str(&own).unwrap();
    let mut other = value.clone();
    other["made_by"] = json!("solver");
    let mut newer = value.clone();
    newer["version"] = json!(VERSION + 1);
    let unsigned = |mut value: Value| {
        value.as_object_mut().unwrap().remove("check");
        value
    };
    run.put("step_000005/stress.bin", zeros(1));
    for text in [
        // With the name of Studio, but changed by hand, written anew or without a sum.
        own.replace("\"time\":5.0", "\"time\":6.0"),
        serde_json::to_string_pretty(&value).unwrap(),
        unsigned(value).to_string(),
        signed(&unsigned(other)),
        signed(&unsigned(newer)),
        String::new(),
        CHECK.into(),
    ] {
        assert_ne!(text, own);
        fs::write(&index, &text).unwrap();
        assert!(!is_own(&index));
        assert!(offer(run.run(), true, Some(&index), None, WANTED).is_err());
        assert!(replace(run.run(), true, &index, None).is_err());
        assert_eq!(fs::read_to_string(&index).unwrap(), text);
    }
    #[cfg(unix)]
    {
        let target = run.run().join("elsewhere.json");
        fs::write(&target, &own).unwrap();
        fs::remove_file(&index).unwrap();
        std::os::unix::fs::symlink(&target, &index).unwrap();
        assert!(!is_own(&index));
    }
}

#[test]
fn pieces_and_several_outputs_are_refused() {
    let run = tetrahedra(true);
    let copy = |to: &str| {
        let target = run.run().join(to);
        fs::create_dir_all(&target).unwrap();
        fs::copy(run.output.join(MANIFEST), target.join(MANIFEST)).unwrap();
    };
    copy("results/second");
    assert!(run.why().contains("results/out, results/second"));
    copy("results/rank0000");
    assert!(run.why().contains("several pieces"));
    let run = tetrahedra(true);
    run.put("partition.npz", "");
    assert!(run.why().contains("several pieces"));
    let empty = Made::new("results");
    assert!(empty.why().contains("knows no results"));
    assert!(!is_known(empty.run(), DEPTH));
}

#[cfg(unix)]
#[test]
fn links_do_not_lead_out_of_the_run() {
    use std::os::unix::fs::symlink;
    let real = tetrahedra(true);
    let run = Made::new("results");
    symlink(&real.output, run.output.join("out")).unwrap();
    assert!(run.why().contains("knows no results"));
    let run = tetrahedra(true);
    let array = run.output.join("step_000005/stress.bin");
    fs::remove_file(&array).unwrap();
    symlink(real.output.join("step_000005/stress.bin"), &array).unwrap();
    let (index, _) = run.index().unwrap();
    assert_eq!(index["steps"][1]["fields"]["stress"], Value::Null);
    let target = run.output.join(INDEX);
    symlink(real.run().join("not-there"), &target).unwrap();
    assert!(write(run.run(), true, &run.run().join("index.json"), None).is_err());
    assert!(!real.run().join("not-there").exists());
}

/// Prints the index and the offer for a run of your own, and writes nothing. `NW_MESH_FILE` can name a
/// mesh file elsewhere.
#[test]
#[ignore = "needs a run"]
fn an_older_run() {
    let run = std::env::var("NW_OLDER_RUN").expect("NW_OLDER_RUN is the folder of a run");
    let start = std::time::Instant::now();
    let mesh = std::env::var("NW_MESH_FILE").ok();
    let mesh = mesh.map(|file| outside(Path::new(&run), Path::new(&file)).unwrap());
    let (text, _, offer) =
        make(&real(Path::new(&run)).unwrap(), true, mesh.as_ref(), WANTED).unwrap();
    println!("{text}");
    eprintln!("{:#?}\n{:?}", offer, start.elapsed());
}

#[test]
fn small_strain_is_named_only_where_it_follows_from_the_displacements() {
    let names = |run: &Made| {
        ["stress", "strain"].map(|name| {
            let field = run.field(name);
            (field["quantity"].clone(), field["measure"].clone())
        })
    };
    let named = |measure: Value| ["stress", "strain"].map(|name| (json!(name), measure.clone()));
    let plain = [(Value::Null, Value::Null), (Value::Null, Value::Null)];
    let has = |run: &Made, text: &str| {
        let (_, offer) = run.index().unwrap();
        offer.missing.iter().any(|note| note.contains(text))
    };
    let run = tetrahedra(false);
    run.formulation("small_strain", "");
    stretch(&run, MUCH, false, 1.);
    assert_eq!(names(&run), named(json!("small strain")));
    // The sum of three steps.
    stretch(&run, LITTLE, false, 2.);
    assert_eq!(names(&run), plain);
    assert!(has(&run, "added up those of all steps"));
    // Newer versions say where a field is, or have a key that the first ones refuse.
    run.config(
        "mesh:\n  integration: full\nphysics:\n  mechanics:\n    formulation: small_strain\n",
    );
    assert_eq!(names(&run), named(json!("small strain")));
    // The first versions stored no strain for an elastic material.
    run.formulation("small_strain", "");
    for step in [0, 5] {
        run.put(&format!("step_{step:06}/strain.bin"), zeros(48));
        run.put(&format!("step_{step:06}/stress.bin"), floats(&[7.; 12]));
    }
    assert_eq!(names(&run), plain);
    assert!(run.field("stress").is_object() && run.field("strain").is_null());
    assert!(has(&run, "strain is left out"));
    // The other form is not what the configuration says, but a strain of the displacements.
    stretch(&run, MUCH, true, 1.);
    assert_eq!(names(&run), named(Value::Null));
}

#[test]
fn zeros_that_were_never_computed_are_not_a_stress() {
    let fields = [("stress", 0.), ("strain", 0.01)];
    let run = voxels("_chunks/step_000003", None, &fields);
    run.config("physics:\n  mechanics:\n    formulation: small_strain\n");
    let stress = |run: &Made| run.field("stress");
    assert_eq!(stress(&run)["measure"], "small strain");
    run.put("_chunks/step_000003/stress.bin", floats(&[-0.; 36]));
    assert_eq!(stress(&run), Value::Null);
    let (_, offer) = run.index().unwrap();
    assert!(offer
        .missing
        .iter()
        .any(|text| text.starts_with("stress is left out")));
    // Before any load both are zero.
    run.put("_chunks/step_000003/strain.bin", zeros(144));
    assert_eq!(stress(&run)["measure"], "small strain");
}

#[test]
fn only_known_vectors_and_tensors_have_axes() {
    let run = Made::new("results/sim");
    let fields = json!({
        "phis": {"shape": [2, 1, 1, 3], "dtype": "float32"},
        "combo_normal": {"shape": [2, 1, 1, 3], "dtype": "float32"},
    });
    let head = json!({"step": 0, "fields": fields});
    run.put("_chunks/step_000000/meta.json", head.to_string());
    for name in ["phis", "combo_normal"] {
        run.put(&format!("_chunks/step_000000/{name}.bin"), zeros(24));
    }
    assert_eq!(run.field("phis")["components"], Value::Null);
    assert_eq!(run.field("combo_normal")["components"], json!(XYZ));
    let run = tetrahedra(true);
    let head = fs::read_to_string(run.output.join("step_000005/meta.json")).unwrap();
    let head = head.replace("\"stress\"", "\"state\"");
    run.put("step_000005/meta.json", head);
    run.put("step_000005/state.bin", zeros(48));
    let (index, _) = run.index().unwrap();
    let state = &index["steps"][1]["fields"]["state"];
    assert!(state.is_object() && state["components"].is_null());
}

#[test]
fn steps_of_an_earlier_run_in_the_same_folder_are_left_out_or_named() {
    let run = Made::new("results/sim");
    let at = |name: &str, seconds: u64| {
        let file = File::options()
            .append(true)
            .open(run.output.join(name))
            .unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    };
    let step = |number: u64, seconds: u64| {
        let fields = json!({"c": {"shape": [2, 1, 1], "dtype": "int8"}});
        let head = json!({"step": number, "fields": fields});
        let folder = format!("_chunks/step_{number:06}");
        run.put(&format!("{folder}/meta.json"), head.to_string());
        run.put(&format!("{folder}/c.bin"), [1, 2]);
        at(&format!("{folder}/meta.json"), seconds);
    };
    // The run with the steps 0 to 200 came after one with 0 to 400.
    for (number, seconds) in [(0, 500), (100, 510), (200, 520), (300, 130), (400, 140)] {
        step(number, seconds);
    }
    let found = |run: &Made| {
        let (index, offer) = run.index().unwrap();
        let steps = index["steps"].as_array().unwrap();
        let steps: Vec<u64> = steps
            .iter()
            .map(|step| step["step"].as_u64().unwrap())
            .collect();
        (steps, offer.missing.join("\n"))
    };
    let (steps, notes) = found(&run);
    assert_eq!(steps.len(), 5);
    assert!(
        notes.contains("may be from an earlier run") && notes.contains("(step 300 and 1 more)")
    );
    let list = |steps: &[u64]| {
        let line = |step: &u64| {
            format!("<DataSet timestep=\"1.0\" part=\"0\" file=\"sim_t{step:06}.vti\"/>\n")
        };
        steps.iter().map(line).collect::<String>()
    };
    run.put("sim.pvd", list(&[0, 100, 200]));
    at("sim.pvd", 530);
    let (steps, notes) = found(&run);
    assert_eq!(steps, [0, 100, 200]);
    assert!(notes.contains("sim.pvd does not name it") && notes.contains("(step 300 and 1 more)"));
    // A run that went on after the list was written, or was not finished.
    for (number, seconds) in [(300, 540), (400, 550)] {
        step(number, seconds);
    }
    let (steps, notes) = found(&run);
    assert_eq!(steps.len(), 5);
    assert!(!notes.contains("earlier run"));
}

#[test]
fn a_look_at_an_unchanged_run_reads_no_steps_and_ends_when_nobody_waits() {
    let run = tetrahedra(true);
    let index = run.output.join(INDEX);
    write(run.run(), true, &index, None).unwrap();
    let nobody = || false;
    let look = |is_wanted: &dyn Fn() -> bool| offer(run.run(), true, Some(&index), None, is_wanted);
    let quiet = look(&nobody).unwrap();
    assert!(
        !quiet.is_news
            && quiet
                .choose_mesh
                .unwrap()
                .contains("no saved configuration")
    );
    // Steps can come without a change of the manifest, and a configuration can come later.
    run.config("name: plate\n");
    assert!(look(&nobody).unwrap_err().contains("Another run"));
    assert!(!look(WANTED).unwrap().is_news);
    // The rest of a file that is still being copied changes nothing else.
    fs::remove_file(&index).unwrap();
    run.put("step_000005/stress.bin", zeros(40));
    write(run.run(), true, &index, None).unwrap();
    run.put("step_000005/stress.bin", zeros(48));
    assert!(look(WANTED).unwrap().is_news);
}
