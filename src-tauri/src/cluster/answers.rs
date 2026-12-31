//! What the cluster program may answer. Everything here is checked before the window sees it.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::program::Trouble;

type Answer = Map<String, Value>;

/// More entries than this are not read.
const MOST_ENTRIES: usize = 5000;
/// Names of files that the window shows at most.
const MOST_NAMES: usize = 100;
const LONGEST_SCRIPT: usize = 200_000;
/// A log keeps its end, and the window stays quick.
const LONGEST_LOG: usize = 1_000_000;

/// Characters that show nothing, or change the order of others on the screen.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// One line for the screen: nothing hidden, and no longer than `most` characters.
pub fn plain(text: &str, most: usize) -> String {
    let mut out: String = text
        .chars()
        .take(most)
        .map(|c| if is_hidden(c) { '\u{fffd}' } else { c })
        .collect();
    if text.chars().nth(most).is_some() {
        out.push('…');
    }
    out
}

/// The end of a log, without the orders to a terminal. A line that was written over itself, as a
/// progress bar does, becomes several.
pub fn log_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' | '\t' => out.push(c),
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    out.push('\n');
                }
            }
            '\u{1b}' if chars.next_if_eq(&'[').is_some() => {
                while chars.next_if(|c| (' '..='?').contains(c)).is_some() {}
                chars.next_if(|c| ('@'..='~').contains(c));
            }
            c if is_hidden(c) => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    let mut start = out.len().saturating_sub(LONGEST_LOG);
    while !out.is_char_boundary(start) {
        start += 1;
    }
    match start {
        0 => out,
        _ => format!("…\n{}", &out[start..]),
    }
}

/// An id goes back to the program as an argument, and names folders, so it is a plain name.
pub fn is_id(id: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || ['.', '_', '-'].contains(&c);
    (1..=150).contains(&id.len()) && !id.starts_with(['.', '-']) && id.chars().all(plain)
}

/// The name of a cluster also goes back as an argument.
pub fn is_target(name: &str) -> bool {
    (1..=100).contains(&name.len()) && !name.starts_with('-') && !name.chars().any(is_hidden)
}

pub fn is_digest(digest: &str) -> bool {
    let hex = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    digest.len() == 64 && digest.bytes().all(hex)
}

fn wrong(what: &str) -> Trouble {
    Trouble::NoAnswer(format!("The cluster program gave {what}."))
}

fn other(what: &str) -> Trouble {
    Trouble::NoAnswer(format!(
        "The cluster program answered for another {what} than the one that was asked for, so Studio does \
         not use the answer."
    ))
}

fn text<'a>(answer: &'a Answer, name: &str) -> Option<&'a str> {
    answer.get(name)?.as_str()
}

fn line(answer: &Answer, name: &str) -> Option<String> {
    text(answer, name).map(|text| plain(text, 300))
}

fn list<'a>(answer: &'a Answer, name: &str) -> Result<&'a [Value], Trouble> {
    let found = answer.get(name).and_then(Value::as_array);
    let found = found.ok_or_else(|| wrong(&format!("no list of {name}")))?;
    Ok(&found[..found.len().min(MOST_ENTRIES)])
}

fn texts(values: &[Value]) -> Vec<String> {
    let texts = values.iter().filter_map(Value::as_str);
    texts.map(|text| plain(text, 300)).collect()
}

/// The answer must be about this job.
pub fn check_id(answer: &Answer, id: &str) -> Result<(), Trouble> {
    match text(answer, "id") == Some(id) {
        true => Ok(()),
        false => Err(other("job")),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Target {
    pub name: String,
    pub kind: String,
    pub is_default: bool,
    /// Proposals; others may exist.
    pub partitions: Vec<String>,
    /// What a request may set, with the defaults. `null` is "not set".
    pub resources: Answer,
    /// "number" or "text" for a field, when the program tells: a default of `null` does not.
    pub kinds: Answer,
    /// NumerixWeave there, as it was named for the last case. Not from the answer.
    pub nw_program: Option<String>,
}

fn is_resource(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Number(number) => number.is_i64(),
        Value::String(text) => text.len() <= 1000 && !text.chars().any(is_hidden),
        _ => false,
    }
}

/// Only whole numbers, texts and "not set".
pub fn are_resources(resources: &Answer) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    (resources.iter()).all(|(name, value)| {
        (1..=60).contains(&name.len()) && name.chars().all(plain) && is_resource(value)
    })
}

