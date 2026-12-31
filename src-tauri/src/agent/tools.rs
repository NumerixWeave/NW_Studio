//! The case tools of NumerixWeave, as a program that Studio starts and talks to over MCP.

use serde_json::{json, Map, Value};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{watch, Mutex};
use tokio::time::{sleep, timeout};

use super::table;
use crate::process::{augment_path, own_group, stop_all};

const PROTOCOL: &str = "2025-06-18";
const START_LIMIT: Duration = Duration::from_secs(60);
const STOP_GRACE: Duration = Duration::from_secs(3);
/// Where the case tools look for the list of folders that they may read.
const FOLDER_LIST: &str = "case-folders.txt";

/// How to start the case tools.
#[derive(Debug, Clone)]
pub struct Launch {
    pub program: PathBuf,
    /// The arguments before those that name the folder.
    pub arguments: Vec<OsString>,
    /// The case tools write below this folder only.
    pub folder: PathBuf,
    /// Where input files are looked for after the folder of the case.
    pub start_in: Option<PathBuf>,
    /// Further folders that the user lets Studio read.
    pub readable: Vec<PathBuf>,
    /// A folder of Studio's own for the settings of this process. The user's own list of folders
    /// for assistants stays as it is and is not used.
    pub settings: PathBuf,
    /// The longest time for one call.
    pub limit: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub is_error: bool,
}

impl Answer {
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }

    /// The members of an answer that is not an error.
    pub fn data(&self) -> Option<Map<String, Value>> {
        if self.is_error {
            return None;
        }
        serde_json::from_str(&self.text).ok()
    }
}

/// The program gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lost {
    pub why: String,
    /// The request had reached the program, so part of it may be done.
    pub was_sent: bool,
}

impl Lost {
    fn before(why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            was_sent: false,
        }
    }

    fn after(why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            was_sent: true,
        }
    }
}

const CLOSED: &str = "The case tools are closed.";
const STOPPED: &str = "The user stopped this.";
/// How long a call that only reads may go on after its turn has ended. Ending the program costs
/// more, because it has to load the applications again.
const READ_GRACE: Duration = Duration::from_secs(5);

struct Running {
    child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    last_id: u64,
}

pub struct CaseTools {
    launch: Launch,
    running: Mutex<Option<Running>>,
    closed: watch::Sender<bool>,
}

/// What the case tools say about themselves, cut down to the closed table.
#[derive(Debug, Clone)]
pub struct Offer {
    pub instructions: String,
    pub tools: Vec<Value>,
}

impl CaseTools {
    pub fn new(launch: Launch) -> Self {
        Self {
            launch,
            running: Mutex::new(None),
            closed: watch::channel(false).0,
        }
    }

    /// Where input files are looked for after the folder of the case.
    pub fn start_in(&self) -> Option<&Path> {
        self.launch.start_in.as_deref()
    }

    /// Whether the case tools can open this file at all.
    pub fn can_open(&self, file: &Path) -> bool {
        std::iter::once(&self.launch.folder)
            .chain(&self.launch.readable)
            .filter_map(|folder| folder.canonicalize().ok())
            .any(|folder| file.starts_with(folder))
    }

    /// Call one tool. Without an answer the program is ended with its application processes
    /// before this returns, so that none of them finishes the work later. Only when the program
    /// itself crashes can an application process go on, because nothing leads to it any more.
    pub async fn call(&self, name: &str, arguments: &Map<String, Value>) -> Result<Answer, Lost> {
        self.call_until(name, arguments, None).await
    }

    /// The same for a call that only reads and is not worth much waiting after `stop`.
    pub async fn read(
        &self,
        name: &str,
        arguments: &Map<String, Value>,
        stop: &mut watch::Receiver<bool>,
    ) -> Result<Answer, Lost> {
        self.call_until(name, arguments, Some(stop)).await
    }

