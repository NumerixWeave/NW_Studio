//! An index for a finished run that has none.
//!
//! NumerixWeave wrote no index at first, but the raw files of its solvers say nearly all that one
//! needs. This module knows the files of TiFEM, TiFFT and TiPF, and recognises them by what is there. It
//! looks at names, sizes and headers. The only arrays that it reads are the types of the elements, the
//! first cells of one tensor, parts of the last step where older versions stored something else, and,
//! for a small mesh, the nodes of its elements.
//!
//! What a stress or a strain is follows from the configuration of the run and from what the solvers
//! do with it. Invariants are computed from these names, so a name is left out wherever the files
//! would allow another one, and the user is told. The same holds for materials and the rest that
//! forces and energies need.
//!
//! An index of Studio can be made again when the files of the run say more or something else now. It
//! has a sum of its own text, so that one from another program, or one that somebody has edited, is
//! never replaced.
//!
//! All files may come from anywhere: names may not lead out of the run, also not by a link. Only the mesh
//! file is also looked for below the folder in which the run was started, when the output lies in it. And
//! nothing is as large as it likes. The finished index is read by the same code as any other before
//! it is written.

mod abaqus;
mod config;
mod facts;
mod seen;
mod strain;

use serde::Serialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::index::{
    open_inside, Results, FORMAT, INDEX, MAX_INDEX, MAX_POINTS, MAX_WIDTH, VERSION,
};
use crate::elements::{Element, Rule, OWN_TABLE};
use config::Config;
use seen::Seen;
pub use seen::{is_same, Prints};
use strain::Follows;

const CONFIG: &str = "config.yaml";
const CHUNKS: &str = "_chunks";
const MANIFEST: &str = "manifest.json";
/// The steps of a grid, in newer versions.
const DUMPS: &str = "dumps_manifest.json";
/// What the manifest of a mesh and the head of a step of voxels call their format.
const MESH_FORMAT: &str = "raw-f32-le";
const VOXEL_FORMAT: &str = "raw-voxel-v1";
/// Folders below a run in which an output is looked for, and entries on the way.
const DEPTH: usize = 4;
const MOST_ENTRIES: usize = 20_000;
const MOST_STEPS: usize = 100_000;
const MOST_FIELDS: usize = 500;
/// The manifest of a mesh can hold the integration points of an element.
const MOST_JSON: u64 = 16 << 20;
const MOST_CONFIG: u64 = 4 << 20;
/// A larger mesh file is not read, nor compared with the elements of the run.
const MOST_MESH: u64 = 64 << 20;
/// Region and node numbers that are written into the index.
const MOST_NUMBERS: usize = 2_000_000;
/// Cells that tell a deformation gradient from a strain.
const SAMPLE: usize = 1000;

/// Files of one run that are written in turn have times in this order, but some drives keep them
/// only to two seconds.
const LATER: Duration = Duration::from_secs(3);

/// The fields whose numbers belong to the axes. Three numbers of any other field can as well be
/// three phases, and six some state of a material.
const VECTORS: [&str; 4] = ["displacement", "velocity", "acceleration", "combo_normal"];
const TENSORS: [&str; 4] = ["stress", "strain", "P", "F"];
const XYZ: [&str; 3] = ["x", "y", "z"];
const SIX: [&str; 6] = ["xx", "yy", "zz", "xy", "xz", "yz"];
const NINE: [&str; 9] = ["xx", "xy", "xz", "yx", "yy", "yz", "zx", "zy", "zz"];
/// Who made an index, as the index says it.
const MADE_BY: &str = "studio";
/// The start of an index of Studio. The sum of the text after it follows.
const CHECK: &str = "{\"check\":\"";

const FORMULATION: [&str; 3] = ["physics", "mechanics", "formulation"];

/// What an index would show, for the user to decide.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offer {
    pub shown: Vec<String>,
    /// What is left out or not known.
    pub missing: Vec<String>,
    /// The index goes beside the results, and not to a folder of Studio.
    pub is_beside: bool,
    /// The steps of the index that is there, when Studio may replace it.
    pub before: Option<String>,
    /// The index would differ from the one that is there.
    pub is_news: bool,
    /// Why there are no regions and node sets, where a mesh file from outside the run could give
    /// them.
    pub choose_mesh: Option<String>,
}

/// Regions and node sets from a mesh file outside the run.
#[derive(Debug, Clone, PartialEq)]
pub struct Outside {
    /// The name of the file, without its folder.
    file: String,
    /// The sum of the mesh that the file was compared with. For any other mesh they do not count.
    mesh: String,
    regions: Option<Vec<i64>>,
    region_names: BTreeMap<i64, String>,
    node_sets: BTreeMap<String, Vec<i64>>,
    /// They come from the index that is there.
    is_kept: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Mesh,
    /// In a folder for all steps.
    Chunks,
    /// Each step in a folder beside the others.
    Steps,
}

impl Kind {
    /// The folder of the steps of a grid within its output, and how their names start.
    fn steps(self) -> (&'static str, &'static str) {
        match self {
            Self::Chunks => (CHUNKS, "step_"),
            _ => ("", "t"),
        }
    }
}

/// The output in a run, by its path there.
#[derive(Debug, Clone, PartialEq)]
struct Output {
    path: String,
    kind: Kind,
}

/// Reasons, each with the first step that it holds for and how many there are.
#[derive(Default)]
struct Notes {
    all: BTreeMap<String, Option<(u64, usize)>>,
    /// Something is not complete, perhaps because it is still being copied.
    is_partial: bool,
}

impl Notes {
    fn add(&mut self, text: impl Into<String>) {
        self.all.entry(text.into()).or_default();
    }

    fn add_in(&mut self, step: u64, text: impl Into<String>) {
        let known = self.all.entry(text.into()).or_default();
        *known = Some(known.map_or((step, 1), |(first, count)| (first, count + 1)));
    }

    fn list(self) -> Vec<String> {
        let words = |(text, steps): (String, Option<(u64, usize)>)| match steps {
            None => format!("{text}."),
            Some((step, 1)) => format!("{text} (step {step})."),
            Some((step, count)) => format!("{text} (step {step} and {} more).", count - 1),
        };
        self.all.into_iter().map(words).collect()
    }
}

/// An array of the run, as it goes into the index.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    file: String,
    dtype: String,
    shape: Vec<usize>,
    at: &'static str,
    components: &'static [&'static str],
    quantity: Option<&'static str>,
    measure: Option<&'static str>,
    shear: Option<&'static str>,
}

impl Entry {
    /// The axes that say where a value is.
    fn leading(at: &str) -> usize {
        match at {
            "point" => 2,
            "cell" => 3,
            _ => 1,
        }
    }

    fn is_like(&self, other: &Self) -> bool {
        let same = |entry: &Self| Self {
            file: String::new(),
            dtype: String::new(),
            ..entry.clone()
        };
        same(self) == same(other)
    }

    fn is_real(&self) -> bool {
        self.dtype.starts_with("float")
    }

    fn value(&self, prefix: &str) -> Value {
        let mut value = json!({
            "file": format!("{prefix}{}", self.file),
            "dtype": self.dtype,
            "shape": self.shape,
            "at": self.at,
        });
        if !self.components.is_empty() {
            value["components"] = json!(self.components);
        }
        let words = [
            ("quantity", self.quantity),
            ("measure", self.measure),
            ("shear", self.shear),
        ];
        for (key, word) in words {
            if let Some(word) = word {
                value[key] = json!(word);
            }
        }
        value
    }

    fn words(&self, name: &str) -> String {
        let shear = self.shear.map(|kind| format!("{kind} shear"));
        let mut about: Vec<String> = (self.measure.map(String::from).into_iter())
            .chain(shear)
            .collect();
        if self.quantity == Some("eroded") {
            about.push("which elements are gone".into());
        }
        match about.is_empty() {
            true => name.into(),
            false => format!("{name} ({})", about.join(", ")),
        }
    }
}

struct Step {
    number: u64,
    time: Option<f64>,
    fields: BTreeMap<String, Entry>,
}

/// The files of one output. Every name goes through [`open_inside`].
struct Files<'a> {
    /// Its own links have been followed.
    run: &'a Path,
    output: &'a str,
    /// Somebody still waits for the answer.
    is_wanted: &'a dyn Fn() -> bool,
}

/// For work that the user has asked for by a click.
pub const WANTED: &dyn Fn() -> bool = &|| true;

fn joined(folder: &str, name: &str) -> String {
    match folder {
        "" => name.into(),
        _ => format!("{folder}/{name}"),
    }
}

/// The start of a file in a run; `None` where it is longer than `most` or not a plain file inside.
fn read_whole(run: &Path, name: &str, most: u64) -> Option<Vec<u8>> {
    read_most(open_inside(run, name)?, most)
}

fn read_most(file: File, most: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(most + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= most).then_some(bytes)
}

fn read_json(run: &Path, name: &str) -> Option<Map<String, Value>> {
    serde_json::from_slice(&read_whole(run, name, MOST_JSON)?).ok()
}

