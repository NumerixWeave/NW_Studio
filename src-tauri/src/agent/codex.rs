//! The user's own Codex as an agent.
//!
//! Studio starts the installed program, which uses its own sign-in. Studio reads no key and asks
//! for none. The program reaches the gate over a Unix socket.
//!
//! Codex cannot be closed off fully. Its features, its other servers and its sub-agents are
//! switched off, but a few tools stay: a place for small scripts through which it makes its calls,
//! which has no files and no network, and one that writes patches, which the read-only sandbox
//! refuses. Codex does not report the use of these. A turn ends when it reports any other tool.

use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio::time::{sleep, timeout};

use super::conversation::{Said, Turn};
use super::door::Door;
use super::gate::{End, Gate};
use super::local::RULES;
use super::program::{ask, is_new_enough, next, Program, Voice, STOP_GRACE, STOP_LIMIT};
use super::table;
use crate::process::{own_group, stop_all};

/// The oldest version that was tried.
const OLDEST: [u64; 3] = [0, 178, 0];
/// The name of the gate among the servers of the program. The settings of Studio are laid over those
/// of the user, so it must not be a name that the user has, such as "numerixweave".
const GATE: &str = "numerixweave_studio";
/// The first answer of the gate comes when the case tools have loaded the applications.
const START_LIMIT: Duration = Duration::from_secs(120);
/// A card waits as long as the user needs. The case tools have a limit of their own.
const TOOL_LIMIT_S: u64 = 86_400;
/// Codex calls tools from small scripts, and goes on without an answer when a script takes longer
/// than this. A card would then be open while it talks on.
const SCRIPT_LIMIT_MS: u64 = 86_400_000;
const WAIT: &str = "- A call that changes the case waits for the user, which can take long. Wait for its answer, and \
                    never end your message before it has come.\n";
/// The user's settings that would send the conversation to somebody else than OpenAI: a program that
/// is told of every answer, and the collectors of a log. They count from the start of the program.
const PRIVATE: [&str; 6] = [
    "notify=[]",
    "analytics.enabled=false",
    "otel.exporter=\"none\"",
    "otel.trace_exporter=\"none\"",
    "otel.metrics_exporter=\"none\"",
    "otel.log_user_prompt=false",
];
/// Servers of the user's plugins, each of which costs one more try.
const MOST_PLUGINS: usize = 40;
/// Switched off whether or not the program says that they are on.
const OFF: [&str; 12] = [
    "apps",
    "browser_use",
    "computer_use",
    "hooks",
    "image_generation",
    "memories",
    "multi_agent",
    "plugins",
    "shell_tool",
    "unified_exec",
    "view_image",
    "worktrees",
];

fn command(program: &Program) -> Command {
    program.command("CODEX_HOME")
}

/// The installed program, when the user has signed in; else what is missing.
pub async fn find() -> Result<Program, String> {
    let program =
        Program::installed("codex").ok_or("Codex can be used too, when it is installed.")?;
    look(&program).await.map(|()| program)
}

/// Whether the program can be used; else what the user can do about it.
pub async fn look(program: &Program) -> Result<(), String> {
    let (version, state) = tokio::join!(
        ask(command(program), &["--version"]),
        ask(command(program), &["login", "status"])
    );
    let silent = "Codex is installed, but did not answer. Look again.";
    // "codex-cli 0.178.0"
    let version = version.filter(|answer| answer.status.success());
    let version = String::from_utf8(version.ok_or(silent)?.stdout).unwrap_or_default();
    if !is_new_enough(version.split_whitespace().last().unwrap_or(""), OLDEST) {
        return Err("Codex is installed, but too old for Studio. Update it.".into());
    }
    match state.ok_or(silent)?.status.success() {
        true => Ok(()),
        false => {
            Err("Codex is installed, but not signed in. Run \"codex login\" in a terminal.".into())
        }
    }
}

pub struct Codex {
    program: Program,
    /// Studio's own program, which Codex starts to reach the gate.
    studio: PathBuf,
    running: Mutex<Option<Box<Running>>>,
    /// A program that had part of the conversation is gone.
    has_forgotten: AtomicBool,
}

