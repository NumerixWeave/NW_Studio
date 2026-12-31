//! Cases of NumerixWeave as folders that can be sent to a cluster.
//!
//! A bundle holds one frozen case with all its inputs and only relative paths, so it means the same on
//! another computer. NumerixWeave makes it, checks it, and runs it there with an approval: a small file
//! that names the bundle and the run options, and is good for one start. Studio writes the approval only
//! after the click of the user, see [`approval`].
//!
//! All that Studio knows about this is in this file: names of commands, files and members, and the
//! meaning of exit codes.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::process::Command;
use tokio::sync::watch;

use super::answers::{is_digest, plain};
use super::folder::is_for_cut;
use super::program::{run, Limits, ALSO};
use crate::agent::tools::write_folder_list;
use crate::process::clean_environment;

const WHO: &str = "NumerixWeave";
/// The folder that is sent has the bundle and, beside it, the approval.
pub const BUNDLE: &str = "bundle";
pub const APPROVAL: &str = "approval.json";
/// In the bundle: one folder for each run, and a record of each start.
const RUNS: &str = "runs";
const STARTED: &str = "started-";
const LIST: &str = "bundle.json";
/// The program on the cluster, unless the user names another one.
pub const PROGRAM: &str = "numerixweave-capabilities";

/// Applications are loaded and inputs are copied.
const WORK: Limits = Limits::seconds(30 * 60);
const LOOK: Limits = Limits::seconds(20);

const NOT_INSTALLED: &str =
    "There is no NumerixWeave on this computer, so Studio cannot pack a case for a cluster. You can send \
     a folder that you have prepared yourself.";
const TOO_OLD: &str =
    "The installed NumerixWeave cannot pack a case for a cluster, so Studio cannot send this case. \
     Install a version that can, or send a folder that you have prepared yourself.";

/// The run options of the approval. More can be named there, but Studio asks for these only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunWith {
    /// Always named: otherwise the environment of the job would choose the device.
    pub backend: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processes: Option<u32>,
}

impl RunWith {
    pub fn check(&self) -> Result<(), String> {
        let letters = self.backend.bytes().all(|b| b.is_ascii_lowercase());
        if self.backend.is_empty() || self.backend.len() > 20 || !letters {
            return Err("Choose what the case runs on.".into());
        }
        match self.processes {
            None | Some(1..=64) => Ok(()),
            _ => Err("The number of processes is between 1 and 64.".into()),
        }
    }
}

/// What the user should know about a bundle before it is sent.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Packed {
    pub digest: String,
    pub title: String,
    pub application: String,
    pub version: String,
    /// The frozen case that was packed, beside the case of the user.
    pub lock: String,
    /// What the check said at the freeze.
    pub warnings: Vec<String>,
    /// Installed packages that are not those of the freeze.
    pub differences: Vec<String>,
    pub options: RunWith,
}

/// The NumerixWeave on this computer.
#[derive(Debug, Clone)]
pub struct Tools {
    pub program: PathBuf,
    /// Folders in which the inputs of a case may be.
    pub readable: Vec<PathBuf>,
}

type Stops = [watch::Receiver<bool>; 2];

impl Tools {
    /// Why this NumerixWeave cannot pack a case. It is asked, because a version number does not tell.
    pub async fn problem(&self, stops: Stops) -> Option<String> {
        if !self.program.is_file() {
            return Some(NOT_INSTALLED.into());
        }
        let words = [BUNDLE.as_ref(), "--help".as_ref()];
        match self.ask(&words, Path::new("/"), None, LOOK, stops).await {
            Ok(done) if done.0.success() && String::from_utf8_lossy(&done.1).contains("--out") => {
                None
            }
            Ok(_) => Some(TOO_OLD.into()),
            Err(problem) => Some(problem),
        }
    }

    async fn ask(
        &self,
        words: &[&OsStr],
        start_in: &Path,
        settings: Option<&Path>,
        limits: Limits,
        stops: Stops,
    ) -> Result<(ExitStatus, Vec<u8>, String), String> {
        let mut command = Command::new(&self.program);
        command.args(words).current_dir(start_in);
        clean_environment(&mut command, &ALSO);
        if let Some(settings) = settings {
            command.env("XDG_CONFIG_HOME", settings);
            command.env("APPDATA", settings);
        }
        run(command, WHO, limits, stops)
            .await
            .map_err(|e| e.to_string())
    }

