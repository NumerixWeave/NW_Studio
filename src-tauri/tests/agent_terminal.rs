//! An agent in a terminal, played by a small MCP client that starts Studio's own program as its
//! server, as a real one does. The window is played by the test.

#![cfg(unix)]

use numerixweave_studio_lib::agent::conversation::{Agent, Conversation, News, Own};
use numerixweave_studio_lib::agent::gate::{Card, Closed, End, Event, Outcome};
use numerixweave_studio_lib::agent::history::{new_id, History, Writer};
use numerixweave_studio_lib::agent::terminal::{Admission, Limits, LinkState, Reception, Terminal};
use numerixweave_studio_lib::agent::tools::{CaseTools, Launch};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};

const START: &str = "name: a\nvalue: 1\n";
const NEXT: &str = "studio_next_message";
const SAID_NO_CASE: &str = "No case is connected";

fn quick() -> Limits {
    Limits {
        wait: Duration::from_millis(700),
        long_wait: Duration::from_secs(30),
        sign: Duration::from_millis(100),
        silence: Duration::from_secs(30),
        in_the_way: Duration::from_millis(300),
        window: Duration::from_secs(5),
    }
}

/// For tests that do something while a call waits, also on a busy computer.
fn patient() -> Limits {
    Limits {
        wait: Duration::from_secs(4),
        ..quick()
    }
}

async fn until<T>(what: &str, find: impl Fn() -> Option<T>) -> T {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        if let Some(found) = find() {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("not there in time: {what}");
}

/// A folder with a case, and the place where programs find Studio.
struct Room {
    _folder: tempfile::TempDir,
    root: PathBuf,
    address: PathBuf,
}

impl Room {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("cases")).unwrap();
        for name in ["a.yaml", "b.yaml"] {
            std::fs::write(root.join("cases").join(name), START).unwrap();
        }
        Self {
            _folder: folder,
            address: root.join("terminal"),
            root,
        }
    }

    fn reception(&self) -> Reception {
        Reception::open(&self.address).unwrap()
    }

    fn talk(&self, name: &str, limits: Limits, writer: Writer) -> Talk {
        let case = self.root.join("cases").join(name);
        let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub_case_tools.py");
        let tools = CaseTools::new(Launch {
            program: "python3".into(),
            arguments: vec![stub.into(), "--log".into(), self.root.join("log").into()],
            folder: self.root.join("cases"),
            start_in: None,
            readable: vec![],
            settings: self.root.join("settings"),
            limit: Duration::from_secs(20),
        });
        let news = Arc::new(Mutex::new(Vec::new()));
        let heard = news.clone();
        let (ask, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let tell = move |item: News| {
            if let News::Own(Own::Asked { id }) = item {
                let _ = ask.send(id);
            }
            heard.lock().unwrap().push(item);
        };
        let agent = Agent::Terminal(Terminal::new(limits));
        let talk = Conversation::start(new_id(), &case, agent, tools, writer, tell).unwrap();
        let admission = Arc::new(Mutex::new(Admission::Yes));
        let shown = Arc::new(Mutex::new(None::<String>));
        let (seen, file) = (shown.clone(), case.clone());
        let (answers, own) = (admission.clone(), talk.clone());
        tokio::spawn(async move {
            while let Some(id) = asked.recv().await {
                let answer = *answers.lock().unwrap();
                let shown = seen.lock().unwrap().clone();
                let shown = shown.unwrap_or_else(|| std::fs::read_to_string(&file).unwrap());
                own.admit(id, answer, shown).unwrap();
            }
        });
        Talk {
            case,
            log: self.root.join("log"),
            talk,
            news,
            admission,
            shown,
        }
    }

    /// Studio with an open case that waits for a program.
    fn open(&self, limits: Limits) -> (Reception, Talk) {
        let reception = self.reception();
        let talk = self.talk("a.yaml", limits, Writer::none());
        reception.lead_to(Some(talk.talk.clone()));
        (reception, talk)
    }
}

/// The conversation, with the test in the place of the window.
struct Talk {
    case: PathBuf,
    log: PathBuf,
    talk: Arc<Conversation>,
    news: Arc<Mutex<Vec<News>>>,
    admission: Arc<Mutex<Admission>>,
    /// The text of the case that the window shows; without it, what is in the file.
    shown: Arc<Mutex<Option<String>>>,
}

impl Talk {
    fn find<T>(&self, find: impl Fn(&News) -> Option<T>) -> Vec<T> {
        self.news.lock().unwrap().iter().filter_map(find).collect()
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.case).unwrap()
    }

    fn patch(&self, value: &str) -> Value {
        use sha2::Digest;
        let digest = sha2::Sha256::digest(self.text());
        let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        json!({"sha256": digest, "patch": [{"op": "replace", "path": "/value", "value": value}]})
    }

    fn reached(&self, call: &str) -> usize {
        let log = std::fs::read_to_string(&self.log).unwrap_or_default();
        log.lines().filter(|line| *line == call).count()
    }

    fn cards(&self) -> Vec<Card> {
        self.find(|item| match item {
            News::Gate(Event::Card(card)) => Some(card.clone()),
            _ => None,
        })
    }

    fn closed(&self) -> Vec<Closed> {
        self.find(|item| match item {
            News::Gate(Event::CardClosed { how, .. }) => Some(*how),
            _ => None,
        })
    }

    /// The card that is open now.
    async fn card(&self) -> String {
        until("a card", || {
            let is_open = self.talk.gate.is_asking();
            self.cards().pop().filter(|_| is_open).map(|card| card.id)
        })
        .await
    }

    fn outcomes(&self) -> Vec<Outcome> {
        self.find(|item| match item {
            News::Gate(Event::Outcome { outcome, .. }) => Some(*outcome),
            _ => None,
        })
    }

    fn ends(&self) -> Vec<End> {
        self.find(|item| match item {
            News::Gate(Event::TurnEnded { end, .. }) => Some(*end),
            _ => None,
        })
    }

    fn texts(&self) -> Vec<String> {
        self.find(|item| match item {
            News::Own(Own::Text { text }) => Some(text.trim().to_string()),
            _ => None,
        })
    }

    fn links(&self) -> Vec<(LinkState, String, bool)> {
        self.find(|item| match item {
            News::Own(Own::Link(link)) => Some((link.state, link.name.clone(), link.held)),
            _ => None,
        })
    }

    async fn connected(&self) {
        until("the connection", || {
            let last = self.links().pop();
            last.filter(|(state, _, _)| *state == LinkState::Connected)
        })
        .await;
    }

    /// Wait until so many turns have ended, and the user can go on.
    async fn ended(&self, turns: usize) -> End {
        until("the end of a turn", || {
            let is_ready = !self.talk.is_working();
            let ends = self.ends();
            (is_ready && ends.len() == turns).then(|| *ends.last().unwrap())
        })
        .await
    }

    async fn send(&self, text: &str) {
        self.talk.send(text.into()).await.unwrap();
    }
}

