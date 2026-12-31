//! The runs that the window shows, and what it asks about them.
//!
//! Large answers are plain bytes: little-endian numbers of 32 bits, in the order that the function
//! names.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;
use tauri::ipc::Response;
use tauri::Manager;

use super::deformed::{displacements, Displacement};
use super::field::{choices, own, Mean, Over, Probe, Reduce, Reducer};
use super::index::{Array, At, Field, Mesh, Results, Shape, INDEX};
use super::older::{is_same, scale_factor, Prints};
use super::recovery::{points_of, Counts, Drawn, Patches, Recovered, Regions, MOST_SUMS};
use super::surface::{Cut, Elements, Surface};
use super::tensor::{what_is_missing, Choice};
use crate::analysis::compare;
use crate::analysis::cracks;
use crate::analysis::far_crack;
use crate::analysis::mesh_error;
use crate::analysis::selection::{Selected, Selection};
use crate::analysis::sharp_crack;
use crate::analysis::solid::Solid;
use crate::analysis::solver_tables;
use crate::runs;

/// What was asked, the step, and for each face its crack and its number.
type CrackFaces = (cracks::Asked, u64, Vec<(u32, u32)>);

/// More would take the window seconds for each step.
pub(crate) const MAX_TRIANGLES: usize = 2_000_000;
/// The run on the screen, and the one before it.
const KEPT: usize = 2;
const CHANGED: &str = "The results of this run have changed. Show them again.";

type Points = Vec<[f32; 3]>;
/// Which writing of the index this is.
type Stamp = (SystemTime, u64);

/// Where the results of a run are.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Place {
    /// Of the arrays.
    pub folder: PathBuf,
    /// The index, when it is not in this folder but in one of Studio.
    pub index: Option<PathBuf>,
    /// For such an index, what tells its run from another one that is put at the same place.
    pub run: Prints,
}

impl From<&Path> for Place {
    fn from(folder: &Path) -> Self {
        Self {
            folder: folder.to_path_buf(),
            index: None,
            run: Prints::new(),
        }
    }
}

pub(crate) struct Opened {
    place: Place,
    stamp: Stamp,
    /// A later writing of the index that has the same steps and more.
    longer: Mutex<Option<Stamp>>,
    pub(crate) results: Results,
    /// Locked during the search, so that a second question waits for the first.
    surface: Mutex<Option<Arc<Surface>>>,
    /// The last picture with hidden elements, and the points of the mesh, which the next one needs
    /// again.
    part: Mutex<Option<Part>>,
    /// The answer of [`Opened::alive`] for the last step. Without it a click reads all elements.
    alive: Mutex<Option<(u64, Alive)>>,
    /// What the last picture with recovered values needs again in the next step.
    recovery: Mutex<Option<Recovery>>,
    /// The last selection. Each new step or cut on the screen needs it again.
    pub(crate) selected: Mutex<Option<(Selection, Arc<Selected>)>>,
    /// Which elements touch, once an analysis has asked for it.
    solid: Mutex<Option<Arc<Solid>>>,
    /// The faces of the cracks that were found last, so that the picture has those of the list.
    pub(crate) cracks: Mutex<Option<CrackFaces>>,
    /// The last front of a sharp crack, with the elements around it.
    pub(crate) front: Mutex<sharp_crack::Last>,
    /// The last comparison with another run.
    pub(crate) compared: Mutex<compare::Last>,
    /// The error of the mesh in the last step that was asked for.
    pub(crate) mesh_error: Mutex<mesh_error::Last>,
    /// The last crack without sharp faces for which J was asked.
    pub(crate) far_crack: Mutex<far_crack::Last>,
}

/// Elements that are still there, unless all are, and what the window has to know of the others.
pub(crate) type Alive = (Option<Arc<[bool]>>, Eroded);

/// The fits at the nodes of a surface.
#[derive(Clone)]
struct Recovery {
    surface: Arc<Surface>,
    /// See [`Eroded::key`]. Eroded elements take no part, also when they are shown.
    eroded: String,
    /// Integration points in each element.
    points: usize,
    drawn: Arc<Drawn>,
}

/// The elements that are shown, when these are not all.
#[derive(Clone)]
struct Part {
    points: Arc<Points>,
    cut: Option<Cut>,
    /// See [`Eroded::key`]; empty when eroded elements are shown.
    eroded: String,
    surface: Arc<Surface>,
    /// Nodes of the elements that are not eroded, when the eroded ones are hidden.
    alive_nodes: Option<Arc<Vec<bool>>>,
}

/// Two numbers and their places, the lowest first.
type Ends = [(f32, usize); 2];

