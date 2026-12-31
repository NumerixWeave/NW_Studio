//! The conversations with agents, one file for each, in a folder of Studio that only the user can
//! read.
//!
//! A file has one JSON object in each line and is only ever added to. It says who said what, what
//! the user allowed and what became of it. It does not hold what the tools answered, because that
//! is a copy of cases and results in a place where nobody expects one.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The form of the lines. A file with another number is left alone and not shown.
const VERSION: u64 = 1;
const ENDING: &str = "jsonl";
/// Characters of the first message that the list shows.
const TITLE: usize = 80;
/// Lines among which the first message is looked for. Others can come before it.
const FIRST_LINES: usize = 12;
/// Conversations that go on from one another; more is a damaged file.
const MOST_BEFORE: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub id: String,
    /// Milliseconds since 1970.
    pub started: u64,
    pub case: String,
    pub agent: String,
    pub title: String,
    /// False for a file of a later Studio, or a damaged one.
    pub readable: bool,
}

/// A point in an earlier conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub conversation: String,
    /// The lines of the history before this point.
    pub lines: usize,
}

/// What was said up to a point, also in the conversations before.
#[derive(Debug, PartialEq, Serialize)]
pub struct Before {
    pub case: PathBuf,
    pub lines: Vec<Value>,
    /// False when a conversation before has been deleted.
    pub is_whole: bool,
}

pub struct History {
    folder: PathBuf,
}

/// Adds to one conversation. Without a file it forgets everything.
pub struct Writer(Option<File>);

pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |time| time.as_millis() as u64)
}

pub fn new_id() -> String {
    format!("{:032x}", rand::random::<u128>())
}

impl Writer {
    pub fn none() -> Self {
        Self(None)
    }

    /// Add one line. `keep` waits until it is on the disk.
    pub fn add(&mut self, mut line: Value, keep: bool) {
        let Some(file) = &mut self.0 else {
            return;
        };
        line["at"] = json!(now());
        // In one piece, so that a crash cannot run two lines together.
        let written = file.write_all(format!("{line}\n").as_bytes());
        let written = written.and_then(|()| if keep { file.sync_data() } else { Ok(()) });
        if let Err(error) = written {
            // The conversation goes on; a history with a hole in the middle would mislead.
            eprintln!("[agent] the conversation is no longer kept: {error}");
            self.0 = None;
        }
    }
}

impl History {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// `from` is where the conversation goes on from, if it does.
    pub fn start(
        &self,
        id: &str,
        case: &Path,
        agent: &str,
        from: Option<&Point>,
    ) -> Result<Writer, String> {
        let file = self.file(id)?;
        make_private_folder(&self.folder).map_err(|e| e.to_string())?;
        let mut options = OpenOptions::new();
        options.append(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut writer = Writer(Some(options.open(file).map_err(|e| e.to_string())?));
        let mut first =
            json!({"v": VERSION, "kind": "start", "id": id, "case": case, "agent": agent});
        if let Some(from) = from {
            first["from"] = json!(from);
        }
        writer.add(first, false);
        Ok(writer)
    }

    /// The newest first.
    pub fn list(&self) -> Result<Vec<Entry>, String> {
        let files = match std::fs::read_dir(&self.folder) {
            Ok(files) => files,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.to_string()),
        };
        let mut entries: Vec<Entry> = files
            .flatten()
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|ending| ending == ENDING))
            .filter_map(|path| {
                let id = path.file_stem()?.to_str()?.to_string();
                is_id(&id).then(|| entry(id, &path))
            })
            .collect();
        entries.sort_by(|a, b| b.started.cmp(&a.started).then(a.id.cmp(&b.id)));
        Ok(entries)
    }

    pub fn read(&self, id: &str) -> Result<Vec<Value>, String> {
        let lines = lines(&self.file(id)?, usize::MAX)?;
        if !is_known(&lines) {
            return Err("This conversation cannot be read by this version of Studio.".into());
        }
        Ok(lines)
    }

    pub fn until(&self, point: &Point) -> Result<Before, String> {
        let mut parts = vec![self.part(point)?];
        let mut is_whole = true;
        while let Some(from) = parts.last().and_then(|part| part.first()?.get("from")) {
            let from = serde_json::from_value(from.clone()).map_err(|e| e.to_string());
            match from.and_then(|from| self.part(&from)) {
                Ok(part) if parts.len() < MOST_BEFORE => parts.push(part),
                _ => {
                    is_whole = false;
                    break;
                }
            }
        }
        let case = parts[0][0]["case"].as_str().unwrap_or("").into();
        parts.reverse();
        Ok(Before {
            case,
            lines: parts.concat(),
            is_whole,
        })
    }

    fn part(&self, point: &Point) -> Result<Vec<Value>, String> {
        let mut lines = self.read(&point.conversation)?;
        if point.lines == 0 || point.lines > lines.len() {
            return Err("This place in the conversation is not there any more.".into());
        }
        lines.truncate(point.lines);
        Ok(lines)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        match std::fs::remove_file(self.file(id)?) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    /// An identifier comes from the window and must not lead to another file.
    fn file(&self, id: &str) -> Result<PathBuf, String> {
        if !is_id(id) {
            return Err("There is no such conversation.".into());
        }
        Ok(self.folder.join(format!("{id}.{ENDING}")))
    }
}

