//! Runs of TiFEM with cracks whose K is known, from their raw files to the table.
//!
//! The folder `centre_plate` has one of them: a plate of 2 W = 100 mm with a crack of 2 a = 30 mm in its
//! middle, under a tension of 100 MPa. It is the half beside the line of symmetry through the middle of the
//! crack, 300 mm high and 1 mm thick, with 720 hexahedra of 8 nodes and no movement along the thickness. So
//! the two points of an element that lie behind each other have the same stress, and only the first is kept.
//! All numbers are those that the solver wrote.

use super::*;
use crate::analysis::curves::{curve, Asked};
use crate::view::older;
use std::path::PathBuf;

const CONFIG: &str = "\
# Half of a plate with a crack in its middle.
name: centre
mesh: {file: meshes/plate.inp, element_type: hex8, dim: 3, scale_factor: 1.0e-3, integration: full}
physics:
  mechanics: {enabled: true, formulation: small_strain, analysis_type: quasi_static}
materials:
  - {id: 0, regions: [0], type: Elastic, Elastic: {E: 210.0e9, nu: 0.3, rho: 7800.0}}
output: {directory: results, frequency: 1, format: vtu, fields: [displacement, stress]}
";

/// The formula of Tada for this plate, within 0.1 %: 100 MPa sqrt(pi a) F(0.3), in MPa sqrt(m).
const K: f64 = 22.957;
/// From a series of stress functions that was fitted to the sides of the plate, in MPa.
const T: f64 = -107.2;

/// What the solver wrote, in memory.
#[derive(Clone)]
struct Raw {
    /// In m.
    places: Vec<[f32; 3]>,
    elements: Vec<[u32; 8]>,
    displacement: Vec<[f32; 3]>,
    /// xx, yy, zz, xy, xz and yz of 8 points in each element, the last axis first.
    stress: Vec<[f32; 6]>,
}

fn rows<const N: usize>(bytes: &[u8]) -> Vec<[f32; N]> {
    let numbers = bytes.chunks_exact(4);
    let numbers: Vec<f32> = numbers
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    numbers
        .chunks_exact(N)
        .map(|row| row.try_into().unwrap())
        .collect()
}

fn bytes<const N: usize>(rows: &[[f32; N]]) -> Vec<u8> {
    rows.iter()
        .flatten()
        .flat_map(|x| x.to_le_bytes())
        .collect()
}

impl Raw {
    fn read() -> Self {
        let elements = include_bytes!("centre_plate/elements.bin").chunks_exact(32);
        let number = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let of_element =
            |b: &[u8]| -> [u32; 8] { std::array::from_fn(|n| number(&b[4 * n..][..4])) };
        let stress = rows(include_bytes!("centre_plate/stress.bin"));
        Self {
            places: rows(include_bytes!("centre_plate/places.bin")),
            elements: elements.map(of_element).collect(),
            displacement: rows(include_bytes!("centre_plate/displacement.bin")),
            stress: stress.into_iter().flat_map(|row| [row; 2]).collect(),
        }
    }

    /// The front, the lower and the upper face of the crack. The front belongs to neither.
    fn crack(&self) -> [Vec<u32>; 3] {
        let mut all = [vec![], vec![], vec![]];
        let height = |element: &[u32; 8]| -> f32 {
            element.iter().map(|n| self.places[*n as usize][1]).sum()
        };
        let mut side = vec![0; self.places.len()];
        for element in &self.elements {
            for node in element {
                side[*node as usize] = if height(element) < 0. { 1 } else { 2 };
            }
        }
        for (node, [x, y, _]) in self.places.iter().enumerate() {
            if *y == 0. && (x.abs() - 0.015).abs() < 1e-6 {
                all[0].push(node as u32);
            } else if *y == 0. && x.abs() < 0.015 {
                all[side[node]].push(node as u32);
            }
        }
        all
    }

