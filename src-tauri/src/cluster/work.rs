//! Plan, submit, look, cancel and fetch.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

use super::answers::{self, Check, Job, Plan, Size, State, Target};
use super::bundle::{self, Packed, RunWith, Tools};
use super::folder::{self, Held};
use super::program::{call, Caller, Limits, Trouble};
use super::store::{now, Ended, Look, Seen, Step, Store, Submission, FOR_CASE, FOR_PLAN};
use crate::results::{measure, ClusterProgram};

/// Nothing is contacted for these.
const LOCAL: Limits = Limits::seconds(60);
/// Several commands on the cluster, each with a limit of its own in the program.
const REMOTE: Limits = Limits::seconds(200);
/// All files that would be sent are read.
const PLAN: Limits = Limits::seconds(30 * 60);
/// The program has its own limit for a transfer, which should come first: its answer says more.
const TRANSFER: Limits = Limits::seconds(3 * 60 * 60);
const LOG_LINES: &str = "2000";
/// The note that lists a folder among the runs.
const RECORD: &str = "studio-run.json";
/// Where the page of a run looks for its output.
const LOG: &str = "studio-run.log";
/// Hidden, so an unfinished fetch is no run yet.
const UNFINISHED: &str = ".nw-fetch-";
const NOT_SET: &str =
    "No cluster program is chosen. Choose one in \"Settings\", under \"Clusters\".";
const NO_RESULTS: &str =
    "The results folder is not available, so there is no place for the results. Look at \"Settings\".";

const STILL_RUNS: &str =
    "The job is not known to have ended, so what is there now may be unfinished. Studio makes a run of it \
     only when you agree to that.";
const NOTHING_THERE: &str =
    "None of the named results is there, so there is nothing to make a run of. The log may say why.";
const TOO_MUCH: &str =
    "More arrived than you allowed, so Studio stopped the fetch. What is there stays: you can allow \
     more and go on.";
/// A full disk harms other programs too.
const LEFT_FREE: u64 = 500_000_000;
const DISK_FULL: &str =
    "The disk of the results folder is almost full, so Studio stopped the fetch. What is there stays: \
     make room and go on.";

const NO_JOB: &str = "There is no such job.";
const NO_TOOLS: &str =
    "Studio has found no NumerixWeave on this computer, so it cannot pack a case for a cluster. You can \
     send a folder that you have prepared yourself.";

/// Where things are, and the program that the user has chosen.
#[derive(Debug, Clone)]
pub struct Setting {
    /// Studio's own folder for clusters.
    pub data: PathBuf,
    pub results: Option<PathBuf>,
    pub chosen: Option<ClusterProgram>,
    /// The NumerixWeave on this computer, which packs cases.
    pub tools: Option<Tools>,
}

impl Setting {
    fn caller(&self) -> Result<Caller, String> {
        let chosen = self.chosen.as_ref().ok_or(NOT_SET)?;
        fs::create_dir_all(&self.data).map_err(|e| e.to_string())?;
        Ok(Caller::of(chosen, &self.data))
    }

    fn store(&self) -> Store {
        Store::new(self.data.clone())
    }
}

/// What the user wants to submit.
#[derive(Debug, Clone, Deserialize)]
pub struct Wanted {
    pub target: String,
    pub name: String,
    pub source: Source,
    /// Only what the user has changed: the program can then fit its other defaults to it.
    pub resources: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// The folder that the user has chosen last. The window does not name it.
    Folder {
        command: Vec<String>,
        fetch: Vec<String>,
    },
    /// The case as it is saved. NumerixWeave freezes and packs it.
    Case {
        path: PathBuf,
        /// NumerixWeave on the cluster.
        program: String,
        options: RunWith,
    },
}

/// What the window shows before the click.
#[derive(Debug, Serialize)]
pub struct Shown {
    pub plan: Plan,
    pub command: Vec<String>,
    pub folder: String,
    pub resources: Map<String, Value>,
    /// What Studio itself finds in the folder, before the program leaves anything out.
    pub held: Held,
    /// For a case. The approval of its run is written after the click, and is sent too.
    pub packed: Option<Packed>,
}

struct Planned {
    plan: Plan,
    request: Value,
    caller: Caller,
    /// The folder with a packed case. Removed with this, unless it is submitted.
    made: Option<(tempfile::TempDir, Packed)>,
}

/// How a click on "Submit" ended.
#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum Outcome {
    Submitted {
        job: Job,
        /// The job was there already, from an attempt that broke off.
        repeated: bool,
    },
    /// Surely no job. The plan has to be made again.
    Refused { message: String },
    /// There may be a job. The submission stays in the list until it is settled.
    Open { message: String },
}