pub fn targets(answer: &Answer) -> Result<Vec<Target>, Trouble> {
    let mut found: Vec<Target> = Vec::new();
    for entry in list(answer, "targets")? {
        let read = || {
            let entry = entry.as_object()?;
            let resources = entry.get("resources")?.as_object()?.clone();
            let partitions = list(entry, "partitions").unwrap_or_default();
            let mut kinds = (entry.get("resource_kinds").and_then(Value::as_object))
                .cloned()
                .unwrap_or_default();
            kinds.retain(|field, kind| {
                resources.contains_key(field) && (*kind == "number" || *kind == "text")
            });
            Some(Target {
                name: text(entry, "name").filter(|name| is_target(name))?.into(),
                kind: line(entry, "kind").unwrap_or_default(),
                is_default: entry.get("default") == Some(&Value::Bool(true)),
                partitions: (partitions.iter().filter_map(Value::as_str))
                    .map(|name| plain(name, 100))
                    .collect(),
                resources: Some(resources).filter(are_resources)?,
                kinds,
                nw_program: None,
            })
        };
        let target = read().ok_or_else(|| wrong("a cluster that Studio cannot read"))?;
        if found.iter().any(|known| known.name == target.name) {
            return Err(wrong("two clusters with one name"));
        }
        found.push(target);
    }
    Ok(found)
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Check {
    pub answers: bool,
    pub message: Option<String>,
}

pub fn check(answer: &Answer, target: &str) -> Result<Check, Trouble> {
    if text(answer, "target") != Some(target) {
        return Err(other("cluster"));
    }
    let answers = answer.get("answers").and_then(Value::as_bool);
    Ok(Check {
        answers: answers.ok_or_else(|| wrong("no word on the cluster"))?,
        message: line(answer, "message"),
    })
}

/// What the program leaves out of the folder.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LeftOut {
    pub files: u64,
    /// A folder that is left out as a whole is one entry.
    pub entries: u64,
    /// The first of the entries. That of a folder ends with a slash.
    pub names: Vec<String>,
}

fn left_out(sent: &Answer) -> Result<Option<LeftOut>, Trouble> {
    let Some(found) = sent.get("left_out").filter(|found| !found.is_null()) else {
        return Ok(None);
    };
    let read = || {
        let found = found.as_object()?;
        let names = list(found, "names").ok()?;
        Some(LeftOut {
            files: found.get("files")?.as_u64()?,
            entries: found.get("entries")?.as_u64()?,
            names: texts(&names[..names.len().min(MOST_NAMES)]),
        })
    };
    read()
        .map(Some)
        .ok_or_else(|| wrong("a plan with files left out that Studio cannot read"))
}

/// What a submission would do, as the program says.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plan {
    pub target: String,
    pub name: String,
    pub run_folder: String,
    /// The job file, whole. It is what the user agrees to.
    pub script: String,
    /// What the job file asks for, when the program tells. It can differ from the request.
    pub resources: Option<Answer>,
    pub files: u64,
    pub bytes: u64,
    /// Patterns of files that are not sent.
    pub exclude: Vec<String>,
    /// `None` when the program does not tell.
    pub left_out: Option<LeftOut>,
    pub fetch: Vec<String>,
    pub digest: String,
}

pub fn plan(answer: &Answer, request: &Value) -> Result<Plan, Trouble> {
    let sent = answer.get("sent").and_then(Value::as_object);
    let sent = sent.ok_or_else(|| wrong("a plan without the files that would be sent"))?;
    for (found, name) in [
        (answer.get("target"), "target"),
        (answer.get("name"), "name"),
        (answer.get("fetch"), "fetch"),
        (sent.get("folder"), "folder"),
    ] {
        if found != Some(&request[name]) {
            return Err(other("request"));
        }
    }
    let script = text(answer, "script").unwrap_or_default();
    let is_shown = |c: char| c == '\n' || c == '\t' || !is_hidden(c);
    if script.trim().is_empty() || script.len() > LONGEST_SCRIPT || !script.chars().all(is_shown) {
        return Err(wrong(
            "a plan with a job file that cannot be shown as it is, so you could not agree to it",
        ));
    }
    let resources = match answer.get("resources") {
        None | Some(Value::Null) => None,
        Some(Value::Object(resources)) if are_resources(resources) => Some(resources.clone()),
        Some(_) => return Err(wrong("a plan with resources that Studio cannot read")),
    };
    let count = |name: &str| sent.get(name).and_then(Value::as_u64);
    let (Some(files), Some(bytes)) = (count("files"), count("bytes")) else {
        return Err(wrong("a plan without the size of the files"));
    };
    Ok(Plan {
        target: request["target"].as_str().unwrap_or_default().into(),
        name: request["name"].as_str().unwrap_or_default().into(),
        run_folder: line(answer, "run_folder").unwrap_or_default(),
        script: script.into(),
        resources,
        files,
        bytes,
        exclude: texts(list(sent, "exclude")?),
        left_out: left_out(sent)?,
        fetch: texts(list(answer, "fetch")?),
        digest: text(answer, "digest")
            .filter(|digest| is_digest(digest))
            .ok_or_else(|| wrong("a plan without a proper digest"))?
            .into(),
    })
}