fn is_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_known(lines: &[Value]) -> bool {
    lines.first().is_some_and(|first| first["v"] == VERSION)
}

/// The first `most` lines. One that was cut off by a crash is left out.
fn lines(file: &Path, most: usize) -> Result<Vec<Value>, String> {
    let file = File::open(file).map_err(|e| e.to_string())?;
    let texts = BufReader::new(file).split(b'\n').take(most);
    Ok(texts
        .map_while(Result::ok)
        .filter_map(|text| serde_json::from_slice(&text).ok())
        .collect())
}

fn entry(id: String, file: &Path) -> Entry {
    let lines = lines(file, FIRST_LINES).unwrap_or_default();
    let readable = is_known(&lines);
    let text = |kind: &str, member: &str| {
        let line = lines.iter().find(|line| line["kind"] == kind);
        let line = line.filter(|_| readable);
        let text = line.and_then(|line| line[member].as_str());
        text.unwrap_or("").to_string()
    };
    Entry {
        id,
        started: lines
            .first()
            .and_then(|first| first["at"].as_u64())
            .unwrap_or(0),
        case: text("start", "case"),
        agent: text("start", "agent"),
        title: text("user", "text").chars().take(TITLE).collect(),
        readable,
    }
}

fn make_private_folder(folder: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history() -> (tempfile::TempDir, History) {
        let folder = tempfile::tempdir().unwrap();
        let history = History::new(folder.path().join("data/conversations"));
        (folder, history)
    }

    #[test]
    fn a_conversation_can_be_listed_read_and_deleted() {
        let (_folder, history) = history();
        assert_eq!(history.list(), Ok(vec![]));
        let id = new_id();
        let mut writer = history
            .start(&id, Path::new("/cases/a.yaml"), "stand-in", None)
            .unwrap();
        writer.add(json!({"kind": "user", "text": "Double\nthe strain"}), true);
        let listed = history.list().unwrap();
        assert_eq!(
            (listed[0].id.as_str(), listed[0].readable),
            (id.as_str(), true)
        );
        assert_eq!(listed[0].case, "/cases/a.yaml");
        assert_eq!(listed[0].title, "Double\nthe strain");
        assert_eq!(history.read(&id).unwrap().len(), 2);
        history.delete(&id).unwrap();
        assert_eq!(history.list(), Ok(vec![]));
    }

    #[test]
    fn a_torn_line_is_left_out_and_a_later_form_is_not_guessed_at() {
        let (_folder, history) = history();
        let (torn, later) = (new_id(), new_id());
        history.start(&torn, Path::new("/a"), "x", None).unwrap();
        let file = history.file(&torn).unwrap();
        let mut text = std::fs::read(&file).unwrap();
        text.extend(b"{\"kind\": \"us");
        std::fs::write(&file, text).unwrap();
        assert_eq!(history.read(&torn).unwrap().len(), 1);
        std::fs::write(history.file(&later).unwrap(), "{\"v\": 2}\n").unwrap();
        assert!(history.read(&later).is_err());
        let listed = history.list().unwrap();
        assert!(
            !listed
                .iter()
                .find(|entry| entry.id == later)
                .unwrap()
                .readable
        );
    }

    #[test]
    fn a_point_brings_the_conversations_before_it() {
        let (_folder, history) = history();
        let ids = [new_id(), new_id(), new_id()];
        let mut from: Option<Point> = None;
        for id in &ids {
            let case = Path::new("/a.yaml");
            let mut writer = history.start(id, case, "x", from.as_ref()).unwrap();
            writer.add(json!({"kind": "user", "text": format!("in {id}")}), false);
            writer.add(json!({"kind": "user", "text": "too late"}), false);
            let conversation = id.clone();
            from = Some(Point {
                conversation,
                lines: 2,
            });
        }
        let last = from.unwrap();
        let said = |before: &Before| -> Vec<String> {
            let texts = before.lines.iter().filter_map(|line| line["text"].as_str());
            texts.map(String::from).collect()
        };
        let before = history.until(&last).unwrap();
        assert!(before.is_whole);
        assert_eq!(before.case, Path::new("/a.yaml"));
        assert_eq!(said(&before), ids.clone().map(|id| format!("in {id}")));
        history.delete(&ids[0]).unwrap();
        let before = history.until(&last).unwrap();
        assert!(!before.is_whole);
        assert_eq!(said(&before).len(), 2);
        for lines in [0, 4] {
            let point = Point {
                lines,
                ..last.clone()
            };
            assert!(history.until(&point).is_err());
        }
        // A damaged file that names itself.
        let own = json!({"v": 1, "kind": "start", "from": {"conversation": ids[1], "lines": 1}});
        std::fs::write(history.file(&ids[1]).unwrap(), format!("{own}\n")).unwrap();
        assert!(!history.until(&last).unwrap().is_whole);
    }

    #[test]
    fn an_identifier_names_no_other_file() {
        let (_folder, history) = history();
        for id in [
            "",
            "..",
            "../../settings",
            "a",
            &format!("{}/", "a".repeat(31)),
        ] {
            assert!(
                history.read(id).is_err() && history.delete(id).is_err(),
                "{id}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let (_folder, history) = history();
        let id = new_id();
        history.start(&id, Path::new("/a"), "x", None).unwrap();
        let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&history.folder), 0o700);
        assert_eq!(mode(&history.file(&id).unwrap()), 0o600);
    }
}