/// The numbers of a picture.
pub(super) struct Numbers {
    mean: Mean,
    /// See [`Opened::numbers`].
    range: Ends,
    is_all: bool,
    /// For recovered values: their range, how many come from where, and whether none is missing.
    on_surface: Option<(Ends, Counts, bool)>,
    pub(super) numbers: Vec<f32>,
}

impl Numbers {
    /// The lowest and the highest number that the colours stand for. Not a number, when there is
    /// none.
    pub(super) fn drawn_range(&self) -> [f32; 2] {
        self.on_surface
            .map_or(self.range, |(range, ..)| range)
            .map(|(number, _)| number)
    }
}

/// The eroded elements of a step.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Eroded {
    pub count: usize,
    /// The same for two steps with the same eroded elements, which have the same surface.
    pub key: String,
}

#[derive(Default)]
pub struct Views {
    runs: Mutex<Vec<Arc<Opened>>>,
    /// How often the window has closed its results. Changed only with the lock of the runs.
    closings: AtomicU64,
}

#[derive(Debug, Serialize)]
pub struct FieldInfo {
    pub at: &'static str,
    pub components: Vec<String>,
    pub unit: Option<String>,
    pub measure: Option<String>,
    pub quantity: Option<String>,
    /// The numbers that can be shown, the best first.
    pub choices: Vec<Choice>,
    /// Why there are no invariants, for a field that looks like a tensor.
    pub missing: Option<String>,
    /// Integration points in each element, else 1.
    pub points: usize,
    /// There are values at nodes, recovered from those at the integration points.
    pub can_recover: bool,
    /// Why not, for a field with real numbers at integration points.
    pub why_not: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct StepInfo {
    pub step: u64,
    pub time: Option<f64>,
    pub fields: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct GridInfo {
    pub shape: [usize; 3],
    pub spacing: [f64; 3],
    pub origin: [f64; 3],
}

#[derive(Debug, Serialize)]
pub struct Overview {
    /// To be sent with every question: numbers of another writing would not fit the picture.
    pub version: String,
    pub grid: Option<GridInfo>,
    pub elements: usize,
    pub nodes: usize,
    pub length_unit: Option<String>,
    /// The run says to which region each element belongs.
    pub has_regions: bool,
    /// Their numbers and words for them, where the run has a list.
    pub regions: Vec<(i64, String)>,
    /// Their names.
    pub node_sets: Vec<String>,
    pub face_sets: Vec<String>,
    pub element_sets: Vec<String>,
    /// The solver has written energies for every step.
    pub has_energies: bool,
    /// Node sets for which it has written the force for every step.
    pub reactions: Vec<String>,
    pub steps: Vec<StepInfo>,
    pub fields: BTreeMap<String, FieldInfo>,
    /// Fields that can move the nodes of the mesh.
    pub displacements: Vec<Displacement>,
}

/// What is asked for: a field, or one layer of it.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Wanted {
    pub step: u64,
    pub field: String,
    pub reduce: Reduce,
    /// Axis and place of a layer of a grid.
    pub layer: Option<(usize, usize)>,
    /// A cut through a mesh. The numbers are for the faces that it leaves.
    #[serde(default)]
    pub cut: Option<Cut>,
    /// Leave out the elements that are eroded in this step.
    #[serde(default)]
    pub without_eroded: bool,
    /// Values at nodes, recovered from those at the integration points.
    #[serde(default)]
    pub recovered: bool,
    /// Which of the numbers at its integration points an element shows. Not for recovered values.
    #[serde(default)]
    pub over: Over,
}

fn stamp_of(place: &Place) -> Result<Stamp, String> {
    let gone = |_| "This run has no index of its results.".to_string();
    let index = place.index.clone();
    let found = index.unwrap_or_else(|| place.folder.join(INDEX));
    let found = found.metadata().map_err(gone)?;
    if !is_same(&place.folder, &place.run) {
        return Err(CHANGED.into());
    }
    Ok((found.modified().map_err(gone)?, found.len()))
}

fn read_index(place: &Place) -> Result<Results, String> {
    let mut results = match &place.index {
        Some(index) => Results::open_apart(index, &place.folder)?,
        None => Results::open(&place.folder)?,
    };
    if let Shape::Mesh(mesh) = &mut results.shape {
        mesh.scale_factor = (mesh.scale_factor).or_else(|| scale_factor(&place.folder));
    }
    Ok(results)
}

impl Opened {
    fn version(&self) -> String {
        let since = self.stamp.0.duration_since(SystemTime::UNIX_EPOCH);
        format!("{}-{}", since.unwrap_or_default().as_nanos(), self.stamp.1)
    }