    /// The part above the crack plane, which is a plane of symmetry.
    fn upper(&self) -> Self {
        let is_up = |element: &[u32; 8]| element.iter().all(|n| self.places[*n as usize][1] >= 0.);
        let mut new = vec![None; self.places.len()];
        let mut half = Self {
            places: vec![],
            elements: vec![],
            displacement: vec![],
            stress: vec![],
        };
        for (number, element) in self
            .elements
            .iter()
            .enumerate()
            .filter(|(_, own)| is_up(own))
        {
            half.elements.push(element.map(|node| {
                *new[node as usize].get_or_insert_with(|| {
                    half.places.push(self.places[node as usize]);
                    half.displacement.push(self.displacement[node as usize]);
                    half.places.len() as u32 - 1
                })
            }));
            half.stress.extend(&self.stress[8 * number..][..8]);
        }
        half
    }

    /// With the other half beside it, so that the crack has two ends.
    fn whole(&self) -> Self {
        let mut whole = self.clone();
        let mirror = |row: &[f32; 3]| [-row[0], row[1], row[2]];
        let twins: Vec<u32> = (0..)
            .zip(&self.places)
            .zip(&self.displacement)
            .map(|((node, place), moved)| {
                if place[0] == 0. {
                    return node;
                }
                whole.places.push(mirror(place));
                whole.displacement.push(mirror(moved));
                whole.places.len() as u32 - 1
            })
            .collect();
        for (element, stress) in self.elements.iter().zip(self.stress.chunks_exact(8)) {
            // Turned round along x, for the nodes and the points alike.
            whole
                .elements
                .push([1, 0, 3, 2, 5, 4, 7, 6].map(|n: usize| twins[element[n] as usize]));
            let turned = [4, 5, 6, 7, 0, 1, 2, 3].map(|n: usize| stress[n]);
            whole
                .stress
                .extend(turned.map(|[xx, yy, zz, xy, xz, yz]| [xx, yy, zz, -xy, -xz, yz]));
        }
        whole
    }

    /// The run in a folder, with an index of Studio.
    fn open(&self, sets: &[(&str, &[u32])]) -> (tempfile::TempDir, Arc<Opened>) {
        let folder = tempfile::tempdir().unwrap();
        let (nodes, elements) = (self.places.len(), self.elements.len());
        let put = |name: &str, bytes: Vec<u8>| {
            let path = folder.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        };
        let mut mesh = String::from("*NODE\n");
        for (n, place) in self.places.iter().enumerate() {
            // In mm, as in the file that the solver has read.
            let [x, y, z] = place.map(|x| 1e3 * f64::from(x));
            mesh += &format!("{}, {x}, {y}, {z}\n", n + 1);
        }
        mesh += "*ELEMENT, TYPE=C3D8, ELSET=plate\n";
        for (n, element) in self.elements.iter().enumerate() {
            let nodes: Vec<String> = element.iter().map(|node| (node + 1).to_string()).collect();
            mesh += &format!("{}, {}\n", n + 1, nodes.join(", "));
        }
        for (name, nodes) in sets {
            mesh += &format!("*NSET, NSET={name}\n");
            nodes
                .iter()
                .for_each(|node| mesh += &format!("{}\n", node + 1));
        }
        put("meshes/plate.inp", mesh.into());
        put("config.yaml", CONFIG.into());
        let head = json!({"Np": nodes, "Ne": elements, "nverts": 8, "nGP": 8, "mesh_written": true,
            "steps": [0], "format": "raw-f32-le", "version": 1});
        put("results/manifest.json", head.to_string().into());
        put("results/X0.bin", bytes(&self.places));
        let numbers = self.elements.iter().flatten();
        put(
            "results/conn.bin",
            numbers.flat_map(|n| n.to_le_bytes()).collect(),
        );
        put("results/types.bin", vec![12; elements]);
        let step = json!({"step": 0, "time": 1.0, "fields": {
            "displacement": {"shape": [nodes, 3], "dtype": "float32", "location": "node"},
            "stress": {"shape": [elements, 8, 6], "dtype": "float32", "location": "point"}}});
        put("results/step_000000/meta.json", step.to_string().into());
        put(
            "results/step_000000/displacement.bin",
            bytes(&self.displacement),
        );
        put("results/step_000000/stress.bin", bytes(&self.stress));
        let opened = indexed(folder.path());
        (folder, opened)
    }
}

