//! One command of the cluster program: start, limits, answer.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};
use tokio::sync::watch;
use tokio::time::{sleep_until, timeout, Instant};

use super::answers::plain;
use crate::process::{clean_environment, own_group, stop_all};
use crate::results::ClusterProgram;

pub const SCHEMA_VERSION: u64 = 1;
/// SSH finds the keys of the user with it. The others are for Windows.
pub const ALSO: [&str; 8] = [
    "SSH_AUTH_SOCK",
    "XDG_CONFIG_HOME",
    "SystemRoot",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
];
/// A program needs time to end a transfer in good order.
const GRACE: Duration = Duration::from_secs(6);
/// Something that the program has started, such as a shared connection, can keep the output open.
const AFTER_END: Duration = Duration::from_secs(2);
/// Of the error output only the end is kept.
const ERRORS_KEPT: usize = 2000;

/// The cluster program with all that decides which settings and notes it uses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Caller {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    pub folder: PathBuf,
}

impl Caller {
    /// Without a chosen folder the program starts in `own`, never in the folder of a case.
    pub fn of(chosen: &ClusterProgram, own: &Path) -> Self {
        Self {
            program: chosen.program.clone(),
            arguments: chosen.arguments.clone(),
            folder: chosen.folder.clone().unwrap_or_else(|| own.to_path_buf()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    pub bytes: usize,
}

impl Limits {
    pub const fn seconds(seconds: u64) -> Self {
        Self {
            time: Duration::from_secs(seconds),
            bytes: 8 << 20,
        }
    }
}

/// Why there is no answer to work with.
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// The program says so itself.
    Said {
        code: String,
        message: String,
    },
    /// It never ran.
    NotStarted(String),
    /// It ran, but what it did is not known.
    NoAnswer(String),
    Stopped,
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // The message is that of the scheduler, not of the program.
            Self::Said { code, message } if code == "refused" => {
                write!(f, "The cluster refused the job: {message}")
            }
            Self::Said { code, message } => match about(code) {
                Some(words) => write!(f, "{words} The cluster program says: {message}"),
                None => write!(f, "The cluster program says: {message}"),
            },
            Self::NotStarted(problem) | Self::NoAnswer(problem) => f.write_str(problem),
            Self::Stopped => f.write_str("Stopped."),
        }
    }
}

fn about(code: &str) -> Option<&'static str> {
    Some(match code {
        "bad_settings" => "The settings of the cluster program are missing or wrong.",
        "cluster_error" => "The cluster did not answer, or refused a command.",
        "digest_differs" => "Something changed after the plan was shown. Plan again.",
        "send_failed" => "The files could not be sent. No job was submitted.",
        "answer_lost" => {
            "The answer of the scheduler did not arrive, so there may be a job. Asking again is safe."
        }
        "not_recorded" => {
            "The cluster program could not write down what the scheduler answered, for example because the \
             disk is full. There may be a job."
        }
        "submission_unknown" => {
            "The connection was lost while the cluster was asked, so there may be a job."
        }
        "fetch_incomplete" => {
            "Some results are missing. What has arrived stays, and \"Fetch results…\" can make a run of what \
             is there."
        }
        "folder_changed" | "folder_in_use" => {
            "The unfinished fetch cannot go on. Start again in a new folder."
        }
        "nothing_to_fetch" => "No files were named for this job, so there is nothing to fetch.",
        _ => return None,
    })
}

const WHO: &str = "The cluster program";

/// Ask one command of the cluster program.
pub async fn call(
    caller: &Caller,
    words: &[&OsStr],
    limits: Limits,
    stops: [watch::Receiver<bool>; 2],
) -> Result<Map<String, Value>, Trouble> {
    if !caller.folder.is_dir() {
        return Err(Trouble::NotStarted(format!(
            "{WHO} could not be started: its folder {} is not there.",
            caller.folder.display()
        )));
    }
    let mut command = Command::new(&caller.program);
    command
        .args(&caller.arguments)
        .args(words)
        .current_dir(&caller.folder);
    clean_environment(&mut command, &ALSO);
    let (status, text, said) = run(command, WHO, limits, stops).await?;
    read_answer(status, &text, &said)
}