#[derive(Debug, Serialize)]
pub struct OpenSubmission {
    pub key: String,
    pub target: String,
    pub name: String,
    pub clicked_ms: u64,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct JobEntry {
    #[serde(flatten)]
    pub job: Job,
    /// Submitted from this Studio.
    pub is_own: bool,
    /// The program does not list it, though Studio submitted it.
    pub is_missing: bool,
    /// What its exit code means, for a case of NumerixWeave.
    pub about_exit: Option<&'static str>,
    #[serde(flatten)]
    pub seen: Seen,
    /// Of an unfinished fetch.
    pub unfinished: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct Jobs {
    pub jobs: Vec<JobEntry>,
    pub open: Vec<OpenSubmission>,
    /// Entries that Studio could not use.
    pub left_out: usize,
    /// Why the list is not complete.
    pub problem: Option<String>,
    /// A submission that is going on now.
    pub sending: Option<Sending>,
    pub fetching: Option<Fetching>,
    /// Clicks that made no job, until the user has seen them.
    pub ended: Vec<Ended>,
    /// Jobs of this Studio that the chosen cluster program does not know.
    pub elsewhere: Vec<Elsewhere>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sending {
    /// Of the submission.
    pub key: String,
    pub target: String,
    pub name: String,
    pub since_ms: u64,
}

/// Jobs that were submitted with another program, other words or another folder to start in.
#[derive(Debug, PartialEq, Serialize)]
pub struct Elsewhere {
    pub program: String,
    pub words: Vec<String>,
    /// `None` for Studio's own, where a program starts without a chosen one.
    pub folder: Option<String>,
    pub jobs: Vec<String>,
}

/// What a look at a job gave.
#[derive(Debug, Serialize)]
pub struct Looked {
    pub seen: Option<Seen>,
    pub problem: Option<String>,
    /// The cluster did not answer at all, so its other jobs need not be asked about now.
    pub is_silent: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fetching {
    pub id: String,
    /// In the folder until now.
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct FetchOffer {
    /// `None` when the program cannot say.
    pub size: Option<Size>,
    /// Why the size is not known, when that is a problem and not a missing command.
    pub problem: Option<String>,
    pub free: Option<u64>,
    /// An earlier fetch that did not end; it goes on.
    pub unfinished: Option<Held>,
}

/// Which results may become a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Take {
    /// All that were named.
    All,
    /// What is there, of a job that has ended.
    WhatIsThere,
    /// What is there, although the job is not known to have ended. The user has agreed to that.
    WhileItRuns,
}

pub struct Clusters {
    planned: Mutex<Option<Planned>>,
    /// Chosen in a dialog.
    folder: Mutex<Option<PathBuf>>,
    /// Held by one plan or submission.
    sending: tokio::sync::Mutex<()>,
    stop_sending: watch::Sender<bool>,
    fetching: tokio::sync::Mutex<()>,
    stop_fetching: watch::Sender<bool>,
    news: Mutex<Option<Fetching>>,
    sends: Mutex<Option<Sending>>,
    /// Held while the file with the seen states, or the one with the ended clicks, is changed.
    noting: Mutex<()>,
    /// Studio is ending.
    closing: watch::Sender<bool>,
    /// Read by each call, so that the end can wait for all.
    calls: tokio::sync::RwLock<()>,
    is_over: AtomicBool,
}

impl Default for Clusters {
    fn default() -> Self {
        Self {
            planned: Mutex::default(),
            folder: Mutex::default(),
            sending: Default::default(),
            stop_sending: watch::Sender::new(false),
            fetching: Default::default(),
            stop_fetching: watch::Sender::new(false),
            news: Mutex::default(),
            sends: Mutex::default(),
            noting: Mutex::default(),
            closing: watch::Sender::new(false),
            calls: Default::default(),
            is_over: AtomicBool::new(false),
        }
    }
}

fn open<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Empties a note about work that goes on when that work ends, however it ends.
struct Until<'a, T>(&'a Mutex<Option<T>>);

impl<T> Drop for Until<'_, T> {
    fn drop(&mut self) {
        *open(self.0) = None;
    }
}

async fn aside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(|e| e.to_string())?
}

impl Clusters {
    /// Why a case cannot be sent; `None` when it can.
    pub async fn case_problem(&self, setting: &Setting) -> Option<String> {
        let Some(tools) = &setting.tools else {
            return Some(NO_TOOLS.into());
        };
        let _call = self.calls.read().await;
        tools.problem(self.stops(None)).await
    }

    fn stops(&self, stop: Option<&watch::Sender<bool>>) -> [watch::Receiver<bool>; 2] {
        let closing = self.closing.subscribe();
        let stop = stop.map_or_else(|| closing.clone(), watch::Sender::subscribe);
        [closing, stop]
    }

    async fn ask(
        &self,
        caller: &Caller,
        words: &[&OsStr],
        limits: Limits,
        stop: Option<&watch::Sender<bool>>,
    ) -> Result<Map<String, Value>, Trouble> {
        let _call = self.calls.read().await;
        call(caller, words, limits, self.stops(stop)).await
    }

    /// End everything at the end of Studio.
    pub async fn close_within(&self, limit: Duration) {
        self.is_over.store(true, Ordering::Relaxed);
        self.closing.send_replace(true);
        let _ = timeout(limit, self.calls.write()).await;
        // Its folder goes with it. One that is being submitted is not here any more.
        *open(&self.planned) = None;
    }

    /// Remove what earlier plans left behind when Studio did not end in good order.
    pub fn clean_up(&self, setting: &Setting) -> Result<(), String> {
        let Ok(_one) = self.sending.try_lock() else {
            return Ok(());
        };
        match open(&self.planned).is_some() {
            true => Ok(()),
            false => setting.store().clean_up(),
        }
    }

    /// Note what is submitted now, until the answer is dropped.
    fn sends(&self, key: &str, request: &Value) -> impl Drop + '_ {
        let text = |name: &str| request[name].as_str().unwrap_or_default().to_string();
        *open(&self.sends) = Some(Sending {
            key: key.into(),
            target: text("target"),
            name: text("name"),
            since_ms: now(),
        });
        Until(&self.sends)
    }

    pub fn is_over(&self) -> bool {
        self.is_over.load(Ordering::Relaxed)
    }

    pub async fn targets(&self, setting: &Setting) -> Result<Vec<Target>, String> {
        let words = ["targets".as_ref()];
        let caller = setting.caller()?;
        let answer = self.ask(&caller, &words, LOCAL, None).await;
        let mut targets = answer
            .and_then(|answer| answers::targets(&answer))
            .map_err(|e| e.to_string())?;
        let store = setting.store();
        for target in &mut targets {
            target.nw_program = store.program_on(&caller, &target.name);
        }
        Ok(targets)
    }

    pub async fn check(&self, setting: &Setting, target: &str) -> Result<Check, String> {
        if !answers::is_target(target) {
            return Err("There is no such cluster.".into());
        }
        let words = ["check".as_ref(), "--target".as_ref(), target.as_ref()];
        let answer = self.ask(&setting.caller()?, &words, REMOTE, None).await;
        answer
            .and_then(|answer| answers::check(&answer, target))
            .map_err(|e| e.to_string())
    }

    pub fn choose_folder(&self, folder: PathBuf) {
        *open(&self.folder) = Some(folder);
    }

