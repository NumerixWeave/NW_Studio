//! Earlier runs, read from the results folder.
//!
//! The service gives each run a folder named after its id, and the applications of NumerixWeave
//! put the configuration there as `config.yaml`. Studio adds what the folder lacks: how the run
//! ended (`studio-run.json`), the setup as the user wrote it (`studio-setup.json`), because
//! `config.yaml` has other paths in it, and the end of the output (`studio-run.log`).
//!
//! The case tools of NumerixWeave keep the runs of a frozen case beside the case, in
//! `frozen/<name>/runs/<run>/`. The runs of the open case are listed as well; their id is the
//! whole path. The same holds for runs in a folder that the user has added, such as one that was
//! fetched from a cluster. The list of these folders is in the settings of Studio and never in a
//! results folder, where a copied file could name any folder of the computer.
//!
//! Studio can add an index to a run that has none (`view/older`). In the results folder it goes beside
//! the results. For every other run, and where that is not possible, it goes to a folder of Studio, so
//! that frozen, copied and read-only runs stay as they are. An index that Studio wrote can be made again.
//! Nothing in this module deletes or changes a file of a run, except the notes of Studio on its own
//! runs.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;
use tauri::Manager;

use crate::blender::{ask, change};
use crate::results::load_settings;
use crate::view::index::INDEX;
use crate::view::older;
use crate::view::open::Place;
use crate::AppState;

const CONFIG: &str = "config.yaml";
const RECORD: &str = "studio-run.json";
const SETUP: &str = "studio-setup.json";
/// Folders and files of a frozen case.
const FROZEN: &str = "frozen";
const FROZEN_RUNS: &str = "runs";
const LOCK: &str = "experiment.lock.json";
/// Left by an application that failed.
const FAILURE: &str = "failure.txt";
const LOG: &str = "studio-run.log";
/// Written by the service for a run on several processes.
const SERVICE_LOGS: &str = "diagnostics";
const SETTINGS_FILE: &str = "settings.toml";
/// Folder in the data of Studio for indexes of runs that it does not write to.
const INDEXES: &str = "result-indexes";
const NO_FOLDER: &str = "Results are kept in a temporary folder, so there is no list of runs.";
const SHOWN_ALREADY: &str = "The results of this run can be shown already.";
const LOG_TAIL: u64 = 64 * 1024;
/// Enough for the head of a configuration, where the name is.
const HEAD: u64 = 16 * 1024;
/// A run with more entries than this is not searched further for something to show.
const MAX_ENTRIES: usize = 20_000;
/// Folders that are looked at in one that the user has added, the newest first.
const MAX_ADDED: usize = 2000;
/// The output of a run is not further below its folder, for a run without any other sign.
const OUTPUT_DEPTH: usize = 2;

/// Where runs may be, and where Studio keeps the indexes that it does not put beside the results.
#[derive(Debug, Clone, Default)]
pub struct Places {
    /// The results folder. Without one, results are temporary.
    pub results: Option<PathBuf>,
    /// Chosen by the user, with all links followed.
    pub added: Vec<PathBuf>,
    pub indexes: PathBuf,
}

/// What Studio knows about a run. A missing value leaves the stored one as it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunRecord {
    pub app_id: Option<String>,
    pub name: Option<String>,
    /// `running`, `done`, `failed` or `cancelled`.
    pub state: Option<String>,
    pub exit_code: Option<i64>,
    pub options: Option<serde_json::Value>,
    /// What the check said about the case before the start.
    pub notes: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct RunEntry {
    pub run_id: String,
    pub name: String,
    /// Milliseconds since 1970.
    pub started_ms: Option<u64>,
    pub record: Option<RunRecord>,
    /// Started in a terminal, from a frozen case.
    pub frozen: bool,
    /// The folder that the user has added, for a run in it.
    pub added: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RunList {
    pub runs: Vec<RunEntry>,
    /// Why the runs in the results folder are not among them.
    pub problem: Option<String>,
    /// Those that the user has added, also when there is no run in them now.
    pub folders: Vec<AddedFolder>,
}

#[derive(Debug, Serialize)]
pub struct AddedFolder {
    pub folder: String,
    /// Runs in it that are in the list.
    pub runs: usize,
    /// Why they are not, or not all.
    pub problem: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RunDetails {
    pub folder: String,
    /// Path to show in the file manager.
    pub shown: String,
    pub config: Option<String>,
    pub has_setup: bool,
    /// File for a 3D viewer, relative to the folder of the run.
    pub viewable: Option<String>,
    /// Studio can show the results itself.
    pub has_results: bool,
    /// It cannot yet, but knows the files, see [`older`].
    pub can_index: bool,
    /// Its index is one of Studio, which can be made again when the files say more.
    pub can_renew: bool,
    pub has_log: bool,
}

/// The part of a lock file that says which case was frozen.
#[derive(Deserialize)]
struct FrozenFrom {
    app_id: String,
    frozen_from: PathBuf,
}

/// Folder of a run that Studio may read. Without a results folder, runs of frozen cases are left.
pub(crate) fn run_folder(places: &Places, run_id: &str) -> Result<PathBuf, String> {
    if Path::new(run_id).is_absolute() {
        let path = Path::new(run_id);
        return (added_run(&places.added, path).map(|(folder, _)| folder))
            .or_else(|| frozen_run(path))
            .ok_or("This run is no longer there.".into());
    }
    own_run(places.results.as_deref().ok_or(NO_FOLDER)?, run_id)
}

/// A folder that the user has added, or one right in it, once every link is followed. With it, the
/// folder that was added.
fn added_run<'a>(added: &'a [PathBuf], path: &Path) -> Option<(PathBuf, &'a Path)> {
    let folder = path.canonicalize().ok().filter(|p| p.is_dir())?;
    let above = folder.parent();
    let from = added
        .iter()
        .find(|added| **added == folder || Some(added.as_path()) == above)?;
    Some((folder, from))
}

/// Studio or an application has left a note about a run here.
fn has_note(folder: &Path) -> bool {
    [CONFIG, SETUP, RECORD]
        .iter()
        .any(|name| folder.join(name).is_file())
}

/// The runs in a folder that the user has added: the folder itself, else the folders right in it.
/// Links in it are not followed. With them, why there may be more; an error when the folder cannot
/// be read.
fn runs_in(added: &Path) -> Result<(Vec<PathBuf>, Option<String>), String> {
    if !crate::folders::is_there(added) {
        return Err("This folder is not available now.".into());
    }
    if has_note(added) || added.join(INDEX).is_file() || older::is_known(added, 0) {
        return Ok((vec![added.to_path_buf()], None));
    }
    let entries = fs::read_dir(added).map_err(|e| format!("This folder cannot be read: {e}"))?;
    let mut folders: Vec<_> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| {
            let written = entry.metadata().and_then(|found| found.modified());
            (written.ok(), entry.path())
        })
        .collect();
    let rest = folders.len().saturating_sub(MAX_ADDED);
    if rest > 0 {
        folders.sort_unstable_by(|a, b| b.cmp(a));
        folders.truncate(MAX_ADDED);
    }
    let more = (rest > 0).then(|| {
        format!("Studio looked at the {MAX_ADDED} newest folders in it, and not at {rest} others.")
    });
    let is_run = |folder: &PathBuf| {
        has_note(folder) || folder.join(INDEX).is_file() || older::is_known(folder, OUTPUT_DEPTH)
    };
    let folders = folders.into_iter().map(|(_, folder)| folder);
    Ok((folders.filter(is_run).collect(), more))
}

