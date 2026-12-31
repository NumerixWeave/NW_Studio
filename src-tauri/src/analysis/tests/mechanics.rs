//! Runs with known answers, written to a folder and read again.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::analysis::body::{plus, times, Vector};
use crate::analysis::job::{Job, Progress};
use crate::analysis::question::{answer, facts, Facts, Possible, Question};
use crate::analysis::series::{Column, Series, Status};
use crate::elements::{Element, Rule};
use crate::view::index::INDEX;
use crate::view::open::{Opened, Views};

mod answers;
mod compare;
mod energies;
mod far_crack;
mod fits;
mod forces;
mod load;
mod mesh_error;
mod orders;
mod reference;
mod sharp_crack;
mod solver;
mod tables;
mod toughness;

/// Every kind of element with each number of points that a stress can have.
const KINDS: [(u8, usize); 7] = [
    (10, 1),
    (12, 1),
    (12, 8),
    (13, 6),
    (24, 4),
    (25, 8),
    (25, 27),
];
/// Wedges have no usual order, so a run must name one.
const OF_WEDGES: &str = "wedge6-gauss-3x2-corners-012";

/// A block of elements of one kind.
#[derive(Clone)]
struct Block {
    kind: u8,
    places: Vec<Vector>,
    elements: Vec<Vec<u32>>,
}

impl Block {
    /// `counts` cubes along each axis, in a block from the origin to `size`.
    fn new(kind: u8, counts: [usize; 3], size: Vector) -> Self {
        let cube = &Element::of(12).unwrap().nodes[..8];
        // The same cut in every cube, so that the triangles of two neighbours meet.
        let tetrahedra: [[usize; 4]; 6] = [
            [0, 1, 2, 6],
            [0, 2, 3, 6],
            [0, 3, 7, 6],
            [0, 7, 4, 6],
            [0, 4, 5, 6],
            [0, 5, 1, 6],
        ];
        let (parts, simple): (Vec<Vec<usize>>, _) = match kind {
            10 | 24 => (tetrahedra.map(|part| part.to_vec()).to_vec(), 10),
            13 => (vec![vec![0, 1, 2, 4, 5, 6], vec![0, 2, 3, 4, 6, 7]], 13),
            _ => (vec![(0..8).collect()], 12),
        };
        let simple = Element::of(simple).unwrap();
        let mut block = Self {
            kind,
            places: Vec::new(),
            elements: Vec::new(),
        };
        let mut known: HashMap<[i64; 3], u32> = HashMap::new();
        for number in 0..counts.iter().product() {
            let [nx, ny, _] = counts;
            let at = [number % nx, number / nx % ny, number / nx / ny];
            for part in &parts {
                let of_node = |node: &Vector| {
                    // A node between corners lies in the middle of them.
                    let mut place = [0.; 3];
                    for (share, corner) in simple.shape(*node).iter().zip(part) {
                        for axis in 0..3 {
                            let x = at[axis] as f64 + 0.5 * (1. + cube[*corner][axis]);
                            place[axis] += share * x;
                        }
                    }
                    let key = place.map(|x| (4. * x).round() as i64);
                    *known.entry(key).or_insert_with(|| {
                        let scale = |axis: usize| place[axis] * size[axis] / counts[axis] as f64;
                        block.places.push([scale(0), scale(1), scale(2)]);
                        block.places.len() as u32 - 1
                    })
                };
                let nodes = Element::of(kind).unwrap().nodes.iter().map(of_node);
                block.elements.push(nodes.collect());
            }
        }
        block
    }

    fn moved(mut self, change: impl Fn(Vector) -> Vector) -> Self {
        self.places.iter_mut().for_each(|x| *x = change(*x));
        self
    }

    /// Another block of the same kind that shares no node with this one.
    fn beside(mut self, other: Self) -> Self {
        let count = self.places.len() as u32;
        self.places.extend(other.places);
        let elements = other.elements.into_iter();
        self.elements
            .extend(elements.map(|nodes| nodes.into_iter().map(|node| node + count).collect()));
        self
    }

    fn nodes_where(&self, is_it: impl Fn(Vector) -> bool) -> Vec<u32> {
        let all = 0..self.places.len() as u32;
        all.filter(|node| is_it(self.places[*node as usize]))
            .collect()
    }

    fn elements_where(&self, is_it: impl Fn(Vector) -> bool) -> Vec<u32> {
        let all = 0..self.elements.len() as u32;
        all.filter(|element| is_it(self.middle(*element as usize)))
            .collect()
    }

    fn middle(&self, element: usize) -> Vector {
        let nodes = &self.elements[element];
        let sum = |axis: usize| {
            nodes
                .iter()
                .map(|n| self.places[*n as usize][axis])
                .sum::<f64>()
        };
        [0, 1, 2].map(|axis| sum(axis) / nodes.len() as f64)
    }

