//! The user's own Antigravity (`agy`) as an agent.
//!
//! Studio starts the installed program, which uses its own sign-in, and talks to it over the Agent
//! Client Protocol. Studio reads no key and asks for none. The program reaches the gate over a Unix
//! socket.
//!
//! The program runs as an agent that Studio describes in a file and that has no tools beside those
//! of its servers. When it does not find that agent it goes on as its usual self, with a terminal
//! and files, and says so only in its log. So Studio reads the log before it sends anything.
//!
//! The program keeps every conversation on the disk. Studio deletes those that it has begun.

use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{watch, Mutex};
use tokio::time::{sleep, timeout, Instant};

use super::conversation::{Said, Turn};
use super::door::Door;
use super::gate::{End, Gate};
use super::local::RULES;
use super::program::{ask, is_new_enough, next, Program, Voice, STOP_GRACE, STOP_LIMIT};
use crate::process::{own_group, stop_all};

/// The oldest version that was tried.
const OLDEST: [u64; 3] = [1, 6, 4];
/// The name of the gate among the servers, and of the agent. The user has none with this name.
const GATE: &str = "numerixweave_studio";
/// The first answer of the gate comes when the case tools have loaded the applications.
const START_LIMIT: Duration = Duration::from_secs(120);
/// How long the log may take to name the agent after the conversation has begun.
const LOG_LIMIT: Duration = Duration::from_secs(5);
const LOG: &str = "agy.log";
/// The log has this when the conversation uses an agent from a file.
const OWN_AGENT: &str = "agentScript=true";
const NOT_OWN_AGENT: &str = "agentScript=false";

/// The question of the program before a call.
const MAY_CALL: &str = "session/request_permission";
/// Its tool for calls to a server.
const CALL: &str = "call_mcp_tool";

const GONE: &str = "Antigravity has ended.";
const STILL_OPEN: &str = "Antigravity ended its answer while a request was still waiting for you, \
                          so the request was closed. Ask it again.";

fn command(program: &Program) -> Command {
    // Its settings are always below the home folder.
    program.command("HOME")
}

/// Where the program keeps its settings and conversations.
pub fn data_folder() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("The home folder is not known.")?;
    Ok(PathBuf::from(home).join(".gemini/antigravity-cli"))
}

/// The installed program, when the user has signed in; else what is missing.
pub async fn find() -> Result<Program, String> {
    let program =
        Program::installed("agy").ok_or("Antigravity can be used too, when it is installed.")?;
    look(&program, &data_folder()?).await.map(|()| program)
}

/// Whether the program can be used; else what the user can do about it.
pub async fn look(program: &Program, data: &Path) -> Result<(), String> {
    let (version, models) = tokio::join!(
        ask(command(program), &["--version"]),
        // Answers only when the user has signed in.
        ask(command(program), &["models"])
    );
    let silent = "Antigravity is installed, but did not answer. Look again.";
    let version = version.filter(|answer| answer.status.success());
    let version = String::from_utf8(version.ok_or(silent)?.stdout).unwrap_or_default();
    if !is_new_enough(version.trim(), OLDEST) {
        return Err("Antigravity is installed, but too old for Studio. Update it.".into());
    }
    if !models.ok_or(silent)?.status.success() {
        return Err(
            "Antigravity is installed, but not signed in or not connected. Run \"agy\" in a \
             terminal."
                .into(),
        );
    }
    confirm_address(data)
}

/// The panel says that the case goes to Google. The user's settings can name another address.
fn confirm_address(data: &Path) -> Result<(), String> {
    let text = match std::fs::read_to_string(data.join("settings.json")) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("The settings of Antigravity cannot be read: {e}")),
    };
    let settings: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("The settings of Antigravity cannot be read: {e}"))?;
    let is_empty = |value: &Value| match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(items) => items.is_empty(),
        _ => false,
    };
    let is_usual = is_empty(&settings["modelProvider"])
        && is_empty(&settings["customModels"])
        && !has_address(&settings["model"])
        && !has_address(&settings["orchestrator"]);
    match is_usual {
        true => Ok(()),
        false => Err(
            "Your settings of Antigravity name models of your own or another way to them, so \
             Studio does not use it."
                .into(),
        ),
    }
}

/// A model can be named by an address, such as "gemini-api://host/models/name" or "blade:name".
fn has_address(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains(':'),
        Value::Array(items) => items.iter().any(has_address),
        Value::Object(items) => items.values().any(has_address),
        _ => false,
    }
}