/// The results folder lists this run itself.
fn is_listed(places: &Places, folder: &Path) -> bool {
    let results = places.results.as_ref().and_then(|r| r.canonicalize().ok());
    let is_in = results.is_some_and(|results| folder.parent() == Some(&results));
    let id = folder.file_name().and_then(|name| name.to_str());
    is_in && id.is_some_and(|id| read_entry(places, id).is_some())
}

/// Runs in the folders that the user has added, without those that the results folder lists, and
/// the folders.
fn list_added(places: &Places) -> (Vec<RunEntry>, Vec<AddedFolder>) {
    let results = places.results.as_ref().and_then(|r| r.canonicalize().ok());
    let mut known = std::collections::BTreeSet::new();
    let mut runs: Vec<RunEntry> = Vec::new();
    let mut folders = Vec::new();
    for added in &places.added {
        let (found, problem) = match runs_in(added) {
            Ok(found) => found,
            Err(problem) => (Vec::new(), Some(problem)),
        };
        let before = runs.len();
        for folder in found {
            let holds_results = (results.as_ref()).is_some_and(|r| r.starts_with(&folder));
            if holds_results || is_listed(places, &folder) || !known.insert(folder.clone()) {
                continue;
            }
            let Some(mut entry) = folder.to_str().and_then(|id| read_entry(places, id)) else {
                continue;
            };
            if entry.name.is_empty() {
                // The folder alone is often called "results".
                let above = added.parent().unwrap_or(added);
                let name = folder.strip_prefix(above).unwrap_or(&folder);
                entry.name = name.to_string_lossy().into_owned();
            }
            entry.added = Some(added.to_string_lossy().into_owned());
            runs.push(entry);
        }
        folders.push(AddedFolder {
            folder: added.to_string_lossy().into_owned(),
            runs: runs.len() - before,
            problem,
        });
    }
    (runs, folders)
}

/// A run of a frozen case, once every link is followed; `None` for any other folder.
fn frozen_run(path: &Path) -> Option<PathBuf> {
    let folder = path.canonicalize().ok().filter(|p| p.is_dir())?;
    let runs = folder.parent()?;
    let is_frozen = runs.file_name()? == FROZEN_RUNS && read_lock(runs.parent()?).is_some();
    is_frozen.then_some(folder)
}

fn read_lock(frozen: &Path) -> Option<FrozenFrom> {
    serde_json::from_str(&fs::read_to_string(frozen.join(LOCK)).ok()?).ok()
}

/// Runs of the frozen versions of a case.
fn list_frozen(case: &Path) -> Vec<RunEntry> {
    let folders = |path: PathBuf| fs::read_dir(path).into_iter().flatten().flatten();
    let Ok(wanted) = case.canonicalize() else {
        return Vec::new();
    };
    let Some(beside) = wanted.parent() else {
        return Vec::new();
    };
    // The lock names the old place when the folder of the case was moved.
    let is_of_case = |from: &Path| match from.canonicalize() {
        Ok(from) => from == wanted,
        Err(_) => from.file_name() == wanted.file_name(),
    };
    folders(beside.join(FROZEN))
        .filter_map(|entry| {
            let lock = read_lock(&entry.path()).filter(|lock| is_of_case(&lock.frozen_from))?;
            Some((entry.path(), lock.app_id))
        })
        .flat_map(|(frozen, app_id)| {
            folders(frozen.join(FROZEN_RUNS)).filter_map(move |entry| {
                let folder = frozen_run(&entry.path())?;
                let path = folder.to_str()?;
                let failed = folder.join(FAILURE).is_file();
                let entry = has_note(&folder).then(|| entry_of(&folder, path))?;
                let record = RunRecord {
                    app_id: Some(app_id.clone()),
                    state: failed.then(|| "failed".into()),
                    ..Default::default()
                };
                Some(RunEntry {
                    record: Some(record),
                    frozen: true,
                    ..entry
                })
            })
        })
        .collect()
}

/// Folder of a run that Studio started. The id comes from the webview and must not lead
/// anywhere else.
fn own_run(root: &Path, run_id: &str) -> Result<PathBuf, String> {
    // The service makes plain names. A run that was copied here can have a dot or a space in its name.
    let plain = !run_id.is_empty()
        && run_id.len() <= 255
        && !run_id.starts_with('.')
        && !run_id
            .chars()
            .any(|c| c.is_control() || ['/', '\\', ':'].contains(&c));
    let folder = root.join(run_id);
    let is_folder = plain && folder.symlink_metadata().is_ok_and(|m| m.is_dir());
    if !is_folder {
        return Err("This run is no longer in the results folder.".into());
    }
    Ok(folder)
}

/// The runs in the results folder and in folders that the user has added, and those of the frozen
/// versions of `case`.
pub fn list(places: &Places, case: Option<&Path>) -> RunList {
    let own = places
        .results
        .as_deref()
        .ok_or(NO_FOLDER.to_string())
        .and_then(|root| {
            fs::read_dir(root).map_err(|e| format!("{} cannot be read: {e}", root.display()))
        });
    let problem = own.as_ref().err().cloned();
    let mut runs: Vec<RunEntry> = own
        .into_iter()
        .flatten()
        .filter_map(|entry| read_entry(places, entry.ok()?.file_name().to_str()?))
        .collect();
    let (added, folders) = list_added(places);
    runs.extend(added);
    for entry in case.map(list_frozen).unwrap_or_default() {
        // Its folder can have been added too.
        match runs.iter_mut().find(|run| run.run_id == entry.run_id) {
            Some(run) => {
                let added = run.added.take();
                *run = RunEntry { added, ..entry };
            }
            None => runs.push(entry),
        }
    }
    runs.sort_by(|a, b| {
        b.started_ms
            .cmp(&a.started_ms)
            .then(a.run_id.cmp(&b.run_id))
    });
    RunList {
        runs,
        problem,
        folders,
    }
}

/// `None` for anything that is not the folder of a run.
fn read_entry(places: &Places, run_id: &str) -> Option<RunEntry> {
    let folder = run_folder(places, run_id).ok()?;
    // Those in added folders have been looked at already.
    if has_note(&folder) || Path::new(run_id).is_absolute() {
        return Some(entry_of(&folder, run_id));
    }
    // Copied here without its configuration.
    older::is_known(&folder, OUTPUT_DEPTH).then(|| RunEntry {
        name: run_id.to_string(),
        ..entry_of(&folder, run_id)
    })
}

fn entry_of(folder: &Path, run_id: &str) -> RunEntry {
    let config = folder.join(CONFIG);
    // Both are written once, when the run starts; the record changes when it ends.
    let started_ms = [&config, &folder.join(SETUP), &folder.join(RECORD)]
        .into_iter()
        .find_map(|path| path.metadata().ok().filter(|m| m.is_file()))
        .or_else(|| folder.metadata().ok())
        .and_then(|found| found.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|age| u64::try_from(age.as_millis()).ok());
    let record = read_record(folder);
    let name = record
        .as_ref()
        .and_then(|r| r.name.clone())
        .or_else(|| config_name(&config))
        .unwrap_or_default();
    RunEntry {
        run_id: run_id.to_string(),
        name,
        started_ms,
        record,
        frozen: false,
        added: None,
    }
}

fn read_record(folder: &Path) -> Option<RunRecord> {
    serde_json::from_str(&fs::read_to_string(folder.join(RECORD)).ok()?).ok()
}