/// An MCP client with Studio's program as its server.
struct Program {
    relay: Child,
    input: Mutex<Option<ChildStdin>>,
    heard: Arc<Mutex<Vec<Value>>>,
    /// The parameters of the calls, by their number.
    calls: Mutex<HashMap<u64, Value>>,
    last: AtomicU64,
}

impl Program {
    async fn start(room: &Room, name: &str) -> Self {
        let mut relay = Command::new(env!("CARGO_BIN_EXE_numerixweave-studio"))
            .arg("--agent-relay")
            .env("NW_STUDIO_AGENT_FOLDER", &room.address)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let mut lines = BufReader::new(relay.stdout.take().unwrap()).lines();
        let kept = heard.clone();
        tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                let message = serde_json::from_str(&line).unwrap();
                kept.lock().unwrap().push(message);
            }
        });
        let program = Self {
            input: Mutex::new(relay.stdin.take()),
            relay,
            heard,
            calls: Mutex::default(),
            last: AtomicU64::new(0),
        };
        let hello = json!({"protocolVersion": "2025-06-18", "capabilities": {},
                           "clientInfo": {"name": name, "version": "1"}});
        let id = program.request("initialize", hello).await;
        let greeting = program.answer(id).await;
        let words = greeting["result"]["instructions"].as_str().unwrap();
        assert!(words.contains(NEXT), "{greeting}");
        program
    }

    async fn say(&self, message: Value) {
        let mut input = self.input.lock().unwrap().take().unwrap();
        input
            .write_all(format!("{message}\n").as_bytes())
            .await
            .unwrap();
        *self.input.lock().unwrap() = Some(input);
    }

    async fn request(&self, method: &str, params: Value) -> u64 {
        let id = self.last.fetch_add(1, Ordering::SeqCst) + 1;
        self.calls.lock().unwrap().insert(id, params.clone());
        self.say(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        id
    }

    async fn answer(&self, id: u64) -> Value {
        until("an answer", || {
            let heard = self.heard.lock().unwrap();
            heard.iter().find(|message| message["id"] == id).cloned()
        })
        .await
    }

    async fn call(&self, name: &str, arguments: Value) -> u64 {
        self.request("tools/call", json!({"name": name, "arguments": arguments}))
            .await
    }

    /// The texts of an answer to a call, and whether it is an error. A call that is not finished
    /// is made again, as the answer says: the tools take their time on a busy computer.
    async fn said(&self, mut id: u64) -> (String, bool) {
        let answer = loop {
            let answer = self.answer(id).await;
            if !answer.to_string().contains("This is not finished yet") {
                break answer;
            }
            let params = self.calls.lock().unwrap()[&id].clone();
            id = self.request("tools/call", params).await;
        };
        let texts = answer["result"]["content"].as_array().unwrap().iter();
        let texts: Vec<&str> = texts.map(|part| part["text"].as_str().unwrap()).collect();
        (texts.join("\n\n"), answer["result"]["isError"] == true)
    }

    async fn ask(&self, name: &str, arguments: Value) -> (String, bool) {
        let id = self.call(name, arguments).await;
        self.said(id).await
    }

    async fn cancel(&self, id: u64) {
        self.say(
            json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                        "params": {"requestId": id}}),
        )
        .await;
        assert!(self.said(id).await.1);
    }

    async fn tools(&self) -> Value {
        let id = self.request("tools/list", json!({})).await;
        self.answer(id).await["result"]["tools"].clone()
    }

    async fn leave(mut self) {
        self.input.lock().unwrap().take();
        let end = tokio::time::timeout(Duration::from_secs(10), self.relay.wait());
        assert!(end.await.unwrap().unwrap().success());
    }
}

#[tokio::test]
async fn a_program_that_was_there_first_finds_studio_later_and_again() {
    let room = Room::new();
    let program = Program::start(&room, "codex").await;
    let tools = program.tools().await;
    assert_eq!(tools.as_array().unwrap().len(), 11);
    for (name, arguments) in [(NEXT, json!({})), ("case_check", json!({}))] {
        let (text, is_error) = program.ask(name, arguments).await;
        assert!(is_error && text.contains(SAID_NO_CASE), "{text}");
    }
    // Studio is open, and the user has not connected a case.
    let reception = room.reception();
    assert!(program.ask(NEXT, json!({})).await.0.contains(SAID_NO_CASE));
    let first = room.talk("a.yaml", quick(), Writer::none());
    reception.lead_to(Some(first.talk.clone()));
    assert!(!program.ask("case_check", json!({})).await.1);
    assert_eq!(program.tools().await, tools);
    first.talk.close().await;
    reception.lead_to(None);
    drop(reception);
    let (mut text, is_error) = program.ask("case_check", json!({})).await;
    assert!(is_error, "{text}");
    if text.contains("was closed during this call") {
        // The call was on its way when the connection ended.
        text = program.ask("case_check", json!({})).await.0;
    }
    assert!(text.contains(SAID_NO_CASE), "{text}");
    let (_reception, second) = room.open(quick());
    let (text, is_error) = program.ask("case_check", json!({})).await;
    assert!(!is_error, "{text}");
    assert_eq!(second.links().len(), 1);
}