/// The names in a folder of a run, sorted, without anything that is a link.
fn folders_in(run: &Path, folder: &str, seen: &mut usize) -> Vec<String> {
    let real = run.join(folder).canonicalize();
    let Some(real) = real.ok().filter(|path| path.starts_with(run)) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in std::fs::read_dir(real).into_iter().flatten().flatten() {
        *seen += 1;
        if *seen > MOST_ENTRIES.max(MOST_STEPS) {
            break;
        }
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            names.extend(entry.file_name().into_string());
        }
    }
    names.sort_unstable();
    names
}

fn has_number(name: &str, start: &str) -> bool {
    let digits = name.strip_prefix(start).unwrap_or_default();
    !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit())
}

fn size(value: Option<&Value>) -> Option<usize> {
    usize::try_from(value?.as_u64()?).ok()
}

/// The shape and the number type of a field in the head of a step.
fn shape_of(record: &Value) -> Option<(Vec<usize>, &str)> {
    let shape = record.get("shape")?.as_array()?;
    if shape.len() > 8 {
        return None;
    }
    let shape: Option<Vec<usize>> = shape.iter().map(|n| size(Some(n))).collect();
    Some((shape?, record.get("dtype")?.as_str()?))
}

fn bytes_of(dtype: &str, shape: &[usize]) -> Option<u64> {
    let one = match dtype {
        "int8" | "uint8" => 1_usize,
        "float32" | "int32" => 4,
        "float64" | "int64" => 8,
        _ => return None,
    };
    let all = shape.iter().try_fold(one, |all, n| all.checked_mul(*n))?;
    u64::try_from(all).ok()
}

/// What kind of output is right in this folder of a run.
fn kind_of(run: &Path, folder: &str, below: &[String]) -> Option<Kind> {
    let format = |name: &str| {
        let head = read_json(run, &joined(folder, name))?;
        head.get("format")?.as_str().map(String::from)
    };
    if format(MANIFEST).as_deref() == Some(MESH_FORMAT) {
        return Some(Kind::Mesh);
    }
    if below.iter().any(|name| name == CHUNKS) {
        let steps = folders_in(run, &joined(folder, CHUNKS), &mut 0);
        let is_step = |name: &String| {
            let head = format!("{CHUNKS}/{name}/meta.json");
            has_number(name, "step_") && open_inside(run, &joined(folder, &head)).is_some()
        };
        if steps.iter().any(is_step) {
            return Some(Kind::Chunks);
        }
    }
    let first = below.iter().find(|name| has_number(name, "t"))?;
    let is_voxels = format(&format!("{first}/meta.json")).as_deref() == Some(VOXEL_FORMAT);
    is_voxels.then_some(Kind::Steps)
}

/// The outputs in a folder and up to `depth` folders below. Nothing below an output is looked at.
fn outputs(run: &Path, depth: usize) -> Vec<Output> {
    let mut found = Vec::new();
    let mut pending = vec![(String::new(), 0)];
    let mut seen = 0;
    while let Some((folder, level)) = pending.pop() {
        let below = folders_in(run, &folder, &mut seen);
        if let Some(kind) = kind_of(run, &folder, &below) {
            found.push(Output { path: folder, kind });
            continue;
        }
        if level < depth && seen <= MOST_ENTRIES {
            let is_other = |name: &&String| {
                !["runtime-home", ".git", "node_modules"].contains(&name.as_str())
                    && !has_number(name, "step_")
            };
            let next = below.iter().filter(is_other).rev();
            pending.extend(next.map(|name| (joined(&folder, name), level + 1)));
        }
    }
    found
}

/// Whether a folder has, not far below, an output that this module knows.
pub fn is_known(run: &Path, depth: usize) -> bool {
    run.canonicalize()
        .is_ok_and(|run| !outputs(&run, depth.min(DEPTH)).is_empty())
}

fn the_output(run: &Path) -> Result<Output, String> {
    let mut all = outputs(run, DEPTH);
    let is_piece = |output: &Output| {
        let name = output.path.rsplit('/').next().unwrap_or_default();
        has_number(name, "rank")
            || open_inside(run, &joined(&output.path, "partition.npz")).is_some()
    };
    if all.iter().any(is_piece) {
        return Err(
            "This run was computed in several pieces, and Studio cannot put them together.".into(),
        );
    }
    match all.len() {
        0 => Err("Studio knows no results in this run that it could show.".into()),
        1 => Ok(all.remove(0)),
        _ => Err(format!(
            "This run has several outputs: {}. Add the folder of one of them as a run of its own.",
            (all.iter().take(5))
                .map(|output| output.path.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Where a configuration may be: beside the output or in a folder above it, up to that of the run.
fn configs(output: &str) -> Vec<String> {
    let mut folder = output;
    let mut names = vec![joined(folder, CONFIG)];
    while !folder.is_empty() {
        folder = folder.rsplit_once('/').map_or("", |(above, _)| above);
        names.push(joined(folder, CONFIG));
    }
    names
}

/// The nearest configuration, and its folder.
fn config_of(run: &Path, output: &str) -> (Config, String) {
    let mut names = configs(output).into_iter();
    let found = names.find_map(|name| Some((read_whole(run, &name, MOST_CONFIG)?, name)));
    let Some((bytes, name)) = found else {
        return (Config::default(), String::new());
    };
    let folder = name.rsplit_once('/').map_or("", |(folder, _)| folder);
    let config = String::from_utf8(bytes).map(|text| Config::read(&text));
    (config.unwrap_or_default(), folder.into())
}

/// Plain numbers in the bytes of an array.
fn numbers_of(dtype: &str, bytes: &[u8]) -> Vec<f64> {
    match dtype {
        "float32" => (bytes.chunks_exact(4))
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()).into())
            .collect(),
        "int32" => (bytes.chunks_exact(4))
            .map(|b| i32::from_le_bytes(b.try_into().unwrap()).into())
            .collect(),
        "float64" => (bytes.chunks_exact(8))
            .map(|b| f64::from_le_bytes(b.try_into().unwrap()))
            .collect(),
        _ => Vec::new(),
    }
}

const NOT_WHOLE: &str = "its file is missing or not complete";

impl Files<'_> {
    fn json(&self, name: &str) -> Option<Map<String, Value>> {
        read_json(self.run, &joined(self.output, name))
    }

    /// The file is there and has this length.
    fn is_whole(&self, name: &str, length: Option<u64>) -> bool {
        let file = open_inside(self.run, &joined(self.output, name));
        let found = file.and_then(|file| file.metadata().ok()).map(|m| m.len());
        length.is_some() && found == length
    }

    /// The field has no number but zero in the last step that has it. `None` without such a step.
    fn is_zero(&self, steps: &[Step], name: &str) -> Option<bool> {
        let entry = steps.iter().rev().find_map(|step| step.fields.get(name))?;
        let mut file = open_inside(self.run, &joined(self.output, &entry.file))?;
        let mut bytes = vec![0; 1 << 20];
        loop {
            match file.read(&mut bytes).ok()? {
                0 => return Some(true),
                // The sign of a zero is in the last byte of a number.
                count if bytes[..count].iter().any(|byte| byte & 0x7f != 0) => return Some(false),
                _ => {}
            }
        }
    }

    fn written(&self, name: &str) -> Option<SystemTime> {
        let file = open_inside(self.run, &joined(self.output, name))?;
        file.metadata().ok()?.modified().ok()
    }

    /// The fields of the steps in these folders. `place` says where a field belongs.
    fn steps(
        &self,
        folders: Vec<(u64, String)>,
        place: impl Fn(&Value, &[usize]) -> Option<&'static str>,
        notes: &mut Notes,
    ) -> Result<Vec<Step>, String> {
        let mut steps: Vec<Step> = Vec::new();
        for (number, folder) in folders {
            if !(self.is_wanted)() {
                return Err("Another run was selected.".into());
            }
            let head = self.json(&format!("{folder}/meta.json"));
            let head = head.filter(|head| head.get("step").and_then(Value::as_u64) == Some(number));
            let Some((head, records)) = head
                .as_ref()
                .and_then(|head| Some((head, head.get("fields")?.as_object()?)))
            else {
                notes.is_partial = true;
                notes.add_in(
                    number,
                    "A step is left out, because its meta.json is missing or damaged",
                );
                continue;
            };
            if head.get("codec").is_some_and(|codec| !codec.is_null()) {
                notes.add_in(
                    number,
                    "A step is left out, because its fields are compressed",
                );
                continue;
            }
            let mut fields = BTreeMap::new();
            for (name, record) in records.iter().take(MOST_FIELDS) {
                match self.entry(&folder, name, record, &place) {
                    Ok(entry) => {
                        fields.insert(name.clone(), entry);
                    }
                    Err(why) => {
                        notes.is_partial |= why == NOT_WHOLE;
                        let name: String = name.chars().take(60).collect();
                        notes.add_in(number, format!("{name} is left out: {why}"));
                    }
                }
            }
            let time = head.get("time").and_then(Value::as_f64);
            steps.push(Step {
                number,
                time: time.filter(|time| time.is_finite()),
                fields,
            });
        }
        // A name must mean the same in all steps. The last step decides.
        let mut meaning: BTreeMap<String, Entry> = BTreeMap::new();
        for step in steps.iter_mut().rev() {
            let number = step.number;
            step.fields.retain(|name, entry| {
                let is_like = (meaning.entry(name.clone()))
                    .or_insert_with(|| entry.clone())
                    .is_like(entry);
                if !is_like {
                    let text = format!("{name} is left out where it differs from the last step");
                    notes.add_in(number, text);
                }
                is_like
            });
        }
        Ok(steps)
    }

    fn entry(
        &self,
        folder: &str,
        name: &str,
        record: &Value,
        place: &impl Fn(&Value, &[usize]) -> Option<&'static str>,
    ) -> Result<Entry, &'static str> {
        if name.is_empty() || name.len() > 200 || name.contains(['/', '\\', '\0']) {
            return Err("its name is not that of a file");
        }
        let (shape, dtype) = shape_of(record).ok_or("its shape is damaged")?;
        let length = bytes_of(dtype, &shape).ok_or("Studio cannot read its type of numbers")?;
        let at = place(record, &shape).ok_or("its shape does not tell where it belongs")?;
        let file = format!("{folder}/{name}.bin");
        if length == 0 || !self.is_whole(&file, Some(length)) {
            return Err(NOT_WHOLE);
        }
        let rest = shape
            .get(Entry::leading(at)..)
            .ok_or("its shape is damaged")?;
        let width = rest.iter().try_fold(1_usize, |all, n| all.checked_mul(*n));
        if width.is_none_or(|n| n > MAX_WIDTH) || (at == "point" && shape[1] > MAX_POINTS) {
            return Err("it has too many numbers at one place");
        }
        let components: &[&str] = match rest {
            [3] if VECTORS.contains(&name) => &XYZ,
            [3, 3] if TENSORS.contains(&name) => &NINE,
            [6] if at != "cell" && TENSORS.contains(&name) => &SIX,
            _ => &[],
        };
        Ok(Entry {
            file,
            dtype: dtype.into(),
            shape,
            at,
            components,
            quantity: None,
            measure: None,
            shear: None,
        })
    }
}

/// Change a field in all steps that have it.
fn each(steps: &mut [Step], name: &str, mut change: impl FnMut(&mut Entry)) {
    for step in steps {
        if let Some(entry) = step.fields.get_mut(name) {
            change(entry);
        }
    }
}

fn first<'a>(steps: &'a [Step], name: &str) -> Option<&'a Entry> {
    steps.iter().find_map(|step| step.fields.get(name))
}