fn indexed(run: &Path) -> Arc<Opened> {
    older::write(run, true, &run.join("none.json"), None).unwrap();
    Views::default().open(&*run.join("results")).unwrap()
}

/// The units one by one, which no file of the run names.
fn given() -> Value {
    json!({"length_unit": "m",
        "fields": {"stress": {"name": "stress", "unit": "Pa"}, "displacement": {"name": "displacement", "unit": "m"}},
        "materials": [{"region": 0, "youngs_modulus": 210e9, "modulus_unit": "Pa"}]})
}

fn about(of: &str, set: &str) -> Value {
    json!({"analysis": {"kind": "sharp_crack", "of": of, "is_plane_stress": false, "rings": 6},
        "nodes": {"of": "nodes", "changes": [{"add": {"node_set": set}}]}, "given": given()})
}

/// J in kJ/m2, KI in MPa sqrt(m), the T-stress in MPa.
fn numbers(table: &Series) -> [f64; 3] {
    let of = |name: &str| {
        let at = table
            .columns
            .iter()
            .position(|column| column.name == format!("{name}, mean along the front"));
        table.rows[0].values[at.unwrap()].unwrap()
    };
    ["J", "KI", "T-stress"].map(of)
}

/// KI that belongs to J in plane strain.
fn k_of(j: f64) -> f64 {
    1e-6 * (1e3 * j * 210e9 / (1. - 0.3 * 0.3)).sqrt()
}

#[test]
fn a_run_of_the_solver_gives_the_k_of_the_handbook() {
    let raw = Raw::read();
    let [front, low, up] = raw.crack();
    let both = [&low[..], &up].concat();
    let sets = [
        ("front", &front[..]),
        ("low", &low),
        ("up", &up),
        ("both", &both),
    ];
    let (_folder, run) = raw.open(&sets);

    // All that the files make certain is in the index.
    let mut bare = about("front", "front");
    bare["given"] = json!({});
    let known = facts(&run, &read(bare)).unwrap();
    assert!(
        known.analyses.iter().all(|one| one.missing.is_empty()),
        "{:?}",
        known.analyses
    );
    let asked = |known: &Facts| -> Vec<String> {
        let labels = known.asks.iter().map(|ask| ask.label.clone());
        labels.collect()
    };
    let scaled = "multiplied the coordinates of its mesh file by 0.001";
    assert_eq!(asked(&known), ["Units of the run"]);
    assert!(known.asks[0].about.contains(scaled));
    let mut each = about("front", "front");
    each["given"] = json!({"units": "each"});
    let known = facts(&run, &read(each)).unwrap();
    assert_eq!(
        asked(&known),
        [
            "Units of the run",
            "Unit of length of the mesh",
            "Unit of \"stress\" (stress)",
            "Unit of \"displacement\" (displacement)",
            "Young's modulus of region 0 \"plate\""
        ]
    );
    assert!(known.asks[1].about.contains(scaled));
    assert_eq!(known.asks[4].said, Some(210e9));

    // One answer for all units, or one for each, give the same.
    let mut whole = about("front", "front");
    whole["given"] = json!({"units": "m, kg, s"});
    let whole = numbers(&ask(&run, &read(whole)).unwrap());
    let table = ask(&run, &read(about("front", "front"))).unwrap();
    let [j, k, t] = numbers(&table);
    near(&whole, &[j, k, t], 1e-12);
    // The elements at the front take 1.8 % from the K of J.
    near(&[k_of(j)], &[0.982 * K], 0.001);
    near(&[k], &[0.992 * K], 0.001);
    near(&[t], &[T], 0.005);
    let reasons = table.reasons.join("\n");
    assert_eq!(table.status, Status::Estimate, "{reasons}");
    assert!(
        reasons.contains("J is too low by about 5.") && !reasons.contains("have been compared"),
        "{reasons}"
    );
    assert!(!table.says("whether the material flows"));

    // A face of the crack, or both, end at the same front.
    let face = |set: &[u32]| [set, &front].concat();
    let sets = [
        ("low", face(&low)),
        ("up", face(&up)),
        ("both", face(&both)),
    ];
    let sets: Vec<(&str, &[u32])> = sets
        .iter()
        .map(|(name, nodes)| (*name, &nodes[..]))
        .collect();
    let (_folder, run) = raw.open(&sets);
    for (name, _) in sets {
        let found = numbers(&ask(&run, &read(about("face", name))).unwrap());
        near(&found, &[j, k, t], 1e-9);
    }
}