#[tokio::test]
async fn studio_that_closes_during_a_call_ends_the_call() {
    let room = Room::new();
    let (reception, talk) = room.open(quick());
    let program = Program::start(&room, "claude-code").await;
    let id = program.call(NEXT, json!({})).await;
    talk.connected().await;
    drop(reception);
    let (text, is_error) = program.said(id).await;
    assert!(is_error && text.contains("was closed"), "{text}");
}

#[tokio::test]
async fn one_program_at_a_time_and_only_a_call_connects_it() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let idle = Program::start(&room, "copilot").await;
    idle.tools().await;
    let first = Program::start(&room, "codex").await;
    first.ask(NEXT, json!({})).await;
    let connected = (LinkState::Connected, "codex".to_string(), false);
    assert_eq!(talk.links(), [connected]);
    let (text, is_error) = idle.ask("case_check", json!({})).await;
    assert!(
        is_error && text.contains("It calls itself codex."),
        "{text}"
    );
    assert_eq!(talk.reached("case_check"), 0);
    first.leave().await;
    until("the loss", || (talk.links().len() == 2).then_some(())).await;
    assert_eq!(talk.links()[1].0, LinkState::Lost);
    assert!(talk.talk.send("hello".into()).await.is_err());
    assert!(!idle.ask("case_check", json!({})).await.1);
    assert_eq!(talk.links()[2].1, "copilot");
}

#[tokio::test]
async fn a_message_goes_to_the_program_and_its_answer_comes_back() {
    let room = Room::new();
    let history = History::new(room.root.join("conversations"));
    let id = new_id();
    let case = room.root.join("cases/a.yaml");
    let writer = history.start(&id, &case, "x", None).unwrap();
    let reception = room.reception();
    let talk = room.talk("a.yaml", quick(), writer);
    talk.talk.go_on_from("(Studio: An earlier record.)".into());
    reception.lead_to(Some(talk.talk.clone()));
    let program = Program::start(&room, "claude-code").await;
    let waiting = program.call(NEXT, json!({})).await;
    talk.connected().await;
    talk.send("Use two").await;
    let (text, _) = program.said(waiting).await;
    for part in [
        "Check first.",
        "a.yaml",
        "An earlier record.",
        "studio_next_message",
    ] {
        assert!(text.contains(part) || part == NEXT, "{part}: {text}");
    }
    assert!(
        text.ends_with("The user writes in Studio (message 1):\n\nUse two"),
        "{text}"
    );
    let read = |item: &News| (*item == News::Own(Own::Thinking)).then_some(());
    assert_eq!(
        talk.find(read).len(),
        1,
        "the window hears that it was read"
    );
    let change = program.call("case_patch", talk.patch("two")).await;
    let card = talk.card().await;
    assert_eq!(talk.text(), START);
    assert!(talk.talk.gate.answer(&card, true));
    assert!(!program.said(change).await.1);
    assert!(talk.text().ends_with("# two\n"));
    let waiting = program
        .call(NEXT, json!({"answer": "It is two now."}))
        .await;
    assert_eq!(talk.ended(1).await, End::Finished);
    assert_eq!(talk.texts(), ["It is two now."]);
    talk.send("Thanks").await;
    let (text, _) = program.said(waiting).await;
    assert_eq!(text, "The user writes in Studio (message 2):\n\nThanks");
    talk.talk.close().await;
    let lines = history.read(&id).unwrap();
    let kinds: Vec<&str> = lines
        .iter()
        .map(|line| line["kind"].as_str().unwrap())
        .collect();
    let expected = [
        "start",
        "connected",
        "user",
        "call",
        "card",
        "answer",
        "outcome",
        "agent",
        "end",
        "user",
        "end",
    ];
    assert_eq!(kinds[..11], expected);
    assert_eq!(history.list().unwrap()[0].title, "Use two");
}

#[tokio::test]
async fn a_request_from_the_terminal_opens_a_turn_and_an_answer_ends_it() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    let (text, is_error) = program.ask("case_check", json!({})).await;
    assert!(
        !is_error && text.contains("The case is locked for the user"),
        "{text}"
    );
    assert_eq!(
        talk.find(|item| (*item == News::Own(Own::Begun)).then_some(()))
            .len(),
        1
    );
    assert!(talk.talk.is_working());
    let change = program.call("case_patch", talk.patch("two")).await;
    talk.talk.gate.answer(&talk.card().await, true);
    let (text, is_error) = program.said(change).await;
    assert!(!is_error && !text.contains("locked for the user"), "{text}");
    program.ask(NEXT, json!({"answer": "Done."})).await;
    assert_eq!(talk.ended(1).await, End::Finished);
    assert_eq!(talk.texts(), ["Done."]);
    // The next one is a new turn. Without an answer, it was given in the terminal.
    program.ask("apps_list", json!({})).await;
    program.ask(NEXT, json!({})).await;
    assert_eq!(talk.ended(2).await, End::Finished);
    // A call that no tool could carry out begins nothing.
    assert!(program.ask("run_start", json!({})).await.1);
    assert_eq!(talk.ends().len(), 2);
    assert!(!talk.talk.is_working());
}