struct Size {
    vtk_type: u8,
    nodes: usize,
    /// Elements, and the nodes of each.
    cells: [usize; 2],
}

fn damaged() -> String {
    "The manifest.json of this run is damaged.".into()
}

/// The size of the mesh of TiFEM, whose files are there and complete.
fn size_of(files: &Files, head: &Map<String, Value>) -> Result<Size, String> {
    if head.get("mesh_written") != Some(&Value::Bool(true)) {
        return Err("This run wrote no mesh.".into());
    }
    let number = |key: &str| size(head.get(key)).ok_or_else(damaged);
    let (nodes, elements, each_has) = (number("Np")?, number("Ne")?, number("nverts")?);
    let type_of_all = one_type(files, elements)?;
    let known = Element::of(type_of_all).map(|element| element.nodes.len());
    if known != Some(each_has) {
        return Err(format!(
            "Studio cannot show elements of the VTK type {type_of_all} with {each_has} nodes."
        ));
    }
    let (points, cells) = ([nodes, 3], [elements, each_has]);
    if !files.is_whole("X0.bin", bytes_of("float32", &points))
        || !files.is_whole("conn.bin", bytes_of("int32", &cells))
    {
        return Err("The files of the mesh are missing or not complete.".into());
    }
    Ok(Size {
        vtk_type: type_of_all,
        nodes,
        cells,
    })
}

/// The mesh and the steps of TiFEM.
fn mesh(
    files: &Files,
    config: &(Config, String),
    outside: Option<&Outside>,
    notes: &mut Notes,
) -> Result<Made, String> {
    let head = files.json(MANIFEST).ok_or_else(damaged)?;
    let whole = size_of(files, &head)?;
    let (type_of_all, nodes, cells) = (whole.vtk_type, whole.nodes, whole.cells);
    let (elements, points) = (cells[0], [nodes, 3]);
    let count = size(head.get("nGP"));
    let place = |record: &Value, shape: &[usize]| {
        let at = shape.first().copied();
        // Older dumps do not say where a field is. Then the shape must leave one answer.
        let has_points = shape.len() > 1 && shape.get(1).copied() == count;
        let by_shape = match (at == Some(nodes), at == Some(elements)) {
            (true, false) => Some("node"),
            (false, true) if has_points => Some("point"),
            (false, true) => Some("element"),
            _ => None,
        };
        match record.get("location").and_then(Value::as_str) {
            Some("node") => (at == Some(nodes)).then_some("node"),
            Some("element") => (at == Some(elements)).then_some("element"),
            Some("point") => (at == Some(elements) && shape.len() > 1).then_some("point"),
            _ => by_shape,
        }
    };
    let numbers = head.get("steps").and_then(Value::as_array);
    let numbers: Option<BTreeSet<u64>> = (numbers.ok_or_else(damaged)?.iter())
        .map(Value::as_u64)
        .collect();
    let numbers = numbers.ok_or_else(damaged)?;
    if numbers.len() > MOST_STEPS {
        return Err("This run has too many steps.".into());
    }
    let folders = numbers
        .into_iter()
        .map(|step| (step, format!("step_{step:06}")))
        .collect::<Vec<_>>();
    // Written since a version in which all routes are as described at `measures`.
    let says_where = folders.last().is_some_and(|(_, folder)| {
        let head = files
            .json(&format!("{folder}/meta.json"))
            .unwrap_or_default();
        let fields = head.get("fields").and_then(Value::as_object);
        fields.is_some_and(|fields| fields.values().any(|field| field.get("location").is_some()))
    });
    let mut steps = files.steps(folders, place, notes)?;
    let is_late = says_where || is_late(&config.0);
    let follows = match is_late {
        true => Follows {
            small: true,
            green: true,
        },
        false => strain::follows(files, &whole, &steps),
    };
    let measures = measures(&config.0, says_where, follows, notes);
    if follows.small || follows.green {
        name_tensors(&mut steps, measures);
    } else {
        let is_still = files.is_zero(&steps, "displacement") != Some(false);
        if !is_still && files.is_zero(&steps, "strain") == Some(true) {
            steps.iter_mut().for_each(|step| {
                step.fields.remove("strain");
            });
            notes.add("strain is left out: it holds only zeros, although nodes have moved");
        }
        if ["stress", "strain"]
            .iter()
            .any(|name| first(&steps, name).is_some())
        {
            notes.add("stress and strain are shown by their components only, and may be wrong: the first versions of TiFEM added up those of all steps for some materials, and nothing in this run shows that a later one computed it");
        }
    }
    name_eroded(&mut steps);
    name_motion(&mut steps, &config.0);

    let quadrature = head.get("quadrature").filter(|table| !table.is_null());
    let mut entry =
        json!({"vtk_type": type_of_all, "file": "conn.bin", "dtype": "int32", "shape": cells});
    if let Some(count) = count {
        let has_table = quadrature.is_some()
            || (config.0.text(&["mesh", "table_element"])).is_some_and(|name| !is_none(name));
        let is_sure = says_where || config.0.has(&["mesh", "element_type"]);
        let order = match quadrature.map(|table| table_order(type_of_all, count, table)) {
            Some(order) => order,
            None if has_table || !is_sure => None,
            None => Rule::name_of(type_of_all, count, None),
        };
        if let Some(order) = order {
            entry["point_order"] = json!(order);
        } else if has_table {
            // Without a name a reader would take the points for the usual ones.
            entry["point_order"] = json!(OWN_TABLE);
            notes.add("The elements have integration points of their own, so there are no recovered values, and the means are not weighted by volume");
        } else if Rule::name_of(type_of_all, count, None).is_some() {
            notes.add("The order of the integration points is not written down; the usual one of TiFEM is taken");
        }
        let formulation = facts::formulation(&config.0, type_of_all, count, says_where);
        if let Some(formulation) = formulation.filter(|_| quadrature.is_none()) {
            entry["formulation"] = formulation;
        }
    }
    let mut shape = Map::new();
    let points = json!({"file": "X0.bin", "dtype": "float32", "shape": points});
    shape.insert("points".into(), points);
    shape.insert("cells".into(), json!([entry]));
    if let Some(factor) = scale_factor_in(&config.0) {
        shape.insert("scale_factor".into(), json!(factor));
        notes.add(format!(
            "The places of the nodes are those of the mesh file times {factor}, the scale_factor of \
             config.yaml, so their unit can be another one than that of the file"
        ));
    }
    let mut shown = vec![format!("{elements} elements with {nodes} nodes")];
    let stored = Stored::read(files, &whole);
    let (mut sets_from, mut choose_mesh) = (None, None);
    let known = stored.as_ref().zip(outside);
    let outside = known
        .filter(|(stored, outside)| stored.sum() == outside.mesh)
        .map(|(_, outside)| outside);
    let found = match outside {
        Some(outside) => {
            sets_from = Some(json!({"file": outside.file, "mesh": outside.mesh}));
            let from = format!("the mesh file {}", outside.file);
            let regions = outside.regions.clone();
            let named = (regions, outside.region_names.clone());
            Ok((named, outside.node_sets.clone(), from))
        }
        None => sets_of(files, config, &whole, stored.as_ref()).map(|sets| {
            let regions = (sets.regions, sets.region_names);
            (regions, sets.node_sets, "the mesh file".into())
        }),
    };
    let own = found
        .as_ref()
        .ok()
        .and_then(|((regions, _), ..)| regions.as_ref());
    let own: Option<BTreeSet<i64>> = own.map(|regions| regions.iter().copied().collect());
    let materials = facts::materials(&config.0, own.as_ref());
    if !materials.is_empty() {
        shown.push(match materials.len() {
            1 => "the constants of a material, from config.yaml".into(),
            count => format!("the constants of the materials of {count} regions, from config.yaml"),
        });
        shape.insert("materials".into(), json!(materials));
    }
    let analysis = facts::analysis(&config.0);
    shown.extend(analysis.map(|kind| format!("a {kind} run, by config.yaml")));
    let mut region_names = BTreeMap::new();
    match found {
        Ok(((regions, names), node_sets, from)) => {
            region_names = names;
            let list = |numbers: &Vec<i64>| json!({"dtype": "int64", "shape": [numbers.len()], "numbers": numbers});
            match &regions {
                Some(regions) => {
                    let count = regions.iter().collect::<BTreeSet<_>>().len();
                    shown.push(format!("{count} regions, from {from}"));
                    shape.insert("element_region".into(), list(regions));
                }
                None => notes.add("Regions: the element sets of the mesh file do not give each element one region"),
            }
            if !node_sets.is_empty() {
                shown.push(format!("{} node sets, from {from}", node_sets.len()));
                let sets = (node_sets.iter()).map(|(name, rows)| (name.clone(), list(rows)));
                shape.insert("node_sets".into(), sets.collect());
            }
        }
        Err(why) => {
            notes.add(format!("Regions and node sets: {why}"));
            if stored.is_some() {
                choose_mesh = Some(format!(
                    "There are no regions and node sets, because {why}."
                ));
            }
        }
    }
    if outside.is_some_and(|outside| !outside.is_kept) {
        choose_mesh = Some("Another mesh file can be chosen.".into());
    }
    Ok(Made {
        shape: ("mesh", Value::Object(shape)),
        analysis,
        region_names,
        steps,
        shown,
        sets_from,
        choose_mesh,
    })
}