    /// Show what a submission would do. It makes any earlier plan worthless.
    pub async fn plan(&self, setting: &Setting, wanted: Wanted) -> Result<Shown, String> {
        let _one = self
            .sending
            .try_lock()
            .map_err(|_| "Studio is still planning or submitting. Wait for the end, or stop it.")?;
        *open(&self.planned) = None;
        let caller = setting.caller()?;
        check_wanted(&wanted)?;
        let (folder, command, fetch, made) = match &wanted.source {
            Source::Folder { command, fetch } => {
                let folder = open(&self.folder).clone();
                let folder = folder.ok_or("Choose the folder that is sent.")?;
                // Without what means nothing: a program refuses or changes such a path.
                let folder: PathBuf = folder.components().collect();
                let fetch = fetch.iter().map(|path| path.trim_end_matches('/').into());
                (folder, command.clone(), fetch.collect(), None)
            }
            Source::Case {
                path,
                program,
                options,
            } => {
                let command = bundle::command(program.trim())?;
                options.check()?;
                let tools = setting.tools.as_ref().ok_or(NO_TOOLS)?;
                let made = setting.store().for_plan(FOR_CASE)?;
                let to = made.path().join(bundle::BUNDLE);
                let _call = self.calls.read().await;
                let stops = self.stops(Some(&self.stop_sending));
                let packed = tools.pack(path, &to, options.clone(), stops).await?;
                let folder = made.path().components().collect();
                (folder, command, bundle::results(), Some((made, packed)))
            }
        };
        if folder.to_str().is_none() {
            return Err("The path of this folder has characters that cannot be sent.".into());
        }
        let look = folder.clone();
        let held = aside(move || folder::look(&look)).await?;
        let request = json!({
            "schema_version": super::program::SCHEMA_VERSION,
            "target": wanted.target,
            "name": wanted.name,
            "folder": folder,
            "command": command,
            "resources": wanted.resources,
            "fetch": fetch,
        });
        let plan = self.make_plan(setting, &caller, &request).await?;
        if plan.files > held.files || plan.bytes > held.bytes {
            return Err(
                "The cluster program names more files than the folder has. If the folder is \
                        changing now, plan again."
                    .into(),
            );
        }
        // The cluster refuses a packed case in which a file is missing.
        if made.is_some() && (plan.files, plan.bytes) != (held.files, held.bytes) {
            let names = plan.left_out.map(|left| left.names).unwrap_or_default();
            let names = match names.is_empty() {
                true => String::new(),
                false => format!(" These are: {}.", names.join(", ")),
            };
            return Err(format!(
                "The cluster program would leave out files of the packed case, which cannot run without \
                 them. It leaves out {}. Change that in its settings.{names}",
                plan.exclude.join(", ")
            ));
        }
        let packed = made.as_ref().map(|(_, packed)| packed.clone());
        *open(&self.planned) = Some(Planned {
            plan: plan.clone(),
            request,
            caller,
            made,
        });
        Ok(Shown {
            packed,
            plan,
            command,
            folder: folder.to_string_lossy().into_owned(),
            resources: wanted.resources,
            held,
        })
    }

    async fn make_plan(
        &self,
        setting: &Setting,
        caller: &Caller,
        request: &Value,
    ) -> Result<Plan, String> {
        let file = setting.store().for_plan(FOR_PLAN)?;
        let path = file.path().join("request.json");
        fs::write(&path, request.to_string()).map_err(|e| e.to_string())?;
        let words = ["plan".as_ref(), "--request".as_ref(), path.as_os_str()];
        let answer = self
            .ask(caller, &words, PLAN, Some(&self.stop_sending))
            .await;
        answer
            .and_then(|answer| answers::plan(&answer, request))
            .map_err(|e| e.to_string())
    }

    /// Write the approval for a packed case, now that the user has clicked, and give back the digest of
    /// the plan with it.
    ///
    /// The approval lies in the folder that is sent, so the digest changes. The user has agreed to the
    /// plan without it. So that plan is made again first, which shows that nothing has changed, and the
    /// new one may differ in this one file only.
    async fn approve(
        &self,
        setting: &Setting,
        planned: &Planned,
        folder: &Path,
        packed: &Packed,
        id: &str,
    ) -> Result<String, String> {
        let clicked = SystemTime::now();
        let (caller, request) = (&planned.caller, &planned.request);
        if self.make_plan(setting, caller, request).await? != planned.plan {
            return Err("Something changed after the plan was shown. Plan again.".into());
        }
        let text = bundle::approval(packed, id, clicked)?;
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(folder.join(bundle::APPROVAL));
        file.and_then(|mut file| file.write_all(text.as_bytes()))
            .map_err(|e| format!("The approval cannot be written: {e}"))?;
        let with = self.make_plan(setting, caller, request).await?;
        let expected = Plan {
            files: planned.plan.files + 1,
            bytes: planned.plan.bytes + text.len() as u64,
            digest: with.digest.clone(),
            ..planned.plan.clone()
        };
        match with == expected && with.digest != planned.plan.digest {
            true => Ok(with.digest),
            false => Err("The plan changed when the approval was added. Plan again.".into()),
        }
    }

    /// Submit the plan with this digest, after the click of the user. A plan is good for one click.
    pub async fn submit(&self, setting: &Setting, digest: &str) -> Result<Outcome, String> {
        let busy = "Studio is already submitting. Wait for the end, or stop it.";
        let _one = self.sending.try_lock().map_err(|_| busy)?;
        let store = setting.store();
        if store.submissions()?.iter().any(Submission::is_open) {
            return Err(
                "An earlier submission is not settled: there may be a job of it. Open \"Runs\" and ask \
                 again, or set it aside, before you submit anything else."
                    .into(),
            );
        }
        let planned = open(&self.planned).take();
        let is_current = |planned: &Planned| {
            planned.plan.digest == digest && Some(&planned.caller) == setting.caller().ok().as_ref()
        };
        let planned = planned
            .filter(is_current)
            .ok_or("This plan does not count any more. Plan again.")?;
        let key = format!("{:032x}", rand::random::<u128>());
        let _sends = self.sends(&key, &planned.request);
        let digest = match &planned.made {
            None => Ok(planned.plan.digest.clone()),
            Some((folder, packed)) => {
                self.approve(setting, &planned, folder.path(), packed, &key)
                    .await
            }
        };
        let digest = digest.inspect_err(|problem| {
            let message = format!("Nothing was submitted. {problem}");
            self.note_end(&store, &key, &planned.request, &message);
        })?;
        let mut submission = Submission {
            key,
            digest,
            caller: planned.caller,
            request: planned.request,
            clicked_ms: now(),
            step: Step::Asked,
            attempts: 0,
            message: "Studio ended before the cluster program answered.".into(),
            job: None,
            own_folder: None,
            bundle: None,
        };
        // Kept from now on: a later attempt has to find the same files, and the same approval.
        if let Some((folder, packed)) = planned.made {
            submission.own_folder = Some(folder.keep());
            submission.bundle = Some(packed.digest);
        }
        let (key, request) = (submission.key.clone(), submission.request.clone());
        let done = self.attempt(&store, submission).await;
        done.inspect_err(|problem| self.note_end(&store, &key, &request, problem))
    }