/// A job as the program lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    /// The number of the scheduler, only for the user. Empty when it is not known.
    pub job_id: String,
    /// The scheduler was asked, and nobody knows whether it took the job.
    #[serde(default)]
    pub is_unsure: bool,
    pub target: String,
    pub name: String,
    pub submitted_at: String,
    pub run_folder: String,
    pub can_fetch: bool,
}

fn job(entry: &Answer) -> Option<Job> {
    let fetch = entry.get("fetch").and_then(Value::as_array);
    Some(Job {
        id: text(entry, "id").filter(|id| is_id(id))?.into(),
        job_id: line(entry, "job_id").unwrap_or_default(),
        is_unsure: text(entry, "submission") == Some("unknown"),
        target: line(entry, "target")?,
        name: line(entry, "name").unwrap_or_default(),
        submitted_at: line(entry, "submitted_at").unwrap_or_default(),
        run_folder: line(entry, "run_folder").unwrap_or_default(),
        can_fetch: fetch.is_none_or(|fetch| !fetch.is_empty()),
    })
}

/// The jobs, and how many entries were left out because they cannot be used.
pub fn jobs(answer: &Answer) -> Result<(Vec<Job>, usize), Trouble> {
    let entries = list(answer, "jobs")?;
    let mut found: Vec<Job> = Vec::new();
    let mut known = std::collections::HashSet::new();
    for job in entries.iter().filter_map(|entry| job(entry.as_object()?)) {
        // On some disks two ids that differ only in case would be one folder.
        if known.insert(job.id.to_lowercase()) {
            found.push(job);
        }
    }
    let total = answer["jobs"].as_array().map_or(0, Vec::len);
    let left_out = total - found.len();
    Ok((found, left_out))
}

/// The answer to a submission. The name comes from the request, because the answer has none.
pub fn submitted(answer: &Answer, target: &str, name: &str) -> Result<Job, Trouble> {
    if text(answer, "target") != Some(target) {
        return Err(other("cluster"));
    }
    let job = job(answer).ok_or_else(|| wrong("a job without a usable id"))?;
    Ok(Job {
        name: name.into(),
        ..job
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
    /// The scheduler does not know the job any more, or the word is new.
    Unknown,
}

impl State {
    pub fn is_over(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub state: State,
    /// The word of the scheduler.
    pub word: Option<String>,
    pub exit_code: Option<i64>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
}

pub fn status(answer: &Answer, id: &str) -> Result<Status, Trouble> {
    check_id(answer, id)?;
    let state = answer.get("state").ok_or_else(|| wrong("no state"))?;
    Ok(Status {
        state: serde_json::from_value(state.clone()).unwrap_or(State::Unknown),
        word: line(answer, "scheduler_state"),
        exit_code: answer.get("exit_code").and_then(Value::as_i64),
        started_at: line(answer, "started_at"),
        ended_at: line(answer, "ended_at"),
    })
}

/// The text of a log; `None` while there is no file.
pub fn log(answer: &Answer, id: &str) -> Result<Option<String>, Trouble> {
    check_id(answer, id)?;
    let exists = answer.get("exists").and_then(Value::as_bool);
    match (exists, text(answer, "text")) {
        (Some(false), _) => Ok(None),
        (Some(true), Some(text)) => Ok(Some(log_text(text))),
        _ => Err(wrong("no log")),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Size {
    pub files: u64,
    pub bytes: u64,
    /// Paths of the request that are missing or cannot be read whole, as far as the program tells.
    pub incomplete: Vec<String>,
}

/// What `size` and `fetch` say about files.
pub fn size(answer: &Answer, id: &str) -> Result<Size, Trouble> {
    check_id(answer, id)?;
    let count = |name: &str| answer.get(name).and_then(Value::as_u64);
    match (count("files"), count("bytes")) {
        (Some(files), Some(bytes)) => Ok(Size {
            files,
            bytes,
            incomplete: texts(list(answer, "incomplete").unwrap_or_default()),
        }),
        _ => Err(wrong("no size")),
    }
}

/// How many links and special files a fetch left out.
pub fn skipped(answer: &Answer) -> usize {
    let skipped = answer.get("skipped").and_then(Value::as_array);
    skipped.map_or(0, Vec::len)
}