fn is_none(value: &str) -> bool {
    matches!(value, "" | "~" | "null" | "Null" | "NULL")
}

/// VTK's number for the type of all elements. The file has one byte for each.
fn one_type(files: &Files, elements: usize) -> Result<u8, String> {
    let missing = || "The file types.bin of the mesh is missing or not complete.".to_string();
    let length = u64::try_from(elements).ok();
    if elements == 0 || !files.is_whole("types.bin", length) {
        return Err(missing());
    }
    let mut file =
        open_inside(files.run, &joined(files.output, "types.bin")).ok_or_else(missing)?;
    let mut bytes = vec![0; 1 << 20];
    let mut known = None;
    loop {
        let count = file.read(&mut bytes).map_err(|_| missing())?;
        if count == 0 {
            return known.ok_or_else(missing);
        }
        let kind = *known.get_or_insert(bytes[0]);
        if bytes[..count].iter().any(|other| *other != kind) {
            return Err("The mesh mixes types of elements, which older runs do not store in a way that Studio reads.".into());
        }
    }
}

/// The name of the order of the points in a table that the run carries, where they are known ones.
///
/// The table has the shape functions of the nodes in the order of the connectivity. They say where a
/// point lies between the nodes that the file lists, so they go before the coordinates of the points,
/// which belong to the axes of the table. For wedges written in the older order of nodes of VTK the
/// two differ.
fn table_order(vtk_type: u8, count: usize, table: &Value) -> Option<&'static str> {
    let rows = |key: &str| -> Option<Vec<Vec<f64>>> {
        let numbers = |row: &Value| row.as_array()?.iter().map(Value::as_f64).collect();
        table.get(key)?.as_array()?.iter().map(numbers).collect()
    };
    let is_near = |a: &[f64], b: &[f64]| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9)
    };
    let element = Element::of(vtk_type)?;
    let has_shapes = table.get("N").is_some_and(|shapes| !shapes.is_null());
    let (key, places) = if has_shapes {
        ("N", rows("N")?)
    } else {
        ("points", rows("points")?)
    };
    let weights = match table.get("weights").filter(|weights| !weights.is_null()) {
        Some(weights) => Some(rows_of_one(weights)?),
        None => None,
    };
    let is_it = |rule: &Rule| {
        let of_point = |point: &crate::elements::Point| match key {
            "N" => element.shape(point.at),
            _ => point.at.to_vec(),
        };
        let own: Vec<f64> = rule.points.iter().map(|point| point.weight).collect();
        rule.points.len() == places.len()
            && (rule.points.iter().zip(&places)).all(|(point, row)| is_near(&of_point(point), row))
            && weights
                .as_ref()
                .is_none_or(|weights| is_near(&own, weights))
    };
    let mut named = Rule::names(vtk_type, count);
    named.find(|name| Rule::of(vtk_type, count, Some(name)).is_some_and(|rule| is_it(&rule)))
}

fn rows_of_one(numbers: &Value) -> Option<Vec<f64>> {
    numbers.as_array()?.iter().map(Value::as_f64).collect()
}

type Measures = (Option<&'static str>, Option<&'static str>);

/// The configuration has a key that the first versions of TiFEM would have refused.
fn is_late(config: &Config) -> bool {
    let keys = [
        &["physics", "mechanics", "tl_tangent"][..],
        &["mesh", "volumetric"],
        &["mesh", "integration"],
    ];
    keys.iter().any(|key| config.has(key))
}

/// Which stress and which strain TiFEM stored.
///
/// With small strain it stores the stress of the small strain and the whole small strain; in the total
/// Lagrangian form the Cauchy stress and the strain after Green and Lagrange, whatever the material.
/// That was not always so. The first versions used small strain for some materials although the
/// configuration asked for the other form, and porous materials did the reverse. So the
/// configuration counts only with something that these versions did not write: the place of a field in
/// `meta.json`, or for the total Lagrangian form a key that they would have refused. For small strain
/// the numbers must follow from the displacements, see [`strain`].
fn measures(config: &Config, says_where: bool, follows: Follows, notes: &mut Notes) -> Measures {
    let formulation = config.text(&FORMULATION);
    let knows_tangent = config.has(&["physics", "mechanics", "tl_tangent"]);
    let why = match formulation {
        Some("small_strain") if says_where || (follows.small && !config.mentions("gtn")) => {
            return (Some("small strain"), Some("small strain"));
        }
        Some("total_lagrangian") if says_where || knows_tangent => {
            // The strain is then that of a changed deformation gradient.
            let volumetric = config.text(&["mesh", "volumetric"]);
            if volumetric.is_some_and(|kind| kind != "standard") {
                notes.add("Which strain it is stays open, because its volume part was averaged over the element");
                return (Some("Cauchy"), None);
            }
            return (Some("Cauchy"), Some("Green-Lagrange"));
        }
        Some("small_strain" | "total_lagrangian") => {
            "the version that ran may have treated the configuration in another way"
        }
        _ if config.0.is_some() => {
            "config.yaml does not say, where Studio can read it, whether it was computed with small strain"
        }
        _ => "no saved configuration says whether it was computed with small strain",
    };
    notes.add(format!(
        "Which stress and which strain it is stays open: {why}"
    ));
    (None, None)
}

fn is_six(entry: &Entry) -> bool {
    entry.at == "point" && entry.components == SIX && entry.is_real()
}

/// TiFEM keeps stresses and strains as symmetric tensors, the shear of a strain as half the change
/// of the angle, in all versions and forms.
fn name_tensors(steps: &mut [Step], (of_stress, of_strain): Measures) {
    each(steps, "stress", |entry| {
        if is_six(entry) {
            (entry.quantity, entry.measure) = (Some("stress"), of_stress);
        }
    });
    each(steps, "strain", |entry| {
        if is_six(entry) {
            (entry.quantity, entry.measure) = (Some("strain"), of_strain);
            entry.shear = Some("tensor");
        }
    });
}