    /// A field at the integration points, from the place of each.
    fn at_points(&self, points: usize, field: impl Fn(Vector) -> Vec<f64>) -> Vec<f64> {
        let element = Element::of(self.kind).unwrap();
        let rule = Rule::of_shape(self.kind, points).unwrap();
        let shapes: Vec<_> = rule.points.iter().map(|p| element.shape(p.at)).collect();
        let mut all = Vec::new();
        for nodes in &self.elements {
            for shape in &shapes {
                let mut place = [0.; 3];
                for (share, node) in shape.iter().zip(nodes) {
                    place = plus(place, times(*share, self.places[*node as usize]));
                }
                all.extend(field(place));
            }
        }
        all
    }

    fn at_nodes(&self, field: impl Fn(Vector) -> Vector) -> Vec<f64> {
        self.places.iter().flat_map(|x| field(*x)).collect()
    }
}

/// A run in a folder of its own.
struct Run {
    folder: tempfile::TempDir,
    index: Value,
}

const SYMMETRIC: [&str; 6] = ["xx", "yy", "zz", "xy", "xz", "yz"];

impl Run {
    /// In m, Pa and kg, unless a test changes the index.
    fn new(block: &Block, analysis: &str) -> Self {
        let mut run = Self {
            folder: tempfile::tempdir().unwrap(),
            index: json!({"format": "numerixweave.view", "version": 1, "analysis": analysis, "steps": []}),
        };
        let width = block.elements[0].len();
        let nodes = block.elements.iter().flatten().map(|node| *node as i32);
        let mut cells = run.whole("cells", &[block.elements.len(), width], nodes);
        cells["vtk_type"] = block.kind.into();
        if block.kind == 13 {
            cells["point_order"] = OF_WEDGES.into();
        }
        let places = block.places.iter().copied().flatten().collect();
        let points = run.floats("points", &[block.places.len(), 3], places);
        run.index["mesh"] = json!({"points": points, "cells": [cells], "length_unit": "m"});
        run
    }

    fn whole(&self, file: &str, shape: &[usize], numbers: impl IntoIterator<Item = i32>) -> Value {
        let bytes: Vec<u8> = numbers.into_iter().flat_map(i32::to_le_bytes).collect();
        std::fs::write(self.folder.path().join(file), bytes).unwrap();
        json!({"file": file, "dtype": "int32", "shape": shape})
    }

    fn floats(&self, file: &str, shape: &[usize], numbers: Vec<f64>) -> Value {
        let bytes: Vec<u8> = numbers.into_iter().flat_map(f64::to_le_bytes).collect();
        std::fs::write(self.folder.path().join(file), bytes).unwrap();
        json!({"file": file, "dtype": "float64", "shape": shape})
    }

    fn step(&mut self) -> &mut Self {
        let steps = self.index["steps"].as_array_mut().unwrap();
        steps.push(json!({"step": steps.len(), "time": 0.5 * steps.len() as f64, "fields": {}}));
        self
    }

    /// Add a field to the last step.
    fn field(&mut self, quantity: &str, unit: &str, numbers: Vec<f64>) -> &mut Self {
        let step = self.index["steps"].as_array().unwrap().len() - 1;
        let nodes = self.index["mesh"]["points"]["shape"][0].as_u64().unwrap() as usize;
        let elements = self.index["mesh"]["cells"][0]["shape"][0].as_u64().unwrap() as usize;
        let (at, shape) = match quantity {
            "stress" => ("point", vec![elements, numbers.len() / elements / 6, 6]),
            "equivalent_plastic_strain" | "work_density" => {
                ("point", vec![elements, numbers.len() / elements])
            }
            "nodal_mass" => ("node", vec![nodes]),
            _ => ("node", vec![nodes, 3]),
        };
        let mut field = self.floats(&format!("{quantity}-{step}"), &shape, numbers);
        field["at"] = at.into();
        field["quantity"] = quantity.into();
        field["unit"] = unit.into();
        if quantity == "stress" {
            field["components"] = json!(SYMMETRIC);
            field["measure"] = "small strain".into();
        }
        self.index["steps"][step]["fields"][quantity] = field;
        self
    }

    fn erode(&mut self, is_eroded: Vec<bool>) -> &mut Self {
        let step = self.index["steps"].as_array().unwrap().len() - 1;
        let numbers = is_eroded.iter().map(|is| i32::from(*is));
        let mut field = self.whole(&format!("eroded-{step}"), &[is_eroded.len()], numbers);
        field["at"] = "element".into();
        field["quantity"] = "eroded".into();
        self.index["steps"][step]["fields"]["eroded"] = field;
        self
    }

