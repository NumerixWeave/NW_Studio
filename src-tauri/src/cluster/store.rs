//! What Studio remembers about jobs, in its own data folder.
//!
//! The note of a submission is on the disk before the cluster program is asked to submit, with the key
//! of the submission. Whatever breaks off then, Studio asks again with the same key, and the program
//! answers with the first job. A new key is used only for a new click on a plan.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::answers::{Job, Status};
use super::program::Caller;

const SUBMISSIONS: &str = "submissions";
const NOTE: &str = "note.json";
const REQUEST: &str = "request.json";
const SEEN: &str = "seen.json";
const ENDED: &str = "ended.json";
const MOST_ENDED: usize = 20;
const PROGRAMS: &str = "programs.json";
/// Has the folders below, and nothing of the cluster program: without a folder of its own that one starts
/// in the folder of these notes, and may keep its things there.
const PLANS: &str = "plans";
/// Folders that are used for one plan, and stay behind when Studio is killed.
pub const FOR_CASE: &str = "case-";
pub const FOR_PLAN: &str = "plan-";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// The program was asked, and gave no answer that settles it. It can be asked again. Early notes call
    /// some of these unknown.
    #[serde(alias = "unknown")]
    Asked,
    Submitted,
    /// The user no longer waits for an answer.
    SetAside,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Submission {
    pub key: String,
    /// Of the plan that the user agreed to.
    pub digest: String,
    /// The same program in the same folder has to be asked again: only it has the notes on the first
    /// attempt.
    pub caller: Caller,
    pub request: Value,
    pub clicked_ms: u64,
    pub step: Step,
    pub attempts: u32,
    /// Why it is not settled.
    pub message: String,
    pub job: Option<Job>,
    /// A folder that Studio made for this submission. It goes when the submission is settled.
    pub own_folder: Option<PathBuf>,
    /// Which case was sent, when Studio knows.
    pub bundle: Option<String>,
}

impl Submission {
    pub fn is_open(&self) -> bool {
        self.step == Step::Asked
    }

    pub fn text(&self, name: &str) -> &str {
        self.request[name].as_str().unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Look {
    #[serde(flatten)]
    pub status: Status,
    pub looked_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    /// The last answer of the cluster.
    pub last: Option<Look>,
    /// The last one that named a state, when the scheduler has forgotten the job since.
    pub before: Option<Look>,
    /// Runs in the results folder that were fetched from the job.
    pub fetched: Vec<String>,
}

/// A click on "Submit" that made no job. Kept until the user has seen it: the dialog may be closed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ended {
    pub key: String,
    pub target: String,
    pub name: String,
    pub ended_ms: u64,
    pub message: String,
}

/// Where NumerixWeave is on a cluster, as it was named for the last job there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Remembered {
    caller: Caller,
    target: String,
    program: String,
}

pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |time| time.as_millis() as u64)
}

pub struct Store {
    folder: PathBuf,
}