/// The fields that TiFEM has always written under these names. It writes no forces of the elements and
/// no masses. A porous material has the plastic strain of its matrix as `peeq`, and a law of the user
/// can mean anything by it.
fn name_motion(steps: &mut [Step], config: &Config) {
    for name in ["displacement", "velocity", "acceleration"] {
        each(steps, name, |entry| {
            if entry.at == "node" && entry.components == XYZ && entry.is_real() {
                entry.quantity = Some(name);
            }
        });
    }
    let is_usual =
        config.has(&["materials"]) && !config.mentions("gtn") && !config.mentions("law:");
    each(steps, "peeq", |entry| {
        if is_usual && entry.at == "point" && entry.shape.len() == 2 && entry.is_real() {
            entry.quantity = Some("equivalent_plastic_strain");
        }
    });
}

/// Whole elements, or single integration points. A run can have both, an index only one.
fn name_eroded(steps: &mut [Step]) {
    let is_mark = |entry: &Entry| {
        !entry.is_real() && entry.shape.len() == Entry::leading(entry.at) && entry.at != "node"
    };
    let names = ["eroded", "is_vanished"];
    let name = names
        .into_iter()
        .find(|name| first(steps, name).is_some_and(is_mark));
    if let Some(name) = name {
        each(steps, name, |entry| entry.quantity = Some("eroded"));
    }
}

/// The mesh as the run stored it.
struct Stored {
    points: Vec<u8>,
    cells: Vec<u8>,
}

impl Stored {
    /// `None` for a mesh that is too large to compare it with a file.
    fn read(files: &Files, size: &Size) -> Option<Self> {
        let whole = |name: &str, length: Option<u64>| {
            let length = length.filter(|n| *n <= MOST_MESH)?;
            read_whole(files.run, &joined(files.output, name), length)
        };
        Some(Self {
            points: whole("X0.bin", bytes_of("float32", &[size.nodes, 3]))?,
            cells: whole("conn.bin", bytes_of("int32", &size.cells))?,
        })
    }

    fn sum(&self) -> String {
        let all = Sha256::new().chain_update(&self.points);
        format!("{:x}", all.chain_update(&self.cells).finalize())
    }

    /// The elements have the same nodes. TiFEM writes the order of the file, but before 26 December
    /// 2026 it wrote wedges in the older order of VTK, which goes round each triangle the other way.
    fn joins(&self, connectivity: &[i32], nodes_each: usize) -> bool {
        let is_in_order = |order: &[usize]| {
            let elements = connectivity.chunks_exact(nodes_each);
            let nodes = elements.flat_map(|element| order.iter().map(|place| element[*place]));
            nodes
                .flat_map(i32::to_le_bytes)
                .eq(self.cells.iter().copied())
        };
        let as_in_file: Vec<usize> = (0..nodes_each).collect();
        is_in_order(&as_in_file) || (nodes_each == 6 && is_in_order(&[0, 2, 1, 3, 5, 4]))
    }

    /// The nodes are at the same places. TiFEM multiplies those of the file by `factor` and stores
    /// 32 bits of each number. An error in the last of these bits grows with the size of the mesh.
    fn is_at(&self, nodes: &[[f64; 3]], factor: f64) -> bool {
        let wanted = || nodes.iter().flatten().map(|x| x * factor);
        let largest = wanted().fold(0.0, |most: f64, x| most.max(x.abs()));
        let most = 2.0 * f64::from(f32::EPSILON) * largest;
        let stored = self.points.chunks_exact(4);
        stored.len() == nodes.len() * 3
            && (stored.zip(wanted())).all(|(bytes, wanted)| {
                let stored = f32::from_le_bytes(bytes.try_into().unwrap());
                (f64::from(stored) - wanted).abs() <= most
            })
    }
}

const TOO_LARGE: &str = "the mesh is too large to compare it with its file";

/// The mesh file of the configuration: its whole name, and that without the folders.
fn mesh_file(config: &Config) -> Option<(&str, &str)> {
    let named = config.text(&["mesh", "file"]).filter(|x| !is_none(x))?;
    Some((named, named.rsplit(['/', '\\']).next()?))
}

/// Where the mesh file may be in the run.
fn mesh_places((config, folder): &(Config, String)) -> Vec<String> {
    let Some((named, base)) = mesh_file(config) else {
        return Vec::new();
    };
    // A run from elsewhere names a file of that computer. Only the name counts then.
    let is_below = (Path::new(named).components()).all(|part| matches!(part, Component::Normal(_)));
    let places = [is_below.then_some(named), Some(base)];
    let places = places.into_iter().flatten();
    places.map(|name| joined(folder, name)).collect()
}

/// The folder in which a run was started that names its output relative to it: that above the output,
/// when the output still lies there under that name.
fn started_in(output: &Path, config: &Config) -> Option<PathBuf> {
    let named = Path::new(config.text(&["output", "directory"])?);
    let mut parts = named.components().filter(|part| *part != Component::CurDir);
    if !parts
        .clone()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let named: PathBuf = parts.by_ref().collect();
    // Nothing is looked for in the root of a drive.
    let start = output.ancestors().nth(named.components().count())?;
    (output.ends_with(&named) && start.parent().is_some()).then(|| start.to_path_buf())
}

/// What the solver multiplied the coordinates of its mesh file by.
fn scale_factor_in(config: &Config) -> Option<f64> {
    let factor = config.number(&["mesh", "scale_factor"]);
    factor.filter(|x| x.is_finite() && *x > 0. && *x != 1.)
}

/// The same for results with an index that does not say it, such as that of a solver. The configuration
/// lies beside them, or in a folder above and names them as its output.
pub fn scale_factor(results: &Path) -> Option<f64> {
    let results = results.canonicalize().ok()?;
    results.ancestors().take(DEPTH).find_map(|folder| {
        let text = read_whole(folder, CONFIG, MOST_CONFIG)?;
        let config = Config::read(&String::from_utf8(text).ok()?);
        let is_of_them = || started_in(&results, &config).is_some_and(|start| start == folder);
        (folder == results || is_of_them()).then(|| scale_factor_in(&config))
    })?
}

/// The sets of the mesh file that lies in the run, or where the run was started. An error says why there are
/// none.
fn sets_of(
    files: &Files,
    config: &(Config, String),
    size: &Size,
    stored: Option<&Stored>,
) -> Result<abaqus::Sets, String> {
    let (named, base) = mesh_file(&config.0).ok_or(match config.0 .0 {
        None => "no saved configuration names the mesh file",
        Some(_) => "config.yaml names no mesh file that Studio can read there",
    })?;
    let mut places = mesh_places(config).into_iter();
    let inside = places.find_map(|name| open_inside(files.run, &name));
    let output = files.run.join(files.output);
    let beside = || open_inside(&started_in(&output, &config.0)?, named);
    let file = inside.or_else(beside).ok_or_else(|| {
        let base: String = base.chars().filter(|c| !c.is_control()).take(100).collect();
        format!("the mesh file {base} is not in the folder of the run")
    })?;
    if !base.to_lowercase().ends_with(".inp") {
        return Err("Studio takes them from Abaqus input files only".into());
    }
    let stored = stored.ok_or(TOO_LARGE)?;
    let text = read_most(file, MOST_MESH).ok_or(TOO_LARGE)?;
    same_mesh(&text, &config.0, size, stored)
}

/// The sets in the text of a mesh file, when it has the mesh of the run.
fn same_mesh(
    text: &[u8],
    config: &Config,
    size: &Size,
    stored: &Stored,
) -> Result<abaqus::Sets, String> {
    let sets = abaqus::read(&String::from_utf8_lossy(text))
        .ok_or("the mesh file is written in a way that Studio does not follow")?;
    let another = "the mesh file has another mesh than the run";
    let cells = [sets.connectivity.len() / sets.nodes_each, sets.nodes_each];
    if sets.nodes.len() != size.nodes || cells != size.cells {
        let words = |nodes: usize, [count, each]: [usize; 2]| {
            format!("{nodes} nodes and {count} elements with {each} nodes each")
        };
        return Err(format!(
            "{another}: {}, and the run has {}",
            words(sets.nodes.len(), cells),
            words(size.nodes, size.cells)
        ));
    }
    if !stored.joins(&sets.connectivity, sets.nodes_each) {
        return Err(format!("{another}: its elements join other nodes"));
    }
    // Without the key TiFEM takes the coordinates as they are. One that cannot be read fits nothing.
    let factor = config.text(&["mesh", "scale_factor"]);
    let factor = factor.map_or(1.0, |text| text.parse().unwrap_or(f64::NAN));
    if !stored.is_at(&sets.nodes, factor) {
        return Err(format!(
            "{another}: its nodes are at other places, also with the scale_factor of the \
             configuration, {factor}"
        ));
    }
    let count = (sets.regions.iter().chain(sets.node_sets.values()))
        .map(Vec::len)
        .sum::<usize>();
    match count <= MOST_NUMBERS {
        true => Ok(sets),
        false => Err("they are too large for the index".into()),
    }
}