    fn names(&self, of: impl Fn(&Mesh) -> &BTreeMap<String, Array>) -> Vec<String> {
        match &self.results.shape {
            Shape::Mesh(mesh) => of(mesh).keys().cloned().collect(),
            Shape::Grid(_) => Vec::new(),
        }
    }

    /// What is in memory is still true. A run that goes on writes its index again for each new step,
    /// which changes nothing about the others. A file that is newer than the index was written again.
    pub(crate) fn is_valid(&self) -> Result<bool, String> {
        let now = stamp_of(&self.place)?;
        if now == self.stamp {
            return Ok(true);
        }
        let mut longer = self.longer.lock().unwrap_or_else(PoisonError::into_inner);
        if *longer == Some(now) {
            return Ok(true);
        }
        let other = read_index(&self.place);
        let is_longer = other.is_ok_and(|other| self.results.begins(&other))
            && self.results.is_older_than(self.stamp.0);
        // The index that was read is the one that was looked at.
        if !is_longer || stamp_of(&self.place)? != now {
            return Ok(false);
        }
        *longer = Some(now);
        Ok(true)
    }

    /// Tells this writing of a run from all others.
    pub(crate) fn name(&self) -> String {
        format!("{} {}", self.version(), self.place.folder.display())
    }

    pub(crate) fn overview(&self) -> Overview {
        let mut fields = BTreeMap::new();
        // The answer looks at every entry of the mesh, and depends only on the number of points.
        let mut known = BTreeMap::new();
        for (name, field) in self.results.steps.iter().flat_map(|step| &step.fields) {
            // A field is alike in all steps.
            if fields.contains_key(name) {
                continue;
            }
            let is_at_points = field.at == At::Point && !field.values.dtype.is_whole();
            let recovery = match &self.results.shape {
                Shape::Mesh(mesh) if is_at_points => {
                    let of_count = known.entry(field.values.shape[1]);
                    let answer = of_count.or_insert_with(|| points_of(mesh, field).map(|_| ()));
                    Some(answer.clone())
                }
                _ => None,
            };
            let info = FieldInfo {
                can_recover: matches!(recovery, Some(Ok(()))),
                why_not: recovery.and_then(Result::err),
                at: match field.at {
                    At::Node => "node",
                    At::Element | At::Point => "element",
                    At::Cell => "cell",
                },
                components: field.components.clone(),
                unit: field.unit.clone(),
                measure: field.measure.clone(),
                quantity: field.quantity.clone(),
                choices: (choices(field).into_iter())
                    .map(|reduce| Choice::new(reduce, field))
                    .collect(),
                missing: what_is_missing(field),
                points: match field.at {
                    At::Point => field.values.shape[1],
                    _ => 1,
                },
            };
            fields.insert(name.clone(), info);
        }
        let (grid, elements, nodes, length_unit) = match &self.results.shape {
            Shape::Mesh(mesh) => (
                None,
                mesh.element_count(),
                mesh.node_count(),
                &mesh.length_unit,
            ),
            Shape::Grid(grid) => {
                let info = GridInfo {
                    shape: grid.shape,
                    spacing: grid.spacing,
                    origin: grid.origin,
                };
                (
                    Some(info),
                    grid.shape.iter().product(),
                    0,
                    &grid.length_unit,
                )
            }
        };
        Overview {
            version: self.version(),
            grid,
            elements,
            nodes,
            length_unit: length_unit.clone(),
            has_regions: matches!(&self.results.shape,
                Shape::Mesh(mesh) if mesh.element_region.is_some()),
            regions: match &self.results.shape {
                Shape::Mesh(mesh) => (mesh.regions.iter())
                    .map(|(number, _)| (*number, mesh.region_words(*number)))
                    .collect(),
                Shape::Grid(_) => Vec::new(),
            },
            node_sets: self.names(|mesh| &mesh.node_sets),
            face_sets: self.names(|mesh| &mesh.face_sets),
            element_sets: self.names(|mesh| &mesh.element_sets),
            has_energies: self.results.has_table(solver_tables::ENERGIES),
            reactions: solver_tables::sets(&self.results),
            steps: self
                .results
                .steps
                .iter()
                .map(|step| StepInfo {
                    step: step.step,
                    time: step.time,
                    fields: step.fields.keys().cloned().collect(),
                })
                .collect(),
            fields,
            displacements: displacements(&self.results),
        }
    }

    pub(crate) fn solid(&self) -> Result<Arc<Solid>, String> {
        let mut known = self.solid.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(solid) = known.as_ref() {
            return Ok(solid.clone());
        }
        let solid = Arc::new(Solid::read(&self.results)?);
        *known = Some(solid.clone());
        Ok(solid)
    }

    /// That of the whole mesh, whatever the picture leaves out.
    pub(crate) fn outer_surface(&self) -> Result<Arc<Surface>, String> {
        self.surface().map(|(surface, _)| surface)
    }