#[test]
fn half_of_a_run_and_a_crack_with_two_ends_give_the_same() {
    let raw = Raw::read();
    let (_folder, run) = raw.open(&[("front", &raw.crack()[0])]);
    let one = numbers(&ask(&run, &read(about("front", "front"))).unwrap());

    let half = raw.upper();
    let (_folder, run) = half.open(&[("front", &half.crack()[0])]);
    let mut question = about("front", "front");
    question["analysis"]["is_half"] = true.into();
    let table = ask(&run, &read(question)).unwrap();
    near(&numbers(&table)[..2], &one[..2], 1e-4);
    near(&numbers(&table)[2..], &one[2..], 1e-3);
    assert_eq!(table.status, Status::Estimate, "{:?}", table.reasons);
    // The crack is 15 mm long from its front to the line of symmetry, or 30 mm between two fronts.
    let said = "J is too low by about 5.4 %";
    assert!(table.says(said), "{:?}", table.reasons);

    let whole = raw.whole();
    let [front, low, up] = whole.crack();
    let (left, right): (Vec<u32>, Vec<u32>) = front
        .iter()
        .partition(|node| whole.places[**node as usize][0] < 0.);
    let face = [&low[..], &up, &front].concat();
    let (_folder, run) = whole.open(&[
        ("left", &left),
        ("right", &right),
        ("front", &front),
        ("face", &face),
    ]);
    for end in ["left", "right"] {
        let table = ask(&run, &read(about("front", end))).unwrap();
        near(&numbers(&table), &one, 1e-4);
        assert!(table
            .reasons
            .iter()
            .any(|why| why.starts_with("Checked: nodes")));
        assert!(table.says(said), "{:?}", table.reasons);
    }
    for (of, set, words) in [
        ("front", "front", "are not one line"),
        ("face", "face", "more than one crack front"),
    ] {
        let problem = ask(&run, &read(about(of, set))).unwrap_err();
        assert!(problem.contains(words), "{problem}");
    }

    // Half of that, in which the plane of symmetry goes on behind the other end.
    let upper = whole.upper();
    let [front, ..] = upper.crack();
    let right: Vec<u32> = (front.into_iter())
        .filter(|node| upper.places[*node as usize][0] > 0.)
        .collect();
    let (_folder, run) = upper.open(&[("right", &right)]);
    let mut question = about("front", "right");
    question["analysis"]["is_half"] = true.into();
    let table = ask(&run, &read(question)).unwrap();
    assert!(table.says(said), "{:?}", table.reasons);
}