/// Take regions and node sets from a mesh file that the user has chosen. The file is only read.
pub fn outside(run: &Path, file: &Path) -> Result<Outside, String> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let not_used = |why: String| format!("{name} is not used: {why}.");
    if !name.to_lowercase().ends_with(".inp") {
        return Err(not_used(
            "Studio reads Abaqus input files (.inp) only".into(),
        ));
    }
    let run = real(run)?;
    let output = the_output(&run)?;
    let files = Files {
        run: &run,
        output: &output.path,
        is_wanted: WANTED,
    };
    let head = files.json(MANIFEST).ok_or_else(damaged)?;
    let size = size_of(&files, &head)?;
    let stored = Stored::read(&files, &size).ok_or_else(|| not_used(TOO_LARGE.into()))?;
    // Opening a pipe would wait for ever.
    let is_file = file.metadata().is_ok_and(|found| found.is_file());
    let opened = is_file.then(|| File::open(file).ok()).flatten();
    let opened = opened.ok_or_else(|| not_used("it cannot be read".into()))?;
    let text = read_most(opened, MOST_MESH).ok_or_else(|| {
        not_used(format!(
            "it cannot be read, or is larger than {} MB",
            MOST_MESH >> 20
        ))
    })?;
    let (config, _) = config_of(&run, &output.path);
    let sets = same_mesh(&text, &config, &size, &stored).map_err(not_used)?;
    if sets.regions.is_none() && sets.node_sets.is_empty() {
        return Err(not_used(
            "it has the mesh of the run, but no node sets, and no element sets that give each \
             element one region"
                .into(),
        ));
    }
    Ok(Outside {
        file: name.into(),
        mesh: stored.sum(),
        regions: sets.regions,
        region_names: sets.region_names,
        node_sets: sets.node_sets,
        is_kept: false,
    })
}

/// The folder of the mesh file that the configuration names, for a dialog to start in. The name can
/// come from another computer, so nothing outside the home folder is looked at: a name on a server
/// would already make a connection.
pub fn mesh_folder(run: &Path, home: &Path) -> Option<PathBuf> {
    let run = real(run).ok()?;
    let (config, _) = config_of(&run, &the_output(&run).ok()?.path);
    let named = Path::new(mesh_file(&config)?.0);
    let mut below = named.strip_prefix(home).ok()?.components();
    if !below.all(|part| matches!(part, Component::Normal(_))) {
        return None;
    }
    let folder = named.parent()?.canonicalize().ok()?;
    (folder.starts_with(home.canonicalize().ok()?) && folder.is_dir()).then_some(folder)
}

/// The voxels and the steps of TiFFT or TiPF.
fn grid(
    files: &Files,
    kind: Kind,
    (config, _): &(Config, String),
    notes: &mut Notes,
) -> Result<Made, String> {
    let (folder, start) = kind.steps();
    let mut names = folders_in(files.run, &joined(files.output, folder), &mut 0);
    names.retain(|name| has_number(name, start));
    let mut folders: BTreeMap<u64, String> = BTreeMap::new();
    for name in names {
        if let Ok(number) = name[start.len()..].parse() {
            folders
                .entry(number)
                .or_insert_with(|| joined(folder, &name));
        }
    }
    // Steps that the run took back stay on the disk, but not in its list.
    let record = DUMPS;
    if open_inside(files.run, &joined(files.output, record)).is_some() {
        let listed = files.json(record).and_then(|record| {
            let steps = record.get("steps")?.as_array()?;
            steps
                .iter()
                .map(|step| step.get("step")?.as_u64())
                .collect::<Option<BTreeSet<_>>>()
        });
        let listed = listed.ok_or(format!("The {record} of this run is damaged."))?;
        folders.retain(|number, _| listed.contains(number));
    } else {
        leave_out_earlier(files, &mut folders, notes);
    }
    if folders.len() > MOST_STEPS {
        return Err("This run has too many steps.".into());
    }
    let mut steps = files.steps(
        folders.into_iter().collect(),
        |_, shape| (shape.len() >= 3).then_some("cell"),
        notes,
    )?;
    let shapes: BTreeSet<&[usize]> = (steps.iter().flat_map(|step| step.fields.values()))
        .map(|entry| &entry.shape[..3])
        .collect();
    let shape: Vec<usize> = match shapes.iter().next() {
        Some(shape) if shapes.len() == 1 => shape.to_vec(),
        None => return Err(nothing(std::mem::take(notes))),
        _ => return Err("The fields of this run do not share one grid.".into()),
    };
    name_voxels(files, config, &mut steps, notes);
    let of_config = || {
        let size = config.three(&["grid", "spacing"]);
        size.or_else(|| config.three(&["grid", "space_step"]))
    };
    let is_usable = |size: &[f64; 3]| size.iter().all(|x| x.is_finite() && *x > 0.0);
    let known = image(files, &shape).filter(|(size, _)| is_usable(size));
    let (spacing, origin) = known
        .or_else(|| Some((of_config().filter(is_usable)?, [0.0; 3])))
        .unwrap_or_else(|| {
            notes.add("The size of a voxel is not known; 1 is taken");
            ([1.0; 3], [0.0; 3])
        });
    Ok(Made {
        shown: vec![format!("{} x {} x {} voxels", shape[0], shape[1], shape[2])],
        shape: (
            "grid",
            json!({"shape": shape, "spacing": spacing, "origin": origin}),
        ),
        analysis: None,
        region_names: BTreeMap::new(),
        steps,
        sets_from: None,
        choose_mesh: None,
    })
}

/// The steps in the list for ParaView, which older versions wrote at the end of a run, with the name
/// of the list. `None` for several lists, which are of several runs.
fn paraview_steps(files: &Files) -> Option<(String, BTreeSet<u64>)> {
    let entries = std::fs::read_dir(files.run.join(files.output)).ok()?;
    let names = entries.flatten().take(MOST_STEPS);
    let names = names.filter_map(|entry| entry.file_name().into_string().ok());
    let mut lists = names.filter(|name| name.ends_with(".pvd"));
    let (list, None) = (lists.next()?, lists.next()) else {
        return None;
    };
    let text = read_whole(files.run, &joined(files.output, &list), MOST_JSON)?;
    let text = String::from_utf8(text).ok()?;
    let step = |rest: &str| {
        let name = rest.split_once('"')?.0.strip_suffix(".vti")?;
        name.rsplit_once("_t")?.1.parse().ok()
    };
    let steps: BTreeSet<u64> = (text.split(" file=\"").skip(1))
        .map(step)
        .collect::<Option<_>>()?;
    (!steps.is_empty()).then_some((list, steps))
}

/// Older versions left the steps of an earlier run in the folder. Those that the list for ParaView
/// does not name are left out, unless they are newer than the list: then it is that of an earlier run
/// itself. Without a list only the times can show that there were two runs.
fn leave_out_earlier(files: &Files, folders: &mut BTreeMap<u64, String>, notes: &mut Notes) {
    let written = |folder: &String| files.written(&format!("{folder}/meta.json"));
    if let Some((list, listed)) = paraview_steps(files) {
        let ended = files.written(&list);
        let is_other = |(number, folder): (&u64, &String)| {
            !listed.contains(number) && written(folder).is_some_and(|time| Some(time) > ended)
        };
        if !folders.iter().any(is_other) {
            folders.retain(|number, _| {
                let is_listed = listed.contains(number);
                if !is_listed {
                    notes.add_in(*number, format!("A step is left out, because {list} does not name it: an earlier run in the same folder may have left it"));
                }
                is_listed
            });
            return;
        }
    }
    let mut newest = None;
    for (number, folder) in folders {
        let time = written(folder);
        if (time.zip(newest)).is_some_and(|(time, newest)| time + LATER < newest) {
            notes.add_in(*number, "A step may be from an earlier run in the same folder: its files are older than those of a step before it");
        }
        newest = newest.max(time);
    }
}

/// The size of a voxel and the origin, from the head of a file for ParaView beside the steps.
fn image(files: &Files, shape: &[usize]) -> Option<([f64; 3], [f64; 3])> {
    let folder = files.run.join(files.output);
    let entries = std::fs::read_dir(folder).ok()?.flatten().take(MOST_ENTRIES);
    let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
    let name = names.filter(|name| name.ends_with(".vti")).min()?;
    let mut head = Vec::new();
    let file = open_inside(files.run, &joined(files.output, &name))?;
    file.take(4096).read_to_end(&mut head).ok()?;
    let head = String::from_utf8_lossy(&head);
    let numbers = |key: &str| -> Option<Vec<f64>> {
        let (_, rest) = head.split_once(&format!(" {key}=\""))?;
        let (value, _) = rest.split_once('"')?;
        value.split_whitespace().map(|x| x.parse().ok()).collect()
    };
    let extent = numbers("WholeExtent")?;
    let is_same = extent.len() == 6
        && (shape.iter().zip(extent.chunks_exact(2)))
            .all(|(count, ends)| ends[1] - ends[0] == *count as f64);
    let spacing = numbers("Spacing")?.try_into().ok()?;
    let origin: [f64; 3] = numbers("Origin")
        .and_then(|x| x.try_into().ok())
        .unwrap_or_default();
    (is_same && origin.iter().all(|x| x.is_finite())).then_some((spacing, origin))
}