    async fn call_until(
        &self,
        name: &str,
        arguments: &Map<String, Value>,
        stop: Option<&mut watch::Receiver<bool>>,
    ) -> Result<Answer, Lost> {
        let params = json!({"name": name, "arguments": arguments});
        let result = self
            .request("tools/call", params, self.launch.limit, stop)
            .await?;
        let texts: Vec<&str> = result["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| part["text"].as_str())
            .collect();
        Ok(Answer {
            text: texts.join("\n"),
            is_error: result["isError"] == true,
        })
    }

    pub async fn offer(&self) -> Result<Offer, Lost> {
        let ask = |method, params| self.request(method, params, START_LIMIT, None);
        let hello = ask("initialize", hello()).await?;
        let listed = ask("tools/list", json!({})).await?;
        Ok(Offer {
            instructions: hello["instructions"].as_str().unwrap_or("").to_string(),
            tools: known_tools(&listed),
        })
    }

    /// End the program for good. A call that is under way ends without an answer.
    pub async fn close(&self) {
        self.closed.send_replace(true);
        if let Some(running) = self.running.lock().await.take() {
            running.stop().await;
        }
    }

    async fn request(
        &self,
        method: &str,
        params: Value,
        limit: Duration,
        mut stop: Option<&mut watch::Receiver<bool>>,
    ) -> Result<Value, Lost> {
        let mut closed = self.closed.subscribe();
        let mut place = tokio::select! {
            biased;
            // What still waits when its turn ends is not begun.
            () = is_on(stop.as_deref_mut()) => return Err(Lost::before(STOPPED)),
            place = self.running.lock() => place,
        };
        if *closed.borrow() {
            return Err(Lost::before(CLOSED));
        }
        // The program is out of its place while it works: when this future is dropped, the
        // program is killed instead of being used again in the middle of an answer.
        let mut running = match place.take() {
            Some(running) => running,
            None => self.start(&mut closed, stop.as_deref_mut()).await?,
        };
        // It may have ended since the last call, and nothing has been sent yet.
        if !matches!(running.child.try_wait(), Ok(None)) {
            running.stop().await;
            running = self.start(&mut closed, stop.as_deref_mut()).await?;
        }
        let stopped = async {
            is_on(stop).await;
            sleep(READ_GRACE).await;
        };
        let lost = tokio::select! {
            answer = running.ask(method, params) => match answer {
                Ok(result) => {
                    *place = Some(running);
                    return result.map_err(Lost::before);
                }
                Err(lost) => lost,
            },
            _ = sleep(limit) => Lost::after("The case tools gave no answer in time."),
            () = is_on(Some(&mut closed)) => Lost::after(CLOSED),
            () = stopped => Lost::after(STOPPED),
        };
        running.stop().await;
        Err(lost)
    }

    /// Start, unless the conversation is closed or the turn is stopped meanwhile.
    async fn start(
        &self,
        closed: &mut watch::Receiver<bool>,
        stop: Option<&mut watch::Receiver<bool>>,
    ) -> Result<Running, Lost> {
        tokio::select! {
            () = is_on(stop) => Err(Lost::before(STOPPED)),
            () = is_on(Some(closed)) => Err(Lost::before(CLOSED)),
            running = self.launch() => running,
        }
    }

    async fn launch(&self) -> Result<Running, Lost> {
        let launch = &self.launch;
        let folders = std::iter::once(&launch.folder).chain(&launch.readable);
        write_folder_list(&launch.settings, folders.map(PathBuf::as_path))
            .map_err(|e| Lost::before(format!("No settings for the tools: {e}")))?;
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.arguments)
            .args(
                launch
                    .start_in
                    .iter()
                    .flat_map(|folder| [std::ffi::OsStr::new("--start-in"), folder.as_os_str()]),
            )
            .arg("--root")
            .arg(&launch.folder)
            .current_dir(&launch.folder)
            .env("XDG_CONFIG_HOME", &launch.settings)
            .env("APPDATA", &launch.settings)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        own_group(&mut command);
        augment_path(&mut command);
        let mut child = command
            .spawn()
            .map_err(|e| Lost::before(format!("The case tools did not start: {e}")))?;
        let mut running = Running {
            input: child.stdin.take().expect("stdin was piped"),
            output: BufReader::new(child.stdout.take().expect("stdout was piped")).lines(),
            child,
            last_id: 0,
        };
        let greeted = timeout(START_LIMIT, async {
            running
                .ask("initialize", hello())
                .await?
                .map_err(Lost::before)?;
            running
                .send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
                .await
        })
        .await
        .unwrap_or_else(|_| Err(Lost::before("The case tools did not start in time.")));
        if let Err(lost) = greeted {
            running.stop().await;
            return Err(Lost::before(lost.why));
        }
        Ok(running)
    }
}

/// Wait until a switch is on; for ever without one.
async fn is_on(switch: Option<&mut watch::Receiver<bool>>) {
    match switch {
        Some(switch) => {
            let _ = switch.wait_for(|on| *on).await;
        }
        None => std::future::pending().await,
    }
}

impl Running {
    async fn stop(mut self) {
        stop_all(&mut self.child, STOP_GRACE).await;
    }

    async fn send(&mut self, message: &Value) -> Result<(), Lost> {
        let line = format!("{message}\n");
        let sent = async {
            self.input.write_all(line.as_bytes()).await?;
            self.input.flush().await
        };
        sent.await
            .map_err(|_| Lost::after("The case tools have ended."))
    }