pub struct Agy {
    program: Program,
    /// Studio's own program, which Antigravity starts to reach the gate.
    studio: PathBuf,
    data: PathBuf,
    running: Mutex<Option<Box<Running>>>,
    /// A program that had part of the conversation is gone.
    has_forgotten: AtomicBool,
}

struct Running {
    child: Child,
    /// It has had no message yet.
    is_new: bool,
    input: Option<ChildStdin>,
    output: Lines<BufReader<ChildStdout>>,
    last_id: u64,
    /// The conversation as the program names it; "" until it has begun.
    session: String,
    is_asked: bool,
    is_ready: bool,
    door: Door,
    /// The folder to work in, with the file of the agent and the log.
    folder: tempfile::TempDir,
}

type Stopped = (End, String);

fn failed(why: impl Into<String>) -> Stopped {
    (End::Failed, why.into())
}

impl Agy {
    pub fn new(program: Program, studio: PathBuf, data: PathBuf) -> Self {
        Self {
            program,
            studio,
            data,
            running: Mutex::new(None),
            has_forgotten: AtomicBool::new(false),
        }
    }

    pub async fn turn(&self, turn: &Turn<'_>) -> End {
        let mut place = self.running.lock().await;
        // Out of its place while it works, so that one that failed is not used again.
        let running = match place.take() {
            Some(running) => Ok(running),
            None => tokio::select! {
                biased;
                () = turn.ended() => return End::StoppedByUser,
                started = self.start(turn.gate) => started,
            },
        };
        let mut running = match running {
            Ok(running) => running,
            Err(why) => {
                (turn.say)(Said::Problem(why));
                return End::Failed;
            }
        };
        let done = match running.is_ready {
            false => tokio::select! {
                biased;
                () = turn.ended() => Err((End::StoppedByUser, String::new())),
                begun = running.begin(&self.studio) => begun,
            },
            true => Ok(()),
        };
        let done = match done {
            Ok(()) => {
                if self.has_forgotten.swap(false, Ordering::SeqCst) {
                    (turn.say)(turn.forgotten("Antigravity"));
                }
                running.work(turn).await
            }
            Err(stopped) => Err(stopped),
        };
        match done {
            Ok(end) => {
                *place = Some(running);
                end
            }
            Err((end, why)) => {
                running.learn_session().await;
                if running.is_ready {
                    self.has_forgotten.store(true, Ordering::SeqCst);
                }
                self.stop(*running).await;
                if !why.is_empty() {
                    (turn.say)(Said::Problem(why));
                }
                end
            }
        }
    }

    pub async fn close(&self) {
        if let Some(running) = self.running.lock().await.take() {
            self.stop(*running).await;
        }
    }

    async fn start(&self, gate: &Arc<Gate>) -> Result<Box<Running>, String> {
        // The settings can have changed since the list of agents was made.
        confirm_address(&self.data)?;
        let offer = gate.offer().await.map_err(|lost| lost.why)?;
        let door = Door::open(gate.clone()).map_err(|e| e.to_string())?;
        let folder = tempfile::tempdir().map_err(|e| e.to_string())?;
        let agents = folder.path().join(".agents/agents");
        std::fs::create_dir_all(&agents).map_err(|e| e.to_string())?;
        let text = agent_file(&offer.instructions, &offer.tools);
        std::fs::write(agents.join(format!("{GATE}.md")), text).map_err(|e| e.to_string())?;
        let mut command = command(&self.program);
        command
            .args(["acp", "--process-per-session", "--sandbox"])
            .args([
                "--include-default-customizations=false",
                "--disable-telemetry",
            ])
            .args(["--agent", GATE, "--cli_log_file"])
            .arg(folder.path().join(LOG))
            .current_dir(folder.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        own_group(&mut command);
        let mut child = command
            .spawn()
            .map_err(|e| format!("Antigravity did not start: {e}"))?;
        Ok(Box::new(Running {
            is_new: true,
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().expect("stdout was piped")).lines(),
            child,
            last_id: 0,
            session: String::new(),
            is_asked: false,
            is_ready: false,
            door,
            folder,
        }))
    }