#[tokio::test]
async fn the_window_can_refuse_a_turn_from_the_terminal() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    for (admission, words) in [(Admission::Unsaved, "not saved"), (Admission::Busy, "busy")] {
        *talk.admission.lock().unwrap() = admission;
        let (text, is_error) = program.ask("case_check", json!({})).await;
        assert!(is_error && text.contains(words), "{text}");
    }
    assert!(!talk.talk.is_working() && talk.ends().is_empty());
    assert_eq!(talk.reached("case_check"), 0);
    *talk.admission.lock().unwrap() = Admission::Yes;
    assert!(!program.ask("case_check", json!({})).await.1);
}

#[tokio::test]
async fn a_message_that_comes_between_two_waits_is_kept() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    let start = Instant::now();
    let answer = json!({"answer": "I am here."});
    let (text, is_error) = program.ask(NEXT, answer.clone()).await;
    assert!(!is_error && text.contains("No message yet."), "{text}");
    assert!(start.elapsed() < Duration::from_secs(10));
    talk.send("first").await;
    // Nothing else is done before it is read.
    let (text, is_error) = program.ask("case_check", json!({})).await;
    assert!(is_error && text.contains("has written a message"), "{text}");
    // The same call again: its answer is on screen already and is not one to this message.
    let (text, _) = program.ask(NEXT, answer).await;
    assert!(text.ends_with("\n\nfirst"), "{text}");
    assert_eq!(talk.texts(), ["I am here."]);
    assert!(talk.talk.is_working());
}

#[tokio::test]
async fn a_message_that_was_lost_on_the_way_comes_again() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    program.ask(NEXT, json!({})).await;
    talk.send("zero").await;
    assert!(program.ask(NEXT, json!({})).await.0.contains("(message 1)"));
    let same = json!({"answer": "Ready.", "message": 1});
    program.ask(NEXT, same.clone()).await;
    assert_eq!(talk.ended(1).await, End::Finished);
    talk.send("first").await;
    assert!(program.ask(NEXT, json!({})).await.0.ends_with("first"));
    // As if the program had given up in the moment in which the message came.
    let (text, _) = program.ask(NEXT, same).await;
    assert!(text.contains("the same message again") && text.ends_with("first"));
    assert_eq!(talk.texts(), ["Ready."]);
    let (text, _) = program.ask(NEXT, json!({})).await;
    assert!(text.ends_with("first"), "{text}");
    // One that never answers does not go round for ever.
    program.ask(NEXT, json!({})).await;
    assert_eq!(talk.ended(2).await, End::NoAnswer);
}

#[tokio::test]
async fn a_message_that_was_lost_comes_again_also_to_a_program_without_numbers() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    program.ask(NEXT, json!({})).await;
    talk.send("zero").await;
    program.ask(NEXT, json!({})).await;
    program.ask("case_check", json!({})).await;
    let same = json!({"answer": "Yes."});
    let waiting = program.call(NEXT, same.clone()).await;
    assert_eq!(
        talk.ended(1).await,
        End::Finished,
        "it has worked on the message"
    );
    talk.send("first").await;
    assert!(program.said(waiting).await.0.ends_with("first"));
    // The program had given up on that call, and makes it again.
    let (text, _) = program.ask(NEXT, same.clone()).await;
    assert!(
        text.contains("the same message again") && text.ends_with("first"),
        "{text}"
    );
    assert_eq!(talk.texts(), ["Yes."]);
    program.ask(NEXT, same).await;
    assert_eq!(talk.ended(2).await, End::Finished);
    assert_eq!(talk.texts(), ["Yes.", "Yes."]);
}

#[tokio::test]
async fn a_message_about_a_case_that_the_window_does_not_show_is_not_sent() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    program.ask(NEXT, json!({})).await;
    std::fs::write(&talk.case, "name: other\n").unwrap();
    let why = talk.talk.send_about("Freeze it".into(), START.into()).await;
    assert!(why.unwrap_err().contains("changed outside Studio"));
    assert!(!talk.talk.is_working());
    let sent = talk.talk.send_about("Freeze it".into(), talk.text()).await;
    sent.unwrap();
    assert!(program.ask(NEXT, json!({})).await.0.ends_with("Freeze it"));
}

#[tokio::test]
async fn the_newest_wait_gets_the_message() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "claude-code").await;
    let old = program.call(NEXT, json!({})).await;
    talk.connected().await;
    // The user asks in the terminal while the program still waits in the background.
    assert!(!program.ask("case_check", json!({})).await.1);
    let new = program.call(NEXT, json!({"answer": "Checked."})).await;
    assert!(program.said(old).await.0.contains("newer call"));
    assert_eq!(talk.ended(1).await, End::Finished);
    talk.send("hello").await;
    assert!(program.said(new).await.0.ends_with("hello"));
}