    /// The surface, and the points of the mesh when they had to be read for it.
    fn surface(&self) -> Result<(Arc<Surface>, Option<Points>), String> {
        let Shape::Mesh(mesh) = &self.results.shape else {
            return Err("This run has a grid, which is shown in layers.".into());
        };
        let mut known = self.surface.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(surface) = known.as_ref() {
            return Ok((surface.clone(), None));
        }
        let points = self.results.points(mesh)?;
        let surface = Arc::new(Surface::find(&self.results, mesh, &points)?);
        *known = Some(surface.clone());
        Ok((surface, Some(points)))
    }

    pub(crate) fn alive(&self, step: u64) -> Result<Alive, String> {
        let mut last = self.alive.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, known)) = last.as_ref().filter(|(of, _)| *of == step) {
            return Ok(known.clone());
        }
        let alive = self.results.alive(step)?;
        let count = alive
            .iter()
            .flatten()
            .filter(|is_alive| !**is_alive)
            .count();
        let key = match (&alive, count) {
            (Some(alive), 1..) => {
                let bytes: Vec<u8> = alive.iter().map(|is_alive| u8::from(*is_alive)).collect();
                format!("{:x}", Sha256::digest(bytes))
            }
            _ => String::new(),
        };
        let alive = alive.filter(|_| count > 0).map(Arc::from);
        let found = (alive, Eroded { count, key });
        *last = Some((step, found.clone()));
        Ok(found)
    }

    pub(super) fn eroded(&self, step: u64) -> Result<Eroded, String> {
        self.alive(step).map(|(_, eroded)| eroded)
    }

    /// The surface that is left by a cut and without the elements that are eroded in a step.
    fn part(
        &self,
        cut: Option<Cut>,
        alive: Option<Arc<[bool]>>,
        eroded: &str,
    ) -> Result<Part, String> {
        let Shape::Mesh(mesh) = &self.results.shape else {
            return Err("This run has a grid, which is shown in layers.".into());
        };
        let (whole, points) = self.surface()?;
        let mut last = self.part.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(last) = last
            .as_ref()
            .filter(|last| last.cut == cut && last.eroded == eroded)
        {
            return Ok(last.clone());
        }
        let points = match (last.as_ref(), points) {
            (Some(last), _) => last.points.clone(),
            (None, Some(points)) => Arc::new(points),
            (None, None) => Arc::new(self.results.points(mesh)?),
        };
        let elements = Elements::read(&self.results, mesh)?;
        let alive_nodes = alive
            .as_ref()
            .map(|alive| elements.nodes_of(&self.results, mesh, alive))
            .transpose()?
            .map(Arc::new);
        let mut is_shown =
            alive.map_or_else(|| vec![true; mesh.element_count()], |alive| alive.to_vec());
        if let Some(cut) = cut {
            elements.cut(&points, cut, &mut is_shown)?;
        }
        let surface = whole.of_shown(&self.results, &elements, &points, &is_shown)?;
        let part = Part {
            points,
            cut,
            eroded: eroded.to_string(),
            surface: Arc::new(surface),
            alive_nodes,
        };
        *last = Some(part.clone());
        Ok(part)
    }

    /// The faces that are drawn, and the points of the mesh when they are at hand. `eroded_in` is the
    /// step whose eroded elements are left out.
    pub(super) fn drawn_faces(
        &self,
        cut: Option<Cut>,
        eroded_in: Option<u64>,
    ) -> Result<(Arc<Surface>, Option<Arc<Points>>), String> {
        let (alive, eroded) = eroded_in.map(|step| self.alive(step)).transpose()?.unzip();
        let alive = alive.flatten();
        let (surface, points) = if cut.is_some() || alive.is_some() {
            let key = eroded.map(|eroded| eroded.key).unwrap_or_default();
            let part = self.part(cut, alive, &key)?;
            (part.surface, Some(part.points))
        } else {
            let (surface, points) = self.surface()?;
            (surface, points.map(Arc::new))
        };
        let triangles = surface.triangles();
        if triangles > MAX_TRIANGLES {
            return Err(format!(
                "This surface has {triangles} triangles. Studio shows at most {MAX_TRIANGLES}."
            ));
        }
        Ok((surface, points))
    }

    /// The same, always with the points.
    pub(crate) fn faces(
        &self,
        cut: Option<Cut>,
        eroded_in: Option<u64>,
    ) -> Result<(Arc<Surface>, Arc<Points>), String> {
        let (surface, points) = self.drawn_faces(cut, eroded_in)?;
        let points = match (points, &self.results.shape) {
            (Some(points), _) => points,
            (None, Shape::Mesh(mesh)) => Arc::new(self.results.points(mesh)?),
            (None, Shape::Grid(_)) => return Err(CHANGED.into()),
        };
        Ok((surface, points))
    }

    /// The lowest x, y and z of the whole part, then the highest, whatever is hidden.
    pub(super) fn ends(&self, points: &[[f32; 3]]) -> Result<[[f32; 3]; 2], String> {
        Ok(self.surface()?.0.ends(points))
    }

    /// The number of faces; the ends of the whole part; for each face the places of its four
    /// corners, x, y and z; then the element behind each face; then the four nodes of each face. A
    /// triangle has its last twice. `eroded_in` is the step whose eroded elements are left out.
    pub(super) fn picture(
        &self,
        cut: Option<Cut>,
        eroded_in: Option<u64>,
    ) -> Result<Vec<u8>, String> {
        let (surface, points) = self.faces(cut, eroded_in)?;
        let faces = surface.corners.len();
        let mut bytes = Vec::with_capacity(28 + faces * 68);
        bytes.extend((faces as u32).to_le_bytes());
        for x in self.ends(&points)?.into_iter().flatten() {
            bytes.extend(x.to_le_bytes());
        }
        for x in surface.places(&points) {
            bytes.extend(x.to_le_bytes());
        }
        for element in &surface.owner {
            bytes.extend(element.to_le_bytes());
        }
        for node in surface.corners.iter().flat_map(own) {
            bytes.extend(node.to_le_bytes());
        }
        Ok(bytes)
    }

    /// The numbers at a node, an element or a cell. A node is eroded with all its elements, which is
    /// looked up only when these are left out of the picture.
    pub(super) fn probe(&self, wanted: &Wanted, place: &[usize]) -> Result<Probe, String> {
        let step = wanted.step;
        let results = &self.results;
        let mut probe = results.probe(step, &wanted.field, wanted.reduce, place)?;
        probe.value = probe.shown(wanted.over);
        let is_at_nodes = results.is_at_nodes(step, &wanted.field)?;
        probe.is_eroded = match (&results.shape, is_at_nodes) {
            (Shape::Grid(_), _) => false,
            // The value stands without this note, so a run that names them badly still shows it.
            (Shape::Mesh(_), false) => results.is_eroded(step, place[0]).unwrap_or(false),
            (Shape::Mesh(_), true) if wanted.without_eroded => {
                let (alive, eroded) = self.alive(step)?;
                let part = alive.map(|alive| self.part(wanted.cut, Some(alive), &eroded.key));
                let nodes = part.transpose()?.and_then(|part| part.alive_nodes);
                nodes.is_some_and(|nodes| !nodes[place[0]])
            }
            _ => false,
        };
        Ok(probe)
    }

    /// The fits for a surface. One lock for all, so that a second question waits for the first.
    fn drawn(
        &self,
        mesh: &Mesh,
        field: &Field,
        surface: &Arc<Surface>,
        alive: Option<&[bool]>,
        eroded: &str,
    ) -> Result<Arc<Drawn>, String> {
        let points = points_of(mesh, field)?;
        let mut last = self.recovery.lock().unwrap_or_else(PoisonError::into_inner);
        let is_same = |last: &&Recovery| {
            Arc::ptr_eq(&last.surface, surface) && last.eroded == eroded && last.points == points
        };
        if let Some(last) = last.as_ref().filter(is_same) {
            return Ok(last.drawn.clone());
        }
        // Both together would need twice the memory.
        *last = None;
        let drawn = Arc::new(Drawn::new(&self.results, mesh, points, surface, alive)?);
        *last = Some(Recovery {
            surface: surface.clone(),
            eroded: eroded.to_string(),
            points,
            drawn: drawn.clone(),
        });
        Ok(drawn)
    }

    /// The recovered values at a node, one for each region that meets there. They do not depend on a
    /// cut, because elements beyond it still take part in the fit.
    pub(crate) fn probe_recovered(
        &self,
        wanted: &Wanted,
        node: usize,
    ) -> Result<Vec<Recovered>, String> {
        let results = &self.results;
        let field = results.field(wanted.step, &wanted.field)?;
        let Shape::Mesh(mesh) = &results.shape else {
            return Err("This run has a grid, and no nodes.".into());
        };
        let points = points_of(mesh, field)?;
        let reducer = Reducer::new(wanted.reduce, field)?;
        if node >= mesh.node_count() {
            return Err("There is no such place in this field.".into());
        }
        let node = node as u32;
        let (alive, eroded) = self.alive(wanted.step)?;
        let last = self
            .recovery
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let known = last.filter(|last| {
            last.eroded == eroded.key && last.points == points && last.drawn.patches.has(node)
        });
        if let Some(known) = known {
            return known.drawn.patches.at(results, field, reducer, node);
        }
        let regions = Regions::read(results, mesh)?;
        let mut wanted = vec![false; mesh.node_count()];
        wanted[node as usize] = true;
        let alive = alive.as_deref();
        Patches::new(results, mesh, points, &regions, alive, &wanted, MOST_SUMS)?
            .at(results, field, reducer, node)
    }

    /// Four numbers for each face of the surface, or one for each cell of a layer.
    pub(super) fn read_numbers(&self, wanted: &Wanted) -> Result<Numbers, String> {
        let Wanted {
            step,
            field,
            reduce,
            layer,
            cut,
            without_eroded,
            recovered,
            over,
        } = wanted;
        let results = &self.results;
        let mut on_surface = None;
        let (mean, range, is_all, numbers) = match (&results.shape, layer) {
            (Shape::Grid(_), Some((axis, place))) if !recovered => {
                let numbers = results.slice(*step, field, *reduce, *axis, *place)?;
                (Mean::None, range_of(&numbers), is_whole(&numbers), numbers)
            }
            (Shape::Mesh(mesh), None) => {
                let (alive, eroded) = match *without_eroded || *recovered {
                    true => self.alive(*step)?,
                    false => (None, Eroded::default()),
                };
                let left = alive.as_ref().filter(|_| *without_eroded);
                let part = match cut.is_some() || left.is_some() {
                    true => {
                        let key = left.map_or("", |_| &eroded.key);
                        Some(self.part(*cut, left.cloned(), key)?)
                    }
                    false => None,
                };
                let surface = match &part {
                    Some(part) => part.surface.clone(),
                    None => self.surface()?.0,
                };
                let mut fits = None;
                let drawn;
                if *recovered {
                    let field = results.field(*step, field)?;
                    if !Choice::new(*reduce, field).can_recover {
                        return Err("There are no recovered values of this number, because it \
                                    jumps between plus and minus."
                            .into());
                    }
                    let reducer = Reducer::new(*reduce, field)?;
                    drawn = self.drawn(mesh, field, &surface, alive.as_deref(), &eroded.key)?;
                    fits = Some((drawn.step(reducer, field.width()), drawn.counts));
                }
                let values = results.values_and(*step, field, *reduce, *over, |rows| {
                    if let Some((fits, _)) = &mut fits {
                        fits.take(rows);
                    }
                })?;
                // What is eroded no longer counts for the range either.
                let counts = match values.is_at_nodes {
                    true => (part.as_ref())
                        .and_then(|part| part.alive_nodes.as_deref().map(Vec::as_slice)),
                    false => left.map(|alive| &**alive),
                };
                let all = &values.numbers;
                let (range, is_all) = match counts {
                    None => (range_of(all), is_whole(all)),
                    Some(counts) => {
                        let some: Vec<f32> = (all.iter().zip(counts))
                            .map(|(x, counts)| if *counts { *x } else { f32::NAN })
                            .collect();
                        let is_all =
                            (some.iter().zip(counts)).all(|(x, counts)| x.is_finite() || !*counts);
                        (range_of(&some), is_all)
                    }
                };
                let numbers = match fits {
                    None => surface.numbers(&values),
                    Some((fits, counts)) => {
                        let numbers = fits.numbers();
                        let range = range_of(&numbers).map(|(number, place)| {
                            (number, own(&surface.corners[place / 4])[place % 4] as usize)
                        });
                        on_surface = Some((range, counts, is_whole(&numbers)));
                        numbers
                    }
                };
                (values.mean, range, is_all, numbers)
            }
            _ => return Err("A layer goes with a grid, and only with a grid.".into()),
        };
        Ok(Numbers {
            mean,
            range,
            is_all,
            on_surface,
            numbers,
        })
    }

    /// A sum: 1 when the numbers are means, 4 when these are weighted by volume, 32 when some of
    /// these are plain all the same, 2 when a number is missing somewhere, 8 for recovered values, 16
    /// when one of these is missing on the surface; the lowest and the highest, and where they are.
    /// With recovered values, then the lowest and the highest of these on the surface with their
    /// nodes, and at how many of its nodes the value is a mean because no fit holds, comes from the
    /// fits of neighbours, or from linear fits where quadratic ones were wanted. Then the numbers:
    /// four for each face of the surface, or one for each cell of a layer.
    ///
    /// The first lowest and highest are those of the raw values of the whole mesh, also inside of it
    /// and beyond a cut, but without eroded elements that are left out; or of the layer.
    pub(super) fn numbers(&self, wanted: &Wanted) -> Result<Vec<u8>, String> {
        let Numbers {
            mean,
            range,
            is_all,
            on_surface,
            numbers,
        } = self.read_numbers(wanted)?;
        let mut bytes = Vec::with_capacity(48 + numbers.len() * 4);
        let marks = 2 * u32::from(!is_all)
            + match mean {
                Mean::None => 0,
                Mean::Plain => 1,
                Mean::Weighted => 1 + 4,
                Mean::Mixed => 1 + 4 + 32,
            }
            + on_surface.map_or(0, |(_, _, is_all)| 8 + 16 * u32::from(!is_all));
        let add_range = |bytes: &mut Vec<u8>, range: Ends| {
            for (number, place) in range {
                bytes.extend(number.to_le_bytes());
                bytes.extend((place as u32).to_le_bytes());
            }
        };
        bytes.extend(marks.to_le_bytes());
        add_range(&mut bytes, range);
        if let Some((range, counts, _)) = on_surface {
            let Counts {
                means,
                neighbours,
                linear,
            } = counts;
            add_range(&mut bytes, range);
            for count in [means, neighbours, linear] {
                bytes.extend((count as u32).to_le_bytes());
            }
        }
        for number in numbers {
            let shown = if number.is_finite() { number } else { f32::NAN };
            bytes.extend(shown.to_le_bytes());
        }
        Ok(bytes)
    }
}