/// Run a program to its end, and give back its output and the end of its error output. When `stops` says
/// so, it is asked to end, then ended. `who` begins a sentence.
pub async fn run(
    mut command: Command,
    who: &str,
    limits: Limits,
    mut stops: [watch::Receiver<bool>; 2],
) -> Result<(ExitStatus, Vec<u8>, String), Trouble> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    own_group(&mut command);
    let [one, two] = &mut stops;
    if *one.borrow() || *two.borrow() {
        return Err(Trouble::NotStarted("Stopped.".into()));
    }
    let mut child = command.spawn().map_err(|e| {
        let program = Path::new(command.as_std().get_program()).display();
        Trouble::NotStarted(format!("{who} could not be started: {program}: {e}"))
    })?;
    let missing = || Trouble::NoAnswer(format!("{who} has no output."));
    let output = child.stdout.take().ok_or_else(missing)?;
    let errors = child.stderr.take().ok_or_else(missing)?;
    let (tell, heard) = watch::channel(Vec::new());
    // Read all the time: a program that cannot write its messages would wait for ever.
    let listening = tokio::spawn(keep_end(errors, tell));
    let done = tokio::select! {
        biased;
        _ = one.wait_for(|is_stopped| *is_stopped) => Err(Trouble::Stopped),
        _ = two.wait_for(|is_stopped| *is_stopped) => Err(Trouble::Stopped),
        done = timeout(limits.time, read_all(&mut child, output, who, limits.bytes)) => {
            done.unwrap_or_else(|_| Err(Trouble::NoAnswer(format!(
                "{who} gave no answer within {}.",
                duration(limits.time)
            ))))
        }
    };
    if done.is_err() {
        stop_all(&mut child, GRACE).await;
    }
    // What was written last may still be on its way.
    let mut listening = listening;
    if timeout(Duration::from_millis(200), &mut listening)
        .await
        .is_err()
    {
        listening.abort();
    }
    let (status, text) = done?;
    let said = String::from_utf8_lossy(&heard.borrow()).into_owned();
    Ok((status, text, said))
}

fn duration(time: Duration) -> String {
    match time.as_secs() {
        seconds if seconds < 120 => format!("{seconds} seconds"),
        seconds => format!("{} minutes", seconds / 60),
    }
}

async fn read_all(
    child: &mut Child,
    mut output: impl AsyncRead + Unpin,
    who: &str,
    most: usize,
) -> Result<(ExitStatus, Vec<u8>), Trouble> {
    let mut text = Vec::new();
    let mut piece = vec![0; 1 << 16];
    let mut ended: Option<(ExitStatus, Instant)> = None;
    let lost = |e: std::io::Error| Trouble::NoAnswer(format!("{who} was lost: {e}"));
    loop {
        let until = ended.map_or_else(Instant::now, |(_, at)| at + AFTER_END);
        tokio::select! {
            read = output.read(&mut piece) => match read.map_err(lost)? {
                0 => break,
                count => text.extend_from_slice(&piece[..count]),
            },
            status = child.wait(), if ended.is_none() => {
                ended = Some((status.map_err(lost)?, Instant::now()));
            }
            _ = sleep_until(until), if ended.is_some() => break,
        }
        if text.len() > most {
            return Err(Trouble::NoAnswer(format!(
                "{who} gave an answer that is too long, so Studio did not read it."
            )));
        }
    }
    let status = match ended {
        Some((status, _)) => status,
        None => child.wait().await.map_err(lost)?,
    };
    Ok((status, text))
}

async fn keep_end(mut errors: impl AsyncRead + Unpin, tell: watch::Sender<Vec<u8>>) {
    let mut piece = vec![0; 1 << 12];
    while let Ok(count @ 1..) = errors.read(&mut piece).await {
        tell.send_modify(|kept| {
            kept.extend_from_slice(&piece[..count]);
            let extra = kept.len().saturating_sub(ERRORS_KEPT);
            kept.drain(..extra);
        });
    }
}

/// The fields of a good answer. An answer that contradicts itself counts as none.
fn read_answer(status: ExitStatus, text: &[u8], said: &str) -> Result<Map<String, Value>, Trouble> {
    let Ok(Value::Object(mut answer)) = serde_json::from_slice(text) else {
        let last = said.lines().rev().find(|line| !line.trim().is_empty());
        let last = last.map(|line| format!(" Its last message: {}", plain(line.trim(), 300)));
        return Err(Trouble::NoAnswer(format!(
            "The cluster program gave no answer that Studio can read.{}",
            last.unwrap_or_default()
        )));
    };
    match answer.remove("schema_version").and_then(|v| v.as_u64()) {
        Some(SCHEMA_VERSION) => {}
        other => {
            let shown = other.map_or("none".into(), |version| version.to_string());
            return Err(Trouble::NoAnswer(format!(
                "Studio knows answers of version {SCHEMA_VERSION}, and the cluster program names {shown}."
            )));
        }
    }
    let is_ok = answer.remove("ok").and_then(|ok| ok.as_bool());
    match is_ok {
        Some(true) if status.success() => Ok(answer),
        Some(false) if !status.success() => {
            let part = |name: &str| answer.get("error")?.get(name)?.as_str();
            // Messages of other programs in it can have several lines.
            let lines = part("message")
                .unwrap_or("no reason given")
                .split_whitespace();
            let mut message = plain(&lines.collect::<Vec<_>>().join(" "), 1000);
            // The user needs it to look for the job on the cluster.
            if let Some(number) = part("job_id").filter(|number| !message.contains(number)) {
                message.push_str(&format!(
                    " The number of the job is {}.",
                    plain(number, 100)
                ));
            }
            Err(Trouble::Said {
                code: plain(part("code").unwrap_or("unknown"), 40),
                message,
            })
        }
        _ => Err(Trouble::NoAnswer(
            "The answer of the cluster program and its exit code say different things.".into(),
        )),
    }
}