/// The `name:` at the top level of a configuration.
fn config_name(config: &Path) -> Option<String> {
    let mut head = Vec::new();
    fs::File::open(config)
        .ok()?
        .take(HEAD)
        .read_to_end(&mut head)
        .ok()?;
    let text = String::from_utf8_lossy(&head);
    let mut lines = text
        .lines()
        .skip_while(|line| !line.starts_with("name:"))
        .peekable();
    let mut value = lines.next()?.strip_prefix("name:")?.trim().to_string();
    // A long text goes on in indented lines.
    while let Some(more) = lines.next_if(|line| line.starts_with(' ')) {
        if value.starts_with('"') && value.ends_with('\\') {
            value.pop();
        } else {
            value.push(' ');
        }
        value.push_str(more.trim());
    }
    let name = yaml_text(&value)?;
    (!name.trim().is_empty()).then_some(name)
}

/// The text of a YAML scalar on one line; `None` for null.
fn yaml_text(value: &str) -> Option<String> {
    if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return Some(inner.replace("''", "'"));
    }
    let Some(inner) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
        let plain = value.split(" #").next().unwrap_or_default().trim();
        return (!matches!(plain, "" | "~" | "null" | "Null" | "NULL")).then(|| plain.to_string());
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let code = chars.next()?;
        let digits = match code {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => 0,
        };
        out.push(match code {
            _ if digits > 0 => {
                let hex: String = chars.by_ref().take(digits).collect();
                char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?
            }
            'n' => '\n',
            't' => '\t',
            other => other,
        });
    }
    Some(out)
}

pub fn update_record(root: &Path, run_id: &str, news: RunRecord) -> Result<(), String> {
    let folder = own_run(root, run_id)?;
    let old = read_record(&folder).unwrap_or_default();
    let record = RunRecord {
        app_id: news.app_id.or(old.app_id),
        name: news.name.or(old.name),
        state: news.state.or(old.state),
        exit_code: news.exit_code.or(old.exit_code),
        options: news.options.or(old.options),
        notes: news.notes.or(old.notes),
    };
    let text = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?;
    write_whole(&folder, RECORD, &text)
}

/// Written aside first, so that a full disk does not leave half a file.
fn write_whole(folder: &Path, name: &str, text: &str) -> Result<(), String> {
    let partial = folder.join(format!("{name}.partial"));
    fs::write(&partial, text).map_err(|e| e.to_string())?;
    fs::rename(&partial, folder.join(name)).map_err(|e| e.to_string())
}

fn read_setup(places: &Places, run_id: &str) -> Result<serde_json::Value, String> {
    let path = run_folder(places, run_id)?.join(SETUP);
    let text = fs::read_to_string(path)
        .map_err(|e| format!("The setup of this run cannot be read: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("The setup of this run is not valid: {e}"))
}

pub fn details(places: &Places, run_id: &str) -> Result<RunDetails, String> {
    let folder = run_folder(places, run_id)?;
    let results = find_results(places, &folder);
    let has_results = results.is_some();
    let own = results.and_then(|place| own_index(run_id, &place));
    Ok(RunDetails {
        has_results,
        can_renew: own.is_some(),
        can_index: !has_results && older::is_known(&folder, usize::MAX),
        viewable: find_viewable(&folder).map(|path| path.to_string_lossy().into_owned()),
        shown: [CONFIG, RECORD]
            .iter()
            .map(|name| folder.join(name))
            .find(|path| path.is_file())
            .unwrap_or_else(|| folder.clone())
            .to_string_lossy()
            .into_owned(),
        // Editing the case of a frozen run would break its lock, and an added run stays as it is.
        config: Some(folder.join(CONFIG))
            .filter(|path| path.is_file() && !Path::new(run_id).is_absolute())
            .map(|path| path.to_string_lossy().into_owned()),
        has_setup: folder.join(SETUP).is_file(),
        has_log: !logs_of(&folder).is_empty(),
        folder: folder.to_string_lossy().into_owned(),
    })
}

/// Files of a run, by their path in its folder, until `take` says that it has seen enough.
fn each_file(folder: &Path, mut take: impl FnMut(&Path) -> bool) {
    let mut pending = vec![folder.to_path_buf()];
    let mut seen = 0;
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).into_iter().flatten().flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // Caches of the compiler, not results.
            if kind.is_dir() && entry.file_name() != "runtime-home" {
                pending.push(entry.path());
            }
            if kind.is_file() && entry.path().strip_prefix(folder).is_ok_and(&mut take) {
                return;
            }
        }
    }
}

/// The best file for a 3D viewer: a collection of all steps, else the last single step.
fn find_viewable(folder: &Path) -> Option<PathBuf> {
    let mut best: Option<(u8, PathBuf)> = None;
    each_file(folder, |path| {
        let rank = match path.extension().and_then(|e| e.to_str()) {
            Some("pvd") => 3,
            Some("vtm" | "pvtu" | "pvti") => 2,
            Some("vtu" | "vti" | "vtk" | "vtp" | "vts" | "vtr" | "xdmf") => 1,
            _ => return false,
        };
        let candidate = (rank, path.to_path_buf());
        if best.as_ref().is_none_or(|current| candidate > *current) {
            best = Some(candidate);
        }
        false
    });
    best.map(|(_, path)| path)
}

/// The results in a run that Studio can show itself. An index that Studio keeps apart does not count
/// when it was made for another run at the same place.
fn find_results(places: &Places, folder: &Path) -> Option<Place> {
    let mut found = None;
    each_file(folder, |path| {
        let is_index = path.file_name().is_some_and(|name| name == INDEX);
        if is_index {
            found = folder.join(path).parent().map(Place::from);
        }
        is_index
    });
    found.or_else(|| {
        let index = index_apart(places, folder)?;
        Some(Place {
            run: older::made_for(&index, folder)?,
            folder: folder.to_path_buf(),
            index: Some(index),
        })
    })
}

/// Where Studio keeps the index of a run that it does not write to.
fn index_apart(places: &Places, folder: &Path) -> Option<PathBuf> {
    let folder = folder.canonicalize().ok()?;
    let name = Sha256::digest(folder.as_os_str().as_encoded_bytes());
    Some(places.indexes.join(format!("{name:x}.json")))
}

pub(crate) fn results_in(places: &Places, folder: &Path) -> Result<Place, String> {
    find_results(places, folder)
        .ok_or_else(|| "This run has no results that Studio can show.".into())
}

/// Studio writes beside the results only in its own results folder.
fn is_beside(run_id: &str) -> bool {
    !Path::new(run_id).is_absolute()
}

/// The index of a run, when Studio wrote it and may replace it. One that was copied together with its
/// run stays as it is.
fn own_index(run_id: &str, place: &Place) -> Option<PathBuf> {
    let index = match &place.index {
        Some(index) => index.clone(),
        None if is_beside(run_id) => place.folder.join(INDEX),
        None => return None,
    };
    older::is_own(&index).then_some(index)
}

/// Regions and node sets from mesh files that the user has chosen, by the folder of the run, until
/// they are in an index.
#[derive(Default)]
pub struct ChosenMeshes(Mutex<BTreeMap<PathBuf, Arc<older::Outside>>>);

impl ChosenMeshes {
    fn all(&self) -> MutexGuard<'_, BTreeMap<PathBuf, Arc<older::Outside>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn of(&self, run: &Path) -> Option<Arc<older::Outside>> {
        self.all().get(run).cloned()
    }
}

/// Counts the runs that the user has selected. A look at a long run ends when the next one starts.
#[derive(Default)]
pub struct Looks(AtomicU64);

impl Looks {
    fn start(&self) -> impl Fn() -> bool + '_ {
        let own = self.0.fetch_add(1, Ordering::Relaxed) + 1;
        move || self.0.load(Ordering::Relaxed) == own
    }
}