    /// Ask again about a submission that is not settled. When there is no job of it yet, this submits
    /// the plan that the user agreed to then.
    pub async fn ask_again(&self, setting: &Setting, key: &str) -> Result<Outcome, String> {
        let busy = "Studio is already submitting. Wait for the end, or stop it.";
        let _one = self.sending.try_lock().map_err(|_| busy)?;
        let store = setting.store();
        let submission = find_open(&store, key)?;
        let _sends = self.sends(key, &submission.request);
        self.attempt(&store, submission).await
    }

    /// Keep the end of a click that made no job. The outcome counts also when this fails.
    fn note_end(&self, store: &Store, key: &str, request: &Value, message: &str) {
        let text = |name: &str| request[name].as_str().unwrap_or_default().to_string();
        let ended = Ended {
            key: key.into(),
            target: text("target"),
            name: text("name"),
            ended_ms: now(),
            message: message.into(),
        };
        let _one = open(&self.noting);
        if let Err(problem) = store.add_ended(ended) {
            eprintln!("[cluster] {problem}");
        }
    }

    /// The user has seen that a click made no job.
    pub fn dismiss(&self, setting: &Setting, key: &str) -> Result<(), String> {
        let _one = open(&self.noting);
        setting.store().dismiss(key)
    }

    /// Stop waiting for an answer. The job may exist.
    pub fn set_aside(&self, setting: &Setting, key: &str) -> Result<(), String> {
        let busy = "Studio is submitting now. Stop it first.";
        let _one = self.sending.try_lock().map_err(|_| busy)?;
        let store = setting.store();
        let mut submission = find_open(&store, key)?;
        submission.step = Step::SetAside;
        store.keep(&submission)?;
        remove_own(&submission);
        Ok(())
    }

    async fn attempt(&self, store: &Store, mut submission: Submission) -> Result<Outcome, String> {
        let is_first = submission.attempts == 0;
        submission.attempts += 1;
        // Before the program is asked. When it cannot be written, nothing is submitted.
        store.keep(&submission)?;
        let request = store.request(&submission)?;
        let words: [&OsStr; 7] = [
            "submit".as_ref(),
            "--request".as_ref(),
            request.as_os_str(),
            "--digest".as_ref(),
            submission.digest.as_ref(),
            "--id".as_ref(),
            submission.key.as_ref(),
        ];
        let answer = self
            .ask(
                &submission.caller,
                &words,
                TRANSFER,
                Some(&self.stop_sending),
            )
            .await;
        let (target, name) = (
            submission.text("target").to_string(),
            submission.text("name").to_string(),
        );
        let read = answer.and_then(|answer| {
            let job = answers::submitted(&answer, &target, &name)?;
            Ok((job, answer.get("repeated") == Some(&Value::Bool(true))))
        });
        let known = |id: &str| {
            let all = store.submissions().unwrap_or_default();
            let mut jobs = all.iter().filter_map(|other| other.job.as_ref());
            jobs.any(|job| job.id == id)
        };
        let read = match read {
            Ok((job, _)) if known(&job.id) => Err(Trouble::NoAnswer(
                "The cluster program answered with a job that belongs to another submission."
                    .into(),
            )),
            read => read,
        };
        match read {
            Ok((job, repeated)) => {
                submission.step = Step::Submitted;
                submission.message.clear();
                submission.job = Some(job.clone());
                remove_own(&submission);
                if submission.bundle.is_some() {
                    // Only a help for the next time.
                    let _ = store.remember_program(&submission);
                }
                store.keep(&submission).map_err(|e| {
                    format!(
                        "The job {} was submitted, but Studio could not note it: {e}",
                        job.id
                    )
                })?;
                Ok(Outcome::Submitted { job, repeated })
            }
            Err(trouble) if is_surely_no_job(&trouble, is_first) => {
                remove_own(&submission);
                store.forget(&submission)?;
                let message = trouble.to_string();
                let whole = format!("Nothing was submitted. {message}");
                self.note_end(store, &submission.key, &submission.request, &whole);
                Ok(Outcome::Refused { message })
            }
            Err(trouble) => {
                submission.message = trouble.to_string();
                // The note from before the call says already that there may be a job.
                let _ = store.keep(&submission);
                Ok(Outcome::Open {
                    message: submission.message,
                })
            }
        }
    }

    /// The jobs that the program knows, and those of Studio. Contacts no cluster.
    pub async fn jobs(&self, setting: &Setting) -> Result<Jobs, String> {
        let store = setting.store();
        let mut found = Jobs {
            sending: open(&self.sends).clone(),
            fetching: open(&self.news).clone(),
            ended: store.ended(),
            ..Default::default()
        };
        let own = match store.submissions() {
            Ok(own) => own,
            Err(problem) => {
                found.problem = Some(problem);
                Vec::new()
            }
        };
        found.open = (own.iter().filter(|s| s.is_open()))
            .map(|s| OpenSubmission {
                key: s.key.clone(),
                target: s.text("target").into(),
                name: s.text("name").into(),
                clicked_ms: s.clicked_ms,
                message: s.message.clone(),
            })
            .collect();
        let caller = setting.caller().ok();
        found.elsewhere = elsewhere(&own, caller.as_ref(), &setting.data);
        let Some(caller) = caller else {
            return Ok(found);
        };
        let answer = self.ask(&caller, &["jobs".as_ref()], LOCAL, None).await;
        let listed = match answer.and_then(|answer| answers::jobs(&answer)) {
            Ok((jobs, left_out)) => {
                found.left_out = left_out;
                Some(jobs)
            }
            Err(trouble) => {
                found.problem.get_or_insert(trouble.to_string());
                None
            }
        };
        let is_listed = listed.is_some();
        let listed = listed.unwrap_or_default();
        let seen = store.seen()?;
        let cases: Vec<String> = (own.iter().filter(|submission| submission.bundle.is_some()))
            .filter_map(|submission| Some(submission.job.as_ref()?.id.clone()))
            .collect();
        let entry = |job: Job, is_own: bool, is_missing: bool| JobEntry {
            about_exit: (seen.get(&job.id).filter(|_| cases.contains(&job.id)))
                .and_then(|seen| seen.last.as_ref()?.status.exit_code)
                .and_then(bundle::about_exit),
            seen: seen.get(&job.id).cloned().unwrap_or_default(),
            unfinished: (setting.results.as_ref())
                .is_some_and(|results| unfinished(results, &job.id).is_some()),
            job,
            is_own,
            is_missing,
        };
        let mut left: Vec<Job> = (own.into_iter())
            .filter(|submission| submission.caller == caller)
            .filter_map(|submission| submission.job)
            .collect();
        let mut jobs = Vec::new();
        for job in listed {
            let before = left.len();
            left.retain(|own| own.id != job.id);
            jobs.push(entry(job, left.len() < before, false));
        }
        // In front, because they are what the user asked for.
        jobs.splice(..0, left.into_iter().map(|job| entry(job, true, is_listed)));
        found.jobs = jobs;
        Ok(found)
    }