/// Without load a deformation gradient is the unit tensor, so its diagonal is near 1. A small strain
/// is far below. `None` where there is no such field.
fn is_gradient(files: &Files, steps: &[Step]) -> Option<bool> {
    let entry =
        first(steps, "strain").filter(|entry| entry.components == NINE && entry.is_real())?;
    let mut bytes = Vec::new();
    let file = open_inside(files.run, &joined(files.output, &entry.file))?;
    let one = bytes_of(&entry.dtype, &[1])?;
    file.take(SAMPLE as u64 * 9 * one)
        .read_to_end(&mut bytes)
        .ok()?;
    let numbers = numbers_of(&entry.dtype, &bytes);
    let diagonal: Vec<f64> = numbers
        .chunks_exact(9)
        .flat_map(|t| [t[0], t[4], t[8]])
        .collect();
    Some(diagonal.iter().sum::<f64>() / diagonal.len().max(1) as f64 > 0.5)
}

/// Stresses and strains of TiFFT. At finite strain older versions wrote zeros as `stress`, which was
/// never computed, and the deformation gradient as `strain`. At small strain `strain` is a gradient of
/// the displacement whose two halves differ, except with one of the solvers, and older versions wrote
/// zeros as `stress` of elastic materials.
fn name_voxels(files: &Files, config: &Config, steps: &mut [Step], notes: &mut Notes) {
    let is_tensor = |entry: &Entry| entry.components == NINE && entry.is_real();
    let has = |steps: &[Step], name: &str| first(steps, name).is_some_and(is_tensor);
    let gradient = is_gradient(files, steps);
    let formulation = config.text(&FORMULATION);
    let is_finite = has(steps, "P")
        || has(steps, "F")
        || gradient == Some(true)
        || formulation == Some("finite_strain");
    if !is_finite {
        let is_zero = has(steps, "stress") && files.is_zero(steps, "stress") == Some(true);
        if is_zero && files.is_zero(steps, "strain") == Some(false) {
            for step in steps.iter_mut() {
                step.fields.remove("stress");
            }
            notes.add("stress is left out: it holds only zeros, although there is strain. Older versions of TiFFT did not store the stress of elastic materials");
        } else if is_zero && first(steps, "strain").is_none() {
            notes.add("Whether stress was stored at all is not known: it holds only zeros");
        } else if has(steps, "stress") {
            let is_named = formulation == Some("small_strain");
            if is_named || gradient == Some(false) {
                each(steps, "stress", |entry| {
                    entry.quantity = Some("stress");
                    entry.measure = is_named.then_some("small strain");
                });
            }
            if !is_named {
                notes.add("Which stress it is stays open: no saved configuration says whether it was computed with small strain");
            }
        }
        if has(steps, "strain") {
            notes.add("strain is shown by its components only: most solvers of TiFFT store the gradient of the displacement there, whose shear parts are not those of a strain");
        }
        return;
    }
    for step in steps.iter_mut() {
        if step.fields.remove("stress").is_some() {
            notes.add("stress is left out: at finite strain it was not computed and holds zeros");
        }
        let Some(strain) = step.fields.remove("strain") else {
            continue;
        };
        if gradient != Some(true) {
            notes.add("strain is left out: at finite strain it should hold the deformation gradient, and it does not");
        } else if !step.fields.contains_key("F") {
            step.fields.insert("F".into(), strain);
            notes.add("strain is shown as F, because it holds the deformation gradient");
        }
    }
    each(steps, "P", |entry| {
        if is_tensor(entry) {
            entry.quantity = Some("stress");
            entry.measure = Some("first Piola-Kirchhoff");
        }
    });
    each(steps, "F", |entry| {
        if is_tensor(entry) {
            entry.measure = Some("deformation gradient");
        }
    });
}