#[tokio::test]
async fn a_card_outlives_the_patience_of_a_program() {
    for yes in [true, false] {
        for is_in_between in [true, false] {
            let room = Room::new();
            let (_reception, talk) = room.open(quick());
            let program = Program::start(&room, "codex").await;
            let change = talk.patch("two");
            // More often than the gate lets the same call pass.
            for _ in 0..4 {
                let (text, is_error) = program.ask("case_patch", change.clone()).await;
                assert!(!is_error && text.contains("has not decided yet"), "{text}");
            }
            let card = talk.card().await;
            if is_in_between {
                assert!(talk.talk.gate.answer(&card, yes));
                until("the click", || (!talk.talk.gate.is_asking()).then_some(())).await;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let again = program.call("case_patch", change.clone()).await;
            if !is_in_between {
                tokio::time::sleep(Duration::from_millis(100)).await;
                assert!(talk.talk.gate.answer(&card, yes));
            }
            let (text, is_error) = program.said(again).await;
            assert_eq!(is_error, !yes, "{text}");
            assert_eq!(text.contains("said no"), !yes, "{text}");
            // Once more is a new question, about a version that is gone or after a no.
            assert!(program.ask("case_patch", change).await.1);
            let writes = usize::from(yes);
            assert_eq!(talk.reached("case_patch"), writes);
            assert_eq!((talk.cards().len(), talk.outcomes().len()), (1, writes));
            assert!(talk.ends().is_empty());
        }
    }
}

#[tokio::test]
async fn a_cancelled_call_leaves_its_card_until_another_one_needs_the_place() {
    let room = Room::new();
    let (_reception, talk) = room.open(patient());
    let program = Program::start(&room, "claude-code").await;
    let change = talk.patch("two");
    let id = program.call("case_patch", change.clone()).await;
    let card = talk.card().await;
    program.cancel(id).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(talk.card().await, card, "the card stays");
    let again = program.call("case_patch", change.clone()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(talk.cards().len(), 1);
    program.cancel(again).await;
    // The agent has thought of something else.
    let other = program.call("case_patch", talk.patch("three")).await;
    until("another card", || (talk.cards().len() == 2).then_some(())).await;
    assert_eq!(talk.closed(), [Closed::Void]);
    assert!(!talk.talk.gate.answer(&card, true));
    assert!(talk.talk.gate.answer(&talk.card().await, true));
    assert!(!program.said(other).await.1);
    assert_eq!(talk.reached("case_patch"), 1);
    assert!(talk.text().ends_with("# three\n"));
}

#[tokio::test]
async fn a_change_of_which_the_program_did_not_hear_is_told_with_the_next_message() {
    let room = Room::new();
    let (_reception, talk) = room.open(patient());
    let program = Program::start(&room, "codex").await;
    let id = program.call("case_patch", talk.patch("two")).await;
    let card = talk.card().await;
    program.cancel(id).await;
    talk.talk.gate.answer(&card, true);
    until("the change", || talk.outcomes().pop()).await;
    // It is reminded once, and goes on without having listened.
    let (text, _) = program.ask(NEXT, json!({"answer": "Please click."})).await;
    assert!(text.contains("have not heard the outcome"), "{text}");
    assert!(talk.texts().is_empty());
    program.ask(NEXT, json!({"answer": "Please click."})).await;
    assert_eq!(talk.ended(1).await, End::Finished);
    talk.send("And now?").await;
    let (text, _) = program.ask(NEXT, json!({})).await;
    assert!(
        text.contains("the case was changed since your last answer"),
        "{text}"
    );
}

#[tokio::test]
async fn an_answer_does_not_close_an_open_card() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    program.ask("case_patch", talk.patch("two")).await;
    let card = talk.card().await;
    let (text, _) = program
        .ask(NEXT, json!({"answer": "Please click Allow."}))
        .await;
    assert!(
        text.contains("still waits for the user's decision"),
        "{text}"
    );
    assert_eq!(talk.card().await, card);
    let waiting = program
        .call(NEXT, json!({"answer": "Please click Allow."}))
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    talk.talk.gate.answer(&card, true);
    assert!(program
        .said(waiting)
        .await
        .0
        .contains("Make the same request again"));
    assert!(talk.ends().is_empty());
}

#[tokio::test]
async fn a_lost_connection_closes_the_card_and_gives_the_case_back() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "claude-code").await;
    program.call("case_patch", talk.patch("two")).await;
    let card = talk.card().await;
    drop(program);
    assert_eq!(talk.ended(1).await, End::ConnectionLost);
    assert_eq!(talk.closed(), [Closed::Void]);
    assert!(!talk.talk.gate.answer(&card, true));
    assert_eq!(
        (talk.text().as_str(), talk.reached("case_patch")),
        (START, 0)
    );
    assert_eq!(talk.links().last().unwrap().0, LinkState::Lost);
    // A message that nobody took comes back to the user.
    let program = Program::start(&room, "claude-code").await;
    program.ask("apps_list", json!({})).await;
    talk.talk.take_over().unwrap();
    talk.ended(2).await;
    talk.send("Are you there?").await;
    program.leave().await;
    assert_eq!(talk.ended(3).await, End::ConnectionLost);
    let back = talk.find(|item| match item {
        News::Own(Own::NotTaken { text }) => Some(text.clone()),
        _ => None,
    });
    assert_eq!(back, ["Are you there?"]);
}

#[tokio::test]
async fn after_a_stop_only_the_user_lets_the_program_go_on() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "claude-code").await;
    let change = program.call("case_patch", talk.patch("two")).await;
    talk.card().await;
    talk.talk.stop().await;
    let (text, is_error) = program.said(change).await;
    assert!(
        is_error && text.contains("The user has stopped this"),
        "{text}"
    );
    assert_eq!(talk.ended(1).await, End::StoppedByUser);
    assert!(talk.links().last().unwrap().2, "the window hears of it");
    for _ in 0..3 {
        let (text, is_error) = program.ask("case_check", json!({})).await;
        assert!(
            is_error && text.contains("The user has stopped this"),
            "{text}"
        );
    }
    assert_eq!(talk.ends().len(), 1);
    talk.talk.let_go_on().unwrap();
    assert!(!program.ask("case_check", json!({})).await.1);
    talk.talk.stop().await;
    talk.ended(2).await;
    talk.send("Go on").await;
    assert!(program.ask(NEXT, json!({})).await.0.ends_with("Go on"));
    assert!(!program.ask("case_check", json!({})).await.1);
}

