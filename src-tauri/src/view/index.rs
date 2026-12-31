//! The index of a run and the arrays that it names.
//!
//! The index comes from a file that anybody may have written. So a name may not lead out of the
//! folder, no size is taken on trust, and an array whose length does not fit is refused: a run
//! may still be writing it.

use rayon::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use super::facts::{
    agreed, each_or_reason, or_reason, region_words, with_regions, Analysis, Deformation,
    Formulation, Law, Material, Region, RunFacts, Stated, ACCELERATION, DISPLACEMENT,
    PLASTIC_STRAIN, VELOCITY,
};
use super::volumes::Shares;
use crate::elements::{Element, Rule};

pub const INDEX: &str = "view.json";
/// In `element_region`, of an element that belongs to none.
pub const NO_REGION: i64 = -1;
const GONE: &str = "The folder of this run is no longer there.";
pub(super) const FORMAT: &str = "numerixweave.view";
pub(super) const VERSION: u32 = 1;
/// Enough for many thousand steps.
pub(super) const MAX_INDEX: u64 = 64 << 20;
/// Faces are counted in 32 bits, six for each element, and memory ends long before.
pub const MAX_ELEMENTS: usize = 200_000_000;
const MAX_NODES: usize = 1_000_000_000;
/// Voxels of a grid. They are never read together.
const MAX_CELLS: usize = 100_000_000_000;
/// Voxels of one layer, which the window would have to show.
pub(super) const MAX_LAYER: usize = 100_000_000;
/// A tensor of the fourth order has 81.
pub(super) const MAX_WIDTH: usize = 100;
pub(super) const MAX_POINTS: usize = 1000;
/// Bytes that are read at a time, see [`Results::piece`].
const PIECE: usize = 16 << 20;
/// Rows that are at most so far from each other are read together, see [`Results::rows`].
const NEAR: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Number {
    Float32,
    Float64,
    Int32,
    Int64,
    Int8,
    UInt8,
}

impl Number {
    fn size(self) -> usize {
        match self {
            Self::Float32 | Self::Int32 => 4,
            Self::Float64 | Self::Int64 => 8,
            Self::Int8 | Self::UInt8 => 1,
        }
    }

    pub(crate) fn is_whole(self) -> bool {
        !matches!(self, Self::Float32 | Self::Float64)
    }
}

/// Little-endian numbers in C order.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Array {
    /// Empty where the index holds the numbers itself.
    #[serde(default)]
    pub file: String,
    pub dtype: Number,
    pub shape: Vec<usize>,
    /// Regions and node sets of a run that has no files for them.
    #[serde(default)]
    numbers: Option<Box<[i64]>>,
}

/// Elements of one type, with VTK's number for it and VTK's order of the nodes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(from = "CellsInFile")]
pub struct Cells {
    pub vtk_type: u8,
    pub nodes: Array,
    /// Name of the order of the integration points, where it is not TiFEM's.
    pub point_order: Option<String>,
    pub formulation: Stated<Formulation>,
}

impl Cells {
    /// The name of the order of the integration points, for a field with `count` of them. `None`
    /// where Studio does not know it. The rest of the run can still be shown.
    pub fn rule(&self, count: usize) -> Option<&'static str> {
        Rule::name_of(self.vtk_type, count, self.point_order.as_deref())
    }
}

/// In the file the keys of the array are beside the others. They are named here one by one: with
/// serde's `flatten`, keys that nobody knows would be kept in memory.
#[derive(Deserialize)]
struct CellsInFile {
    vtk_type: u8,
    file: String,
    dtype: Number,
    shape: Vec<usize>,
    point_order: Option<String>,
    #[serde(default, deserialize_with = "or_reason")]
    formulation: Stated<Formulation>,
}