    /// Ask one command and read its JSON. Its refusal is a sentence on the error output.
    async fn answer(
        &self,
        words: &[&OsStr],
        case: &Path,
        stops: Stops,
    ) -> Result<(bool, Map<String, Value>), String> {
        let folder = case.parent().ok_or("The case has no folder.")?;
        // The list of folders that the user made for assistants stays as it is and is not used.
        let settings = tempfile::tempdir().map_err(|e| e.to_string())?;
        let folders = std::iter::once(folder).chain(self.readable.iter().map(PathBuf::as_path));
        write_folder_list(settings.path(), folders).map_err(|e| e.to_string())?;
        let asked = self.ask(words, folder, Some(settings.path()), WORK, stops);
        let (status, output, errors) = asked.await?;
        match serde_json::from_slice(&output) {
            Ok(Value::Object(answer)) => Ok((status.success(), answer)),
            _ => {
                let said = plain(errors.trim(), 1000);
                Err(match said.is_empty() {
                    true => format!("{WHO} gave no answer that Studio can read."),
                    false => format!("{WHO} says: {said}"),
                })
            }
        }
    }

    /// Freeze the case, pack it into the new folder `to`, and compare the result with its list.
    pub async fn pack(
        &self,
        case: &Path,
        to: &Path,
        options: RunWith,
        stops: Stops,
    ) -> Result<Packed, String> {
        let bytes = fs::read(case).map_err(|e| format!("{}: {e}", case.display()))?;
        let version = format!("{:x}", Sha256::digest(bytes));
        // Freezing the same version again changes nothing and gives the same lock file.
        let words = ["freeze".as_ref(), case.as_os_str(), version.as_ref()];
        let (_, frozen) = self.answer(&words, case, stops.clone()).await?;
        let lock = frozen.get("lock_file").and_then(Value::as_str);
        let Some(lock) = lock.filter(|_| frozen.get("frozen") == Some(&Value::Bool(true))) else {
            return Err(format!(
                "The case is not ready to run, so it was not frozen. {}",
                findings(&frozen)
            ));
        };
        let words = [
            BUNDLE.as_ref(),
            lock.as_ref(),
            "--out".as_ref(),
            to.as_os_str(),
        ];
        let (_, made) = self.answer(&words, case, stops.clone()).await?;
        let words = ["bundle-check".as_ref(), to.as_os_str(), "--json".as_ref()];
        let (is_good, checked) = self.answer(&words, case, stops).await?;
        let problems = texts(&checked, "problems");
        if !is_good || checked.get("ok") != Some(&Value::Bool(true)) || !problems.is_empty() {
            return Err(format!(
                "The packed case cannot be used. {}",
                problems.join(" ")
            ));
        }
        let digest = digest_of(to)?;
        for answer in [&made, &checked] {
            if text(answer, "digest") != digest {
                return Err("The packed case is not the one that NumerixWeave names.".into());
            }
        }
        Ok(Packed {
            digest,
            title: text(&checked, "title"),
            application: text(&checked, "application"),
            version: text(&checked, "package_version"),
            lock: lock.into(),
            warnings: texts(&checked, "warnings"),
            differences: texts(&checked, "differences"),
            options,
        })
    }
}

fn text(answer: &Map<String, Value>, name: &str) -> String {
    plain(
        answer.get(name).and_then(Value::as_str).unwrap_or_default(),
        300,
    )
}

fn texts(answer: &Map<String, Value>, name: &str) -> Vec<String> {
    let found = answer.get(name).and_then(Value::as_array);
    let texts = found.into_iter().flatten().filter_map(Value::as_str);
    texts.take(50).map(|text| plain(text, 500)).collect()
}