    /// Change the entry of a field in all steps.
    fn change(&mut self, field: &str, key: &str, value: Value) -> &mut Self {
        for step in self.index["steps"].as_array_mut().unwrap() {
            step["fields"][field][key] = value.clone();
        }
        self
    }

    fn regions(&mut self, regions: Vec<i32>, materials: Value) -> &mut Self {
        self.index["mesh"]["element_region"] = self.whole("regions", &[regions.len()], regions);
        self.index["mesh"]["materials"] = materials;
        self
    }

    fn open(&self) -> Arc<Opened> {
        self.try_open().unwrap()
    }

    fn try_open(&self) -> Result<Arc<Opened>, String> {
        let file = self.folder.path().join(INDEX);
        std::fs::write(file, self.index.to_string()).unwrap();
        Views::default().open(self.folder.path())
    }

    fn ask(&self, question: Value) -> Result<Series, String> {
        ask(&self.open(), &read(question))
    }

    fn facts(&self, question: Value) -> Facts {
        facts(&self.open(), &read(question)).unwrap()
    }

    /// Which analyses of the whole part the run allows by itself.
    fn possible(&self) -> Vec<Possible> {
        let nodes = json!({"nodes": [0]});
        let questions = [
            json!({"analysis": {"kind": "node_force"}, "set": nodes}),
            json!({"analysis": {"kind": "plane_force", "point": [0, 0, 0], "normal": [1, 0, 0]}}),
            json!({"analysis": {"kind": "energies"}, "set": nodes}),
        ];
        let all = questions.into_iter();
        all.flat_map(|question| self.facts(question).analyses)
            .collect()
    }
}

/// A question as the window sends it. `set` has lists in place of the rules of a selection.
fn read(mut question: Value) -> Question {
    let set = question["set"].take();
    for of in ["nodes", "elements"] {
        if let Some(numbers) = set.get(of) {
            question[of] = json!({"of": of, "changes": [{"add": {of: numbers}}]});
        }
    }
    serde_json::from_value(question).unwrap()
}

fn ask(run: &Opened, question: &Question) -> Result<Series, String> {
    ask_with(run, question, &|| false, &|_| ())
}

fn ask_with(
    run: &Opened,
    question: &Question,
    is_stopped: &(dyn Fn() -> bool + Sync),
    tell: &dyn Fn(Progress),
) -> Result<Series, String> {
    answer(run, question, &Job { is_stopped, tell })
}

/// Short words for the columns.
const KEYS: [(&str, &str); 21] = [
    ("force_x", "force on the body, x"),
    ("force_y", "force on the body, y"),
    ("force_z", "force on the body, z"),
    ("moment_x", "moment on the body, x"),
    ("moment_y", "moment on the body, y"),
    ("moment_z", "moment on the body, z"),
    ("force_size", "force on the body, size"),
    ("normal_force", "normal force, tension positive"),
    ("shear_force", "shear force, size"),
    ("bending", "bending moment, size"),
    ("torsion", "torsion, about the normal"),
    (
        "force_left_ratio",
        "the same, as a part of the forces of the elements there",
    ),
    ("kinetic_energy", "kinetic energy"),
    ("elastic_energy", "stored elastic energy"),
    ("internal_work", "internal work"),
    (
        "internal_work_change",
        "internal work: change with every second step left out",
    ),
    (
        "not_recoverable",
        "not recoverable: internal work less the change of stored energy",
    ),
    ("plastic_work", "plastic work"),
    ("external_work", "work of the forces on the chosen nodes"),
    (
        "balance",
        "balance: kinetic energy gained and internal work, less the work of the forces",
    ),
    (
        "plastic_work_change",
        "plastic work: change with every second step left out",
    ),
];

fn name_of(key: &str) -> String {
    let (key, region) = match key.split_once("_region_") {
        Some((key, region)) => (key, format!(", region {region}")),
        None => (key, String::new()),
    };
    let known = KEYS.iter().find(|(known, _)| *known == key);
    format!("{}{region}", known.expect(key).1)
}

trait Table {
    fn has(&self, key: &str) -> bool;
    fn column(&self, key: &str) -> &Column;
    fn values(&self, key: &str) -> Vec<Option<f64>>;
    fn of(&self, key: &str) -> Vec<f64>;
    fn status(&self, key: &str) -> Status;
    /// The three components in a step.
    fn vector(&self, key: &str, step: usize) -> Vector;
    fn says(&self, words: &str) -> bool;
}

impl Table for Series {
    fn has(&self, key: &str) -> bool {
        let name = name_of(key);
        self.columns.iter().any(|column| column.name == name)
    }

    fn column(&self, key: &str) -> &Column {
        let name = name_of(key);
        let found = self.columns.iter().find(|column| column.name == name);
        found.unwrap_or_else(|| panic!("no column {key}: {:?}", self.notes))
    }