    fn note(
        &self,
        setting: &Setting,
        id: &str,
        act: impl FnOnce(&mut Seen),
    ) -> Result<Seen, String> {
        let _one = open(&self.noting);
        setting.store().change_seen(id, act)
    }

    /// Ask the cluster for the state of a job, and keep the answer with its time.
    pub async fn look(&self, setting: &Setting, id: &str) -> Result<Looked, String> {
        if !answers::is_id(id) {
            return Err(NO_JOB.into());
        }
        let words = ["status".as_ref(), id.as_ref()];
        let answer = self.ask(&setting.caller()?, &words, REMOTE, None).await;
        let no_news = |trouble: Trouble, is_silent| Looked {
            seen: None,
            problem: Some(trouble.to_string()),
            is_silent,
        };
        let status = match answer {
            Ok(answer) => match answers::status(&answer, id) {
                Ok(status) => status,
                Err(trouble) => return Ok(no_news(trouble, false)),
            },
            Err(trouble) => {
                let is_silent = match &trouble {
                    Trouble::Said { code, .. } => code == "cluster_error",
                    _ => true,
                };
                return Ok(no_news(trouble, is_silent));
            }
        };
        let seen = self.keep_look(setting, id, status)?;
        Ok(Looked {
            seen: Some(seen),
            problem: None,
            is_silent: false,
        })
    }

    fn keep_look(
        &self,
        setting: &Setting,
        id: &str,
        status: answers::Status,
    ) -> Result<Seen, String> {
        let look = Look {
            status,
            looked_ms: now(),
        };
        self.note(setting, id, |seen| {
            let is_news = look.status.state != State::Unknown;
            let last = seen.last.take();
            // Schedulers forget jobs that have ended. What is known about the end stays known.
            let is_end = |look: &Look| look.status.state.is_over();
            if !is_news && last.as_ref().is_some_and(is_end) {
                seen.last = last;
                return;
            }
            seen.before = match is_news {
                true => None,
                false => last
                    .filter(|look| look.status.state != State::Unknown)
                    .or(seen.before.take()),
            };
            seen.last = Some(look);
        })
    }

    /// Ask one command about a job. The id goes first or second, never as an option.
    async fn about(
        &self,
        setting: &Setting,
        words: &[&str],
        limits: Limits,
    ) -> Result<Map<String, Value>, String> {
        if !answers::is_id(words[1]) {
            return Err(NO_JOB.into());
        }
        let words: Vec<&OsStr> = words.iter().map(|word| word.as_ref()).collect();
        let answer = self.ask(&setting.caller()?, &words, limits, None).await;
        answer.map_err(|e| e.to_string())
    }

    pub async fn log(
        &self,
        setting: &Setting,
        id: &str,
        errors: bool,
    ) -> Result<Option<String>, String> {
        let mut words = vec!["log", id, "--lines", LOG_LINES];
        if errors {
            words.push("--errors");
        }
        let answer = self.about(setting, &words, REMOTE).await?;
        answers::log(&answer, id).map_err(|e| e.to_string())
    }

    /// Ask the cluster to stop a job. A later look tells whether it has ended.
    pub async fn cancel(&self, setting: &Setting, id: &str) -> Result<(), String> {
        let answer = self.about(setting, &["cancel", id], REMOTE).await?;
        answers::check_id(&answer, id).map_err(|e| e.to_string())?;
        match answer.get("requested") {
            Some(Value::Bool(true)) => Ok(()),
            _ => Err("The cluster program does not say that the job was asked to stop.".into()),
        }
    }

    /// How much there is to fetch, and how much room.
    pub async fn fetch_offer(&self, setting: &Setting, id: &str) -> Result<FetchOffer, String> {
        if !answers::is_id(id) {
            return Err(NO_JOB.into());
        }
        let results = setting.results.clone().ok_or(NO_RESULTS)?;
        let words = ["size".as_ref(), id.as_ref()];
        let answer = self.ask(&setting.caller()?, &words, REMOTE, None).await;
        let (size, problem) = match answer.and_then(|answer| answers::size(&answer, id)) {
            Ok(size) => (Some(size), None),
            // The command is optional, and a program without it says this.
            Err(Trouble::Said { code, .. }) if code == "invalid_request" => (None, None),
            Err(trouble) => (None, Some(trouble.to_string())),
        };
        let id = id.to_string();
        aside(move || {
            let unfinished = unfinished(&results, &id);
            Ok(FetchOffer {
                size,
                problem,
                free: folder::free(&results),
                unfinished: unfinished.and_then(|folder| folder::look(&folder).ok()),
            })
        })
        .await
    }

    pub fn fetching(&self) -> Option<Fetching> {
        open(&self.news).clone()
    }