#[tokio::test]
async fn the_limits_of_a_turn_hold_for_requests_from_the_terminal() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    for _ in 0..2 {
        assert!(!program.ask("apps_list", json!({})).await.1);
    }
    assert!(program.ask("apps_list", json!({})).await.1);
    assert_eq!(talk.ended(1).await, End::Repeated);
    let (text, is_error) = program.ask("case_check", json!({})).await;
    assert!(is_error && text.contains("asked for three times"), "{text}");
    talk.talk.let_go_on().unwrap();
    for value in ["x", "y", "z"] {
        let id = program.call("case_patch", talk.patch(value)).await;
        talk.talk.gate.answer(&talk.card().await, false);
        assert!(program.said(id).await.1);
    }
    assert_eq!(talk.ended(2).await, End::TooManyRefused);
    assert!(program.ask("case_check", json!({})).await.1);
    assert_eq!((talk.text().as_str(), talk.cards().len()), (START, 3));
}

#[tokio::test]
async fn a_case_that_is_changed_outside_ends_the_turn_and_can_be_used_again() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "claude-code").await;
    let change = program.call("case_patch", talk.patch("two")).await;
    talk.card().await;
    std::fs::write(&talk.case, "name: mine\n").unwrap();
    let (text, is_error) = program.said(change).await;
    assert!(
        is_error && text.contains("not by a call that the user allowed"),
        "{text}"
    );
    assert_eq!(talk.ended(1).await, End::ChangedOutside);
    assert_eq!(talk.text(), "name: mine\n");
    let (text, _) = program.ask("case_check", json!({})).await;
    assert!(
        text.contains("allows requests from the terminal again"),
        "{text}"
    );
    talk.send("I did that. Go on").await;
    assert!(program.ask(NEXT, json!({})).await.0.ends_with("Go on"));
    let change = program.call("case_patch", talk.patch("two")).await;
    talk.talk.gate.answer(&talk.card().await, true);
    assert!(!program.said(change).await.1);
    assert_eq!(talk.text(), "name: mine\n# two\n");
    // The program writes the file itself, and says that all is well.
    std::fs::write(&talk.case, "name: sneaked\n").unwrap();
    program.call(NEXT, json!({"answer": "Done."})).await;
    assert_eq!(talk.ended(2).await, End::ChangedOutside);
}

#[tokio::test]
async fn a_silent_program_gives_the_case_back() {
    let room = Room::new();
    let silence = Duration::from_millis(500);
    let (_reception, talk) = room.open(Limits {
        silence,
        ..patient()
    });
    let program = Program::start(&room, "codex").await;
    program.ask("case_check", json!({})).await;
    assert_eq!(talk.ended(1).await, End::Silent);
    // Its answer is still shown, and it can go on by itself.
    program.ask(NEXT, json!({"answer": "It took long."})).await;
    assert_eq!(talk.texts(), ["It took long."]);
    // A message waits for as long as the user lets it.
    talk.send("first").await;
    tokio::time::sleep(silence * 2).await;
    assert_eq!(talk.ends().len(), 1);
    assert!(program.ask(NEXT, json!({})).await.0.ends_with("first"));
    // A card for which nobody asks does not stay for ever.
    let id = program.call("case_patch", talk.patch("two")).await;
    talk.card().await;
    program.cancel(id).await;
    assert_eq!(talk.ended(2).await, End::Silent);
    assert_eq!(
        (talk.closed(), talk.text().as_str()),
        (vec![Closed::Void], START)
    );
    assert!(!program.ask("case_check", json!({})).await.1);
}

#[tokio::test]
async fn a_message_takes_the_place_of_a_request_from_the_terminal() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "claude-code").await;
    let change = program.call("case_patch", talk.patch("two")).await;
    talk.card().await;
    talk.talk.take_over().unwrap();
    assert_eq!(talk.ended(1).await, End::Finished);
    talk.send("Use three instead").await;
    let (text, is_error) = program.said(change).await;
    assert!(is_error && text.contains(NEXT), "{text}");
    assert!(program
        .ask(NEXT, json!({}))
        .await
        .0
        .ends_with("Use three instead"));
    assert_eq!(talk.reached("case_patch"), 0);
    // A turn with a message is ended by an answer or a stop, not by this.
    talk.talk.take_over().unwrap();
    assert!(!program.ask("case_check", json!({})).await.1);
}

#[tokio::test]
async fn a_program_that_wants_it_hears_that_a_call_still_waits() {
    let room = Room::new();
    let (_reception, talk) = room.open(patient());
    let program = Program::start(&room, "codex").await;
    let mut params = json!({"name": NEXT, "_meta": {"progressToken": "p"}});
    let id = program.request("tools/call", params.clone()).await;
    program.said(id).await;
    params["name"] = json!("case_patch");
    params["arguments"] = talk.patch("two");
    let id = program.request("tools/call", params).await;
    program.said(id).await;
    let heard = program.heard.lock().unwrap();
    let signs = heard
        .iter()
        .filter(|one| one["method"] == "notifications/progress");
    let signs: Vec<&Value> = signs.map(|one| &one["params"]).collect();
    assert!(signs.iter().all(|one| one["progressToken"] == "p"));
    for text in [
        "Waiting for a message of the user",
        "Waiting for the user's decision",
    ] {
        let of_one = signs.iter().filter(|one| one["message"] == text);
        let counts: Vec<u64> = of_one
            .map(|one| one["progress"].as_u64().unwrap())
            .collect();
        assert!(counts.len() > 2 && counts.is_sorted(), "{text}: {counts:?}");
    }
}