/// The mesh file that the user has chosen for a run without an index, or had chosen for one that was
/// made before the run changed.
fn mesh_for_new(
    places: &Places,
    folder: &Path,
    chosen: &ChosenMeshes,
) -> Option<Arc<older::Outside>> {
    let of_old = || older::chosen_in(&index_apart(places, folder)?).map(Arc::new);
    chosen.of(folder).or_else(of_old)
}

/// What a new index of a run would show. Nothing is written.
fn offer(
    places: &Places,
    run_id: &str,
    chosen: &ChosenMeshes,
    is_wanted: &dyn Fn() -> bool,
) -> Result<older::Offer, String> {
    let folder = run_folder(places, run_id)?;
    let Some(place) = find_results(places, &folder) else {
        let mesh = mesh_for_new(places, &folder, chosen);
        return older::offer(&folder, is_beside(run_id), None, mesh.as_deref(), is_wanted);
    };
    let mesh = chosen.of(&folder);
    let index = own_index(run_id, &place).ok_or(SHOWN_ALREADY)?;
    older::offer(
        &folder,
        place.index.is_none(),
        Some(&index),
        mesh.as_deref(),
        is_wanted,
    )
}

/// Add an index to a run that has none, or replace one of Studio.
fn make_index(places: &Places, run_id: &str, chosen: &ChosenMeshes) -> Result<(), String> {
    let folder = run_folder(places, run_id)?;
    match find_results(places, &folder) {
        Some(place) => {
            let mesh = chosen.of(&folder);
            let index = own_index(run_id, &place).ok_or(SHOWN_ALREADY)?;
            older::replace(&folder, place.index.is_none(), &index, mesh.as_deref())?;
        }
        None => {
            let mesh = mesh_for_new(places, &folder, chosen);
            let index = index_apart(places, &folder).ok_or("This run is no longer there.")?;
            older::write(&folder, is_beside(run_id), &index, mesh.as_deref())?;
        }
    }
    // From now on they are in the index.
    chosen.all().remove(&folder);
    Ok(())
}

/// Check a folder with runs that the user adds.
fn checked(places: &Places, folder: &Path, home: &Path) -> Result<PathBuf, String> {
    let folder = crate::folders::checked(folder, home)?;
    let results = places.results.as_ref().and_then(|r| r.canonicalize().ok());
    if results.is_some_and(|results| folder == results) || is_listed(places, &folder) {
        return Err("The list has the runs of this folder already.".into());
    }
    match runs_in(&folder)?.0.is_empty() {
        true => Err(format!(
            "Studio finds no run in {}. Choose the folder of one run, or the folder that has the \
             folders of several.",
            folder.display()
        )),
        false => Ok(folder),
    }
}

/// What Studio kept of the output, else the logs of the service, the launcher's first.
fn logs_of(folder: &Path) -> Vec<PathBuf> {
    let own = folder.join(LOG);
    if own.is_file() {
        return vec![own];
    }
    let mut logs: Vec<PathBuf> = fs::read_dir(folder.join(SERVICE_LOGS))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "log") && path.is_file())
        .collect();
    logs.sort();
    // The reason, as the application wrote it, goes last.
    logs.extend(Some(folder.join(FAILURE)).filter(|path| path.is_file()));
    logs
}

/// The end of the output, which says why a run failed.
pub fn log_tail(places: &Places, run_id: &str) -> Result<String, String> {
    let logs = logs_of(&run_folder(places, run_id)?);
    match logs.as_slice() {
        [] => Err("No output was kept for this run.".into()),
        [only] => tail_of(only),
        several => {
            let mut text = String::new();
            for path in several {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                text.push_str(&format!("== {name} ==\n{}\n", tail_of(path)?));
            }
            Ok(text)
        }
    }
}

fn tail_of(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    let start = length.saturating_sub(LOG_TAIL);
    file.seek(SeekFrom::Start(start))
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(LOG_TAIL)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(match text.split_once('\n') {
        // The first line is cut off.
        Some((_, rest)) if start > 0 => format!("…\n{rest}"),
        _ => text,
    })
}

/// The newest version of a program among the entries of a folder of programs.
pub(crate) fn newest_in(programs: &Path, name_starts: &str, suffix: &str) -> Option<PathBuf> {
    let mut found: Vec<(Vec<u32>, PathBuf)> = fs::read_dir(programs)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (name.starts_with(name_starts) && name.ends_with(suffix)).then(|| {
                let version = name
                    .split(|c: char| !c.is_ascii_digit())
                    .filter_map(|part| part.parse().ok())
                    .collect();
                (version, entry.path())
            })
        })
        .collect();
    found.sort();
    found.pop().map(|(_, path)| path)
}

fn paraview_command(home: &Path) -> Option<std::process::Command> {
    if cfg!(target_os = "macos") {
        let app = newest_in(Path::new("/Applications"), "ParaView", ".app")
            .or_else(|| newest_in(&home.join("Applications"), "ParaView", ".app"))?;
        let mut command = std::process::Command::new("/usr/bin/open");
        command.arg("-n").arg("-a").arg(app);
        return Some(command);
    }
    if cfg!(windows) {
        let programs = std::env::var_os("ProgramFiles")?;
        let program = newest_in(Path::new(&programs), "ParaView", "")?.join("bin/paraview.exe");
        return program
            .is_file()
            .then(|| std::process::Command::new(program));
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join("paraview"))
        .find(|program| program.is_file())
        .map(std::process::Command::new)
}

fn open_viewable(places: &Places, run_id: &str, home: &Path) -> Result<(), String> {
    let folder = run_folder(places, run_id)?;
    let file = find_viewable(&folder).ok_or("This run has no file that ParaView opens.")?;
    let mut command = paraview_command(home)
        .ok_or("ParaView was not found on this computer. Use \"Show in folder\" instead.")?;
    command.arg(folder.join(file));
    if cfg!(target_os = "macos") {
        // `open` returns as soon as the app has started, and says so when it has not.
        let done = command.output().map_err(|e| e.to_string())?;
        return if done.status.success() {
            Ok(())
        } else {
            let reason = String::from_utf8_lossy(&done.stderr).trim().to_string();
            Err(format!("ParaView could not be started: {reason}"))
        };
    }
    let mut child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("ParaView could not be started: {e}"))?;
    // Reap the process when it ends; ParaView itself can stay open for hours.
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn in_use(app: &tauri::AppHandle) -> Result<crate::results::ResultsInUse, String> {
    let state = app.state::<AppState>();
    let known = state.results.lock().map_err(|_| "state poisoned")?;
    Ok(known.clone())
}