fn is_whole(numbers: &[f32]) -> bool {
    numbers.iter().all(|x| x.is_finite())
}

/// The lowest and the highest number and their places. Not a number, when there is none.
fn range_of(numbers: &[f32]) -> Ends {
    let mut range = [(f32::NAN, 0); 2];
    for (place, x) in numbers.iter().enumerate().filter(|(_, x)| x.is_finite()) {
        if range[0].0.is_nan() || *x < range[0].0 {
            range[0] = (*x, place);
        }
        if range[1].0.is_nan() || *x > range[1].0 {
            range[1] = (*x, place);
        }
    }
    range
}

impl Views {
    fn lock(&self) -> MutexGuard<'_, Vec<Arc<Opened>>> {
        self.runs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The results in a folder, from memory when the index is as it was.
    pub(crate) fn open(&self, place: impl Into<Place>) -> Result<Arc<Opened>, String> {
        let place = place.into();
        let stamp = stamp_of(&place)?;
        let is_it = |run: &Arc<Opened>| run.place == place && run.stamp == stamp;
        let closings = self.closings.load(Ordering::Relaxed);
        let known = self.lock().iter().find(|run| is_it(run)).cloned();
        let run = match known {
            Some(run) => run,
            // Without the lock: a long index must not hold up the others, nor the closing.
            None => Arc::new(Opened {
                stamp,
                longer: Mutex::default(),
                results: read_index(&place)?,
                place,
                surface: Mutex::default(),
                part: Mutex::default(),
                alive: Mutex::default(),
                recovery: Mutex::default(),
                selected: Mutex::default(),
                solid: Mutex::default(),
                cracks: Mutex::default(),
                front: Mutex::default(),
                compared: Mutex::default(),
                mesh_error: Mutex::default(),
                far_crack: Mutex::default(),
            }),
        };
        self.keep(run, closings)
    }