struct Running {
    child: Child,
    /// It has had no message yet.
    is_new: bool,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    last_id: u64,
    /// The conversation as Codex names it; "" until it has begun.
    thread: String,
    door: Door,
    /// An empty folder to work in.
    folder: tempfile::TempDir,
}

const PROVIDER: &str = "openai";
const GONE: &str = "Codex has ended.";
const STILL_OPEN: &str =
    "Codex ended its answer while a request was still waiting for you, so the \
                          request was closed. Ask it again.";

type Stopped = (End, String);

fn failed(why: impl Into<String>) -> Stopped {
    (End::Failed, why.into())
}

impl Codex {
    pub fn new(program: Program, studio: PathBuf) -> Self {
        Self {
            program,
            studio,
            running: Mutex::new(None),
            has_forgotten: AtomicBool::new(false),
        }
    }

    pub async fn turn(&self, turn: &Turn<'_>) -> End {
        let mut place = self.running.lock().await;
        // Out of its place while it works, so that one that failed is not used again.
        let running = match place.take() {
            Some(running) => Ok(running),
            None => self.start(turn.gate),
        };
        let mut running = match running {
            Ok(running) => running,
            Err(why) => {
                (turn.say)(Said::Problem(why));
                return End::Failed;
            }
        };
        let done = match running.thread.is_empty() {
            true => tokio::select! {
                biased;
                () = turn.ended() => Err((End::StoppedByUser, String::new())),
                begun = running.begin(&self.program, &self.studio) => begun,
            },
            false => Ok(()),
        };
        let done = match done {
            Ok(()) => {
                if self.has_forgotten.swap(false, Ordering::SeqCst) {
                    (turn.say)(turn.forgotten("Codex"));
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
                if !running.thread.is_empty() {
                    self.has_forgotten.store(true, Ordering::SeqCst);
                }
                running.stop().await;
                if !why.is_empty() {
                    (turn.say)(Said::Problem(why));
                }
                end
            }
        }
    }

    pub async fn close(&self) {
        if let Some(running) = self.running.lock().await.take() {
            running.stop().await;
        }
    }

    fn start(&self, gate: &Arc<Gate>) -> Result<Box<Running>, String> {
        let door = Door::open(gate.clone()).map_err(|e| e.to_string())?;
        let folder = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut command = command(&self.program);
        command
            .args(PRIVATE.iter().flat_map(|setting| ["-c", *setting]))
            .arg("app-server")
            .current_dir(folder.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        own_group(&mut command);
        let mut child = command
            .spawn()
            .map_err(|e| format!("Codex did not start: {e}"))?;
        Ok(Box::new(Running {
            is_new: true,
            input: child.stdin.take().expect("stdin was piped"),
            output: BufReader::new(child.stdout.take().expect("stdout was piped")).lines(),
            child,
            last_id: 0,
            thread: String::new(),
            door,
            folder,
        }))
    }
}

/// The names of the user's own servers. Only the names are used: the rest can hold keys.
async fn servers_of(program: &Program) -> Option<Vec<String>> {
    let answer = ask(command(program), &["mcp", "list", "--json"]).await?;
    let listed: Vec<Value> = serde_json::from_slice(&answer.stdout).ok()?;
    let names = listed.iter().map(|server| server["name"].as_str());
    names.map(|name| name.map(String::from)).collect()
}

/// The features that are on. A line has the name, the stage and "true" or "false".
async fn features_of(program: &Program) -> Option<Vec<String>> {
    let answer = ask(command(program), &["features", "list"]).await?;
    let text = String::from_utf8(answer.stdout).ok()?;
    let lines = text.lines().map(|line| line.split_whitespace());
    let on = lines.filter_map(|words| {
        let words: Vec<&str> = words.collect();
        let is_on = words.last() == Some(&"true") && !words.contains(&"removed");
        is_on.then(|| words[0].to_string())
    });
    let on: Vec<String> = on.collect();
    (!on.is_empty()).then_some(on)
}

impl Running {
    async fn stop(mut self) {
        stop_all(&mut self.child, STOP_GRACE).await;
    }

    async fn send(&mut self, message: &Value) -> Result<(), Stopped> {
        let line = format!("{message}\n");
        let sent = async {
            self.input.write_all(line.as_bytes()).await?;
            self.input.flush().await
        };
        sent.await.map_err(|_| failed(GONE))
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<u64, Stopped> {
        self.last_id += 1;
        let id = self.last_id;
        self.send(&json!({"id": id, "method": method, "params": params}))
            .await?;
        Ok(id)
    }

    /// The next message of the program. What it asks is refused here: Studio has switched off
    /// everything that would need an answer.
    async fn hear(&mut self) -> Result<Value, Stopped> {
        loop {
            let event = next(&mut self.output).await.ok_or(failed(GONE))?;
            if event.get("method").is_none() || event.get("id").is_none() {
                return Ok(event);
            }
            let error = json!({"code": -32000, "message": "Studio does not allow this."});
            self.send(&json!({"id": event["id"], "error": error}))
                .await?;
        }
    }

    /// Ask, and pass over everything until the answer.
    async fn ask(&mut self, method: &str, params: Value) -> Result<Result<Value, String>, Stopped> {
        let id = self.request(method, params).await?;
        loop {
            let mut event = self.hear().await?;
            if event["id"] != id {
                continue;
            }
            return Ok(match event.get("error") {
                Some(error) => Err(error["message"].as_str().unwrap_or("").to_string()),
                None => Ok(event["result"].take()),
            });
        }
    }

    async fn begin(&mut self, program: &Program, studio: &PathBuf) -> Result<(), Stopped> {
        let begun = timeout(START_LIMIT, self.begin_thread(program, studio)).await;
        begun.unwrap_or_else(|_| Err(failed("Codex did not begin in time.")))
    }

    async fn begin_thread(&mut self, program: &Program, studio: &PathBuf) -> Result<(), Stopped> {
        let (servers, features) = tokio::join!(servers_of(program), features_of(program));
        let (Some(servers), Some(features)) = (servers, features) else {
            return Err(failed(
                "Codex did not say which servers and features it has, so Studio cannot switch \
                 them off. Send the message again.",
            ));
        };
        let client = json!({
            "name": "numerixweave_studio", "title": "NumerixWeave Studio",
            "version": env!("CARGO_PKG_VERSION"),
        });
        let hello = self
            .ask("initialize", json!({"clientInfo": client}))
            .await?;
        hello.map_err(refusal)?;
        self.send(&json!({"method": "initialized"})).await?;
        self.confirm_address().await?;

        let off = features.iter().map(String::as_str).chain(OFF);
        let mut off: Map<String, Value> = off.map(|name| (name.into(), json!(false))).collect();
        let scripts = json!({"enabled": false, "default_exec_yield_time_ms": SCRIPT_LIMIT_MS});
        off.insert("code_mode".into(), scripts);
        let mut table: Map<String, Value> = servers
            .into_iter()
            .map(|name| (name, json!({"enabled": false})))
            .collect();
        let (_, arguments) = self.door.command().map_err(|e| failed(e.to_string()))?;
        let texts: Option<Vec<&str>> = arguments.iter().map(|one| one.to_str()).collect();
        table.insert(
            GATE.into(),
            json!({
                "command": studio, "args": texts, "required": true,
                // The gate asks the user.
                "default_tools_approval_mode": "approve",
                "tool_timeout_sec": TOOL_LIMIT_S,
                "startup_timeout_sec": START_LIMIT.as_secs(),
            }),
        );
        for _ in 0..MOST_PLUGINS {
            let started = self
                .ask(
                    "thread/start",
                    json!({
                        "cwd": self.folder.path(),
                        "sandbox": "read-only",
                        "approvalPolicy": "never",
                        // Nothing of the conversation is kept by the program.
                        "ephemeral": true,
                        "modelProvider": PROVIDER,
                        "developerInstructions": format!("{RULES}{WAIT}"),
                        "config": {
                            "notify": [],
                            "features": off,
                            "agents": {"enabled": false},
                            "web_search": "disabled",
                            "project_doc_max_bytes": 0,
                            "mcp_servers": table,
                        },
                    }),
                )
                .await?;
            match started {
                Ok(thread) => {
                    let id = thread["thread"]["id"].as_str().unwrap_or("").to_string();
                    let sandbox = &thread["sandbox"];
                    if id.is_empty()
                        || thread["modelProvider"] != PROVIDER
                        || sandbox["type"] != "readOnly"
                        || sandbox["networkAccess"] == true
                    {
                        return Err(failed("Codex did not begin as Studio had asked."));
                    }
                    self.confirm_servers(&id).await?;
                    self.thread = id;
                    return Ok(());
                }
                Err(why) => {
                    // A server that comes with a plugin has its command elsewhere, and cannot be
                    // switched off without one to go with it. Once is enough for each.
                    let name = plugin_server(&why)
                        .filter(|name| table.get(name).is_none_or(|one| one["command"].is_null()));
                    let name = name.ok_or_else(|| refusal(why))?;
                    let nothing = json!({"command": "/usr/bin/false", "enabled": false});
                    table.insert(name, nothing);
                }
            }
        }
        Err(failed(
            "Codex has too many plugins with servers of their own.",
        ))
    }

    /// The panel says that the case goes to OpenAI. The user's settings can name another address.
    async fn confirm_address(&mut self) -> Result<(), Stopped> {
        let read = self.ask("config/read", json!({"includeLayers": false}));
        let settings = read.await?.map_err(refusal)?;
        let settings = &settings["config"];
        let usual = settings["chatgpt_base_url"].as_str();
        let is_usual = usual.is_none_or(|address| address.starts_with("https://chatgpt.com/"));
        let is_changed = !settings["openai_base_url"].is_null()
            || !settings["model_providers"][PROVIDER].is_null()
            || !is_usual;
        match settings.is_object() && !is_changed {
            true => Ok(()),
            false => Err(failed(
                "Your settings of Codex send its requests to another address than that of OpenAI, \
                 so Studio does not use it.",
            )),
        }
    }

    /// Only the gate may offer tools.
    async fn confirm_servers(&mut self, thread: &str) -> Result<(), Stopped> {
        loop {
            let listed = self
                .ask("mcpServerStatus/list", json!({"threadId": thread}))
                .await?
                .map_err(refusal)?;
            let servers = listed["data"]
                .as_array()
                .ok_or_else(|| refusal(String::new()))?;
            let mut is_there = false;
            for server in servers {
                let tools = server["tools"]
                    .as_object()
                    .filter(|tools| !tools.is_empty());
                let Some(tools) = tools else { continue };
                if server["name"] != GATE || !tools.keys().all(|name| table::tool(name).is_some()) {
                    return Err((End::UnexpectedTools, String::new()));
                }
                is_there = true;
            }
            if is_there && listed["nextCursor"].is_null() {
                return Ok(());
            }
            if !listed["nextCursor"].is_null() {
                return Err((End::UnexpectedTools, String::new()));
            }
            sleep(Duration::from_millis(200)).await;
        }
    }

    /// An error means that the program cannot be used any more.
    async fn work(&mut self, turn: &Turn<'_>) -> Result<End, Stopped> {
        let input =
            json!([{"type": "text", "text": turn.text_for(self.is_new), "text_elements": []}]);
        let params = json!({"threadId": self.thread, "input": input});
        let request = tokio::select! {
            biased;
            // A message that was written in part cannot be continued.
            () = turn.ended() => return Err((End::StoppedByUser, String::new())),
            sent = self.request("turn/start", params) => sent?,
        };
        let was_new = std::mem::replace(&mut self.is_new, false);
        let mut voice = Voice::default();
        let mut id = String::new();
        let mut waiting = HashSet::new();
        loop {
            let event = tokio::select! {
                biased;
                () = turn.ended() => return self.interrupt(request, id, was_new).await,
                event = self.hear() => event?,
            };
            if event["id"] == request {
                if let Some(error) = event.get("error") {
                    // A message that was refused is not in its memory.
                    self.is_new = was_new;
                    (turn.say)(Said::Problem(problem(error)));
                    return Ok(End::Failed);
                }
                id = turn_id(&event["result"]);
                continue;
            }
            let params = &event["params"];
            match event["method"].as_str().unwrap_or("") {
                "item/agentMessage/delta" => {
                    voice.say(turn, params["delta"].as_str().unwrap_or(""));
                }
                "item/started" => {
                    check_item(&params["item"])?;
                    match params["item"]["type"].as_str() {
                        Some("agentMessage") => voice.begin_part(),
                        Some("mcpToolCall") => {
                            waiting.insert(params["item"]["id"].to_string());
                        }
                        _ => {}
                    }
                    voice.think(turn);
                }
                "thread/tokenUsage/updated" => {
                    let usage = &params["tokenUsage"];
                    if let Some(used) = usage["last"]["totalTokens"].as_u64() {
                        let window = usage["modelContextWindow"].as_u64();
                        (turn.say)(Said::Context { used, window });
                    }
                }
                "item/completed" => {
                    waiting.remove(&params["item"]["id"].to_string());
                }
                "turn/completed" => {
                    let end = end_of(&params["turn"], turn, &voice);
                    if end == End::Finished && !waiting.is_empty() {
                        (turn.say)(Said::Problem(STILL_OPEN.into()));
                        return Ok(End::Failed);
                    }
                    return Ok(end);
                }
                _ => voice.think(turn),
            }
        }
    }

    /// Ask the program to stop its answer, and wait for its word that it has. Only then can it
    /// take the next message without mixing up the two.
    async fn interrupt(
        &mut self,
        request: u64,
        mut id: String,
        was_new: bool,
    ) -> Result<End, Stopped> {
        let stopped = async {
            let mut is_asked = false;
            loop {
                if !id.is_empty() && !is_asked {
                    is_asked = true;
                    let params = json!({"threadId": self.thread, "turnId": id});
                    self.request("turn/interrupt", params).await?;
                }
                let event = self.hear().await?;
                if event["id"] == request {
                    if event.get("error").is_some() {
                        self.is_new = was_new;
                        return Ok(());
                    }
                    id = turn_id(&event["result"]);
                }
                if event["method"] == "turn/completed" {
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

fn turn_id(result: &Value) -> String {
    result["turn"]["id"].as_str().unwrap_or("").into()
}

/// Whatever Codex does is an item. These are its words, and calls that go to the gate.
fn check_item(item: &Value) -> Result<(), Stopped> {
    let is_known = match item["type"].as_str().unwrap_or("") {
        "userMessage" | "agentMessage" | "reasoning" | "plan" | "contextCompaction" => true,
        "mcpToolCall" => match item["server"].as_str() {
            Some(GATE) => true,
            // These only ask which files the gate offers, and it offers none.
            Some("codex") => {
                let tool = item["tool"].as_str().unwrap_or("");
                ["list_mcp_resources", "list_mcp_resource_templates"].contains(&tool)
            }
            _ => false,
        },
        _ => false,
    };
    match is_known {
        true => Ok(()),
        false => Err((End::UnexpectedTools, String::new())),
    }
}

fn end_of(done: &Value, turn: &Turn<'_>, voice: &Voice) -> End {
    match done["status"].as_str().unwrap_or("") {
        "completed" if voice.spoke => End::Finished,
        "failed" if done["error"]["codexErrorInfo"] == "contextWindowExceeded" => End::CutOff,
        "failed" => {
            (turn.say)(Said::Problem(problem(&done["error"])));
            End::Failed
        }
        _ => End::NoAnswer,
    }
}

fn problem(error: &Value) -> String {
    refusal(error["message"].as_str().unwrap_or("").into()).1
}

fn refusal(why: String) -> Stopped {
    let why: String = why.trim().chars().take(300).collect();
    failed(match why.is_empty() {
        true => "Codex could not answer.".into(),
        false => format!("Codex could not answer: {why}"),
    })
}

/// The server in a refusal such as "invalid transport\nin `mcp_servers.github`".
fn plugin_server(why: &str) -> Option<String> {
    let (_, rest) = why.split_once("invalid transport")?;
    let (_, rest) = rest.split_once("mcp_servers.")?;
    let end = rest.find(|c: char| !c.is_alphanumeric() && c != '-' && c != '_');
    let name = &rest[..end.unwrap_or(rest.len())];
    (!name.is_empty()).then(|| name.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_of_a_plugin_is_read_from_the_refusal() {
        let why = "failed to load configuration: invalid transport\nin `mcp_servers.codex_app`\n";
        assert_eq!(plugin_server(why), Some("codex_app".into()));
        assert_eq!(plugin_server("in `mcp_servers.codex_app`"), None);
        assert_eq!(plugin_server("invalid transport"), None);
    }
}