/// Written aside and to the disk first: after a crash there is the old text or the new one.
fn write_whole(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let partial = path.with_extension("partial");
        let mut file = fs::File::create(&partial)?;
        file.write_all(&serde_json::to_vec_pretty(value)?)?;
        file.sync_all()?;
        fs::rename(&partial, path)
    };
    write().map_err(|e| format!("{} cannot be written: {e}", path.display()))
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("{} is not valid: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{} cannot be read: {e}", path.display())),
    }
}

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    fn of(&self, key: &str) -> PathBuf {
        self.folder.join(SUBMISSIONS).join(key)
    }

    /// A new folder for one plan.
    pub fn for_plan(&self, start: &str) -> Result<tempfile::TempDir, String> {
        let plans = self.folder.join(PLANS);
        let make = || {
            fs::create_dir_all(&plans)?;
            tempfile::Builder::new().prefix(start).tempdir_in(&plans)
        };
        make().map_err(|e| format!("{} cannot be used: {e}", plans.display()))
    }

    /// All submissions, the newest first. One that cannot be read is an error: it may be a job.
    pub fn submissions(&self) -> Result<Vec<Submission>, String> {
        let folder = self.folder.join(SUBMISSIONS);
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("{} cannot be read: {e}", folder.display())),
        };
        let mut found: Vec<Submission> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| format!("{} cannot be read: {e}", folder.display()))?;
            // The desktop puts files of its own into any folder.
            if !entry.path().is_dir() {
                continue;
            }
            // Without a note nothing was asked yet.
            found.extend(read(&entry.path().join(NOTE))?);
        }
        found.sort_by(|a, b| (b.clicked_ms, &b.key).cmp(&(a.clicked_ms, &a.key)));
        Ok(found)
    }

    pub fn keep(&self, submission: &Submission) -> Result<(), String> {
        write_whole(&self.of(&submission.key).join(NOTE), submission)
    }

    /// The request as a file for the program. Written each time, so it is always that of the note.
    pub fn request(&self, submission: &Submission) -> Result<PathBuf, String> {
        let file = self.of(&submission.key).join(REQUEST);
        write_whole(&file, &submission.request)?;
        Ok(file)
    }

    /// For a submission that made no job.
    pub fn forget(&self, submission: &Submission) -> Result<(), String> {
        let folder = self.of(&submission.key);
        // The note goes first, because it is what counts.
        fs::remove_file(folder.join(NOTE)).map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(folder);
        Ok(())
    }

    pub fn ended(&self) -> Vec<Ended> {
        read(&self.folder.join(ENDED))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub fn add_ended(&self, ended: Ended) -> Result<(), String> {
        let mut all = self.ended();
        all.insert(0, ended);
        all.truncate(MOST_ENDED);
        write_whole(&self.folder.join(ENDED), &all)
    }

    pub fn dismiss(&self, key: &str) -> Result<(), String> {
        let mut all = self.ended();
        all.retain(|ended| ended.key != key);
        write_whole(&self.folder.join(ENDED), &all)
    }

    fn programs(&self) -> Vec<Remembered> {
        read(&self.folder.join(PROGRAMS))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// NumerixWeave on a cluster of this cluster program.
    pub fn program_on(&self, caller: &Caller, target: &str) -> Option<String> {
        let all = self.programs().into_iter();
        let mut fitting = all.filter(|known| known.caller == *caller && known.target == target);
        fitting.next().map(|known| known.program)
    }

    pub fn remember_program(&self, submission: &Submission) -> Result<(), String> {
        let Some(program) = submission.request["command"][0].as_str() else {
            return Ok(());
        };
        let (caller, target) = (&submission.caller, submission.text("target"));
        let mut all = self.programs();
        all.retain(|known| known.caller != *caller || known.target != target);
        all.push(Remembered {
            caller: caller.clone(),
            target: target.into(),
            program: program.into(),
        });
        write_whole(&self.folder.join(PROGRAMS), &all)
    }

    /// Remove folders of plans that nobody needs any more. Nothing is removed when a note cannot be read,
    /// because a submission that is not settled needs its folder. Links are left alone.
    pub fn clean_up(&self) -> Result<(), String> {
        let is_folder = |path: &Path| path.symlink_metadata().is_ok_and(|found| found.is_dir());
        let plans = self.folder.join(PLANS);
        if !is_folder(&self.folder) || !is_folder(&plans) {
            return Ok(());
        }
        let submissions = self.submissions()?;
        let needed: Vec<_> = (submissions.iter().filter(|submission| submission.is_open()))
            .filter_map(|submission| submission.own_folder.as_ref()?.file_name())
            .collect();
        let entries = fs::read_dir(&plans).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let is_for_plan = [FOR_CASE, FOR_PLAN]
                .iter()
                .any(|start| name.as_encoded_bytes().starts_with(start.as_bytes()));
            if is_for_plan && is_folder(&entry.path()) && !needed.contains(&name.as_os_str()) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Ok(())
    }

    /// Everything in it can be asked again, so a file that is not valid counts as empty.
    pub fn seen(&self) -> Result<BTreeMap<String, Seen>, String> {
        match fs::read(self.folder.join(SEEN)) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(format!("The notes on jobs cannot be read: {e}")),
        }
    }

    /// Change what is known about a job. The caller makes sure that there is one change at a time.
    pub fn change_seen(&self, id: &str, act: impl FnOnce(&mut Seen)) -> Result<Seen, String> {
        let mut all = self.seen()?;
        let seen = all.entry(id.into()).or_default();
        act(seen);
        let seen = seen.clone();
        write_whole(&self.folder.join(SEEN), &all)?;
        Ok(seen)
    }
}