    /// Keeps a run in memory, unless the window has closed its results while it was read.
    pub(super) fn keep(&self, run: Arc<Opened>, closings: u64) -> Result<Arc<Opened>, String> {
        let mut all = self.lock();
        if self.closings.load(Ordering::Relaxed) != closings {
            run.results.close();
            run.results.go_on()?;
        }
        let is_it = |other: &&Arc<Opened>| other.place == run.place && other.stamp == run.stamp;
        let run = all.iter().find(is_it).cloned().unwrap_or(run);
        let (same, mut others): (Vec<_>, Vec<_>) =
            all.drain(..).partition(|other| other.place == run.place);
        for gone in same.iter().filter(|other| !Arc::ptr_eq(other, &run)) {
            gone.results.close();
        }
        for gone in others.drain((KEPT - 1).min(others.len())..) {
            gone.results.close();
        }
        all.push(run.clone());
        all.append(&mut others);
        Ok(run)
    }

    /// Where the results in the folder of a run are, when they are open with this version. That
    /// saves a search through all files of the run for each question.
    pub(crate) fn place_in(&self, run: &Path, version: &str) -> Option<Place> {
        let all = self.lock();
        let is_it = |known: &&Arc<Opened>| {
            known.place.folder.starts_with(run) && known.version() == version
        };
        let place = all.iter().find(is_it)?.place.clone();
        drop(all);
        stamp_of(&place).is_ok().then_some(place)
    }