    /// Bring the results of a job into a new run in the results folder, and give back its name there.
    ///
    /// They arrive in a hidden folder beside the runs, which becomes the run when all is there. So an
    /// unfinished fetch is never taken for results, and nothing that exists is replaced.
    ///
    /// When named results are missing on the cluster, `take` says whether the others become a run. A
    /// transfer that broke off also ends with that error, so they do only when no less has arrived than
    /// `size` has named before. The run says what it lacks, and has the log of the job.
    pub async fn fetch(
        &self,
        setting: &Setting,
        job: &Job,
        most_bytes: u64,
        anew: bool,
        take: Take,
    ) -> Result<String, String> {
        let busy = "Studio is already fetching results. Wait for the end, or stop it.";
        let _one = self.fetching.try_lock().map_err(|_| busy)?;
        let caller = setting.caller()?;
        let results = setting.results.clone().ok_or(NO_RESULTS)?;
        let last = || -> Result<_, String> {
            let seen = setting.store().seen()?.remove(&job.id);
            Ok(seen.and_then(|seen| seen.last).map(|look| look.status))
        };
        let is_over = |state: &Option<answers::Status>| {
            state.as_ref().is_some_and(|status| status.state.is_over())
        };
        let mut state = last()?;
        let _fetching = Until(&self.news);
        let news = |files, bytes| {
            *open(&self.news) = Some(Fetching {
                id: job.id.clone(),
                files,
                bytes,
            });
        };
        news(0, 0);
        let mut there = None;
        if take != Take::All {
            if !is_over(&state) && !job.is_unsure {
                self.look(setting, &job.id).await?;
                state = last()?;
            }
            if !is_over(&state) && take != Take::WhileItRuns {
                return Err(STILL_RUNS.into());
            }
            let words = ["size".as_ref(), job.id.as_ref()];
            let answer = self.ask(&caller, &words, REMOTE, Some(&self.stop_fetching));
            there = match answer
                .await
                .and_then(|answer| answers::size(&answer, &job.id))
            {
                Ok(size) => Some(size),
                Err(Trouble::Said { code, .. }) if code == "invalid_request" => None,
                Err(trouble) => return Err(trouble.to_string()),
            };
        }
        let started = unfinished(&results, &job.id).filter(|_| !anew);
        let folder = started.unwrap_or_else(|| unfinished_name(&results, &job.id));
        let words = [
            "fetch".as_ref(),
            job.id.as_ref(),
            "--to".as_ref(),
            folder.as_os_str(),
        ];
        let work = self.ask(&caller, &words, TRANSFER, Some(&self.stop_fetching));
        tokio::pin!(work);
        let mut why_stopped = None;
        let mut pause = Duration::from_millis(500);
        let answer = loop {
            tokio::select! {
                answer = &mut work => break answer,
                _ = sleep(pause) => {}
            }
            let (place, begun) = (folder.clone(), Instant::now());
            // The folder may not be there yet.
            let Ok(held) = aside(move || measure(&place)).await else {
                continue;
            };
            news(held.files, held.bytes);
            // Counting many files takes long, and must not take all the time of the disk.
            pause = (begun.elapsed() * 10).max(Duration::from_millis(500));
            if held.bytes > most_bytes {
                why_stopped = Some(TOO_MUCH);
            } else if folder::free(&results).is_some_and(|free| free < LEFT_FREE) {
                why_stopped = Some(DISK_FULL);
            }
            if why_stopped.is_some() {
                self.stop_fetching.send_replace(true);
            }
        };
        if why_stopped.is_some() {
            self.stop_fetching.send_replace(false);
        }
        if let Some(why) = why_stopped {
            return Err(why.into());
        }
        let is_of_job = |s: &Submission| s.job.as_ref().is_some_and(|own| own.id == job.id);
        let own = setting.store().submissions().unwrap_or_default();
        let bundle = own.into_iter().find(is_of_job).and_then(|own| own.bundle);
        let about_exit = (bundle.as_ref().and(state.as_ref()))
            .and_then(|status| status.exit_code)
            .and_then(bundle::about_exit);
        let (answer, lacks) = match answer {
            Ok(answer) => (Some(answer), None),
            Err(Trouble::Said { code, message })
                if code == "fetch_incomplete" && take != Take::All =>
            {
                (None, Some(message))
            }
            Err(e) => {
                return Err(match (about_exit, &e) {
                    (Some(about), Trouble::Said { .. }) => format!("{about} {e}"),
                    _ => e.to_string(),
                })
            }
        };
        let mut log = None;
        let mut notes = Vec::new();
        if let Some(message) = &lacks {
            notes = notes_on_missing(there.as_ref(), message);
            notes.extend(about_exit.map(String::from));
            log = self.whole_log(setting, &job.id, &mut notes).await;
        }
        let said = match &answer {
            Some(answer) => answers::size(answer, &job.id).map_err(|e| e.to_string())?,
            // Without `size` nobody can say it, and a note does.
            None => there.unwrap_or_default(),
        };
        let named = |answer: &Map<String, Value>| {
            answer.get("folder").and_then(Value::as_str) == folder.to_str()
        };
        let is_here = answer.as_ref().is_none_or(named);
        if !is_here {
            return Err(
                "The cluster program names another folder than the one that Studio gave it, so Studio does \
                 not use the results."
                    .into(),
            );
        }
        let skipped = answer.as_ref().map_or(0, answers::skipped);
        notes.extend(notes_on(job, state.as_ref(), skipped));
        notes.extend(
            bundle.map(|digest| format!("The case that was sent has the digest {digest}.")),
        );
        let wanted = job.id.clone();
        let exit_code = state.as_ref().and_then(|s| s.exit_code);
        let is_partial = lacks.is_some();
        let name = match is_partial {
            true => format!("{} (incomplete)", job.name),
            false => job.name.clone(),
        };
        let mut record = json!({
            "name": name,
            "state": state.map(|status| status.state).filter(|state| state.is_over()),
            "exit_code": exit_code,
            "options": {"cluster": job.target, "job": job.job_id},
            "notes": notes,
        });
        let folder = folder.clone();
        let into = results.clone();
        let run = aside(move || {
            let held = check_fetched(&folder, said, most_bytes)?;
            if is_partial && held.whole().0 == 0 {
                return Err(NOTHING_THERE.into());
            }
            if let Some(notes) = record["notes"].as_array_mut().filter(|_| is_partial) {
                notes.extend(note_on_cut(&held).map(Value::from));
            }
            let only = bundle::only_run(&folder);
            let top = only.as_ref().map_or(&folder, |(run, _)| run);
            // That note would stay, and nothing would say that the run is incomplete.
            if is_partial && top.join(RECORD).symlink_metadata().is_ok() {
                return Err(format!(
                    "The results have a file {RECORD} of their own, so Studio cannot note there that they are \
                     incomplete. They are in {}.",
                    folder.display()
                ));
            }
            // The run of a packed case lies deep in the folder of its bundle.
            let Some((run, records)) = only else {
                let name = make_run(&folder, &record, &results, &wanted)?;
                leave_out_cut(&results.join(&name));
                return Ok(name);
            };
            let name = make_run(&run, &record, &results, &wanted)?;
            leave_out_cut(&results.join(&name));
            for record in records {
                let file = record.file_name().unwrap_or_default();
                let _ = fs::rename(&record, results.join(&name).join(file));
            }
            // Nothing is left but notes of the cluster program and unfinished files. Otherwise the folder
            // stays.
            if folder::look(&folder).is_ok_and(|left| left.whole().0 == 0) {
                let _ = fs::remove_dir_all(&folder);
            }
            Ok(name)
        })
        .await?;
        if let Some(text) = log {
            // The run is there already, and good without it.
            if let Err(problem) = put_new(&into.join(&run).join(LOG), &text) {
                eprintln!("[cluster] The log of the job cannot be kept: {problem}");
            }
        }
        let fetched = run.clone();
        self.note(setting, &job.id, |seen| seen.fetched.push(fetched))?;
        Ok(run)
    }