#[tokio::test]
async fn another_case_needs_another_connection() {
    let room = Room::new();
    let (reception, first) = room.open(quick());
    let program = Program::start(&room, "claude-code").await;
    let waiting = program.call(NEXT, json!({})).await;
    first.connected().await;
    reception.lead_to(None);
    first.talk.close().await;
    assert!(program.said(waiting).await.0.contains(SAID_NO_CASE));
    assert!(program
        .ask("case_check", json!({}))
        .await
        .0
        .contains(SAID_NO_CASE));
    let second = room.talk("b.yaml", quick(), Writer::none());
    reception.lead_to(Some(second.talk.clone()));
    let (text, _) = program.ask("case_check", json!({})).await;
    assert!(
        text.contains("b.yaml") && text.contains("About this case"),
        "{text}"
    );
    // The case before cannot be changed from here.
    let mut change = second.patch("two");
    change["path"] = json!("a.yaml");
    assert!(program.ask("case_patch", change).await.1);
    assert!(second.cards().is_empty());
}

#[tokio::test]
async fn what_a_crash_left_and_wrong_rights_are_told_apart() {
    use std::os::unix::fs::PermissionsExt;
    let room = Room::new();
    let program = Program::start(&room, "codex").await;
    let rights = |mode| {
        let rights = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&room.address, rights).unwrap();
    };
    std::fs::create_dir(&room.address).unwrap();
    rights(0o700);
    drop(std::os::unix::net::UnixListener::bind(room.address.join("agent")).unwrap());
    assert!(program.ask(NEXT, json!({})).await.0.contains(SAID_NO_CASE));
    let (_reception, _talk) = room.open(quick());
    assert!(!program.ask("case_check", json!({})).await.1);
    rights(0o755);
    let other = Program::start(&room, "codex").await;
    let (text, is_error) = other.ask(NEXT, json!({})).await;
    assert!(is_error && text.contains("chmod 700"), "{text}");
}

#[tokio::test]
async fn a_case_that_the_window_does_not_show_yet_begins_no_turn() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    *talk.shown.lock().unwrap() = Some(START.into());
    std::fs::write(&talk.case, "name: other\n").unwrap();
    let (text, is_error) = program.ask("case_patch", talk.patch("two")).await;
    assert!(
        is_error && text.contains("changed outside Studio"),
        "{text}"
    );
    assert!(talk.cards().is_empty() && !talk.talk.is_working());
    // The window has looked at the file.
    *talk.shown.lock().unwrap() = None;
    let change = program.call("case_patch", talk.patch("two")).await;
    talk.talk.gate.answer(&talk.card().await, true);
    assert!(!program.said(change).await.1);
}

#[tokio::test]
async fn an_earlier_conversation_is_told_only_with_a_message() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    talk.talk.go_on_from("(Studio: An earlier record.)".into());
    let first = Program::start(&room, "codex").await;
    let mut texts = vec![first.ask("case_check", json!({})).await.0];
    talk.talk.stop().await;
    talk.ended(1).await;
    first.leave().await;
    let second = Program::start(&room, "copilot").await;
    for _ in 0..2 {
        texts.push(second.ask(NEXT, json!({})).await.0);
    }
    assert!(
        texts
            .iter()
            .all(|text| !text.contains("An earlier record.")),
        "{texts:?}"
    );
    talk.send("Go on").await;
    let (text, _) = second.ask(NEXT, json!({})).await;
    assert!(
        text.contains("An earlier record.") && text.ends_with("Go on"),
        "{text}"
    );
    second
        .ask(NEXT, json!({"answer": "Done.", "message": 2}))
        .await;
    talk.send("And now").await;
    let (text, _) = second.ask(NEXT, json!({})).await;
    assert!(!text.contains("An earlier record."), "{text}");
}

#[tokio::test]
async fn the_limits_go_on_until_the_user_does_something() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    let refuse = |value: &'static str| {
        let (talk, program) = (&talk, &program);
        async move {
            let id = program.call("case_patch", talk.patch(value)).await;
            talk.talk.gate.answer(&talk.card().await, false);
            assert!(program.said(id).await.1);
        }
    };
    // It ends its own turn before the third refusal.
    refuse("a").await;
    refuse("b").await;
    program.ask(NEXT, json!({})).await;
    assert_eq!(talk.ended(1).await, End::Finished);
    refuse("c").await;
    assert_eq!(talk.ended(2).await, End::TooManyRefused);
    // A leave, a message and a yes are signs of the user.
    talk.talk.let_go_on().unwrap();
    refuse("d").await;
    refuse("e").await;
    let id = program.call("case_patch", talk.patch("f")).await;
    talk.talk.gate.answer(&talk.card().await, true);
    assert!(!program.said(id).await.1);
    program.ask(NEXT, json!({})).await;
    assert_eq!(talk.ended(3).await, End::Finished);
    refuse("g").await;
    refuse("h").await;
    program.ask(NEXT, json!({})).await;
    assert_eq!(talk.ended(4).await, End::Finished);
    talk.send("Go on").await;
    program.ask(NEXT, json!({})).await;
    refuse("i").await;
    refuse("j").await;
    program.ask(NEXT, json!({"answer": "Sorry."})).await;
    assert_eq!(talk.ended(5).await, End::Finished);
    // Looking at the case at the start of each question is no loop.
    talk.send("Go on").await;
    program.ask(NEXT, json!({})).await;
    program
        .ask(NEXT, json!({"answer": "Yes?", "message": 6}))
        .await;
    for turn in 7..12 {
        assert!(!program.ask("case_check", json!({})).await.1);
        program.ask(NEXT, json!({})).await;
        assert_eq!(talk.ended(turn).await, End::Finished);
    }
}