    pub(crate) fn same(
        &self,
        place: impl Into<Place>,
        version: &str,
    ) -> Result<Arc<Opened>, String> {
        let place = place.into();
        let is_it = |run: &&Arc<Opened>| run.place == place && run.version() == version;
        let known = self.lock().iter().find(is_it).cloned();
        let run = match known {
            Some(run) => run,
            None => self.open(place.clone())?,
        };
        match run.version() == version && run.is_valid()? {
            true => Ok(run),
            false => Err(CHANGED.into()),
        }
    }

    /// Forget all runs, and end the work on them.
    pub(crate) fn close(&self) {
        let mut all = self.lock();
        self.closings.fetch_add(1, Ordering::Relaxed);
        for run in all.drain(..) {
            run.results.close();
        }
    }
}

/// Work on a run that the window shows.
pub(crate) async fn with_run<T: Send + 'static>(
    app: tauri::AppHandle,
    run_id: String,
    version: Option<String>,
    work: impl FnOnce(&Opened) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    with_run_in(
        |app| app.state::<Views>().inner(),
        app,
        run_id,
        version,
        work,
    )
    .await
}

pub(crate) async fn with_run_in<T: Send + 'static>(
    views: fn(&tauri::AppHandle) -> &Views,
    app: tauri::AppHandle,
    run_id: String,
    version: Option<String>,
    work: impl FnOnce(&Opened) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let handle = app.clone();
    runs::with_places(app, move |places, _| {
        let views = views(&handle);
        let folder = runs::run_folder(places, &run_id)?;
        let known = (version.as_ref()).and_then(|version| views.place_in(&folder, version));
        let place = known.map_or_else(|| runs::results_in(places, &folder), Ok)?;
        let run = match version {
            Some(version) => views.same(place.clone(), &version)?,
            None => views.open(place.clone())?,
        };
        while_valid([&run], || work(&run))
    })
    .await
}