    /// The inner error is the program's own refusal of the request.
    async fn ask(&mut self, method: &str, params: Value) -> Result<Result<Value, String>, Lost> {
        self.last_id += 1;
        let id = self.last_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await?;
        loop {
            let line = match self.output.next_line().await {
                Ok(Some(line)) => line,
                _ => return Err(Lost::after("The case tools have ended.")),
            };
            let Ok(mut message) = serde_json::from_str::<Value>(&line) else {
                return Err(Lost::after("The case tools sent something unreadable."));
            };
            // Notes and questions of the program are not answered; it offers nothing that needs it.
            if message.get("method").is_some() || message["id"] != id {
                continue;
            }
            if let Some(error) = message.get("error") {
                let text = error["message"].as_str().unwrap_or("The request failed.");
                return Ok(Err(text.to_string()));
            }
            return Ok(Ok(message["result"].take()));
        }
    }
}

fn hello() -> Value {
    json!({
        "protocolVersion": PROTOCOL,
        "capabilities": {},
        "clientInfo": {"name": "numerixweave-studio", "version": env!("CARGO_PKG_VERSION")},
    })
}

/// The list of readable folders for one process, in a folder of its own for settings.
pub(crate) fn write_folder_list<'a>(
    settings: &Path,
    folders: impl Iterator<Item = &'a Path>,
) -> std::io::Result<()> {
    let folder = settings.join("numerixweave");
    std::fs::create_dir_all(&folder)?;
    let list: String = folders
        .map(|path| format!("{}\n", path.display()))
        .collect();
    std::fs::write(folder.join(FOLDER_LIST), list)
}

/// The tools of the table, described in the words of the case tools. A tool that now needs an
/// argument which the table does not name is left out.
fn known_tools(listed: &Value) -> Vec<Value> {
    let mut tools = Vec::new();
    for offered in listed["tools"].as_array().into_iter().flatten() {
        let Some(tool) = offered["name"].as_str().and_then(table::tool) else {
            continue;
        };
        let mut offered = offered.clone();
        let schema = &mut offered["inputSchema"];
        let needs_more = schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|name| !name.as_str().is_some_and(|name| tool.knows(name)));
        if needs_more || tool.name == table::ALLOW_EXPERIMENTAL {
            continue;
        }
        if let Some(properties) = schema["properties"].as_object_mut() {
            properties.retain(|name, _| tool.knows(name));
        }
        tools.push(offered);
    }
    tools
}

/// Resolve links and `..` as Python does, which the case tools and the applications use: also in
/// a path of which a part does not exist.
pub fn resolved(folder: &Path, path: &str) -> Option<PathBuf> {
    // Such a name reads as another one on a card.
    if path.trim().is_empty() || path.chars().any(is_deceptive) {
        return None;
    }
    let path = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
            Path::new(&home).join(rest.trim_start_matches(['/', '\\']))
        }
        // The home of another user.
        Some(_) => return None,
        None => folder.join(path),
    };
    let mut at = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                at.pop();
            }
            part => {
                at.push(part);
                match at.canonicalize() {
                    Ok(found) => at = found,
                    // A link to nothing exists, but does not resolve.
                    Err(_) if at.symlink_metadata().is_ok() => return None,
                    Err(_) => {}
                }
            }
        }
    }
    Some(at)
}

pub(super) fn is_deceptive(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_offered_only_as_far_as_the_table_knows_it() {
        let listed = json!({"tools": [
            {"name": "run_start", "inputSchema": {"properties": {}}},
            {"name": "case_check", "inputSchema": {
                "properties": {"path": {}, "upload": {}}, "required": ["path"]}},
            {"name": "case_freeze", "inputSchema": {
                "properties": {"path": {}, "target": {}}, "required": ["path", "target"]}},
            {"name": table::ALLOW_EXPERIMENTAL, "inputSchema": {"properties": {}}},
        ]});
        let tools = known_tools(&listed);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["inputSchema"]["properties"], json!({"path": {}}));
    }

    #[test]
    fn a_path_is_judged_by_where_it_leads() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("cases")).unwrap();
        std::fs::write(root.join("other.yaml"), "").unwrap();
        let cases = root.join("cases");
        assert_eq!(
            resolved(&cases, "../other.yaml"),
            Some(root.join("other.yaml"))
        );
        assert_eq!(
            resolved(&cases, "new/a.yaml"),
            Some(cases.join("new/a.yaml"))
        );
        assert_eq!(
            resolved(&cases, "gone/../../other.yaml"),
            Some(root.join("other.yaml"))
        );
        for bad in ["", " ", "a\nb", "a\u{202e}b", "~someone/a"] {
            assert_eq!(resolved(&cases, bad), None, "{bad:?}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("other.yaml"), cases.join("link.yaml")).unwrap();
            assert_eq!(resolved(&cases, "link.yaml"), Some(root.join("other.yaml")));
            std::os::unix::fs::symlink(root.join("gone"), cases.join("loose")).unwrap();
            assert_eq!(resolved(&cases, "loose"), None);
        }
    }
}