    /// The end of the output and of the errors of a job, for a run that is kept as it is. `notes` says why
    /// there is none.
    async fn whole_log(
        &self,
        setting: &Setting,
        id: &str,
        notes: &mut Vec<String>,
    ) -> Option<String> {
        let output = self.log(setting, id, false).await;
        let errors = self.log(setting, id, true).await;
        if let Some(problem) = output.as_ref().err().or(errors.as_ref().err()) {
            notes.push(format!(
                "The log of the job could not be read whole. {problem}"
            ));
        } else if (&output, &errors) == (&Ok(None), &Ok(None)) {
            notes.push("There was no log of the job.".into());
        }
        let parts = [("output", output), ("errors", errors)];
        let parts = parts.into_iter().filter_map(|(name, text)| {
            let text = text.ok()??;
            (!text.is_empty()).then(|| format!("== {name} of the job ==\n{}\n", text.trim_end()))
        });
        let text: String = parts.collect();
        (!text.is_empty()).then_some(text)
    }

    /// Stop planning or submitting, and return when the program has ended.
    pub async fn stop_sending(&self) {
        self.stop_sending.send_replace(true);
        let _gone = self.sending.lock().await;
        self.stop_sending.send_replace(false);
    }

    pub async fn stop_fetching(&self) {
        self.stop_fetching.send_replace(true);
        let _gone = self.fetching.lock().await;
        self.stop_fetching.send_replace(false);
    }
}

pub(super) fn check_wanted(wanted: &Wanted) -> Result<(), String> {
    let is_name = |name: &str| {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        (1..=100).contains(&name.len()) && !name.starts_with(['-', '_']) && name.chars().all(plain)
    };
    if !is_name(&wanted.name) {
        return Err("The name of a job has only letters, digits, - and _.".into());
    }
    if !answers::is_target(&wanted.target) {
        return Err("Choose a cluster.".into());
    }
    if !answers::are_resources(&wanted.resources) {
        return Err("A resource has to be a whole number or a text on one line.".into());
    }
    if let Source::Folder { command, fetch } = &wanted.source {
        if command.first().is_none_or(|word| word.trim().is_empty()) {
            return Err("Say which program runs on the cluster.".into());
        }
        // A name with a dot right in the folder is for the notes of the program.
        let is_inside = |path: &String| {
            let mut parts = path.trim_end_matches('/').split('/');
            !path.starts_with('.')
                && !path.contains('\\')
                && parts.all(|part| !["", ".", ".."].contains(&part))
        };
        if let Some(path) = fetch.iter().find(|path| !is_inside(path)) {
            return Err(format!(
                "{path:?} has to be a path inside the folder, without \"..\" and without a dot in front."
            ));
        }
    }
    Ok(())
}

/// Jobs that were submitted through anything else than the chosen program, by where they are known.
fn elsewhere(own: &[Submission], chosen: Option<&Caller>, data: &Path) -> Vec<Elsewhere> {
    let mut found: Vec<Elsewhere> = Vec::new();
    for submission in own.iter().filter(|s| Some(&s.caller) != chosen) {
        let Some(job) = &submission.job else {
            continue;
        };
        let Caller {
            program,
            arguments,
            folder,
        } = &submission.caller;
        let mut place = Elsewhere {
            program: program.to_string_lossy().into_owned(),
            words: arguments.clone(),
            folder: (folder != data).then(|| folder.to_string_lossy().into_owned()),
            jobs: vec![],
        };
        let is_same = |known: &&mut Elsewhere| {
            (&known.program, &known.words, &known.folder)
                == (&place.program, &place.words, &place.folder)
        };
        let name = format!("{} ({})", job.name, job.target);
        match found.iter_mut().find(is_same) {
            Some(known) => known.jobs.push(name),
            None => {
                place.jobs.push(name);
                found.push(place);
            }
        }
    }
    found
}

/// How many jobs of this Studio only the chosen program knows.
pub fn own_jobs(setting: &Setting) -> usize {
    let own = setting.store().submissions().unwrap_or_default();
    let caller = setting.caller().ok();
    let is_known = |s: &&Submission| s.job.is_some() && Some(&s.caller) == caller.as_ref();
    own.iter().filter(is_known).count()
}

fn find_open(store: &Store, key: &str) -> Result<Submission, String> {
    let all = store.submissions()?;
    let mut open = all.into_iter().filter(Submission::is_open);
    let found = open.find(|submission| submission.key == key);
    found.ok_or("This submission is settled already.".into())
}

/// Whether the program promises that there is no job for the key.
///
/// The first time, a program that refuses the request has asked no cluster. Later, an attempt before
/// may have made a job, so only the errors count that a program gives after it has looked for one.
pub(super) fn is_surely_no_job(trouble: &Trouble, is_first: bool) -> bool {
    match trouble {
        Trouble::Said { code, .. } => match code.as_str() {
            "digest_differs" | "send_failed" | "refused" => true,
            "invalid_request" | "bad_settings" | "unknown_target" => is_first,
            _ => false,
        },
        Trouble::NotStarted(_) => is_first,
        Trouble::NoAnswer(_) | Trouble::Stopped => false,
    }
}

fn remove_own(submission: &Submission) {
    if let Some(folder) = &submission.own_folder {
        let _ = fs::remove_dir_all(folder);
    }
}