/// The files are read after the index. A run that starts again meanwhile replaces them, and one that goes
/// on only adds steps.
pub(crate) fn while_valid<T, const N: usize>(
    runs: [&Opened; N],
    work: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let answer = work()?;
    for run in runs {
        if !run.is_valid()? {
            return Err(CHANGED.into());
        }
    }
    Ok(answer)
}

/// Work on the run that the window shows together with another one.
pub(crate) async fn with_two_runs<T: Send + 'static>(
    views: fn(&tauri::AppHandle) -> &Views,
    app: tauri::AppHandle,
    [run, other]: [(String, String); 2],
    work: impl FnOnce(&Opened, &Opened) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let handle = app.clone();
    runs::with_places(app, move |places, _| {
        let views = views(&handle);
        // The shown one last, so that it is the one that stays when a third is opened.
        let open = |(run_id, version): (String, String)| {
            let folder = runs::run_folder(places, &run_id)?;
            let known = views.place_in(&folder, &version);
            let place = known.map_or_else(|| runs::results_in(places, &folder), Ok)?;
            views.same(place, &version)
        };
        let other = open(other)?;
        let own = open(run)?;
        while_valid([&own, &other], || work(&own, &other))
    })
    .await
}

#[tauri::command]
pub async fn view_open(app: tauri::AppHandle, run_id: String) -> Result<Overview, String> {
    with_run(app, run_id, None, |run| Ok(run.overview())).await
}

#[tauri::command]
pub async fn view_surface(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    cut: Option<Cut>,
    eroded_in: Option<u64>,
) -> Result<Response, String> {
    let bytes = with_run(app, run_id, Some(version), move |run| {
        run.picture(cut, eroded_in)
    })
    .await?;
    Ok(Response::new(bytes))
}

#[tauri::command]
pub async fn view_values(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    wanted: Wanted,
) -> Result<Response, String> {
    let bytes = with_run(app, run_id, Some(version), move |run| run.numbers(&wanted)).await?;
    Ok(Response::new(bytes))
}

#[tauri::command]
pub async fn view_probe(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    wanted: Wanted,
    place: Vec<usize>,
) -> Result<Probe, String> {
    with_run(app, run_id, Some(version), move |run| {
        run.probe(&wanted, &place)
    })
    .await
}

#[tauri::command]
pub async fn view_probe_recovered(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    wanted: Wanted,
    node: usize,
) -> Result<Vec<Recovered>, String> {
    with_run(app, run_id, Some(version), move |run| {
        run.probe_recovered(&wanted, node)
    })
    .await
}

#[tauri::command]
pub async fn view_eroded(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    step: u64,
) -> Result<Eroded, String> {
    with_run(app, run_id, Some(version), move |run| run.eroded(step)).await
}

/// Give the memory back.
#[tauri::command]
pub fn view_close(views: tauri::State<'_, Views>) {
    views.close();
}