/// What keeps a case from being frozen.
fn findings(answer: &Map<String, Value>) -> String {
    let found = answer.get("findings").and_then(Value::as_array);
    let stops = |finding: &&Value| {
        ["block", "ask"].contains(&finding["level"].as_str().unwrap_or_default())
    };
    let messages: Vec<String> = (found.into_iter().flatten().filter(stops))
        .filter_map(|finding| finding["message"].as_str())
        .take(5)
        .map(|message| plain(message, 500))
        .collect();
    match messages.is_empty() {
        true => "The page \"Check\" says why.".into(),
        false => messages.join(" "),
    }
}

/// The digest of a bundle as anybody can compute it: over its list without the digest itself, with
/// sorted keys, no spaces, and other letters than ASCII as they are.
fn digest_of(bundle: &Path) -> Result<String, String> {
    let bytes = fs::read(bundle.join(LIST)).map_err(|e| format!("{LIST} cannot be read: {e}"))?;
    let mut list: Map<String, Value> =
        serde_json::from_slice(&bytes).map_err(|e| format!("{LIST} is not valid: {e}"))?;
    let said = list.remove("digest");
    let digest = format!(
        "sha256:{:x}",
        Sha256::digest(Value::Object(list).to_string())
    );
    match said.as_ref().and_then(Value::as_str) == Some(digest.as_str()) {
        true => Ok(digest),
        false => Err(format!(
            "The digest in {LIST} does not belong to its files."
        )),
    }
}

/// What runs on the cluster, in the folder that was sent.
pub fn command(program: &str) -> Result<Vec<String>, String> {
    // Nothing there turns these into a folder: each word of the command is taken as it is.
    if program.starts_with('~') || program.contains('$') {
        return Err(
            "\"~\" and \"$\" do not work in the path of NumerixWeave on the cluster. Give its full path, \
             beginning with \"/\"."
                .into(),
        );
    }
    let is_plain = |c: char| !c.is_control() && !['=', '\\'].contains(&c);
    if program.is_empty() || program.starts_with('-') || !program.chars().all(is_plain) {
        return Err("Name the program on the cluster, or its full path there.".into());
    }
    let words = [program, "run-bundle", BUNDLE, "--approval", APPROVAL];
    Ok(words.map(String::from).to_vec())
}

pub fn results() -> Vec<String> {
    vec![format!("{BUNDLE}/{RUNS}")]
}

/// The approval of one start. Only the submission after a click of the user makes one.
pub fn approval(packed: &Packed, id: &str, clicked: SystemTime) -> Result<String, String> {
    let is_known = packed.digest.strip_prefix("sha256:").is_some_and(is_digest);
    if !is_known {
        return Err("The packed case has no proper digest.".into());
    }
    Ok(format!(
        "{:#}\n",
        json!({
            "format": "numerixweave-run-approval",
            "version": 1,
            "id": id,
            "bundle_digest": packed.digest,
            "run_options": packed.options,
            "approved_at": utc(clicked),
            "client": concat!("NumerixWeave Studio ", env!("CARGO_PKG_VERSION")),
        })
    ))
}