    fn values(&self, key: &str) -> Vec<Option<f64>> {
        let name = self.column(key).name.clone();
        let place = self.columns.iter().position(|column| column.name == name);
        self.rows
            .iter()
            .map(|row| row.values[place.unwrap()])
            .collect()
    }

    fn of(&self, key: &str) -> Vec<f64> {
        let values = self.values(key).into_iter();
        values.map(|x| x.unwrap_or(f64::NAN)).collect()
    }

    fn status(&self, key: &str) -> Status {
        self.column(key).status.unwrap()
    }

    fn vector(&self, key: &str, step: usize) -> Vector {
        ["x", "y", "z"].map(|axis| self.of(&format!("{key}_{axis}"))[step])
    }

    fn says(&self, words: &str) -> bool {
        self.notes.iter().any(|note| note.contains(words))
    }
}

/// `within` is a part of the size of the wanted numbers.
#[track_caller]
fn near(found: &[f64], wanted: &[f64], within: f64) {
    let size = wanted.iter().fold(0., |size: f64, x| size.max(x.abs()));
    let is_near = |(a, b): (&f64, &f64)| (a - b).abs() <= within * size.max(1e-300);
    assert!(
        found.len() == wanted.len() && found.iter().zip(wanted).all(is_near),
        "{found:?} is not {wanted:?}"
    );
}

/// `NW_VIEW_RUN=<folder> NW_QUESTION=<json> cargo test --release --lib a_question_about_a_real_run --
/// --ignored --nocapture` says what a run of your own allows, and prints the answer.
#[test]
#[ignore = "needs the folder of a run"]
fn a_question_about_a_real_run() {
    let folder = std::env::var("NW_VIEW_RUN").unwrap();
    let results = Views::default().open(Path::new(&folder)).unwrap();
    let question = std::env::var("NW_QUESTION").unwrap();
    let question = read(serde_json::from_str(&question).unwrap());
    let known = facts(&results, &question).unwrap();
    for found in known.analyses {
        println!("{}: {:?}", found.name, found.missing);
    }
    println!("found: {:?}", known.found);
    for ask in known.asks {
        println!("{}", serde_json::to_string(&ask).unwrap());
    }
    let start = std::time::Instant::now();
    let table = ask(&results, &question).unwrap();
    println!("{} ms", start.elapsed().as_millis());
    println!("{}", table.csv());
}

/// `cargo test --release --lib a_million_elements -- --ignored --nocapture` says how long a step takes.
#[test]
#[ignore = "takes long and measures only"]
fn a_million_elements() {
    let block = Block::new(12, [100; 3], [1.; 3]);
    let mut run = Run::new(&block, "dynamic");
    run.index["mesh"]["materials"] = json!([{"density": 1.0, "density_unit": "kg/m^3",
        "youngs_modulus": 1.0, "modulus_unit": "Pa", "poissons_ratio": 0.3, "law": "elastic"}]);
    for _ in 0..2 {
        run.step()
            .field("stress", "Pa", block.at_points(8, |[x, ..]| vec![x; 6]))
            .field("displacement", "m", block.at_nodes(|x| x.map(|x| 0.01 * x)))
            .field("velocity", "m/s", block.at_nodes(|x| x))
            .field("acceleration", "m/s^2", block.at_nodes(|x| x));
    }
    run.change("stress", "measure", "Cauchy".into());
    let results = run.open();
    let end = block.nodes_where(|[x, ..]| x == 1.);
    for analysis in [
        json!({"kind": "plane_force", "point": [0.5, 0, 0], "normal": [1, 0, 0]}),
        json!({"kind": "node_force"}),
        json!({"kind": "energies"}),
    ] {
        let start = std::time::Instant::now();
        let question = json!({"analysis": analysis, "steps": [0, 1], "set": {"nodes": end}});
        let table = ask(&results, &read(question)).unwrap();
        let columns = table.columns.len();
        println!(
            "{} ms for 2 steps, {columns} columns: {analysis}",
            start.elapsed().as_millis()
        );
    }
    // Selections that are no front of a crack: a face, nearly the most that is looked at, and all.
    for (of, nodes) in [
        ("front", end),
        ("front", block.nodes_where(|[x, ..]| x > 0.915)),
        ("face", block.nodes_where(|_| true)),
    ] {
        let start = std::time::Instant::now();
        let count = nodes.len();
        let question = json!({"analysis": {"kind": "sharp_crack", "of": of, "rings": 6},
            "set": {"nodes": nodes}});
        let found = facts(&results, &read(question)).unwrap();
        let why = &found.analyses[0].missing[0];
        let time = start.elapsed().as_millis();
        println!("{time} ms to look at {count} nodes as a {of}: {why}");
    }
}