struct Made {
    shape: (&'static str, Value),
    /// Static or dynamic, where that is known.
    analysis: Option<&'static str>,
    steps: Vec<Step>,
    shown: Vec<String>,
    /// The mesh file outside the run that gave the regions and node sets.
    sets_from: Option<Value>,
    region_names: BTreeMap<i64, String>,
    /// See [`Offer::choose_mesh`].
    choose_mesh: Option<String>,
}

fn nothing(notes: Notes) -> String {
    let mut text = String::from("No step of this run has a field that can be shown.");
    for note in notes.list().iter().take(3) {
        text.push(' ');
        text.push_str(note);
    }
    text
}

/// Names of files in an index start in the folder of the arrays: that of the output when the index
/// goes there, else that of the run.
fn prefix(shape: &mut Value, folder: &str) {
    if let Some(file) = shape.get("file").and_then(Value::as_str) {
        shape["file"] = json!(joined(folder, file));
    }
    match shape {
        Value::Object(all) => all.values_mut().for_each(|value| prefix(value, folder)),
        Value::Array(all) => all.iter_mut().for_each(|value| prefix(value, folder)),
        _ => {}
    }
}

fn steps_in_words(count: usize, first: u64, last: u64) -> String {
    match count {
        1 => format!("Step {first}"),
        _ => format!("{count} steps, {first} to {last}"),
    }
}

fn sum_of(text: &str) -> String {
    format!("{:x}", Sha256::digest(text))
}

/// Put the sum of an index in front of the rest of it.
fn signed(index: &Value) -> String {
    let text = index.to_string();
    let rest = &text[1..];
    format!("{CHECK}{}\",{rest}", sum_of(rest))
}

/// The parts of an index that say who wrote it and when it is out of date.
#[derive(serde::Deserialize)]
struct Head {
    format: String,
    version: u32,
    made_by: String,
    /// Files that the run writes once. Only in an index that Studio keeps apart: the times change
    /// when a run is copied together with its index.
    #[serde(default)]
    run: Prints,
    #[serde(default)]
    seen: Option<Seen>,
    /// See [`Offer::choose_mesh`].
    #[serde(default)]
    choose_mesh: Option<String>,
}

/// An index that Studio wrote, exactly as it wrote it. `None` for any other file and for a link.
fn own(index: &Path) -> Option<(String, Head)> {
    if !index.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let text = String::from_utf8(read_most(File::open(index).ok()?, MAX_INDEX)?).ok()?;
    let (sum, rest) = text.strip_prefix(CHECK)?.split_once("\",")?;
    if sum != sum_of(rest) {
        return None;
    }
    let head: Head = serde_json::from_str(&text).ok()?;
    let is_known = head.made_by == MADE_BY && head.format == FORMAT && head.version <= VERSION;
    is_known.then_some((text, head))
}

/// Studio wrote this index, and nobody has changed it since.
pub fn is_own(index: &Path) -> bool {
    own(index).is_some()
}

/// The files that tell for which run an index was made that Studio keeps apart. `None` when it does
/// not say it, or when another run is there now.
pub fn made_for(index: &Path, run: &Path) -> Option<Prints> {
    let bytes = read_most(File::open(index).ok()?, MAX_INDEX)?;
    let known = serde_json::from_slice::<Head>(&bytes).ok()?.run;
    (!known.is_empty() && is_same(run, &known)).then_some(known)
}

/// The regions and node sets of a chosen mesh file in an index of Studio. They count only for the
/// same mesh, whatever else has changed.
pub fn chosen_in(index: &Path) -> Option<Outside> {
    kept(&serde_json::from_str(&own(index)?.0).ok()?)
}

/// What an index says about the results, without what it says about itself.
fn content(text: &str) -> Option<Value> {
    let mut value: Value = serde_json::from_str(text).ok()?;
    for key in ["check", "run", "seen", "choose_mesh"] {
        value.as_object_mut()?.remove(key);
    }
    Some(value)
}

/// The regions and node sets that an index of Studio has from a file outside the run.
fn kept(index: &Value) -> Option<Outside> {
    let from = &index["sets_from"];
    let numbers = |list: &Value| -> Option<Vec<i64>> {
        (list["numbers"].as_array()?.iter())
            .map(Value::as_i64)
            .collect()
    };
    let sets = index["mesh"]["node_sets"].as_object().into_iter().flatten();
    Some(Outside {
        file: from["file"].as_str()?.into(),
        mesh: from["mesh"].as_str()?.into(),
        regions: numbers(&index["mesh"]["element_region"]),
        region_names: (index["regions"].as_array().into_iter().flatten())
            .filter_map(|one| Some((one["id"].as_i64()?, one["name"].as_str()?.into())))
            .collect(),
        node_sets: sets
            .map(|(name, list)| Some((name.clone(), numbers(list)?)))
            .collect::<Option<_>>()?,
        is_kept: true,
    })
}

/// The text of an index for a run, the folder of its arrays, and what it shows.
fn make(
    run: &Path,
    is_beside: bool,
    outside: Option<&Outside>,
    is_wanted: &dyn Fn() -> bool,
) -> Result<(String, PathBuf, Offer), String> {
    let output = the_output(run)?;
    // Before the files are read, so that a change in the meantime is not missed.
    let (seen, of_run) = (Seen::of(run, &output), seen::of_run(run, &output));
    let files = Files {
        run,
        output: &output.path,
        is_wanted,
    };
    let config = config_of(run, &output.path);
    let mut notes = Notes::default();
    let mut made = match output.kind {
        Kind::Mesh => mesh(&files, &config, outside, &mut notes)?,
        kind => grid(&files, kind, &config, &mut notes)?,
    };
    made.steps.retain(|step| !step.fields.is_empty());
    let (Some(from), Some(to)) = (made.steps.first(), made.steps.last()) else {
        return Err(nothing(notes));
    };
    let mut shown = made.shown;
    shown.push(steps_in_words(made.steps.len(), from.number, to.number));
    let fields: BTreeMap<&String, &Entry> =
        made.steps.iter().flat_map(|step| &step.fields).collect();
    shown.extend(fields.iter().map(|(name, entry)| entry.words(name)));
    notes.add("Units are not known");

    let folder = match is_beside {
        true => "",
        false => output.path.as_str(),
    };
    let start = match folder {
        "" => String::new(),
        _ => format!("{folder}/"),
    };
    prefix(&mut made.shape.1, folder);
    let steps: Vec<Value> = (made.steps.iter())
        .map(|step| {
            let fields: Map<String, Value> = (step.fields.iter())
                .map(|(name, entry)| (name.clone(), entry.value(&start)))
                .collect();
            let mut value = json!({"step": step.number, "fields": fields});
            if let Some(time) = step.time {
                value["time"] = json!(time);
            }
            value
        })
        .collect();
    let mut index =
        json!({"format": FORMAT, "version": VERSION, "made_by": MADE_BY, "steps": steps});
    let is_chosen = made.sets_from.is_some();
    if let Some(from) = made.sets_from {
        index["sets_from"] = from;
    }
    index[made.shape.0] = made.shape.1;
    if !made.region_names.is_empty() {
        let names = made.region_names.iter();
        // In the words of the solvers, which write such a list themselves.
        index["regions"] = names
            .map(|(id, name)| json!({"id": id, "name": name}))
            .collect();
    }
    if let Some(analysis) = made.analysis {
        index["analysis"] = json!(analysis);
    }
    // The rest of a file that is not complete can come without any other change.
    if !notes.is_partial {
        index["seen"] = json!(seen);
    }
    if !is_beside {
        index["run"] = json!(of_run);
    }
    // After a file was chosen, another one is offered only until the page is left.
    if let Some(reason) = made.choose_mesh.as_ref().filter(|_| !is_chosen) {
        index["choose_mesh"] = json!(reason);
    }
    let text = signed(&index);
    if text.len() as u64 > MAX_INDEX {
        return Err("This run has too many steps and fields for one index.".into());
    }
    let arrays = match is_beside {
        true => run.join(&output.path),
        false => run.to_path_buf(),
    };
    Results::read(&text, &arrays)?;
    let offer = Offer {
        shown,
        missing: notes.list(),
        is_beside,
        before: None,
        is_news: true,
        choose_mesh: made.choose_mesh,
    };
    Ok((text, arrays, offer))
}

/// What an index of the run would show, or why there can be none. Nothing is written. `index` is the
/// one that is there, when Studio may replace it.
pub fn offer(
    run: &Path,
    is_beside: bool,
    index: Option<&Path>,
    outside: Option<&Outside>,
    is_wanted: &dyn Fn() -> bool,
) -> Result<Offer, String> {
    let run = real(run)?;
    let Some(index) = index else {
        return make(&run, is_beside, outside, is_wanted).map(|(.., offer)| offer);
    };
    let (old, head) = own(index).ok_or(NOT_OWN)?;
    let is_same =
        |seen: &Seen| the_output(&run).is_ok_and(|output| Seen::of(&run, &output) == *seen);
    if outside.is_none() && head.seen.as_ref().is_some_and(is_same) {
        return Ok(Offer {
            shown: Vec::new(),
            missing: Vec::new(),
            is_beside,
            before: None,
            is_news: false,
            choose_mesh: head.choose_mesh,
        });
    }
    let value = content(&old).ok_or(NOT_OWN)?;
    let (text, _, mut offer) = make(
        &run,
        is_beside,
        outside.or(kept(&value).as_ref()),
        is_wanted,
    )?;
    let number = |step: Option<&Value>| step.and_then(|step| step["step"].as_u64());
    let steps = value["steps"].as_array().map_or(&[][..], Vec::as_slice);
    offer.before = number(steps.first())
        .zip(number(steps.last()))
        .map(|(first, last)| steps_in_words(steps.len(), first, last));
    offer.is_news = content(&text).as_ref() != Some(&value);
    Ok(offer)
}

fn real(run: &Path) -> Result<PathBuf, String> {
    run.canonicalize()
        .map_err(|_| "The folder of this run is no longer there.".into())
}

const NOT_OWN: &str = "Studio replaces only an index that it wrote itself and that nobody changed.";

/// Write an index beside the results if that is wished for and possible, else as the file `apart`. One
/// of Studio that is there for another run, which was at the same place before, is replaced.
pub fn write(
    run: &Path,
    is_beside: bool,
    apart: &Path,
    outside: Option<&Outside>,
) -> Result<(), String> {
    let run = real(run)?;
    let known = || "This run has an index already.".to_string();
    if is_beside {
        let (text, arrays, _) = make(&run, true, outside, WANTED)?;
        match add_file(&arrays.join(INDEX), text.as_bytes()) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(known()),
            // The folder can be closed for writing, or on a drive that cannot do it in one step.
            Err(_) => {}
        }
    }
    let is_of_another = made_for(apart, &run).is_none() && is_own(apart);
    let (text, ..) = make(&run, false, outside, WANTED)?;
    let add = |()| match is_of_another {
        true => (draft(apart, text.as_bytes())?.persist(apart))
            .map(|_| ())
            .map_err(|e| e.error),
        false => add_file(apart, text.as_bytes()),
    };
    (apart.parent().map_or(Ok(()), std::fs::create_dir_all))
        .and_then(add)
        .map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => known(),
            _ => format!("The index cannot be written to {}: {e}", apart.display()),
        })
}

/// Put a new index in the place of one that Studio wrote. Until the new one is whole, and after any
/// failure, the old one stays.
pub fn replace(
    run: &Path,
    is_beside: bool,
    index: &Path,
    outside: Option<&Outside>,
) -> Result<(), String> {
    let run = real(run)?;
    let (old, _) = own(index).ok_or(NOT_OWN)?;
    let value = content(&old).ok_or(NOT_OWN)?;
    let (text, arrays, _) = make(&run, is_beside, outside.or(kept(&value).as_ref()), WANTED)?;
    // The names of files in the index start in its folder.
    let is_there = |folder: &Path| folder.canonicalize().is_ok_and(|folder| folder == arrays);
    if is_beside && !index.parent().is_some_and(is_there) {
        return Err("The results of this run are in another folder now than its index.".into());
    }
    if content(&text).as_ref() == Some(&value) {
        return Err("The files of this run say nothing new.".into());
    }
    let failed = |e| format!("The index cannot be written to {}: {e}", index.display());
    let new = draft(index, text.as_bytes()).map_err(failed)?;
    // Making it can take a while, in which a solver may have written an index of its own.
    if own(index).is_none_or(|(now, _)| now != old) {
        return Err(NOT_OWN.into());
    }
    new.persist(index).map_err(|e| failed(e.error))?;
    Ok(())
}

/// The file appears whole or not at all, and never takes the place of another one.
fn add_file(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = draft(target, bytes)?;
    new.persist_noclobber(target).map_err(|e| e.error)?;
    Ok(())
}

/// A whole file beside `target` under another name, which goes away unless it is kept.
fn draft(target: &Path, bytes: &[u8]) -> std::io::Result<tempfile::NamedTempFile> {
    let folder = target.parent().ok_or(ErrorKind::InvalidInput)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix(".view.json.");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Temporary files are private, and this one will not stay temporary.
        builder.permissions(std::fs::Permissions::from_mode(0o666));
    }
    let mut draft = builder.tempfile_in(folder)?;
    draft.write_all(bytes)?;
    draft.as_file().sync_all()?;
    Ok(draft)
}

/// What an index would say about a run with this configuration, for tests of its readers.
#[cfg(test)]
pub fn said_by(config: &str, regions: &[i64]) -> Value {
    let config = Config::read(config);
    let regions = regions.iter().copied().collect();
    json!({
        "materials": facts::materials(&config, Some(&regions)),
        "analysis": facts::analysis(&config),
    })
}

#[cfg(test)]
mod tests;