impl From<CellsInFile> for Cells {
    fn from(cells: CellsInFile) -> Self {
        Self {
            vtk_type: cells.vtk_type,
            nodes: Array {
                file: cells.file,
                dtype: cells.dtype,
                shape: cells.shape,
                numbers: None,
            },
            point_order: cells.point_order,
            formulation: cells.formulation,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Mesh {
    /// Before any displacement.
    pub points: Array,
    /// Element numbers go on from one entry to the next.
    pub cells: Vec<Cells>,
    pub element_region: Option<Array>,
    /// The volume of each integration point before any displacement: element, then point. The mean
    /// of an element is weighted by them.
    pub point_volumes: Option<Array>,
    #[serde(default)]
    pub node_sets: BTreeMap<String, Array>,
    /// The nodes of each face, a row for each.
    #[serde(default)]
    pub face_sets: BTreeMap<String, Array>,
    #[serde(default)]
    pub element_sets: BTreeMap<String, Array>,
    /// With what `regions` says, which is not in the mesh.
    #[serde(default, deserialize_with = "each_or_reason")]
    pub materials: Vec<Result<Material, String>>,
    /// Number and name of each region, where the index has a list of them.
    #[serde(skip)]
    pub regions: Vec<(i64, Option<String>)>,
    pub length_unit: Option<String>,
    /// The solver multiplied the coordinates of its mesh file by this, so the unit of `points` can be
    /// another one than that of the file.
    pub scale_factor: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Grid {
    pub shape: [usize; 3],
    pub spacing: [f64; 3],
    pub origin: [f64; 3],
    pub length_unit: Option<String>,
}

/// What a row of a field belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum At {
    Node,
    Element,
    /// An integration point: the second axis counts them within the element.
    Point,
    /// A voxel; the first three axes are x, y and z.
    Cell,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(from = "FieldInFile")]
pub struct Field {
    pub values: Array,
    pub at: At,
    /// Names of the numbers at one place, in the order of the file.
    pub components: Vec<String>,
    pub unit: Option<String>,
    /// What it is, where that matters: `stress` has an equivalent stress; `eroded` is not zero for
    /// the elements that the run has taken out; the others are in `facts.rs`.
    pub quantity: Option<String>,
    /// Which stress or strain it is, as "Cauchy".
    pub measure: Option<String>,
    /// Of a strain: `tensor` or `engineering` for shear components that are half or all of the
    /// change of an angle.
    pub shear: Option<String>,
    /// Whether the axes are those of the `deformed` or the `undeformed` body.
    pub frame: Option<String>,
}

#[derive(Deserialize)]
struct FieldInFile {
    file: String,
    dtype: Number,
    shape: Vec<usize>,
    at: At,
    #[serde(default)]
    components: Vec<String>,
    unit: Option<String>,
    quantity: Option<String>,
    measure: Option<String>,
    shear: Option<String>,
    frame: Option<String>,
}

impl From<FieldInFile> for Field {
    fn from(field: FieldInFile) -> Self {
        Self {
            values: Array {
                file: field.file,
                dtype: field.dtype,
                shape: field.shape,
                numbers: None,
            },
            at: field.at,
            components: field.components,
            unit: field.unit,
            quantity: field.quantity,
            measure: field.measure,
            shear: field.shear,
            frame: field.frame,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Step {
    pub step: u64,
    pub time: Option<f64>,
    pub fields: BTreeMap<String, Field>,
}

/// There is one for each open run, so its size does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Mesh(Mesh),
    Grid(Grid),
}

#[derive(Deserialize)]
struct Head {
    format: String,
    version: u32,
    #[serde(default)]
    made_by: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Body {
    mesh: Option<Mesh>,
    grid: Option<Grid>,
    #[serde(default, deserialize_with = "or_reason")]
    analysis: Stated<Analysis>,
    #[serde(default, deserialize_with = "each_or_reason")]
    regions: Vec<Result<Region, String>>,
    #[serde(default, deserialize_with = "or_reason")]
    run: Stated<serde_json::Map<String, serde_json::Value>>,
    #[serde(default)]
    tables: serde_json::Value,
    steps: Vec<Step>,
}

/// An index that has been checked, and the folder of its arrays.
#[derive(Debug)]
pub struct Results {
    folder: PathBuf,
    pub shape: Shape,
    pub analysis: Stated<Analysis>,
    pub deformation: Option<Deformation>,
    pub steps: Vec<Step>,
    /// What the index says about tables that the solver wrote, by their names.
    tables: serde_json::Value,
    /// The program that wrote the index, where it says so.
    pub made_by: Option<String>,
    /// Bytes that are read at a time. Tests make it smaller, so that short files have several pieces.
    pub(super) piece: usize,
    /// Those of the last field that needed them.
    pub(super) shares: Mutex<Option<Arc<Shares>>>,
    /// Nobody waits for an answer any more, so long work ends early.
    is_closed: AtomicBool,
}

impl Mesh {
    pub fn node_count(&self) -> usize {
        self.points.shape[0]
    }

    pub fn element_count(&self) -> usize {
        self.cells.iter().map(|cells| cells.nodes.shape[0]).sum()
    }

    /// Of the coordinates, as a part of them.
    pub(super) fn rounding(&self) -> f64 {
        match self.points.dtype {
            Number::Float32 => f64::from(f32::EPSILON),
            _ => f64::EPSILON,
        }
    }

    fn check(&self) -> Result<(), String> {
        if !matches!(self.points.shape[..], [count, 3] if count > 0 && count <= MAX_NODES) {
            return Err("The points of the mesh do not have three numbers each.".into());
        }
        let mut elements = 0_usize;
        for cells in &self.cells {
            let [count, nodes] = cells.nodes.shape[..] else {
                return Err("The elements of the mesh are not a table.".into());
            };
            let element = Element::of(cells.vtk_type).ok_or_else(|| {
                format!(
                    "Studio cannot show elements of the VTK type {}.",
                    cells.vtk_type
                )
            })?;
            let wanted = element.nodes.len();
            if nodes != wanted || !cells.nodes.dtype.is_whole() {
                return Err(format!(
                    "Elements of the VTK type {} need {wanted} node numbers each.",
                    cells.vtk_type
                ));
            }
            elements = elements.saturating_add(count);
        }
        if elements == 0 {
            return Err("The mesh has no elements.".into());
        }
        if elements > MAX_ELEMENTS {
            return Err(format!(
                "The mesh has {elements} elements, too many to show."
            ));
        }
        if let Some(region) = &self.element_region {
            if region.shape != [elements] || !region.dtype.is_whole() {
                return Err("The regions do not have one number for each element.".into());
            }
        }
        if let Some(volumes) = &self.point_volumes {
            let is_table = matches!(volumes.shape[..], [count, points]
                if count == elements && (1..=MAX_POINTS).contains(&points));
            if !is_table || volumes.dtype.is_whole() {
                return Err("The volumes do not have a number for each integration point.".into());
            }
        }
        let is_list = |set: &Array| set.shape.len() == 1 && set.dtype.is_whole();
        if let Some((name, _)) = self.node_sets.iter().find(|(_, set)| !is_list(set)) {
            return Err(format!("The node set {name:?} is not a list of nodes."));
        }
        if let Some((name, _)) = self.element_sets.iter().find(|(_, set)| !is_list(set)) {
            return Err(format!(
                "The element set {name:?} is not a list of elements."
            ));
        }
        let is_faces =
            |set: &Array| matches!(set.shape[..], [_, 3 | 4 | 6 | 8 | 9]) && set.dtype.is_whole();
        match self.face_sets.iter().find(|(_, set)| !is_faces(set)) {
            Some((name, _)) => Err(format!("The face set {name:?} is not a table of faces.")),
            None => Ok(()),
        }
    }

    /// The elements of a region in words, for a sentence.
    pub fn region_words(&self, region: i64) -> String {
        let of_list = self.regions.iter().find(|(number, _)| *number == region);
        let mut others = self.materials.iter().flatten();
        let name = of_list.and_then(|(_, name)| name.as_deref()).or_else(|| {
            others
                .find(|one| one.region == Some(region))?
                .name
                .as_deref()
        });
        region_words(region, name)
    }
}

impl Grid {
    /// How many cells a layer across an axis has along the two others.
    pub(crate) fn layer(&self, axis: usize, place: usize) -> Result<(usize, usize), String> {
        let [nx, ny, nz] = self.shape;
        if axis > 2 || place >= self.shape[axis] {
            return Err("There is no such layer in the grid.".into());
        }
        Ok([(ny, nz), (nx, nz), (nx, ny)][axis])
    }

    fn check(&self) -> Result<(), String> {
        let cells = self
            .shape
            .iter()
            .try_fold(1_usize, |all, n| all.checked_mul(*n));
        let is_even = self.spacing.iter().all(|s| s.is_finite() && *s > 0.0);
        if cells.is_none_or(|n| n == 0 || n > MAX_CELLS)
            || !is_even
            || !self.origin.iter().all(|o| o.is_finite())
        {
            return Err("The grid has no usable size.".into());
        }
        Ok(())
    }
}

impl Field {
    /// Numbers at one place, 1 for a plain number.
    pub fn width(&self) -> usize {
        self.values.shape[self.leading()..].iter().product()
    }

    /// The axes that say where a value is.
    pub(super) fn leading(&self) -> usize {
        match self.at {
            At::Node | At::Element => 1,
            At::Point => 2,
            At::Cell => 3,
        }
    }

    /// One name, unit and order of components stands for a field in all steps.
    fn is_like(&self, other: &Self) -> bool {
        self.at == other.at
            && self.components == other.components
            && self.unit == other.unit
            && self.quantity == other.quantity
            && self.measure == other.measure
            && self.shear == other.shear
            && self.frame == other.frame
            && self.values.shape == other.values.shape
    }

    fn fits(&self, shape: &Shape) -> bool {
        let sizes = &self.values.shape;
        let is_at_home = sizes.len() >= self.leading()
            && match (shape, self.at) {
                (Shape::Mesh(mesh), At::Node) => sizes[0] == mesh.node_count(),
                (Shape::Mesh(mesh), At::Element | At::Point) => sizes[0] == mesh.element_count(),
                (Shape::Grid(grid), At::Cell) => sizes[..3] == grid.shape,
                _ => false,
            };
        let trailing = sizes.get(self.leading()..).unwrap_or_default();
        let width = trailing
            .iter()
            .try_fold(1_usize, |all, n| all.checked_mul(*n));
        is_at_home
            && !sizes.contains(&0)
            && width.is_some_and(|n| n <= MAX_WIDTH)
            && (self.at != At::Point || sizes[1] <= MAX_POINTS)
            && (self.components.is_empty() || self.components.len() == self.width())
    }
}

/// The programs of NumerixWeave name the quantity only of a stress and of what is eroded. The names of
/// their other fields are fixed, and a user's own law can have a plastic strain of another kind.
fn name_quantities(
    steps: &mut [Step],
    materials: &[Result<Material, String>],
    made_by: Option<&serde_json::Value>,
) {
    let made_by = made_by.and_then(|by| by.as_str());
    let is_of_solver = matches!(made_by, Some("tiprpo" | "tiprpo-view-index"));
    let is_mises = |one: &Result<Material, String>| {
        let kind = one.as_ref().ok().and_then(|one| one.kind.as_deref());
        kind.is_some_and(|kind| kind.starts_with("elastic-plastic"))
            || one
                .as_ref()
                .is_ok_and(|one| matches!(one.law, Some(Law::Elastic | Law::VonMises)))
    };
    let is_usual = !materials.is_empty() && materials.iter().all(is_mises);
    for (name, field) in steps.iter_mut().flat_map(|step| &mut step.fields) {
        if field.quantity.is_some() {
            continue;
        }
        let is_real = !field.values.dtype.is_whole();
        let is_vector = field.at == At::Node && field.components.iter().eq(["x", "y", "z"]);
        let quantity = match name.as_str() {
            // Only a strain has a kind of shear.
            _ if is_real && field.shear.is_some() => "strain",
            _ if !is_of_solver || !is_real => continue,
            DISPLACEMENT | VELOCITY | ACCELERATION if is_vector => name,
            "peeq" if is_usual && field.at == At::Point && field.values.shape.len() == 2 => {
                PLASTIC_STRAIN
            }
            _ => continue,
        };
        field.quantity = Some(quantity.to_string());
    }
}

impl Array {
    /// Bytes of the whole array; `None` for a size that no file has.
    pub(crate) fn length(&self) -> Option<usize> {
        let count = self
            .shape
            .iter()
            .try_fold(1_usize, |all, n| all.checked_mul(*n))?;
        count.checked_mul(self.dtype.size())
    }
}

impl Results {
    /// Read the index of a folder. An error is a sentence for the user.
    pub fn open(folder: &Path) -> Result<Self, String> {
        let real = folder.canonicalize().map_err(|_| GONE.to_string())?;
        Self::from_file(open_inside(&real, INDEX), folder)
    }

    /// Read an index that Studio keeps elsewhere, for arrays in `folder`.
    pub fn open_apart(index: &Path, folder: &Path) -> Result<Self, String> {
        Self::from_file(File::open(index).ok(), folder)
    }

    fn from_file(file: Option<File>, folder: &Path) -> Result<Self, String> {
        let file = file.ok_or("This run has no index of its results.")?;
        let mut text = String::new();
        let length = file
            .take(MAX_INDEX + 1)
            .read_to_string(&mut text)
            .map_err(|e| format!("The index of the results cannot be read: {e}"))?;
        if length as u64 > MAX_INDEX {
            return Err("The index of the results is too long.".into());
        }
        Self::read(&text, folder)
    }

    /// Check the text of an index for arrays in `folder`.
    pub(super) fn read(text: &str, folder: &Path) -> Result<Self, String> {
        let folder = folder.canonicalize().map_err(|_| GONE.to_string())?;
        let damaged = |e: serde_json::Error| format!("The index of the results is damaged: {e}");
        let head: Head = serde_json::from_str(text).map_err(damaged)?;
        if head.format != FORMAT || head.version != VERSION {
            return Err(format!(
                "The index of the results is of another version ({} {}). This Studio reads {FORMAT} \
                 {VERSION}.",
                head.format, head.version
            ));
        }
        let mut body: Body = serde_json::from_str(text).map_err(damaged)?;
        let facts = match &body.run {
            Some(Ok(run)) => RunFacts::read(run),
            _ => RunFacts::default(),
        };
        let materials: Vec<Result<Material, String>> = body
            .regions
            .into_iter()
            .map(|one| one.map(Material::from))
            .collect();
        name_quantities(&mut body.steps, &materials, head.made_by.as_ref());
        let shape = match (body.mesh, body.grid) {
            (Some(mut mesh), None) => {
                let named = materials.iter().flatten();
                mesh.regions = named
                    .filter_map(|one| Some((one.region?, one.name.clone())))
                    .collect();
                mesh.materials = with_regions(mesh.materials, materials);
                for cells in &mut mesh.cells {
                    cells.formulation =
                        Formulation::with(cells.formulation.take(), &facts.formulation);
                }
                mesh.check()?;
                Shape::Mesh(mesh)
            }
            (None, Some(grid)) => {
                grid.check()?;
                Shape::Grid(grid)
            }
            _ => return Err("The index of the results needs either a mesh or a grid.".into()),
        };
        if let Some(two) = body.steps.windows(2).find(|two| two[0].step >= two[1].step) {
            return Err(format!(
                "The index of the results is damaged: step {} comes after step {}.",
                two[1].step, two[0].step
            ));
        }
        let mut known: BTreeMap<&str, &Field> = BTreeMap::new();
        for (name, field) in body.steps.iter().flat_map(|step| &step.fields) {
            if !known.entry(name).or_insert(field).is_like(field) {
                return Err(format!(
                    "The field {name:?} does not mean the same in all steps of this run."
                ));
            }
        }
        for step in &body.steps {
            if let Some((name, _)) = step.fields.iter().find(|(_, field)| !field.fits(&shape)) {
                return Err(format!(
                    "The field {name:?} of step {} does not fit the mesh or the grid.",
                    step.step
                ));
            }
        }
        Ok(Self {
            folder,
            shape,
            analysis: agreed(body.analysis, facts.analysis, "whether the run is static"),
            deformation: facts.deformation,
            steps: body.steps,
            tables: body.tables,
            made_by: (head.made_by.as_ref())
                .and_then(|by| by.as_str())
                .map(String::from),
            piece: PIECE,
            shares: Mutex::default(),
            is_closed: AtomicBool::new(false),
        })
    }

    /// The index names a table of the solver.
    pub fn has_table(&self, name: &str) -> bool {
        !self.tables[name].is_null()
    }

    /// The file of a table that the index names, and its name.
    pub(crate) fn table(&self, name: &str) -> Result<(File, String), String> {
        let file = self.tables[name]["file"].as_str().ok_or_else(|| {
            format!("The index of the results names no file for the table {name:?}.")
        })?;
        let found = open_inside(&self.folder, file).ok_or_else(|| {
            format!("The file {file:?} is not in the folder of the run, or cannot be read.")
        })?;
        Ok((found, file.into()))
    }

    /// The files of the index are as old as `since`, or older.
    pub(super) fn is_older_than(&self, since: SystemTime) -> bool {
        let mesh = match &self.shape {
            Shape::Grid(_) => Vec::new(),
            Shape::Mesh(mesh) => {
                let sets = [&mesh.node_sets, &mesh.face_sets, &mesh.element_sets];
                let sets = sets.into_iter().flat_map(BTreeMap::values);
                let single = mesh.element_region.iter().chain(&mesh.point_volumes);
                let cells = mesh.cells.iter().map(|cells| &cells.nodes);
                [&mesh.points]
                    .into_iter()
                    .chain(cells)
                    .chain(single)
                    .chain(sets)
                    .collect()
            }
        };
        let fields = self.steps.iter().flat_map(|step| step.fields.values());
        let mut all = mesh.into_iter().chain(fields.map(|field| &field.values));
        all.all(|array| {
            let written = || self.folder.join(&array.file).metadata()?.modified();
            array.numbers.is_some() || written().is_ok_and(|written| written <= since)
        })
    }

    /// Another writing of the same index that has at most more steps.
    pub(super) fn begins(&self, other: &Self) -> bool {
        self.shape == other.shape
            && self.analysis == other.analysis
            && self.deformation == other.deformation
            && other.steps.starts_with(&self.steps)
    }

    pub(crate) fn close(&self) {
        self.is_closed.store(true, Ordering::Relaxed);
    }

    pub(crate) fn go_on(&self) -> Result<(), String> {
        match self.is_closed.load(Ordering::Relaxed) {
            true => Err("The results were closed.".into()),
            false => Ok(()),
        }
    }

    /// Open an array whose file is as long as the index says. Before this, a size is only a claim, so
    /// nothing may be reserved for it.
    fn file(&self, array: &Array) -> Result<Box<dyn Source>, String> {
        if let Some(numbers) = &array.numbers {
            if array.dtype != Number::Int64 || array.shape != [numbers.len()] {
                return Err("The index of the results has a list that does not fit.".into());
            }
            let bytes: Vec<u8> = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
            return Ok(Box::new(Cursor::new(bytes)));
        }
        let name = &array.file;
        let missing =
            || format!("The file {name} is missing, or is not in the folder of this run.");
        let file = open_inside(&self.folder, name).ok_or_else(missing)?;
        let found = file.metadata().map_err(|_| missing())?;
        if array.length().map(|n| n as u64) != Some(found.len()) {
            return Err(format!(
                "The file {name} is not complete, or is not what the index says."
            ));
        }
        Ok(Box::new(file))
    }

    pub(crate) fn check(&self, array: &Array) -> Result<(), String> {
        self.file(array).map(|_| ())
    }

    pub(super) fn reader(&self, array: &Array) -> Result<Reader, String> {
        Ok(Reader {
            file: self.file(array)?,
            name: array.file.clone(),
            dtype: array.dtype,
            bytes: Vec::new(),
            numbers: Vec::new(),
        })
    }

    /// Hand over the numbers in pieces of whole rows. `row` is how many numbers belong together.
    pub(crate) fn for_each_piece(
        &self,
        array: &Array,
        row: usize,
        mut take: impl FnMut(&[f64]) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut reader = self.reader(array)?;
        let piece = (self.piece / (row * array.dtype.size())).max(1) * row;
        let mut left = array.shape.iter().product::<usize>();
        while left > 0 {
            self.go_on()?;
            let count = piece.min(left);
            take(reader.next(count)?)?;
            left -= count;
        }
        Ok(())
    }

    /// Numbers from `first` on, wherever they are in the file.
    pub(super) fn read_part(
        &self,
        array: &Array,
        parts: impl Iterator<Item = usize>,
        length: usize,
        mut take: impl FnMut(&[f64]),
    ) -> Result<(), String> {
        let size = array.dtype.size();
        let mut file = self.file(array)?;
        let mut bytes = vec![0_u8; length * size];
        let mut numbers = Vec::with_capacity(length);
        for first in parts {
            file.seek(SeekFrom::Start((first * size) as u64))
                .map_err(|e| format!("The file {} cannot be read: {e}", array.file))?;
            read_exact(&mut *file, &mut bytes, &array.file)?;
            numbers.clear();
            decode(array.dtype, &bytes, &mut numbers);
            take(&numbers);
        }
        Ok(())
    }

    /// The rows with these numbers, which must rise. Rows that are close to each other are read
    /// together.
    pub(crate) fn rows(
        &self,
        array: &Array,
        row: usize,
        numbers: &[u32],
    ) -> Result<Vec<f64>, String> {
        use std::io::{Seek, SeekFrom};
        let size = row * array.dtype.size();
        let mut file = self.file(array)?;
        let (mut bytes, mut read) = (Vec::new(), Vec::new());
        let mut all = Vec::with_capacity(numbers.len() * row);
        for near in numbers.chunk_by(|a, b| b - a <= NEAR) {
            self.go_on()?;
            let first = near[0] as usize;
            let count = near[near.len() - 1] as usize - first + 1;
            file.seek(SeekFrom::Start((first * size) as u64))
                .map_err(|e| format!("The file {} cannot be read: {e}", array.file))?;
            bytes.resize(count * size, 0);
            read_exact(&mut file, &mut bytes, &array.file)?;
            read.clear();
            decode(array.dtype, &bytes, &mut read);
            match count == near.len() {
                true => all.append(&mut read),
                false => near.iter().for_each(|number| {
                    let start = (*number as usize - first) * row;
                    all.extend_from_slice(&read[start..start + row]);
                }),
            }
        }
        Ok(all)
    }

    /// Node or region numbers. A number outside of `below` is refused.
    pub(crate) fn whole_numbers(
        &self,
        array: &Array,
        row: usize,
        keep: usize,
        below: usize,
    ) -> Result<Vec<u32>, String> {
        self.check(array)?;
        let mut all = Vec::with_capacity(array.shape.iter().product::<usize>() / row * keep);
        self.for_each_piece(array, row, |numbers| {
            for number in numbers.chunks_exact(row).flat_map(|row| &row[..keep]) {
                if *number < 0.0 || *number >= below as f64 {
                    return Err(format!(
                        "The file {} has a number that is not possible.",
                        array.file
                    ));
                }
                all.push(*number as u32);
            }
            Ok(())
        })?;
        Ok(all)
    }
}

/// Where the numbers of an array come from.
trait Source: Read + Seek + Send {}

impl<T: Read + Seek + Send> Source for T {}

/// Reads an array from its start, as many numbers at a time as asked for.
pub(super) struct Reader {
    file: Box<dyn Source>,
    name: String,
    dtype: Number,
    bytes: Vec<u8>,
    numbers: Vec<f64>,
}

impl Reader {
    pub(super) fn next(&mut self, count: usize) -> Result<&[f64], String> {
        self.bytes.resize(count * self.dtype.size(), 0);
        read_exact(&mut *self.file, &mut self.bytes, &self.name)?;
        self.numbers.clear();
        decode(self.dtype, &self.bytes, &mut self.numbers);
        Ok(&self.numbers)
    }
}

/// A file below a folder whose own links have been followed. `None` for a name or a link that leads
/// out of it, and for anything but a plain file: opening a pipe would wait for ever.
pub(super) fn open_inside(folder: &Path, name: &str) -> Option<File> {
    let mut parts = Path::new(name).components().peekable();
    parts.peek()?;
    if !parts.all(|part| matches!(part, Component::Normal(_))) {
        return None;
    }
    let path = folder.join(name).canonicalize().ok()?;
    let is_file = path.starts_with(folder) && path.metadata().ok()?.is_file();
    is_file.then(|| File::open(path).ok()).flatten()
}

fn read_exact(file: &mut dyn Source, bytes: &mut [u8], name: &str) -> Result<(), String> {
    file.read_exact(bytes)
        .map_err(|e| format!("The file {name} cannot be read: {e}"))
}

/// Numbers that one processor decodes at a time.
const SHARE: usize = 1 << 16;

/// Every type fits: whole numbers are node, region or phase numbers, far below 2^53.
fn decode(kind: Number, bytes: &[u8], into: &mut Vec<f64>) {
    macro_rules! numbers {
        ($kind:ty) => {
            into.par_extend(
                bytes
                    .par_chunks_exact(size_of::<$kind>())
                    .with_min_len(SHARE)
                    .map(|b| <$kind>::from_le_bytes(b.try_into().unwrap()) as f64),
            )
        };
    }
    match kind {
        Number::Float32 => numbers!(f32),
        Number::Float64 => numbers!(f64),
        Number::Int32 => numbers!(i32),
        Number::Int64 => numbers!(i64),
        Number::Int8 => numbers!(i8),
        Number::UInt8 => numbers!(u8),
    }
}