    /// End the program, and delete what it has kept of the conversation.
    async fn stop(&self, mut running: Running) {
        // At the end of its input it also ends the servers that it has started.
        running.input = None;
        let _ = timeout(STOP_GRACE, running.child.wait()).await;
        stop_all(&mut running.child, STOP_GRACE).await;
        // The tools of the gate, and the path of the case.
        let _ = std::fs::remove_dir_all(self.data.join("mcp").join(GATE));
        let id = running.session.as_str();
        // The name becomes a part of a path that is deleted.
        if !is_session_id(id) {
            return;
        }
        // The program does not delete this itself: a copy of all that was said, and the answers of
        // the tools.
        let _ = std::fs::remove_dir_all(self.data.join("brain").join(id));
        let clean = ["conversations", "clean", "--yes", id];
        ask(command(&self.program), &clean).await;
        // Still there when the program could not do it.
        for end in ["db", "db-wal", "db-shm"] {
            let file = self.data.join("conversations").join(format!("{id}.{end}"));
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Such as "9daa9fb6-2e53-42ce-bd8f-32de48209949".
fn is_session_id(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The agent without tools of its own. It is not told what its servers offer, so this names it.
fn agent_file(instructions: &str, tools: &[Value]) -> String {
    let tools: String = tools
        .iter()
        .map(|tool| {
            let name = tool["name"].as_str().unwrap_or("");
            let text = tool["description"].as_str().unwrap_or("");
            format!("- {name}: {text}\n  arguments: {}\n", tool["inputSchema"])
        })
        .collect();
    format!(
        "---\nname: {GATE}\ndescription: Works on one simulation case.\n\
         excludeDefaultComponents: true\ntools: []\n---\n\
         {RULES}\
         - A call that changes the case waits for the user, which can take long. Wait for its \
         answer, and never end your message before it has come.\n\
         {instructions}\n\
         Call the tools with call_mcp_tool on the server {GATE}. These are all of them:\n{tools}"
    )
}

impl Running {
    async fn send(&mut self, mut message: Value) -> Result<(), Stopped> {
        message["jsonrpc"] = json!("2.0");
        let line = format!("{message}\n");
        let input = self.input.as_mut().ok_or(failed(GONE))?;
        let sent = async {
            input.write_all(line.as_bytes()).await?;
            input.flush().await
        };
        sent.await.map_err(|_| failed(GONE))
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<u64, Stopped> {
        self.last_id += 1;
        let id = self.last_id;
        self.send(json!({"id": id, "method": method, "params": params}))
            .await?;
        Ok(id)
    }

    /// The next message of the program that says something, or asks whether it may make a call.
    async fn hear(&mut self) -> Result<Value, Stopped> {
        loop {
            let event = next(&mut self.output).await.ok_or(failed(GONE))?;
            let is_question = event.get("method").is_some() && event.get("id").is_some();
            if !is_question || event["method"] == MAY_CALL {
                return Ok(event);
            }
            let error = json!({"code": -32601, "message": "Studio does not offer this."});
            self.send(json!({"id": event["id"], "error": error}))
                .await?;
        }
    }

    /// The program asks before each call, and waits for this answer as long as it takes. It gives
    /// up on the call itself after three minutes, which can be too short for a card. So the gate
    /// decides now, and the call finds its answer ready.
    async fn allow(&mut self, question: &Value, gate: &Gate) -> Result<(), Stopped> {
        let params = &question["params"];
        let call = &params["toolCall"];
        check_call(call)?;
        if call["name"] == CALL {
            let asked = &call["rawInput"];
            let name = asked["ToolName"].as_str().unwrap_or("");
            let (gone, cancelled) = watch::channel(false);
            let decided = gate.call_ahead(name, asked.get("Arguments"), cancelled);
            tokio::pin!(decided);
            tokio::select! {
                () = &mut decided => {}
                // A card ends with the program that asked. A change that was allowed is completed.
                _ = self.child.wait() => {
                    gone.send_replace(true);
                    decided.await;
                }
            }
        }
        let options = params["options"].as_array();
        let once = options.and_then(|all| all.iter().find(|one| one["kind"] == "allow_once"));
        let outcome = match once {
            Some(option) => json!({"outcome": "selected", "optionId": option["optionId"]}),
            None => json!({"outcome": "cancelled"}),
        };
        self.send(json!({"id": question["id"], "result": {"outcome": outcome}}))
            .await
    }

    /// Ask, and pass over everything until the answer.
    async fn ask(&mut self, method: &str, params: Value) -> Result<Value, Stopped> {
        let id = self.request(method, params).await?;
        loop {
            let mut event = self.hear().await?;
            if event["id"] != id {
                continue;
            }
            return match event.get("error") {
                Some(error) => Err(failed(problem(error))),
                None => Ok(event["result"].take()),
            };
        }
    }

    async fn begin(&mut self, studio: &Path) -> Result<(), Stopped> {
        let begun = timeout(START_LIMIT, self.begin_session(studio)).await;
        begun.unwrap_or_else(|_| Err(failed("Antigravity did not begin in time.")))
    }

    async fn begin_session(&mut self, studio: &Path) -> Result<(), Stopped> {
        let nothing = json!({"readTextFile": false, "writeTextFile": false});
        let hello = json!({
            "protocolVersion": 1,
            "clientInfo": {"name": GATE, "version": env!("CARGO_PKG_VERSION")},
            "clientCapabilities": {"fs": nothing, "terminal": false},
        });
        self.ask("initialize", hello).await?;
        let (_, arguments) = self.door.command().map_err(|e| failed(e.to_string()))?;
        let arguments: Option<Vec<&str>> = arguments.iter().map(|one| one.to_str()).collect();
        let gate = json!({"name": GATE, "command": studio, "args": arguments, "env": []});
        let new = json!({"cwd": self.folder.path(), "mcpServers": [gate]});
        self.is_asked = true;
        let session = self.ask("session/new", new).await?;
        // Kept also when the rest fails, so that it is deleted.
        self.session = session["sessionId"].as_str().unwrap_or("").into();
        if self.session.is_empty() {
            return Err(failed("Antigravity did not begin a conversation."));
        }
        self.confirm_agent().await?;
        self.is_ready = true;
        Ok(())
    }

    /// After a stop between the request for a conversation and its answer: wait for the name, which
    /// is needed to delete what the program has saved.
    async fn learn_session(&mut self) {
        if !self.is_asked || !self.session.is_empty() {
            return;
        }
        let name = async {
            loop {
                let event = self.hear().await.ok()?;
                if let Some(id) = event["result"]["sessionId"].as_str() {
                    return Some(id.to_string());
                }
            }
        };
        if let Ok(Some(id)) = timeout(STOP_LIMIT, name).await {
            self.session = id;
        }
    }

    /// Whether the program works as the agent without tools, by its log.
    async fn confirm_agent(&self) -> Result<(), Stopped> {
        let end = Instant::now() + LOG_LIMIT;
        loop {
            let log = self.log();
            if log.contains(NOT_OWN_AGENT) {
                return Err((End::UnexpectedTools, String::new()));
            }
            if log.contains(OWN_AGENT) {
                return Ok(());
            }
            if Instant::now() > end {
                return Err(failed(
                    "Antigravity did not confirm that its own tools are off, so Studio does not \
                     use it. Its version may be too new for this Studio.",
                ));
            }
            sleep(Duration::from_millis(100)).await;
        }
    }

    /// The program and its worker write one file each, whose names begin alike.
    fn log(&self) -> String {
        let files = std::fs::read_dir(self.folder.path());
        let files = files.into_iter().flatten().flatten();
        let logs = files.filter(|file| file.file_name().to_string_lossy().starts_with(LOG));
        logs.filter_map(|file| std::fs::read(file.path()).ok())
            .map(|text| String::from_utf8_lossy(&text).into_owned())
            .collect()
    }

    /// An error means that the program cannot be used any more.
    async fn work(&mut self, turn: &Turn<'_>) -> Result<End, Stopped> {
        let prompt = json!([{"type": "text", "text": turn.text_for(self.is_new)}]);
        let params = json!({"sessionId": self.session, "prompt": prompt});
        let request = tokio::select! {
            biased;
            // A message that was written in part cannot be continued.
            () = turn.ended() => return Err((End::StoppedByUser, String::new())),
            sent = self.request("session/prompt", params) => sent?,
        };
        let was_new = std::mem::replace(&mut self.is_new, false);
        let mut voice = Voice::default();
        let mut waiting = HashSet::new();
        loop {
            let event = tokio::select! {
                biased;
                () = turn.ended() => return self.interrupt(request, was_new).await,
                event = self.hear() => event?,
            };
            if event["method"] == MAY_CALL {
                // Not given up in the middle: an allowed change is completed.
                self.allow(&event, turn.gate).await?;
                continue;
            }
            if event["id"] == request {
                if let Some(error) = event.get("error") {
                    // A message that was refused is not in its memory.
                    self.is_new = was_new;
                    (turn.say)(Said::Problem(problem(error)));
                    return Ok(End::Failed);
                }
                let end = end_of(&event["result"], &voice);
                if end == End::Finished && !waiting.is_empty() {
                    (turn.say)(Said::Problem(STILL_OPEN.into()));
                    return Ok(End::Failed);
                }
                return Ok(end);
            }
            let update = &event["params"]["update"];
            match update["sessionUpdate"].as_str().unwrap_or("") {
                "agent_message_chunk" => {
                    voice.say(turn, update["content"]["text"].as_str().unwrap_or(""));
                }
                "tool_call" | "tool_call_update" => {
                    check_call(update)?;
                    let id = update["toolCallId"].to_string();
                    match update["status"].as_str() {
                        Some("completed" | "failed") => waiting.remove(&id),
                        _ => waiting.insert(id),
                    };
                    voice.begin_part();
                    voice.think(turn);
                }
                "usage_update" => {
                    let used = update["used"].as_u64().filter(|used| *used > 0);
                    if let Some(used) = used {
                        let window = update["size"].as_u64();
                        (turn.say)(Said::Context { used, window });
                    }
                }
                _ => voice.think(turn),
            }
        }
    }

    /// Ask the program to stop its answer, and wait for its word that it has. Only then can it
    /// take the next message without mixing up the two.
    async fn interrupt(&mut self, request: u64, was_new: bool) -> Result<End, Stopped> {
        let stopped = async {
            let params = json!({"sessionId": self.session});
            self.send(json!({"method": "session/cancel", "params": params}))
                .await?;
            loop {
                let event = self.hear().await?;
                if event["method"] == MAY_CALL {
                    let no = json!({"outcome": {"outcome": "cancelled"}});
                    self.send(json!({"id": event["id"], "result": no})).await?;
                } else if event["id"] == request {
                    if event.get("error").is_some() {
                        self.is_new = was_new;
                    }
                    return Ok::<(), Stopped>(());
                }
            }
        };
        match timeout(STOP_LIMIT, stopped).await {
            Ok(Ok(())) => Ok(End::StoppedByUser),
            // The next message says that the program was started again.
            _ => Err((End::StoppedByUser, String::new())),
        }
    }
}

/// The tools of the agent: a call to the gate, and two that ask which files a server offers. The
/// gate offers none. The last one lists its own tasks, and it has none.
fn check_call(call: &Value) -> Result<(), Stopped> {
    let is_known = match call["name"].as_str().unwrap_or("") {
        CALL | "read_resource" => call["rawInput"]["ServerName"] == GATE,
        // Names of other servers are refused by the program.
        "list_resources" | "manage_task" => true,
        _ => false,
    };
    match is_known {
        true => Ok(()),
        false => Err((End::UnexpectedTools, String::new())),
    }
}

fn end_of(done: &Value, voice: &Voice) -> End {
    match done["stopReason"].as_str().unwrap_or("") {
        "end_turn" if voice.spoke => End::Finished,
        "max_tokens" | "max_turn_requests" => End::CutOff,
        _ => End::NoAnswer,
    }
}

fn problem(error: &Value) -> String {
    let why = error["message"].as_str().unwrap_or("").trim();
    let why: String = why.chars().take(300).collect();
    match why.is_empty() {
        true => "Antigravity could not answer.".into(),
        false => format!("Antigravity could not answer: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_name_of_a_conversation_becomes_a_path() {
        assert!(is_session_id("9daa9fb6-2e53-42ce-bd8f-32de48209949"));
        for bad in [
            "",
            "..",
            "../../../../../../../../../../../etc/",
            "9daa9fb6",
        ] {
            assert!(!is_session_id(bad), "{bad}");
        }
    }

    #[test]
    fn settings_with_another_way_to_a_model_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(confirm_address(folder.path()), Ok(()));
        let with = |text: &str| {
            std::fs::write(folder.path().join("settings.json"), text).unwrap();
            confirm_address(folder.path()).is_ok()
        };
        assert!(with("\u{feff}{\"model\": \"a\", \"customModels\": []}"));
        for bad in [
            "{\"modelProvider\": \"gemini\"}",
            "{\"customModels\": {\"a\": {}}}",
            "{\"model\": \"gemini-api://proxy.invalid/v1/models/x\"}",
            "{\"model\": \"blade:x\"}",
            "{\"orchestrator\": {\"planner\": \"beyond-api://proxy.invalid/x\"}}",
            "{",
        ] {
            assert!(!with(bad), "{bad}");
        }
    }
}