#[tokio::test]
async fn the_same_short_answer_twice_is_two_answers() {
    let room = Room::new();
    let (_reception, talk) = room.open(quick());
    let program = Program::start(&room, "codex").await;
    program.ask(NEXT, json!({})).await;
    for turn in 1..3 {
        talk.send("Is it so?").await;
        program.ask(NEXT, json!({})).await;
        // Without the number, the question comes once more and the second answer counts.
        let (text, _) = program.ask(NEXT, json!({"answer": "Yes."})).await;
        assert!(text.contains("the same message again"), "{text}");
        program.ask(NEXT, json!({"answer": "Yes."})).await;
        assert_eq!(talk.ended(turn).await, End::Finished);
    }
    for turn in 3..5 {
        talk.send("Is it so?").await;
        program.ask(NEXT, json!({})).await;
        program
            .ask(NEXT, json!({"answer": "Yes.", "message": turn}))
            .await;
        assert_eq!(talk.ended(turn).await, End::Finished);
    }
    assert_eq!(talk.texts(), ["Yes."; 4]);
}

/// Try a real program, with a script in the place of the panel. Close Studio first: this takes its
/// address. Each line of the script is an order:
///
/// `connected` (wait until a program is connected), `message TEXT`, `yes`, `no` (the next card),
/// `answer` (wait for the end of the turn), `stop`, `allow` (requests from the terminal again),
/// `outside` (change the file as another program would), `wait SECONDS`.
///
/// ```text
/// NW_SCRIPT=script.txt cargo test --test agent_terminal -- --ignored --nocapture real_program
/// ```
///
/// Without a script the orders are read from the keyboard. With `NW_CASE_TOOLS` (the program
/// `numerixweave-capabilities`) and `NW_CASE` a copy of a real case is used.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a program in a terminal, and somebody who starts it"]
async fn try_a_real_program() {
    use numerixweave_studio_lib::agent::address;
    let mut room = Room::new();
    room.address = address::folder();
    let (cases, settings) = (room.root.join("cases"), room.root.join("settings"));
    if let Ok(case) = std::env::var("NW_CASE") {
        std::fs::copy(case, cases.join("a.yaml")).unwrap();
    }
    let real = std::env::var("NW_CASE_TOOLS").ok();
    let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub_case_tools.py");
    let tools = CaseTools::new(Launch {
        arguments: match &real {
            Some(_) => vec!["mcp".into()],
            None => vec![stub.into(), "--log".into(), room.root.join("log").into()],
        },
        program: real.map_or("python3".into(), PathBuf::from),
        folder: cases.clone(),
        start_in: None,
        readable: vec![],
        settings,
        limit: Duration::from_secs(600),
    });
    let news = Arc::new(Mutex::new(Vec::new()));
    let heard = news.clone();
    let (ask, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let tell = move |item: News| {
        println!("  {}", serde_json::to_string(&item).unwrap());
        if let News::Own(Own::Asked { id }) = item {
            let _ = ask.send(id);
        }
        heard.lock().unwrap().push(item);
    };
    let agent = Agent::Terminal(Terminal::new(Limits::default()));
    let case = cases.join("a.yaml");
    let talk = Conversation::start(new_id(), &case, agent, tools, Writer::none(), tell).unwrap();
    let (own, file) = (talk.clone(), case.clone());
    tokio::spawn(async move {
        while let Some(id) = asked.recv().await {
            let shown = std::fs::read_to_string(&file).unwrap();
            own.admit(id, Admission::Yes, shown).unwrap();
        }
    });
    let reception = room.reception();
    reception.lead_to(Some(talk.clone()));
    println!(
        "Add this server to the program, start the program, and tell it: Work with me in \
         NumerixWeave Studio.\n  nw-studio -- {} --agent-relay\nThe case is {}.",
        env!("CARGO_BIN_EXE_numerixweave-studio"),
        case.display()
    );
    let (order, mut orders) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || match std::env::var("NW_SCRIPT") {
        Ok(script) => {
            for line in std::fs::read_to_string(script).unwrap().lines() {
                let _ = order.send(line.into());
            }
        }
        Err(_) => {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                let _ = order.send(line);
            }
        }
    });
    let pause = || tokio::time::sleep(Duration::from_millis(100));
    while let Some(line) = orders.recv().await {
        let (order, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        println!("> {line}");
        match order {
            "" => {}
            "connected" => loop {
                let is_there = |item: &News| match item {
                    News::Own(Own::Link(link)) => Some(link.state == LinkState::Connected),
                    _ => None,
                };
                if news.lock().unwrap().iter().filter_map(is_there).next_back() == Some(true) {
                    break;
                }
                pause().await;
            },
            "message" => {
                if let Err(why) = talk.send(rest.into()).await {
                    println!("  not sent: {why}");
                }
            }
            "yes" | "no" => loop {
                let card = news
                    .lock()
                    .unwrap()
                    .iter()
                    .rev()
                    .find_map(|item| match item {
                        News::Gate(Event::Card(card)) => Some(card.id.clone()),
                        _ => None,
                    });
                if card.is_some_and(|card| talk.gate.answer(&card, order == "yes")) {
                    break;
                }
                pause().await;
            },
            "answer" => {
                while talk.is_working() {
                    pause().await;
                }
            }
            "stop" => talk.stop().await,
            "allow" => talk.let_go_on().unwrap(),
            "outside" => {
                let text = std::fs::read_to_string(&case).unwrap();
                std::fs::write(&case, text + "# from outside\n").unwrap();
            }
            "wait" => {
                let seconds = rest.parse().unwrap_or(1.0);
                tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
            }
            _ => println!("  There is no such order."),
        }
    }
    talk.close().await;
    println!(
        "The case is now:\n{}",
        std::fs::read_to_string(&case).unwrap()
    );
}