/// Folders for the fetches of a job: a fetch that cannot go on leaves its folder, and the next one is
/// taken.
fn unfinished_folders<'a>(results: &'a Path, id: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    (1..).map(move |number| match number {
        1 => results.join(format!("{UNFINISHED}{id}")),
        _ => results.join(format!("{UNFINISHED}{id}-{number}")),
    })
}

fn unfinished_name(results: &Path, id: &str) -> PathBuf {
    let mut names = unfinished_folders(results, id);
    let is_free = |path: &PathBuf| path.symlink_metadata().is_err();
    names.find(is_free).unwrap_or_default()
}

/// The newest unfinished fetch of a job.
fn unfinished(results: &Path, id: &str) -> Option<PathBuf> {
    let is_folder = |path: &PathBuf| path.symlink_metadata().is_ok_and(|found| found.is_dir());
    unfinished_folders(results, id).take_while(is_folder).last()
}

fn notes_on(job: &Job, state: Option<&answers::Status>, skipped: usize) -> Vec<String> {
    let number = match job.job_id.as_str() {
        "" => "without a known number",
        number => number,
    };
    let mut notes = vec![format!(
        "Fetched from the cluster {}, job {number} ({}).",
        job.target, job.id
    )];
    match state.map(|status| status.state) {
        Some(State::Done) => {}
        Some(State::Failed | State::Cancelled) => notes.push(
            "The job did not end as planned, so the results may stop early or be damaged.".into(),
        ),
        _ => notes.push(
            "At the last look the job had not ended, or its state was not known. The results may be \
             incomplete, and their last step may be cut off."
                .into(),
        ),
    }
    if skipped > 0 {
        notes.push(format!(
            "Links or special files on the cluster that were not fetched: {skipped}."
        ));
    }
    notes
}

fn notes_on_missing(there: Option<&Size>, message: &str) -> Vec<String> {
    let missing = there.map(|size| size.incomplete.join(", "));
    let missing = missing.filter(|names| !names.is_empty());
    let named = missing.map(|names| format!(" Missing or not whole: {names}."));
    let mut notes = vec![format!(
        "This run is incomplete: not all results that were named for the job were on the cluster.{} \
         The cluster program says: {}",
        named.unwrap_or_default(),
        answers::plain(message, 300)
    )];
    if there.is_none() {
        notes.push(
            "The cluster program cannot say how much there was, so more than this may be missing."
                .into(),
        );
    }
    notes
}

/// The program can say anything, so Studio looks itself.
fn check_fetched(folder: &Path, said: Size, most_bytes: u64) -> Result<Held, String> {
    let is_folder = folder.symlink_metadata().is_ok_and(|found| found.is_dir());
    if !is_folder {
        return Err("The cluster program says that all is there, but there is no folder.".into());
    }
    let held = folder::look(folder)?;
    if held.links > 0 || held.special > 0 {
        return Err(format!(
            "The results came with {} links or special files, which can lead out of their folder. Studio \
             does not take them in. They are in {}.",
            held.links + held.special,
            folder.display()
        ));
    }
    if held.bytes > most_bytes {
        return Err(TOO_MUCH.into());
    }
    let (files, bytes) = held.whole();
    if files < said.files || bytes < said.bytes {
        return Err(format!(
            "Files are missing: the cluster program names {} files with {} bytes, and {files} files with \
             {bytes} bytes are there.",
            said.files, said.bytes
        ));
    }
    Ok(held)
}

fn note_on_cut(held: &Held) -> Option<String> {
    let more = match held.cut - held.cut_names.len() as u64 {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    (held.cut > 0).then(|| {
        format!(
            "Cut off on the way, so not in this run, or only as they were at an earlier fetch: {}{more}.",
            held.cut_names.join(", ")
        )
    })
}

/// Take unfinished files out of a new run. Only now, because until then the fetch could go on with them.
fn leave_out_cut(run: &Path) {
    if let Err(problem) = folder::remove_cut(run) {
        eprintln!(
            "[cluster] Unfinished files stay in {}: {problem}",
            run.display()
        );
    }
}

/// Make a folder of results a run of its own, with a note that says what it is.
fn make_run(folder: &Path, record: &Value, results: &Path, id: &str) -> Result<String, String> {
    let is_new = put_record(folder, record)?;
    take_in(folder, results, id).inspect_err(|_| {
        // The program would not go on in a folder with a file that it did not bring.
        if is_new {
            let _ = fs::remove_file(folder.join(RECORD));
        }
    })
}

/// Say what the run is. A note that came with the results stays as it is, and the answer is false.
fn put_record(folder: &Path, record: &Value) -> Result<bool, String> {
    match put_new(&folder.join(RECORD), &record.to_string()) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

fn put_new(path: &Path, text: &str) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    let mut file = options.write(true).create_new(true).open(path)?;
    file.write_all(text.as_bytes())
}

/// Make the folder a run of its own, under a name that is free.
fn take_in(folder: &Path, results: &Path, id: &str) -> Result<String, String> {
    let names = (1..).map(|number| match number {
        1 => id.to_string(),
        _ => format!("{id}-{number}"),
    });
    for name in names {
        let run = results.join(&name);
        // Making the folder fails when the name is taken, also by a file. An empty folder can then be
        // replaced by another one on Unix; Windows wants it gone.
        match fs::create_dir(&run) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
        if cfg!(windows) {
            fs::remove_dir(&run).map_err(|e| e.to_string())?;
        }
        return match fs::rename(folder, &run) {
            Ok(()) => Ok(name),
            Err(e) => {
                let _ = fs::remove_dir(&run);
                Err(format!("The results stay in {}: {e}", folder.display()))
            }
        };
    }
    Err("There is no free name.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dismissal reads and writes the same file.
    #[test]
    fn the_end_of_a_click_waits_for_other_changes_of_the_list() {
        let data = tempfile::tempdir().unwrap();
        let store = Store::new(data.path().to_path_buf());
        let clusters = Clusters::default();
        std::thread::scope(|scope| {
            let held = open(&clusters.noting);
            let noting = scope.spawn(|| clusters.note_end(&store, "k", &json!({}), "no"));
            std::thread::sleep(Duration::from_millis(100));
            assert!(store.ended().is_empty());
            drop(held);
            noting.join().unwrap();
        });
        assert_eq!(store.ended().len(), 1);
    }
}