/// A copy of a run in a folder of reference runs: `<case>.yaml`, `meshes/` and `results/<case>/`.
fn copied(root: &Path, case: &str) -> (tempfile::TempDir, Arc<Opened>) {
    let folder = tempfile::tempdir().unwrap();
    let copy = |from: PathBuf, to: PathBuf| {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(from, to).unwrap();
    };
    let text = std::fs::read_to_string(root.join(format!("{case}.yaml"))).unwrap();
    let mesh = text
        .split("file: ")
        .nth(1)
        .unwrap()
        .split(',')
        .next()
        .unwrap();
    copy(root.join(mesh), folder.path().join(mesh));
    std::fs::write(folder.path().join("config.yaml"), &text).unwrap();
    let raw = root.join("results").join(case);
    let mut open = vec![PathBuf::new()];
    while let Some(below) = open.pop() {
        for entry in std::fs::read_dir(raw.join(&below)).unwrap() {
            let name = below.join(entry.unwrap().file_name());
            match raw.join(&name).is_dir() {
                true => open.push(name),
                false => copy(raw.join(&name), folder.path().join("results").join(&name)),
            }
        }
    }
    let opened = indexed(folder.path());
    (folder, opened)
}

/// `NW_REFERENCE_RUNS=<folder> cargo test --release --lib runs_with_known_k -- --ignored --nocapture`
/// compares cracks in a folder of runs like the one above with the handbook. With `NW_QUESTIONS`, a list of
/// questions, and `NW_CASES` it prints the tables of these instead.
#[test]
#[ignore = "needs a folder of runs"]
fn runs_with_known_k() {
    let root = PathBuf::from(std::env::var("NW_REFERENCE_RUNS").unwrap());
    if let Ok(questions) = std::env::var("NW_QUESTIONS") {
        let questions: Vec<Value> = serde_json::from_str(&questions).unwrap();
        for case in std::env::var("NW_CASES").unwrap().split(' ') {
            let (_folder, run) = copied(&root, case);
            for question in &questions {
                println!("== {case} {question}");
                match ask(&run, &read(question.clone())) {
                    Ok(table) => println!("{}", table.csv()),
                    Err(why) => println!("refused: {why}"),
                }
            }
        }
        return;
    }
    // K and T from handbooks: Tada for the plates, ASTM E1820 for the compact specimen, Sneddon for the round
    // crack. T of the plates is that of Fett. That of the compact specimen is from the strain on the faces of
    // the crack, because handbooks have it for other places of the load.
    let known = [
        ("centre", 22.957, -107.2),
        ("edge", 36.093, -61.0),
        ("ct", 43.196, 91.),
        ("penny", 11.284, -80.),
    ];
    let mut wrong = Vec::new();
    for (shape, k_known, t_known) in known {
        for mesh in [
            "hex8_n10",
            "hex8_n20",
            "hex20_n10",
            "hex20_n20",
            "tet10_n10",
        ] {
            let case = format!("{shape}_{mesh}");
            if !root.join(format!("{case}.yaml")).is_file() {
                continue;
            }
            let (_folder, run) = copied(&root, &case);
            let table = ask(&run, &read(about("front", "crack_front"))).unwrap();
            let [j, k, t] = numbers(&table);
            let low = |k: f64| 100. * (1. - k / k_known);
            let missing = 100. * (1. - (k_of(j) / k_known).powi(2));
            let said = table.reasons.iter().chain(&table.notes);
            let said = said.filter_map(|text| text.split("J is too low by about ").nth(1));
            let said: f64 = said
                .filter_map(|text| text.split(' ').next()?.parse().ok())
                .next()
                .unwrap();
            println!(
                "{case:17} K of J {:.3} ({:.2} % low), KI {k:.3} ({:.2} % low), T {t:.1} ({t_known}), J {missing:.1} % \
                 low, said {said:.1} % ({:.2} of it), {:?}",
                k_of(j), low(k_of(j)), low(k), missing / said, table.status
            );
            let is_right = (0. ..4.).contains(&low(k_of(j)))
                && (-0.2..6.1).contains(&low(k))
                && (t - t_known).abs() < 0.06 * t_known.abs()
                && (0.5..2.).contains(&(missing / said))
                // It can have other doubts too, but none of them is on trial.
                && (said <= 2. || table.status == Status::Estimate)
                && table.status <= Status::Estimate;
            if !is_right {
                wrong.push(case);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The run `bar` of the same folder: a bar of 100 mm that is held at one end, with a pressure of 100 MPa on
/// the other from the start. A wave runs through it and comes back twice as strong.
#[test]
#[ignore = "needs a folder of runs"]
fn a_wave_in_a_bar() {
    let root = PathBuf::from(std::env::var("NW_REFERENCE_RUNS").unwrap());
    let (_folder, run) = copied(&root, "bar");
    let mut given = given();
    given["fields"]["velocity"] = json!({"name": "velocity", "unit": "m/s"});
    given["fields"]["acceleration"] = json!({"name": "acceleration", "unit": "m/s2"});
    given["materials"][0]["density"] = 7800.into();
    given["materials"][0]["density_unit"] = "kg/m3".into();
    let at = |set: &str| json!({"of": "nodes", "changes": [{"add": {"node_set": set}}]});
    let (speed, load) = ((210e9_f64 / 7800.).sqrt(), 100.);
    let moved = 100e6 / (7800. * speed);
    let passage = 0.1 / speed;

    let question =
        |kind: Value, set: &str| read(json!({"analysis": kind, "nodes": at(set), "given": given}));
    let energies = json!({"kind": "energies", "starts_unloaded": true});
    let table = ask(&run, &question(energies, "loaded_end")).unwrap();
    let all = [
        table.of("kinetic_energy"),
        table.of("elastic_energy"),
        table.of("external_work"),
        table.of("balance"),
    ];
    let end = load * moved * table.rows.last().unwrap().time.unwrap();
    for (n, row) in table.rows.iter().enumerate() {
        let time = row.time.unwrap();
        let work = load * moved * time;
        let kinetic = 0.5
            * load
            * moved
            * if time < passage {
                time
            } else {
                2. * passage - time
            };
        let known = [kinetic, work - kinetic, work, 0.];
        for (found, known) in all.iter().zip(known) {
            assert!(
                (found[n] - known).abs() < 0.005 * end,
                "{time}: {} is not {known}",
                found[n]
            );
        }
        assert!(all[3][n].abs() < 1e-4 * end);
    }

    let force = |set: &str| ask(&run, &question(json!({"kind": "node_force"}), set)).unwrap();
    let pushed = force("loaded_end");
    assert_eq!(pushed.status, Status::Balanced, "{:?}", pushed.reasons);
    near(&pushed.of("force_x"), &vec![load; pushed.rows.len()], 1e-5);
    let held = force("held_end");
    let late = held.rows.iter().zip(held.of("force_x"));
    let late: Vec<f64> = late
        .filter(|(row, _)| row.time.unwrap() > 1.1 * passage)
        .map(|(_, x)| x)
        .collect();
    let mean = late.iter().sum::<f64>() / late.len() as f64;
    near(&[mean], &[-2. * load], 0.005);

    // The time at which the velocity at a node passes half of its last value there.
    let arrives = |node: u32| {
        let asked =
            json!({"field": "velocity", "reduce": {"component": 0}, "of": {"place": [node]}});
        let asked: Asked = serde_json::from_value(asked).unwrap();
        let curve = curve(&run, &asked, || false, |_| ()).unwrap();
        let rows: Vec<[f64; 2]> = curve
            .rows
            .iter()
            .map(|row| [row.time.unwrap(), row.values[0].unwrap()])
            .collect();
        let half = 0.5 * moved;
        let two = rows.windows(2).find(|two| two[1][1] > half).unwrap();
        two[0][0] + (half - two[0][1]) / (two[1][1] - two[0][1]) * (two[1][0] - two[0][0])
    };
    // At 30 and 80 mm.
    let found = 0.05 / (arrives(320) - arrives(120));
    println!("mean force of the support {mean:.2} N, speed {found:.0} m/s, known {speed:.0} m/s");
    near(&[found], &[speed], 0.01);
}