/// Run `work` on the places of runs, away from the main thread.
pub async fn with_places<T: Send + 'static>(
    app: tauri::AppHandle,
    work: impl FnOnce(&Places, &Path) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let results = in_use(&app)?.folder;
    tauri::async_runtime::spawn_blocking(move || {
        // The page "Settings" says when the settings cannot be read.
        let settings = load_settings(&data.join(SETTINGS_FILE)).unwrap_or_default();
        let places = Places {
            results,
            added: settings.run_folders,
            indexes: data.join(INDEXES),
        };
        work(&places, &home)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_runs(
    app: tauri::AppHandle,
    case_path: Option<String>,
) -> Result<RunList, String> {
    let reason = in_use(&app)?.problem;
    with_places(app, move |places, _| {
        let mut found = list(places, case_path.as_deref().map(Path::new));
        if places.results.is_none() && !reason.is_empty() {
            found.problem = Some(reason);
        }
        Ok(found)
    })
    .await
}

#[tauri::command]
pub async fn run_details(app: tauri::AppHandle, run_id: String) -> Result<RunDetails, String> {
    // The run that was selected before no longer needs its answer.
    let _ = app.state::<Looks>().start();
    with_places(app, move |places, _| details(places, &run_id)).await
}

#[tauri::command]
pub async fn run_log(app: tauri::AppHandle, run_id: String) -> Result<String, String> {
    with_places(app, move |places, _| log_tail(places, &run_id)).await
}

/// Note the state of a run. The setup comes with the start, the output with the end.
#[tauri::command]
pub async fn record_run(
    app: tauri::AppHandle,
    run_id: String,
    record: RunRecord,
    setup: Option<serde_json::Value>,
    log: Option<String>,
) -> Result<(), String> {
    with_places(app, move |places, _| {
        let folder = places.results.as_deref().ok_or(NO_FOLDER)?;
        update_record(folder, &run_id, record)?;
        let own = own_run(folder, &run_id)?;
        if let Some(setup) = setup {
            write_whole(&own, SETUP, &setup.to_string())?;
        }
        log.map_or(Ok(()), |text| write_whole(&own, LOG, &text))
    })
    .await
}

#[tauri::command]
pub async fn run_setup(app: tauri::AppHandle, run_id: String) -> Result<serde_json::Value, String> {
    with_places(app, move |places, _| read_setup(places, &run_id)).await
}

#[tauri::command]
pub async fn open_run_in_paraview(app: tauri::AppHandle, run_id: String) -> Result<(), String> {
    with_places(app, move |places, home| {
        open_viewable(places, &run_id, home)
    })
    .await
}

/// What a new index of a run would show. Nothing is written.
#[tauri::command]
pub async fn results_offer(app: tauri::AppHandle, run_id: String) -> Result<older::Offer, String> {
    let handle = app.clone();
    with_places(app, move |places, _| {
        let looks = handle.state::<Looks>();
        let is_wanted = looks.start();
        offer(places, &run_id, &handle.state::<ChosenMeshes>(), &is_wanted)
    })
    .await
}

/// Make the results of a run readable, by a click of the user.
#[tauri::command]
pub async fn index_results(app: tauri::AppHandle, run_id: String) -> Result<(), String> {
    let handle = app.clone();
    with_places(app, move |places, _| {
        make_index(places, &run_id, &handle.state::<ChosenMeshes>())
    })
    .await
}

/// Ask for the mesh file of a run, and say what its index would show with it. Gives back nothing
/// when the user gives up. The window never names a file: only one from the dialog is opened.
#[tauri::command]
pub async fn choose_mesh_file(
    app: tauri::AppHandle,
    run_id: String,
) -> Result<Option<older::Offer>, String> {
    let handle = app.clone();
    with_places(app, move |places, home| {
        let folder = run_folder(places, &run_id)?;
        let Some(file) = ask_mesh(&handle, older::mesh_folder(&folder, home)) else {
            return Ok(None);
        };
        let chosen = handle.state::<ChosenMeshes>();
        let found = older::outside(&folder, &file)?;
        chosen.all().insert(folder, Arc::new(found));
        offer(places, &run_id, &chosen, older::WANTED).map(Some)
    })
    .await
}

#[cfg(not(feature = "scripted-dialogs"))]
fn ask_mesh(app: &tauri::AppHandle, start: Option<PathBuf>) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    let mut dialog = (app.dialog().file()).add_filter("Abaqus input file", &["inp", "INP"]);
    if let Some(folder) = start {
        dialog = dialog.set_directory(folder);
    }
    dialog.blocking_pick_file()?.into_path().ok()
}

#[cfg(feature = "scripted-dialogs")]
fn ask_mesh(_app: &tauri::AppHandle, _start: Option<PathBuf>) -> Option<PathBuf> {
    crate::documents::scripted_answer()
}

/// Ask for a folder with runs, and list them from now on where they are. Gives back the first of
/// them, or nothing when the user gives up.
#[tauri::command]
pub async fn add_runs_folder(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let handle = app.clone();
    with_places(app, move |places, home| {
        // The dialog blocks its thread until the user has answered.
        let Some(folder) = ask(&handle, true) else {
            return Ok(None);
        };
        let folder = checked(places, &folder, home)?;
        let first = runs_in(&folder)?.0.into_iter().min();
        change(&settings_file(&handle)?, |settings| {
            if !settings.run_folders.contains(&folder) {
                settings.run_folders.push(folder);
            }
        })?;
        Ok(first.map(|run| run.to_string_lossy().into_owned()))
    })
    .await
}

/// Remove the indexes that Studio keeps for the runs in a folder that is no longer in the list. Those
/// of runs that are listed in another way stay: the sets of a chosen mesh file are only there.
fn forget(places: &Places, gone: &Path) {
    let mut left = places.clone();
    left.added.retain(|added| added != gone);
    // Without its drive a folder has no runs now. Their indexes count again when it is added again.
    for run in runs_in(gone).map(|(runs, _)| runs).unwrap_or_default() {
        let is_left = |id: &str| run_folder(&left, id).is_ok();
        if run.to_str().is_some_and(is_left) || is_listed(&left, &run) {
            continue;
        }
        if let Some(index) = index_apart(&left, &run) {
            // Most runs have none.
            let _ = fs::remove_file(index);
        }
    }
}

/// Take a folder off the list. Its files stay.
#[tauri::command]
pub async fn remove_runs_folder(app: tauri::AppHandle, folder: String) -> Result<(), String> {
    let handle = app.clone();
    with_places(app, move |places, _| {
        let wanted = |known: &PathBuf| known.to_string_lossy() == folder;
        change(&settings_file(&handle)?, |settings| {
            settings.run_folders.retain(|known| !wanted(known));
        })?;
        for gone in places.added.iter().filter(|known| wanted(known)) {
            forget(places, gone);
        }
        Ok(())
    })
    .await
}

fn settings_file(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(data.join(SETTINGS_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tempfile::tempdir;

    fn at(results: &Path) -> Places {
        Places {
            results: Some(results.into()),
            ..Default::default()
        }
    }

    fn results_of(places: &Places, run_id: &str) -> Result<Place, String> {
        results_in(places, &run_folder(places, run_id)?)
    }

    fn make_run(root: &Path, id: &str, config: &str, started: u64) -> PathBuf {
        let folder = root.join(id);
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(CONFIG);
        fs::write(&path, config).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(started))
            .unwrap();
        folder
    }

    #[test]
    fn lists_runs_newest_first_and_leaves_other_folders_out() {
        let root = tempdir().unwrap();
        make_run(root.path(), "a1", "version: '2.0'\nname: 'bar'\n", 100);
        make_run(root.path(), "b2", "solver:\n  name: inner\n", 200);
        fs::create_dir(root.path().join("notes")).unwrap();
        fs::write(root.path().join("file"), b"x").unwrap();
        let runs = list(&at(root.path()), None).runs;
        let shown: Vec<_> = runs
            .iter()
            .map(|r| (r.run_id.as_str(), r.name.as_str()))
            .collect();
        assert_eq!(shown, [("b2", ""), ("a1", "bar")]);
        assert_eq!(runs[1].started_ms, Some(100_000));
        assert!(runs[0].record.is_none());
        assert!(list(&at(&root.path().join("missing")), None)
            .problem
            .is_some());
    }

    #[test]
    fn finds_the_results_that_studio_can_show() {
        let root = tempdir().unwrap();
        let run = make_run(root.path(), "a1", "name: bar\n", 100);
        assert!(!details(&at(root.path()), "a1").unwrap().has_results);
        assert!(results_of(&at(root.path()), "a1").is_err());
        let output = run.join("results/bar");
        fs::create_dir_all(&output).unwrap();
        fs::write(output.join(INDEX), "{}").unwrap();
        fs::write(output.join("all.pvd"), "").unwrap();
        let found = details(&at(root.path()), "a1").unwrap();
        assert!(found.has_results);
        assert_eq!(found.viewable.as_deref(), Some("results/bar/all.pvd"));
        let place = results_of(&at(root.path()), "a1").unwrap();
        assert_eq!(place, Place::from(output.as_path()));
        assert!(results_of(&at(root.path()), "../a1").is_err());
    }

    /// The files of a run on a small grid, without an index.
    fn put_voxels(output: &Path) {
        let step = output.join("_chunks/step_000000");
        fs::create_dir_all(&step).unwrap();
        let head = r#"{"step": 0, "fields": {"c": {"shape": [2, 1, 1], "dtype": "int8"}}}"#;
        fs::write(step.join("meta.json"), head).unwrap();
        fs::write(step.join("c.bin"), [1, 2]).unwrap();
    }

    #[test]
    fn a_run_without_an_index_gets_one_beside_its_results() {
        let home = tempdir().unwrap();
        let results = home.path().join("results");
        let run = make_run(&results, "a1", "name: bar\n", 100);
        let places = Places {
            indexes: home.path().join("indexes"),
            ..at(&results)
        };
        assert!(!details(&places, "a1").unwrap().can_index);
        assert!(make_index(&places, "a1", &ChosenMeshes::default()).is_err());
        put_voxels(&run.join("results"));
        assert!(details(&places, "a1").unwrap().can_index);
        make_index(&places, "a1", &ChosenMeshes::default()).unwrap();
        assert!(run.join("results").join(INDEX).is_file() && !places.indexes.exists());
        let found = details(&places, "a1").unwrap();
        assert!(found.has_results && !found.can_index);
        assert!(make_index(&places, "a1", &ChosenMeshes::default()).is_err());
        // Another step makes the index of Studio old. A view that is open sees the new version.
        assert!(found.can_renew);
        let chosen = ChosenMeshes::default();
        assert!(
            !offer(&places, "a1", &chosen, older::WANTED)
                .unwrap()
                .is_news
        );
        let views = crate::view::open::Views::default();
        let open = || views.open(results_of(&places, "a1").unwrap()).unwrap();
        let before = open().overview();
        let chunks = run.join("results/_chunks");
        fs::create_dir(chunks.join("step_000001")).unwrap();
        fs::copy(
            chunks.join("step_000000/c.bin"),
            chunks.join("step_000001/c.bin"),
        )
        .unwrap();
        let head = fs::read_to_string(chunks.join("step_000000/meta.json")).unwrap();
        let head = head.replace("\"step\": 0", "\"step\": 1");
        fs::write(chunks.join("step_000001/meta.json"), head).unwrap();
        assert!(
            offer(&places, "a1", &chosen, older::WANTED)
                .unwrap()
                .is_news
        );
        make_index(&places, "a1", &chosen).unwrap();
        let after = open().overview();
        assert_eq!((before.steps.len(), after.steps.len()), (1, 2));
        assert_ne!(before.version, after.version);
        // In an added folder Studio writes nothing, also not over its own index.
        let run = run.canonicalize().unwrap();
        let elsewhere = Places {
            added: vec![run.clone()],
            ..Places::default()
        };
        let found = details(&elsewhere, run.to_str().unwrap()).unwrap();
        assert!(found.has_results && !found.can_renew);
        // An index of a solver is not touched.
        fs::write(run.join("results").join(INDEX), "{}").unwrap();
        assert!(!details(&places, "a1").unwrap().can_renew);
        assert!(make_index(&places, "a1", &chosen).is_err());
        // Copied into the results folder without its configuration.
        put_voxels(&results.join("copied/out"));
        let copied = list(&places, None).runs;
        assert!(copied.iter().any(|run| run.name == "copied"));
    }

    #[cfg(unix)]
    #[test]
    fn an_index_goes_to_studio_where_nothing_can_be_written() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempdir().unwrap();
        let results = home.path().join("results");
        let output = make_run(&results, "a1", "", 100).join("results");
        put_voxels(&output);
        let places = Places {
            indexes: home.path().join("indexes"),
            ..at(&results)
        };
        fs::set_permissions(&output, fs::Permissions::from_mode(0o555)).unwrap();
        // The superuser may write everywhere.
        let is_closed = fs::write(output.join("x"), "").is_err();
        make_index(&places, "a1", &ChosenMeshes::default()).unwrap();
        fs::set_permissions(&output, fs::Permissions::from_mode(0o755)).unwrap();
        if is_closed {
            assert!(!output.join(INDEX).exists());
            assert!(results_of(&places, "a1").unwrap().index.is_some());
        }
    }

    #[test]
    fn runs_from_elsewhere_are_listed_where_they_are_and_stay_as_they_are() {
        let home = tempdir().unwrap();
        let home = home.path().canonicalize().unwrap();
        let results = home.join("results");
        make_run(&results, "a1", "name: own\n", 100);
        let fetched = home.join("fetched");
        let with_config = make_run(&fetched, "one", "name: far\n", 300);
        put_voxels(&with_config.join("results/sim"));
        put_voxels(&fetched.join("two"));
        fs::create_dir(fetched.join("notes")).unwrap();
        let places = Places {
            added: vec![fetched.clone()],
            indexes: home.join("indexes"),
            ..at(&results)
        };
        let count = |folder: &Path| crate::results::measure(folder).unwrap().files;
        let before = count(&fetched);
        let runs = list(&places, None).runs;
        let mut names: Vec<_> = runs.iter().map(|run| run.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["far", "fetched/two", "own"]);
        let far = runs.iter().find(|run| run.name == "far").unwrap();
        assert_eq!(far.added.as_deref(), fetched.to_str());
        assert!(details(&places, &far.run_id).unwrap().can_index);
        make_index(&places, &far.run_id, &ChosenMeshes::default()).unwrap();
        assert_eq!(count(&fetched), before);
        assert!(details(&places, &far.run_id).unwrap().can_renew);
        let place = results_of(&places, &far.run_id).unwrap();
        let opened = crate::view::open::Views::default().open(place).unwrap();
        assert_eq!(opened.results.steps.len(), 1);
        assert!(update_record(&results, &far.run_id, RunRecord::default()).is_err());

        // The folder above the results folder does not list that one as a run.
        let above = Places {
            added: vec![home.clone()],
            ..places.clone()
        };
        let names: Vec<_> = list(&above, None)
            .runs
            .into_iter()
            .map(|run| run.run_id)
            .collect();
        assert!(
            !names.contains(&results.to_string_lossy().into_owned()),
            "{names:?}"
        );

        // Only what the user has added is in reach, and a copied note cannot add anything.
        let secret = make_run(&home.join("other"), "x", "", 1);
        let note = serde_json::json!({ "run_folders": [secret], "added": secret, "name": "n" });
        fs::write(results.join("a1").join(RECORD), note.to_string()).unwrap();
        assert!(details(&places, secret.to_str().unwrap()).is_err());
        assert!(details(&places, fetched.join("one/results").to_str().unwrap()).is_err());
        assert_eq!(list(&places, None).runs.len(), 3);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&secret, fetched.join("link")).unwrap();
            assert_eq!(list(&places, None).runs.len(), 3);
            let link = fetched.join("link");
            assert!(details(&places, link.to_str().unwrap()).is_err());
        }

        // The folder of one run can be added too.
        assert_eq!(
            runs_in(&with_config).unwrap().0,
            std::slice::from_ref(&with_config)
        );
        assert_eq!(
            checked(&places, &with_config, &home.join("me")).unwrap(),
            with_config
        );
        for wrong in [
            &results,
            &results.join("a1"),
            &fetched.join("notes"),
            &home.join("gone"),
        ] {
            assert!(checked(&places, wrong, &home.join("me")).is_err());
        }
    }

    /// A folder with one run elsewhere that is in the list.
    fn far(home: &Path) -> (Places, PathBuf) {
        let home = home.canonicalize().unwrap();
        let run = make_run(&home.join("far"), "run", "name: far\n", 100);
        put_voxels(&run.join("results"));
        let places = Places {
            added: vec![home.join("far")],
            indexes: home.join("indexes"),
            ..Places::default()
        };
        (places, run)
    }

    #[test]
    fn an_index_kept_apart_does_not_count_for_another_run_at_the_same_place() {
        let home = tempdir().unwrap();
        let (places, run) = far(home.path());
        let id = run.to_str().unwrap();
        let chosen = ChosenMeshes::default();
        make_index(&places, id, &chosen).unwrap();
        let views = crate::view::open::Views::default();
        let opened = views.open(results_of(&places, id).unwrap()).unwrap();
        let version = opened.overview().version;
        assert!(views.place_in(&run, &version).is_some());
        assert!(!offer(&places, id, &chosen, older::WANTED).unwrap().is_news);

        // Another run is put there, with the same files but another configuration.
        fs::rename(&run, run.with_file_name("old")).unwrap();
        make_run(run.parent().unwrap(), "run", "name: far\nx: 1\n", 100);
        put_voxels(&run.join("results"));
        assert!(views.place_in(&run, &version).is_none());
        assert!(results_of(&places, id).is_err());
        let found = details(&places, id).unwrap();
        assert!(!found.has_results && found.can_index && !found.can_renew);
        assert!(offer(&places, id, &chosen, older::WANTED).unwrap().is_news);
        make_index(&places, id, &chosen).unwrap();
        assert!(details(&places, id).unwrap().can_renew);
        // Also with the configuration of the first, but other steps.
        let head = run.join("results/_chunks/step_000000/meta.json");
        let file = fs::File::options().append(true).open(head).unwrap();
        file.set_modified(UNIX_EPOCH).unwrap();
        assert!(!details(&places, id).unwrap().has_results);
    }

    #[test]
    fn open_results_are_found_without_a_search() {
        let home = tempdir().unwrap();
        let (places, run) = far(home.path());
        let id = run.to_str().unwrap();
        make_index(&places, id, &ChosenMeshes::default()).unwrap();
        let place = results_of(&places, id).unwrap();
        let views = crate::view::open::Views::default();
        let version = views.open(place.clone()).unwrap().overview().version;
        assert_eq!(views.place_in(&run, &version), Some(place.clone()));
        assert_eq!(views.place_in(&run, "1-1"), None);
        assert_eq!(views.place_in(&places.indexes, &version), None);
        fs::remove_file(place.index.unwrap()).unwrap();
        assert_eq!(views.place_in(&run, &version), None);
    }

    #[test]
    fn a_folder_off_the_list_takes_only_the_indexes_that_nobody_needs() {
        let home = tempdir().unwrap();
        let (mut places, run) = far(home.path());
        let folder = places.added[0].clone();
        places.added.push(run.clone());
        let id = run.to_str().unwrap();
        make_index(&places, id, &ChosenMeshes::default()).unwrap();
        forget(&places, &run);
        assert!(details(&places, id).unwrap().has_results);
        places.added.pop();
        forget(&places, &folder);
        assert!(!details(&places, id).unwrap().has_results);
        assert!(run.join("results/_chunks").is_dir());
    }

    #[test]
    fn an_added_folder_is_listed_also_without_runs() {
        let home = tempdir().unwrap();
        let (places, run) = far(home.path());
        let folder = places.added[0].clone();
        let state = || list(&places, None).folders.remove(0);
        assert_eq!((state().runs, state().problem), (1, None));
        fs::rename(&run, home.path().join("away")).unwrap();
        assert_eq!((state().runs, state().problem), (0, None));
        fs::remove_dir(&folder).unwrap();
        assert!(state().problem.unwrap().contains("not available"));
        assert_eq!(state().folder, folder.to_str().unwrap());
    }

    #[test]
    fn a_large_folder_shows_its_newest_runs_and_says_what_was_not_looked_at() {
        let home = tempdir().unwrap();
        let (places, run) = far(home.path());
        for n in 0..MAX_ADDED {
            fs::create_dir(places.added[0].join(format!("x{n}"))).unwrap();
        }
        // Files do not count.
        fs::write(places.added[0].join("note.txt"), "").unwrap();
        let old = |folder: &Path, seconds| {
            let folder = fs::File::open(folder).unwrap();
            folder
                .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        };
        old(&run, 1);
        let found = list(&places, None);
        assert!(found.runs.is_empty());
        let problem = found.folders[0].problem.as_ref().unwrap();
        assert!(problem.contains("not at 1 others"), "{problem}");
        old(&run, 1 << 33);
        assert_eq!(list(&places, None).runs.len(), 1);
    }

    #[test]
    fn copied_runs_can_have_any_plain_name_and_an_output_can_be_a_run_of_its_own() {
        let home = tempdir().unwrap();
        let home = home.path().canonicalize().unwrap();
        let results = home.join("results");
        make_run(&results, "plate_0.5mm (2)", "name: plate\n", 100);
        let two = make_run(&results, "two", "name: two\n", 100);
        put_voxels(&two.join("a"));
        put_voxels(&two.join("b"));
        fs::create_dir(results.join(".hidden")).unwrap();
        fs::write(results.join(".hidden").join(CONFIG), "").unwrap();
        let mut places = Places {
            indexes: home.join("indexes"),
            ..at(&results)
        };
        let runs = list(&places, None).runs;
        assert_eq!(runs.len(), 2);
        assert!(details(&places, "plate_0.5mm (2)").is_ok());
        let why = offer(&places, "two", &ChosenMeshes::default(), older::WANTED);
        assert!(why.unwrap_err().contains("Add the folder of one"));
        assert!(checked(&places, &two, &home.join("me")).is_err());
        let one = checked(&places, &two.join("a"), &home.join("me")).unwrap();
        places.added.push(one.clone());
        let found = list(&places, None);
        assert_eq!((found.runs.len(), found.folders[0].runs), (3, 1));
        let id = one.to_str().unwrap();
        make_index(&places, id, &ChosenMeshes::default()).unwrap();
        assert!(details(&places, id).unwrap().has_results && !one.join(INDEX).exists());
    }

    #[test]
    fn a_newer_look_ends_an_older_one() {
        let looks = Looks::default();
        let first = looks.start();
        assert!(first());
        let second = looks.start();
        assert!(!first() && second());
    }

    #[test]
    fn lists_the_runs_of_frozen_versions_of_the_open_case_only() {
        let home = tempdir().unwrap();
        let results = home.path().join("results");
        fs::create_dir(&results).unwrap();
        let case = home.path().join("plate.yaml");
        fs::write(&case, "name: plate\n").unwrap();
        for (name, from) in [("plate-1", "plate.yaml"), ("other-1", "other.yaml")] {
            let frozen = home.path().join("frozen").join(name);
            make_run(&frozen.join("runs"), "r1", "name: plate\n", 100);
            let from = home.path().join(from);
            let lock = serde_json::json!({ "app_id": "tifem", "frozen_from": from });
            fs::write(frozen.join(LOCK), lock.to_string()).unwrap();
        }
        assert!(list(&at(&results), None).runs.is_empty());
        let run = list(&at(&results), Some(&case)).runs.remove(0);
        assert_eq!(list(&at(&results), Some(&case)).runs.len(), 1);
        assert!(run.frozen && run.run_id.contains("plate-1"));
        assert_eq!(run.record.unwrap().app_id.as_deref(), Some("tifem"));
        assert!(details(&at(&results), &run.run_id)
            .unwrap()
            .config
            .is_none());
        assert!(update_record(&results, &run.run_id, RunRecord::default()).is_err());
        // Any other folder stays out of reach, also by way of a frozen run.
        for path in [home.path().to_path_buf(), Path::new(&run.run_id).join("..")] {
            assert!(details(&at(&results), path.to_str().unwrap()).is_err());
        }
        // The folder of its runs can be in the list too.
        let runs = Path::new(&run.run_id).parent().unwrap();
        let both = Places {
            added: vec![runs.to_path_buf()],
            ..at(&results)
        };
        let twice = list(&both, Some(&case)).runs;
        assert_eq!(twice.len(), 1);
        assert!(twice[0].frozen && twice[0].added.as_deref() == runs.to_str());
        // The results folder can be away, and the folder of the case can have another name now.
        assert!(details(&Places::default(), &run.run_id).is_ok());
        let away = list(&Places::default(), Some(&case));
        assert_eq!((away.runs.len(), away.problem.is_some()), (1, true));
        let lock = serde_json::json!({ "app_id": "tifem", "frozen_from": "/moved/plate.yaml" });
        fs::write(
            home.path().join("frozen/plate-1").join(LOCK),
            lock.to_string(),
        )
        .unwrap();
        fs::write(Path::new(&run.run_id).join(FAILURE), "no node set TOP").unwrap();
        assert!(log_tail(&Places::default(), &run.run_id)
            .unwrap()
            .contains("TOP"));
        let failed = list(&at(&results), Some(&case)).runs.remove(0);
        assert_eq!(failed.record.unwrap().state.as_deref(), Some("failed"));
    }

    #[test]
    fn reads_names_as_yaml_writes_them() {
        for (line, name) in [
            ("bar # first try", Some("bar")),
            ("'it''s'", Some("it's")),
            ("\"Z\\xFCrich \\\"bar\\\"\"", Some("Zürich \"bar\"")),
            (
                "impact of a rod\n  on a wall",
                Some("impact of a rod on a wall"),
            ),
            ("\"Z\\xFCrich\\\n  \\ bar\"", Some("Zürich bar")),
            ("null", None),
            ("", None),
        ] {
            let root = tempdir().unwrap();
            let folder = make_run(root.path(), "a1", &format!("a: 1\nname: {line}\nb: 2\n"), 1);
            assert_eq!(config_name(&folder.join(CONFIG)).as_deref(), name, "{line}");
        }
    }

    #[test]
    fn a_record_keeps_what_an_update_does_not_mention() {
        let root = tempdir().unwrap();
        let folder = make_run(root.path(), "a1", "name: bar\n", 100);
        let start = RunRecord {
            app_id: Some("tifem".into()),
            name: Some("bar 2".into()),
            state: Some("running".into()),
            options: Some(serde_json::json!({ "processes": 2 })),
            ..Default::default()
        };
        update_record(root.path(), "a1", start).unwrap();
        let end = RunRecord {
            state: Some("failed".into()),
            exit_code: Some(3),
            ..Default::default()
        };
        update_record(root.path(), "a1", end).unwrap();
        let run = list(&at(root.path()), None).runs.remove(0);
        let record = run.record.unwrap();
        assert_eq!(run.name, "bar 2");
        assert_eq!(record.app_id.as_deref(), Some("tifem"));
        assert_eq!(record.state.as_deref(), Some("failed"));
        assert_eq!(record.exit_code, Some(3));
        assert_eq!(record.options.unwrap()["processes"], 2);
        fs::remove_file(folder.join(CONFIG)).unwrap();
        assert_eq!(list(&at(root.path()), None).runs.len(), 1);
        assert!(details(&at(root.path()), "a1").unwrap().config.is_none());
        fs::write(folder.join(RECORD), "{").unwrap();
        assert!(list(&at(root.path()), None).runs[0].record.is_none());
    }

    #[test]
    fn an_id_cannot_leave_the_results_folder() {
        let root = tempdir().unwrap();
        make_run(root.path(), "a1", "", 100);
        let inner = root.path().join("a1");
        for id in ["", "..", "../a1", "a1/..", "a1\\x", "missing"] {
            assert!(details(&at(&inner), id).is_err(), "{id}");
            assert!(update_record(&inner, id, RunRecord::default()).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&inner, root.path().join("link")).unwrap();
            assert!(details(&at(root.path()), "link").is_err());
            assert_eq!(list(&at(root.path()), None).runs.len(), 1);
        }
    }

    #[test]
    fn finds_the_file_that_shows_the_whole_run() {
        let root = tempdir().unwrap();
        let folder = make_run(root.path(), "a1", "", 100);
        assert!(details(&at(root.path()), "a1").unwrap().viewable.is_none());
        let results = folder.join("results");
        fs::create_dir_all(folder.join("runtime-home")).unwrap();
        fs::create_dir_all(&results).unwrap();
        fs::write(folder.join("runtime-home/cache.pvd"), b"").unwrap();
        for name in ["s_0010.vtu", "s_0020.vtu", "s.npz"] {
            fs::write(results.join(name), b"").unwrap();
        }
        let viewable = || PathBuf::from(details(&at(root.path()), "a1").unwrap().viewable.unwrap());
        assert_eq!(viewable(), Path::new("results").join("s_0020.vtu"));
        fs::write(results.join("all.pvd"), b"").unwrap();
        assert_eq!(viewable(), Path::new("results").join("all.pvd"));
    }

    #[test]
    fn shows_the_end_of_a_long_log() {
        let root = tempdir().unwrap();
        let folder = make_run(root.path(), "a1", "", 100);
        assert!(log_tail(&at(root.path()), "a1").is_err());
        let service = folder.join(SERVICE_LOGS);
        fs::create_dir(&service).unwrap();
        fs::write(service.join("rank0001.log"), "Traceback\n").unwrap();
        assert_eq!(log_tail(&at(root.path()), "a1").unwrap(), "Traceback\n");
        fs::write(service.join("launcher.log"), "start\n").unwrap();
        let both = log_tail(&at(root.path()), "a1").unwrap();
        assert!(both.find("start").unwrap() < both.find("Traceback").unwrap());
        fs::write(folder.join(LOG), "one\ntwo\n").unwrap();
        assert_eq!(log_tail(&at(root.path()), "a1").unwrap(), "one\ntwo\n");
        let long = "0123456789\n".repeat(20_000) + "last\n";
        fs::write(folder.join(LOG), long).unwrap();
        let tail = log_tail(&at(root.path()), "a1").unwrap();
        assert!(tail.starts_with("…\n0123456789\n") && tail.ends_with("last\n"));
        assert!(tail.len() as u64 <= LOG_TAIL + 10);
    }

    #[test]
    fn picks_the_newest_paraview() {
        let programs = tempdir().unwrap();
        assert!(newest_in(programs.path(), "ParaView", ".app").is_none());
        for name in ["ParaView-5.9.1.app", "ParaView-5.13.0.app", "Other.app"] {
            fs::create_dir(programs.path().join(name)).unwrap();
        }
        let found = newest_in(programs.path(), "ParaView", ".app").unwrap();
        assert!(found.ends_with("ParaView-5.13.0.app"));
    }
}