/// ISO 8601 in UTC. The date is that of the Gregorian calendar, in which 400 years have 146097 days.
fn utc(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs());
    let (mut days, rest) = (seconds / 86_400, seconds % 86_400);
    let mut year = 1970;
    let is_long = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    while days >= 365 + u64::from(is_long(year)) {
        days -= 365 + u64::from(is_long(year));
        year += 1;
    }
    let february = 28 + u64::from(is_long(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    format!(
        "{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}Z",
        days + 1,
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// What an exit code of the command on the cluster means, when the code alone does not say it.
pub fn about_exit(code: i64) -> Option<&'static str> {
    match code {
        78 => Some("NumerixWeave started nothing, so there may be no results. The errors of the job say why. An approval is good for one start, also when the scheduler starts the job again."),
        130 | 143 => Some("The run was stopped from outside, for example at the time limit."),
        _ => None,
    }
}

/// The one run in what was fetched from a bundle, with the records of its start; `None` when there is
/// anything else, so that nothing is left out.
pub fn only_run(fetched: &Path) -> Option<(PathBuf, Vec<PathBuf>)> {
    let runs = fetched.join(BUNDLE).join(RUNS);
    let (mut found, mut records) = (None, Vec::new());
    for entry in fs::read_dir(runs).ok()? {
        let entry = entry.ok()?;
        let kind = entry.file_type().ok()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_dir() && found.is_none() && !is_for_cut(&entry.file_name()) {
            found = Some(entry.path());
        } else if kind.is_file() && name.starts_with(STARTED) && name.ends_with(".json") {
            records.push(entry.path());
        } else if name != ".DS_Store" && !(kind.is_dir() && is_for_cut(&entry.file_name())) {
            return None;
        }
    }
    let only = |folder: &Path, name: &str| {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        let mut names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
        // Notes of the cluster program begin with a dot.
        names.all(|found| found == name || found.starts_with('.'))
    };
    let is_alone = only(fetched, BUNDLE) && only(&fetched.join(BUNDLE), RUNS);
    found.filter(|_| is_alone).map(|run| (run, records))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_time_is_written_as_the_calendar_has_it() {
        for (seconds, text) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_399, "2000-02-28T23:59:59Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_798_761_599, "2026-12-31T23:59:59Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(utc(UNIX_EPOCH + Duration::from_secs(seconds)), text);
        }
    }

    #[test]
    fn the_digest_is_that_of_the_python_text() {
        let folder = tempfile::tempdir().unwrap();
        // From json.dumps(..., sort_keys=True, separators=(",", ":"), ensure_ascii=False).
        let digest = "sha256:c4f3381de45a50f840f321e37394a9b59cb07a1f658c7698cf039063b88fe944";
        let list = json!({"title": "bär \u{1}\u{7f}/\"\\\n", "b": {"z": 1, "a": ["é", 2]}, "digest": digest});
        fs::write(folder.path().join(LIST), format!("{list:#}")).unwrap();
        assert_eq!(digest_of(folder.path()).unwrap(), digest);
        fs::write(
            folder.path().join(LIST),
            list.to_string().replace("bär", "bar"),
        )
        .unwrap();
        assert!(digest_of(folder.path()).is_err());
    }

    const ONE_ELEMENT: &str = "*NODE\n1,0,0,0\n2,1,0,0\n3,1,1,0\n4,0,1,0\n5,0,0,1\n6,1,0,1\n7,1,1,1\n8,0,1,1\n\
        *ELEMENT, TYPE=C3D8, ELSET=0\n1,1,2,3,4,5,6,7,8\n*NSET, NSET=bottom\n1,2,3,4\n*NSET, NSET=top\n5,6,7,8\n";

    /// The other tests use a stand-in, which cannot tell when the real program takes other words.
    #[tokio::test]
    async fn the_installed_numerixweave_packs_a_case() {
        let Ok(workspace) = std::env::var("NUMERIXWEAVE_PACKAGED_WORKSPACE") else {
            eprintln!("skipping the real packing: NUMERIXWEAVE_PACKAGED_WORKSPACE is unset");
            return;
        };
        let workspace = PathBuf::from(workspace);
        let example = workspace.join("examples/fem/demos/00_elastic_smoke");
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        fs::create_dir(root.join("meshes")).unwrap();
        fs::copy(example.join("config.yaml"), root.join("config.yaml")).unwrap();
        fs::write(root.join("meshes/block.inp"), ONE_ELEMENT).unwrap();
        let tools = Tools {
            program: workspace.join(".venv/bin/numerixweave-capabilities"),
            readable: vec![],
        };
        let (_never, stop) = watch::channel(false);
        let stops = || [stop.clone(), stop.clone()];
        assert_eq!(tools.problem(stops()).await, None);
        let options = RunWith {
            backend: "cpu".into(),
            processes: None,
        };
        let to = root.join("to send");
        let packed = tools
            .pack(&root.join("config.yaml"), &to, options, stops())
            .await
            .unwrap();
        assert_eq!(packed.application, "tifem");
        assert!(is_digest(packed.digest.strip_prefix("sha256:").unwrap()));
        assert!(to.join("case.yaml").is_file() && approval(&packed, "one", UNIX_EPOCH).is_ok());
    }
}
