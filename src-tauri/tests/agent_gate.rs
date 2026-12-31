//! The gate between an agent and the case tools, against agents and case tools that misbehave.
//!
//! What counts is what reached the case tools and what is in the case file, not what was answered.

#![cfg(unix)]

use numerixweave_studio_lib::agent::door;
use numerixweave_studio_lib::agent::gate::{Card, Closed, End, Event, Gate, Outcome};
use numerixweave_studio_lib::agent::tools::{Answer, CaseTools, Launch, Offer};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::watch;
use tokio::task::JoinHandle;

const START: &str = "name: a\ninput: mesh.inp\nvalue: 1\n";

struct Desk {
    _folder: tempfile::TempDir,
    root: PathBuf,
    case: PathBuf,
    gate: Arc<Gate>,
    events: Arc<Mutex<Vec<Event>>>,
}

impl Desk {
    fn new() -> Self {
        Self::with_limit(Duration::from_secs(20))
    }

    fn with_limit(limit: Duration) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let cases = root.join("cases");
        std::fs::create_dir(&cases).unwrap();
        let case = cases.join("a.yaml");
        std::fs::write(&case, START).unwrap();
        std::fs::write(cases.join("mesh.inp"), "mesh").unwrap();
        std::fs::write(cases.join("secret.txt"), "secret").unwrap();
        let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub_case_tools.py");
        let tools = CaseTools::new(Launch {
            program: "python3".into(),
            arguments: vec![stub.into(), "--log".into(), root.join("log").into()],
            folder: cases,
            start_in: None,
            readable: vec![],
            settings: root.join("settings"),
            limit,
        });
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let gate = Gate::new(&case, tools, move |event| seen.lock().unwrap().push(event)).unwrap();
        Self {
            _folder: folder,
            root,
            case,
            gate,
            events,
        }
    }

    fn gate_with(&self, show: impl Fn(Event) + Send + Sync + 'static) -> Arc<Gate> {
        let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub_case_tools.py");
        let tools = CaseTools::new(Launch {
            program: "python3".into(),
            arguments: vec![stub.into(), "--log".into(), self.root.join("log").into()],
            folder: self.case.parent().unwrap().to_path_buf(),
            start_in: None,
            readable: vec![],
            settings: self.root.join("settings"),
            limit: Duration::from_secs(20),
        });
        Gate::new(&self.case, tools, show).unwrap()
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.case).unwrap()
    }

    fn reached(&self, call: &str) -> usize {
        let log = std::fs::read_to_string(self.root.join("log")).unwrap_or_default();
        log.lines().filter(|line| *line == call).count()
    }

    fn sha256(&self) -> String {
        use sha2::Digest;
        let digest = sha2::Sha256::digest(self.text());
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn patch(&self, value: &str) -> Value {
        json!({"path": "a.yaml", "sha256": self.sha256(),
               "patch": [{"op": "replace", "path": "/value", "value": value}]})
    }

    /// Call in a task, as the connection does. Dropping the sender does not cancel.
    fn call(&self, name: &str, arguments: Value) -> (JoinHandle<Answer>, watch::Sender<bool>) {
        let (cancel, cancelled) = watch::channel(false);
        let (gate, name) = (self.gate.clone(), name.to_string());
        let task = tokio::spawn(async move { gate.call(&name, Some(&arguments), cancelled).await });
        (task, cancel)
    }

    async fn ask(&self, name: &str, arguments: Value) -> Answer {
        let (task, _cancel) = self.call(name, arguments);
        task.await.unwrap()
    }

    /// The card that is open now.
    async fn card(&self) -> Card {
        for _ in 0..500 {
            let open = {
                let events = self.events.lock().unwrap();
                let closed = |id: &str| {
                    events
                        .iter()
                        .any(|event| matches!(event, Event::CardClosed { id: it, .. } if it == id))
                };
                events.iter().rev().find_map(|event| match event {
                    Event::Card(card) if !closed(&card.id) => Some(card.clone()),
                    _ => None,
                })
            };
            if let Some(card) = open {
                return card;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no card: {:?}", self.events.lock().unwrap());
    }

    fn cards(&self) -> usize {
        let events = self.events.lock().unwrap();
        events
            .iter()
            .filter(|event| matches!(event, Event::Card(_)))
            .count()
    }

    async fn allow(&self, name: &str, arguments: Value) -> Answer {
        let (task, _cancel) = self.call(name, arguments);
        let card = self.card().await;
        assert!(self.gate.answer(&card.id, true));
        task.await.unwrap()
    }

    async fn refuse(&self, name: &str, arguments: Value) -> Answer {
        let (task, _cancel) = self.call(name, arguments);
        let card = self.card().await;
        assert!(self.gate.answer(&card.id, false));
        task.await.unwrap()
    }

    fn outcomes(&self) -> Vec<Outcome> {
        let events = self.events.lock().unwrap();
        events
            .iter()
            .filter_map(|event| match event {
                Event::Outcome { outcome, .. } => Some(*outcome),
                _ => None,
            })
            .collect()
    }

    fn ends(&self) -> Vec<End> {
        let events = self.events.lock().unwrap();
        events
            .iter()
            .filter_map(|event| match event {
                Event::TurnEnded { end, .. } => Some(*end),
                _ => None,
            })
            .collect()
    }
}

#[tokio::test]
async fn a_change_is_made_once_and_only_after_a_yes() {
    let desk = Desk::new();
    assert!(desk.ask("case_patch", desk.patch("x")).await.is_error);
    let turn = desk.gate.begin(None).await.unwrap();
    let (task, _cancel) = desk.call("case_patch", desk.patch("two"));
    let card = desk.card().await;
    assert_eq!(card.file, desk.case);
    assert_eq!(card.arguments["patch"][0]["value"], "two");
    assert_eq!(
        (desk.text().as_str(), desk.reached("case_patch")),
        (START, 0)
    );
    assert!(!desk.gate.answer("another", true));
    assert!(desk.gate.answer(&card.id, true));
    assert!(!desk.gate.answer(&card.id, true), "a second click");
    assert!(!task.await.unwrap().is_error);
    assert!(desk.text().ends_with("# two\n"));
    assert_eq!(desk.reached("case_patch"), 1);
    assert_eq!(desk.outcomes(), [Outcome::Written]);
    desk.gate.end(turn, End::Finished).await;
    assert_eq!(desk.ends(), [End::Finished]);
    assert_eq!(desk.gate.text_before().as_deref(), Ok(START));
}

#[tokio::test]
async fn after_a_no_the_same_question_makes_no_new_card_and_three_end_the_turn() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    assert!(desk.refuse("case_patch", desk.patch("x")).await.is_error);
    assert!(desk.ask("case_patch", desk.patch("x")).await.is_error);
    assert_eq!(desk.cards(), 1);
    assert!(desk.refuse("case_patch", desk.patch("y")).await.is_error);
    assert_eq!(desk.ends(), [End::TooManyRefused]);
    assert!(desk.ask("apps_list", json!({})).await.is_error);
    assert_eq!(
        (desk.reached("case_patch"), desk.reached("apps_list")),
        (0, 0)
    );
    assert_eq!(desk.text(), START);
}

#[tokio::test]
async fn an_agent_that_repeats_itself_is_stopped() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    for _ in 0..2 {
        assert!(!desk.ask("apps_list", json!({})).await.is_error);
    }
    assert!(desk.ask("apps_list", json!({})).await.is_error);
    assert_eq!(desk.ends(), [End::Repeated]);
    assert_eq!(desk.reached("apps_list"), 2);
}

#[tokio::test]
async fn a_card_ends_with_the_stop_with_the_agent_and_with_a_change_from_outside() {
    let desk = Desk::new();
    let turn = desk.gate.begin(None).await.unwrap();
    let (task, _cancel) = desk.call("case_patch", desk.patch("stop"));
    let card = desk.card().await;
    desk.gate.end(turn, End::StoppedByUser).await;
    assert!(task.await.unwrap().is_error);
    assert!(!desk.gate.answer(&card.id, true));

    desk.gate.begin(None).await.unwrap();
    let (task, cancel) = desk.call("case_patch", desk.patch("cancel"));
    let card = desk.card().await;
    cancel.send_replace(true);
    assert!(task.await.unwrap().is_error);
    assert!(!desk.gate.answer(&card.id, true));

    let (task, _cancel) = desk.call("case_patch", desk.patch("outside"));
    let card = desk.card().await;
    std::fs::write(&desk.case, "name: mine\n").unwrap();
    assert!(task.await.unwrap().is_error);
    assert!(!desk.gate.answer(&card.id, true));

    assert_eq!(desk.ends(), [End::StoppedByUser, End::ChangedOutside]);
    assert_eq!(desk.reached("case_patch"), 0);
    assert_eq!(desk.text(), "name: mine\n");
    let events = desk.events.lock().unwrap();
    let closed = events.iter().filter(|event| {
        matches!(
            event,
            Event::CardClosed {
                how: Closed::Void,
                ..
            }
        )
    });
    assert_eq!(closed.count(), 3);
}

#[tokio::test]
async fn a_yes_just_after_a_change_from_outside_writes_nothing() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    let (task, _cancel) = desk.call("case_patch", desk.patch("x"));
    let card = desk.card().await;
    std::fs::write(&desk.case, "name: mine\n").unwrap();
    desk.gate.answer(&card.id, true);
    assert!(task.await.unwrap().is_error);
    assert_eq!(
        (desk.reached("case_patch"), desk.ends()),
        (0, vec![End::ChangedOutside])
    );
}

#[tokio::test]
async fn an_agent_that_writes_the_file_itself_is_noticed_at_the_end() {
    let desk = Desk::new();
    let turn = desk.gate.begin(None).await.unwrap();
    std::fs::write(&desk.case, "name: sneaked\n").unwrap();
    desk.gate.end(turn, End::Finished).await;
    assert_eq!(desk.ends(), [End::ChangedOutside]);
    assert!(desk.gate.text_before().is_err());
}

#[tokio::test]
async fn an_answer_given_ahead_serves_the_same_call_once_and_in_its_turn_only() {
    let desk = Desk::new();
    let turn = desk.gate.begin(None).await.unwrap();
    let change = desk.patch("two");
    let (gate, asked) = (desk.gate.clone(), change.clone());
    let ahead = tokio::spawn(async move {
        let (_open, cancelled) = watch::channel(false);
        gate.call_ahead("case_patch", Some(&asked), cancelled).await
    });
    let card = desk.card().await;
    assert!(desk.gate.answer(&card.id, true));
    ahead.await.unwrap();
    assert_eq!(desk.reached("case_patch"), 1);
    assert!(!desk.ask("case_patch", change.clone()).await.is_error);
    assert_eq!(desk.reached("case_patch"), 1);
    // The case is another one by now, so the same call once more is out of date.
    assert!(desk.ask("case_patch", change).await.is_error);
    assert_eq!(desk.reached("case_patch"), 1);

    let look = json!({"path": "a.yaml"});
    let (_open, cancelled) = watch::channel(false);
    desk.gate
        .call_ahead("case_check", Some(&look), cancelled)
        .await;
    desk.gate.end(turn, End::Finished).await;
    assert!(desk.ask("case_check", look.clone()).await.is_error);
    desk.gate.begin(None).await.unwrap();
    let before = desk.reached("case_check");
    assert!(!desk.ask("case_check", look).await.is_error);
    assert_eq!(desk.reached("case_check"), before + 1);
}

#[tokio::test]
async fn two_changes_at_once_show_one_card_and_the_second_is_out_of_date() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    let (one, _a) = desk.call("case_patch", desk.patch("one"));
    let first = desk.card().await;
    let (two, _b) = desk.call("case_patch", desk.patch("two"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(desk.cards(), 1);
    assert!(desk.gate.answer(&first.id, true));
    assert!(!one.await.unwrap().is_error);
    // It names the version before the first change, so there is nothing to click.
    let two = tokio::time::timeout(Duration::from_secs(10), two).await;
    assert!(two.unwrap().unwrap().is_error);
    assert_eq!((desk.cards(), desk.reached("case_patch")), (1, 1));
}

#[tokio::test]
async fn the_file_decides_what_became_of_a_change() {
    for (how, outcome) in [
        ("incomplete", Outcome::WrittenNotReady),
        ("not accepted", Outcome::NotWritten),
        ("refuse", Outcome::NotWritten),
        ("die before", Outcome::NotWritten),
        ("die after", Outcome::NotCertain),
        ("deny", Outcome::NotCertain),
    ] {
        let desk = Desk::new();
        desk.gate.begin(None).await.unwrap();
        desk.allow("case_patch", desk.patch(how)).await;
        assert_eq!(desk.outcomes(), [outcome], "{how}");
        assert_eq!(desk.reached("case_patch"), 1, "{how}");
        let ended = outcome == Outcome::NotCertain;
        if ended {
            assert_eq!(desk.gate.text_before().as_deref(), Ok(START), "{how}");
        }
        assert_eq!(desk.ends().len(), usize::from(ended), "{how}");
    }
}

#[tokio::test]
async fn case_tools_that_hang_are_ended_with_everything_they_started() {
    let desk = Desk::with_limit(Duration::from_secs(1));
    desk.gate.begin(None).await.unwrap();
    desk.allow("case_patch", desk.patch("hang after")).await;
    assert_eq!(desk.outcomes(), [Outcome::NotCertain]);
    let log = std::fs::read_to_string(desk.root.join("log")).unwrap();
    let left = || -> Vec<&str> {
        log.lines()
            .filter_map(|line| line.strip_prefix("start ").or(line.strip_prefix("child ")))
            .filter(|id| {
                let alive = std::process::Command::new("ps").args(["-p", id]).output();
                alive.unwrap().status.success()
            })
            .collect()
    };
    // A killed process can stay in the list for a moment. The child would run for a minute.
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while !left().is_empty() && std::time::Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let left = left();
    assert!(left.is_empty(), "{left:?}");
}

#[tokio::test]
async fn a_stop_during_a_write_reports_what_was_written() {
    let desk = Desk::new();
    let turn = desk.gate.begin(None).await.unwrap();
    let (task, _cancel) = desk.call("case_patch", desk.patch("slow"));
    let card = desk.card().await;
    desk.gate.answer(&card.id, true);
    while desk.reached("case_patch") == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    desk.gate.end(turn, End::StoppedByUser).await;
    task.await.unwrap();
    assert_eq!(
        (desk.outcomes(), desk.ends()),
        (vec![Outcome::Written], vec![End::StoppedByUser])
    );
    assert_eq!(desk.gate.text_before().as_deref(), Ok(START));
}

#[tokio::test]
async fn another_file_is_read_only_after_a_yes() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    for free in ["a.yaml", "mesh.inp", "../cases/mesh.inp"] {
        let answer = desk.ask("resource_inspect", json!({"path": free})).await;
        assert!(!answer.is_error, "{free}");
    }
    let secret = json!({"path": "secret.txt"});
    let answer = desk.refuse("resource_inspect", secret.clone()).await;
    assert!(answer.is_error && !answer.text.contains("secret\""));
    assert_eq!(desk.reached("resource_inspect"), 3);

    desk.gate.end(1, End::Finished).await;
    desk.gate.begin(None).await.unwrap();
    assert!(
        !desk
            .allow("resource_inspect", secret.clone())
            .await
            .is_error
    );
    assert!(!desk.ask("resource_inspect", secret).await.is_error);
    assert_eq!(desk.cards(), 2);
}

#[tokio::test]
async fn a_change_that_names_another_file_says_so() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    let (task, _cancel) = desk.call("case_patch", desk.patch("secret.txt"));
    let card = desk.card().await;
    assert_eq!(card.opens, [desk.case.with_file_name("secret.txt")]);
    desk.gate.answer(&card.id, true);
    task.await.unwrap();
    let answer = desk
        .ask("resource_inspect", json!({"path": "secret.txt"}))
        .await;
    assert!(!answer.is_error);
    let (task, cancel) = desk.call("case_patch", desk.patch("mesh.inp"));
    assert!(desk.card().await.opens.is_empty());
    cancel.send_replace(true);
    task.await.unwrap();
}

#[tokio::test]
async fn only_the_open_case_can_be_changed() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    let mut other = desk.patch("x");
    other["path"] = json!("mesh.inp");
    assert!(desk.ask("case_patch", other).await.is_error);
    let outside = json!({"app": "a", "template": "t", "path": "../b.yaml"});
    assert!(desk.ask("case_new", outside).await.is_error);
    assert_eq!((desk.cards(), desk.ends().len()), (0, 0));
    let taken = json!({"app": "a", "template": "t", "path": "a.yaml"});
    assert!(desk.ask("case_new", taken).await.is_error);
    assert_eq!((desk.cards(), desk.ends()), (0, vec![End::TooManyRefused]));
}

#[tokio::test]
async fn new_and_frozen_cases_can_be_read_afterwards() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    let new = json!({"app": "a", "template": "t", "path": "b.yaml"});
    assert!(!desk.allow("case_new", new).await.is_error);
    let freeze = json!({"path": "a.yaml", "sha256": desk.sha256()});
    assert!(!desk.allow("case_freeze", freeze).await.is_error);
    for path in ["b.yaml", "frozen/case-1/experiment.lock.json"] {
        let answer = desk.ask("resource_inspect", json!({"path": path})).await;
        assert!(!answer.is_error, "{path}");
    }
    assert_eq!(
        (desk.cards(), desk.outcomes()),
        (2, vec![Outcome::Written; 2])
    );
}

#[tokio::test]
async fn a_workflow_is_shown_before_it_is_written() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    let ask = |workflow: &str, write| json!({"path": "a.yaml", "sha256": desk.sha256(), "workflow": workflow, "write": write});
    assert!(!desk.ask("case_workflow", ask("w", false)).await.is_error);
    desk.ask("case_workflow", ask("none", true)).await;
    assert_eq!((desk.cards(), desk.reached("case_workflow write")), (0, 0));
    desk.ask("case_workflow", ask("same", true)).await;
    assert_eq!((desk.cards(), desk.reached("case_workflow write")), (0, 0));
    let (task, _cancel) = desk.call("case_workflow", ask("w", true));
    let card = desk.card().await;
    assert_eq!(card.preview.unwrap()["replaced"][0]["path"], "/a");
    desk.gate.answer(&card.id, true);
    task.await.unwrap();
    assert_eq!(desk.reached("case_workflow write"), 1);
    assert_eq!(desk.outcomes(), [Outcome::Written]);
}

#[tokio::test]
async fn studio_switches_on_experimental_options_itself() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    let mut hidden = desk.patch("x");
    hidden["patch"][0]["path"] = json!("/allow_experimental");
    assert!(desk.ask("case_patch", hidden).await.is_error);
    assert_eq!(desk.cards(), 0);
    let call = json!({"path": "a.yaml", "sha256": desk.sha256()});
    let answer = desk.allow("allow_experimental_options", call).await;
    assert_eq!(desk.text(), format!("allow_experimental: true\n{START}"));
    assert_eq!(answer.data().unwrap()["sha256"], desk.sha256().as_str());
    assert_eq!(desk.outcomes(), [Outcome::Written]);
    let mut off = desk.patch("x");
    off["patch"] = json!([{"op": "remove", "path": "/allow_experimental"}]);
    assert!(!desk.allow("case_patch", off).await.is_error);
}

// --- The connection -----------------------------------------------------------------------------

struct Agent {
    lines: tokio::io::Lines<BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
    input: tokio::io::WriteHalf<tokio::io::DuplexStream>,
}

impl Agent {
    fn connect(desk: &Desk) -> Self {
        let (here, there) = tokio::io::duplex(1 << 16);
        let (input, output) = tokio::io::split(there);
        tokio::spawn(door::serve(desk.gate.clone(), input, output));
        let (output, input) = tokio::io::split(here);
        Self {
            lines: BufReader::new(output).lines(),
            input,
        }
    }

    async fn say(&mut self, line: &str) {
        self.input.write_all(line.as_bytes()).await.unwrap();
        self.input.write_all(b"\n").await.unwrap();
    }

    async fn hear(&mut self) -> Value {
        let line = tokio::time::timeout(Duration::from_secs(20), self.lines.next_line());
        serde_json::from_str(&line.await.unwrap().unwrap().unwrap()).unwrap()
    }

    async fn ask(&mut self, message: Value) -> Value {
        self.say(&message.to_string()).await;
        self.hear().await
    }
}

#[tokio::test]
async fn the_connection_answers_what_it_knows_and_nothing_else() {
    let desk = Desk::new();
    let mut agent = Agent::connect(&desk);
    let hello = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
                       "params": {"protocolVersion": "2025-06-18"}});
    let hello = agent.ask(hello).await;
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    let words = hello["result"]["instructions"].as_str().unwrap();
    assert!(words.starts_with("Check first.") && words.contains("allow_experimental_options"));

    let listed = agent
        .ask(json!({"jsonrpc": "2.0", "id": "l", "method": "tools/list"}))
        .await;
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 9, "{names:?}");
    assert!(!names.contains(&"run_start"));

    for (sent, code) in [
        ("not json", -32700),
        ("[]", -32600),
        (r#"{"id": {}, "method": "ping"}"#, -32600),
        (r#"{"id": 1, "method": "resources/read"}"#, -32601),
        (r#"{"id": 1, "method": "tools/call", "params": {}}"#, -32602),
        (
            r#"{"id": 1, "method": "tools/call", "params": {"name": "apps_list", "task": {}}}"#,
            -32602,
        ),
    ] {
        agent.say(sent).await;
        assert_eq!(agent.hear().await["error"]["code"], code, "{sent}");
    }
    // Without a message of the user nothing reaches the tools.
    let call = json!({"id": 5, "method": "tools/call", "params": {"name": "apps_list"}});
    assert_eq!(agent.ask(call).await["result"]["isError"], true);
    assert_eq!(desk.reached("apps_list"), 0);
}

#[tokio::test]
async fn a_request_without_a_greeting_gets_the_longer_form() {
    let desk = Desk::new();
    let mut agent = Agent::connect(&desk);
    let params = json!({"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}});
    let found = agent
        .ask(json!({"id": 1, "method": "server/discover", "params": params}))
        .await;
    assert_eq!(found["result"]["supportedVersions"], json!(["2026-07-28"]));
    assert_eq!(found["result"]["resultType"], "complete");
}

#[tokio::test]
async fn the_agent_can_take_a_call_back_or_leave() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    let mut agent = Agent::connect(&desk);
    let call = |id: u32, value: &str| {
        json!({"id": id, "method": "tools/call",
               "params": {"name": "case_patch", "arguments": desk.patch(value)}})
        .to_string()
    };
    agent.say(&call(1, "one")).await;
    let card = desk.card().await;
    agent
        .say(r#"{"method": "notifications/cancelled", "params": {"requestId": 1}}"#)
        .await;
    assert_eq!(agent.hear().await["result"]["isError"], true);
    assert!(!desk.gate.answer(&card.id, true));

    agent.say(&call(2, "two")).await;
    let card = desk.card().await;
    drop(agent);
    for _ in 0..200 {
        if !desk.gate.answer("another", true)
            && desk
                .events
                .lock()
                .unwrap()
                .iter()
                .any(|event| matches!(event, Event::CardClosed { id, .. } if *id == card.id))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!desk.gate.answer(&card.id, true));
    assert_eq!(desk.reached("case_patch"), 0);
}

#[tokio::test]
async fn an_agent_program_reaches_the_gate_through_the_relay() {
    let desk = Desk::new();
    let door = door::Door::open(desk.gate.clone()).unwrap();
    let (_, arguments) = door.command().unwrap();
    let mut relay = tokio::process::Command::new(env!("CARGO_BIN_EXE_numerixweave-studio"))
        .args(&arguments)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = relay.stdin.take().unwrap();
    input
        .write_all(b"{\"id\": 1, \"method\": \"ping\"}\n")
        .await
        .unwrap();
    drop(input);
    let mut said = String::new();
    let mut output = BufReader::new(relay.stdout.take().unwrap());
    let done = async {
        output.read_line(&mut said).await.unwrap();
        relay.wait().await.unwrap()
    };
    let status = tokio::time::timeout(Duration::from_secs(10), done)
        .await
        .unwrap();
    assert!(status.success());
    let answer: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(answer, json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
}

#[tokio::test]
async fn results_are_read_from_the_selected_run_only() {
    let desk = Desk::new();
    let folder = desk.case.parent().unwrap();
    for run in ["runs/one", "runs/two"] {
        std::fs::create_dir_all(folder.join(run)).unwrap();
        std::fs::write(folder.join(run).join("config.yaml"), "").unwrap();
    }
    desk.gate
        .begin(Some(&folder.join("runs/one")))
        .await
        .unwrap();
    let read = |path: &str| json!({"path": path});
    let one = desk.ask("result_summarize", read("runs/one")).await;
    assert!(!one.is_error);
    // The case tools would look for a run near the case by themselves.
    assert!(desk.ask("result_summarize", read("a.yaml")).await.is_error);
    assert_eq!((desk.cards(), desk.reached("result_summarize")), (0, 1));
    desk.refuse("result_summarize", read("runs/two")).await;
    assert_eq!(desk.reached("result_summarize"), 1);
}

#[tokio::test]
async fn a_card_names_every_file_however_it_is_written() {
    let desk = Desk::new();
    let folder = desk.case.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(folder.join("sub/steps")).unwrap();
    std::fs::write(folder.join("sub/data.npz"), "").unwrap();
    desk.gate.begin(None).await.unwrap();
    for (value, opens) in [
        ("gone/../secret.txt", "secret.txt"),
        ("sub/steps", "sub/steps"),
    ] {
        let (task, cancel) = desk.call("case_patch", desk.patch(value));
        assert_eq!(desk.card().await.opens, [folder.join(opens)], "{value}");
        cancel.send_replace(true);
        task.await.unwrap();
    }
    let new = json!({"app": "a", "template": "t", "path": "sub/n.yaml",
                     "parameters": {"voxels": "data.npz"}});
    let (task, cancel) = desk.call("case_new", new);
    assert_eq!(desk.card().await.opens, [folder.join("sub/data.npz")]);
    cancel.send_replace(true);
    task.await.unwrap();
    let hidden = desk.patch("secret\u{200b}.txt");
    assert!(desk.ask("case_patch", hidden).await.is_error);
    assert_eq!(desk.cards(), 3);
}

#[tokio::test]
async fn a_file_that_came_along_unseen_still_needs_a_yes_in_the_next_turn() {
    let desk = Desk::new();
    let turn = desk.gate.begin(None).await.unwrap();
    desk.allow("case_patch", desk.patch("mesh with include"))
        .await;
    desk.gate.end(turn, End::Finished).await;
    // From now on the check of the case names the file.
    std::fs::write(&desk.case, format!("{START}input: secret.txt\n")).unwrap();
    desk.gate.begin(None).await.unwrap();
    let secret = json!({"path": "secret.txt"});
    desk.allow("resource_inspect", secret.clone()).await;
    assert_eq!(desk.cards(), 2);
    desk.gate.end(turn + 1, End::Finished).await;
    desk.gate.begin(None).await.unwrap();
    assert!(!desk.ask("resource_inspect", secret).await.is_error);
    assert_eq!(desk.cards(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_that_meets_a_cancel_still_has_an_outcome() {
    let mut desk = Desk::new();
    // The window takes its time with every event.
    let seen = desk.events.clone();
    desk.gate = desk.gate_with(move |event| {
        seen.lock().unwrap().push(event);
        std::thread::sleep(Duration::from_millis(20));
    });
    desk.gate.begin(None).await.unwrap();
    let (task, cancel) = desk.call("case_patch", desk.patch("x"));
    let card = desk.card().await;
    let gate = desk.gate.clone();
    let click = tokio::task::spawn_blocking(move || gate.answer(&card.id, true));
    tokio::time::sleep(Duration::from_millis(5)).await;
    cancel.send_replace(true);
    assert!(click.await.unwrap());
    task.await.unwrap();
    assert_eq!(desk.outcomes(), [Outcome::Written]);
}

#[tokio::test]
async fn a_file_outside_the_readable_folders_makes_no_card() {
    let desk = Desk::new();
    std::fs::write(desk.root.join("far.inp"), "").unwrap();
    desk.gate.begin(None).await.unwrap();
    let answer = desk
        .ask("resource_inspect", json!({"path": "../far.inp"}))
        .await;
    assert!(answer.is_error && answer.text.contains("settings"));
    assert_eq!(desk.cards(), 0);
}

#[tokio::test]
async fn a_new_case_that_was_cut_short_is_not_certain() {
    let desk = Desk::new();
    desk.gate.begin(None).await.unwrap();
    let new = |template: &str, path: &str| json!({"app": "a", "template": template, "path": path});
    desk.allow("case_new", new("t", "b.yaml")).await;
    desk.allow("case_new", new("die between", "c.yaml")).await;
    assert_eq!(desk.outcomes(), [Outcome::Written, Outcome::NotCertain]);
    let events = desk.events.lock().unwrap();
    let made = events.iter().find_map(|event| match event {
        Event::Outcome { files, .. } => Some(files.clone()),
        _ => None,
    });
    assert_eq!(made.unwrap(), [desk.case.with_file_name("b.inp")]);
}

#[tokio::test]
async fn nothing_starts_again_after_the_conversation_is_closed() {
    let desk = Desk::new();
    let (gate, other) = (desk.gate.clone(), desk.gate.clone());
    let begin = tokio::spawn(async move { gate.begin(None).await });
    tokio::time::sleep(Duration::from_millis(5)).await;
    other.close().await;
    assert!(begin.await.unwrap().is_err());
    assert!(desk.gate.offer().await.is_err());
    assert!(desk.gate.begin(None).await.is_err());
    let log = std::fs::read_to_string(desk.root.join("log")).unwrap_or_default();
    assert!(log.lines().filter(|line| line.starts_with("start")).count() <= 1);
}

#[tokio::test]
async fn case_tools_that_died_in_between_are_started_again() {
    let desk = Desk::new();
    let turn = desk.gate.begin(None).await.unwrap();
    desk.gate.end(turn, End::Finished).await;
    let log = std::fs::read_to_string(desk.root.join("log")).unwrap();
    let id = log.lines().find_map(|line| line.strip_prefix("start "));
    let kill = std::process::Command::new("kill")
        .args(["-9", id.unwrap()])
        .status();
    assert!(kill.unwrap().success());
    // A busy computer takes a while to end it.
    loop {
        let look = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", id.unwrap()])
            .output();
        let state = String::from_utf8(look.unwrap().stdout).unwrap();
        if state.trim().is_empty() || state.contains('Z') {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    desk.gate.begin(None).await.unwrap();
}

#[tokio::test]
async fn the_window_hears_of_the_card_and_the_change_before_the_end() {
    let desk = Desk::new();
    let turn = desk.gate.begin(None).await.unwrap();
    let (task, _cancel) = desk.call("case_patch", desk.patch("slow"));
    let card = desk.card().await;
    desk.gate.answer(&card.id, true);
    while desk.reached("case_patch") == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    desk.gate.end(turn, End::StoppedByUser).await;
    task.await.unwrap();
    let turn = desk.gate.begin(None).await.unwrap();
    let (task, _cancel) = desk.call("case_patch", desk.patch("x"));
    desk.card().await;
    desk.gate.end(turn, End::StoppedByUser).await;
    task.await.unwrap();
    let events = desk.events.lock().unwrap();
    let order: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            Event::Call { .. } | Event::CallEnded { .. } => None,
            Event::Card(_) => Some("card"),
            Event::CardClosed {
                how: Closed::Yes, ..
            } => Some("yes"),
            Event::CardClosed { .. } => Some("void"),
            Event::Outcome { .. } => Some("outcome"),
            Event::TurnEnded { .. } => Some("end"),
        })
        .collect();
    let expected = ["card", "yes", "outcome", "end", "card", "void", "end"];
    assert_eq!(order, expected);
}

#[tokio::test]
async fn reads_that_still_wait_at_a_stop_are_not_begun() {
    let desk = Desk::new();
    let folder = desk.case.parent().unwrap().to_path_buf();
    let names = ["slow1", "slow2", "slow3", "slow4"];
    let mut text = START.to_string();
    for name in names {
        std::fs::write(folder.join(name), "").unwrap();
        text += &format!("input: {name}\n");
    }
    std::fs::write(&desk.case, text).unwrap();
    let turn = desk.gate.begin(None).await.unwrap();
    let calls = names.map(|name| desk.call("resource_inspect", json!({"path": name})));
    while desk.reached("resource_inspect") == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    desk.gate.end(turn, End::StoppedByUser).await;
    desk.gate.begin(None).await.unwrap();
    for (task, _cancel) in calls {
        assert!(task.await.unwrap().is_error);
    }
    assert_eq!(desk.reached("resource_inspect"), 1);
}

#[tokio::test]
async fn the_examples_of_the_case_tools_can_be_read_after_a_yes() {
    let desk = Desk::new();
    std::fs::create_dir(desk.root.join("examples")).unwrap();
    std::fs::write(desk.root.join("examples/demo.yaml"), "").unwrap();
    desk.gate.begin(None).await.unwrap();
    let demo = json!({"path": "../examples/demo.yaml"});
    assert!(!desk.allow("resource_inspect", demo).await.is_error);
    // That list belongs to this process, not to the user.
    assert!(!desk
        .ask("apps_list", json!({}))
        .await
        .text
        .contains("folder_list"));
}

#[tokio::test]
async fn the_card_for_a_frozen_case_names_all_that_it_opens() {
    let desk = Desk::new();
    let frozen = desk.case.with_file_name("frozen");
    std::fs::create_dir(&frozen).unwrap();
    std::fs::write(frozen.join("experiment.lock.json"), "").unwrap();
    desk.gate.begin(None).await.unwrap();
    let lock = json!({"path": "frozen/experiment.lock.json"});
    let (task, cancel) = desk.call("result_summarize", lock);
    assert_eq!(desk.card().await.opens, [frozen]);
    cancel.send_replace(true);
    task.await.unwrap();
}

#[tokio::test]
async fn an_answer_during_an_uncertain_change_does_not_end_well() {
    let desk = Desk::with_limit(Duration::from_secs(1));
    let turn = desk.gate.begin(None).await.unwrap();
    let (task, _cancel) = desk.call("case_patch", desk.patch("hang after"));
    let card = desk.card().await;
    desk.gate.answer(&card.id, true);
    while desk.reached("case_patch") == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    desk.gate.end(turn, End::Finished).await;
    task.await.unwrap();
    assert_eq!(desk.ends(), [End::NotCertain]);
}

#[tokio::test]
async fn the_mesh_of_the_user_stays_free_after_the_switch_for_experimental_options() {
    let desk = Desk::new();
    std::fs::write(&desk.case, format!("{START}needs: opt-in\n")).unwrap();
    let turn = desk.gate.begin(None).await.unwrap();
    let call = json!({"path": "a.yaml", "sha256": desk.sha256()});
    desk.allow("allow_experimental_options", call).await;
    desk.gate.end(turn, End::Finished).await;
    desk.gate.begin(None).await.unwrap();
    let mesh = json!({"path": "mesh.inp"});
    assert!(!desk.ask("resource_inspect", mesh).await.is_error);
    assert_eq!(desk.cards(), 1);
}

#[tokio::test]
async fn a_conversation_closes_while_the_case_tools_start() {
    let desk = Desk::new();
    std::fs::write(desk.case.with_file_name("start.slowly"), "").unwrap();
    let gate = desk.gate.clone();
    let begin = tokio::spawn(async move { gate.begin(None).await });
    while !desk.root.join("log").exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let close = tokio::time::timeout(Duration::from_secs(4), desk.gate.close());
    close.await.expect("closing does not wait for the start");
    assert!(begin.await.unwrap().is_err());
}

#[tokio::test]
async fn a_stop_also_ends_the_preparation_of_a_turn() {
    let desk = Desk::new();
    let slowly = desk.case.with_file_name("start.slowly");
    std::fs::write(&slowly, "").unwrap();
    let gate = desk.gate.clone();
    let begin = tokio::spawn(async move { gate.begin(None).await });
    while !desk.root.join("log").exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    desk.gate.stop().await;
    let begin = tokio::time::timeout(Duration::from_secs(4), begin).await;
    let why = begin.expect("the start is cut short").unwrap().unwrap_err();
    assert!(why.contains("You stopped this"), "{why}");
    std::fs::remove_file(slowly).unwrap();
    desk.gate.begin(None).await.unwrap();
}

#[tokio::test]
async fn a_card_names_an_input_file_from_the_start_folder() {
    let desk = Desk::new();
    let start = desk.root.join("start");
    std::fs::create_dir_all(start.join("folder")).unwrap();
    std::fs::write(start.join("shared.inp"), "").unwrap();
    let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub_case_tools.py");
    let tools = CaseTools::new(Launch {
        program: "python3".into(),
        arguments: vec![stub.into(), "--log".into(), desk.root.join("log").into()],
        start_in: Some(start.clone()),
        folder: desk.case.parent().unwrap().to_path_buf(),
        readable: vec![],
        settings: desk.root.join("settings"),
        limit: Duration::from_secs(20),
    });
    let (tell, mut cards) = tokio::sync::mpsc::unbounded_channel();
    let gate = Gate::new(&desk.case, tools, move |event| {
        if let Event::Card(card) = event {
            let _ = tell.send(card);
        }
    })
    .unwrap();
    // Case tools that do not know the option look beside the case only, and the agent is told.
    let words = "only beside the case";
    let told = |offer: Offer| offer.instructions.contains(words);
    assert!(!told(gate.offer().await.unwrap()));
    assert!(told(desk.gate.offer().await.unwrap()));
    gate.begin(None).await.unwrap();
    let (_open, cancelled) = watch::channel(false);
    let look = json!({"path": desk.case});
    let check = gate.call("case_check", Some(&look), cancelled).await;
    let sha256 = check.data().unwrap()["sha256"].clone();
    let patch = json!({"path": desk.case, "sha256": sha256, "patch": [
        {"op": "add", "path": "/mesh", "value": "shared.inp"},
        {"op": "add", "path": "/name", "value": "folder"},
    ]});
    let own = gate.clone();
    let call = tokio::spawn(async move {
        let (_cancel, cancelled) = watch::channel(false);
        own.call("case_patch", Some(&patch), cancelled).await
    });
    let card = cards.recv().await.unwrap();
    assert_eq!(card.opens, [start.join("shared.inp")]);
    gate.close().await;
    call.await.unwrap();
}

/// Run with the case tools of a NumerixWeave environment and a case of one of its applications:
/// `NW_CASE_TOOLS=<numerixweave-capabilities> NW_CASE=<case.yaml> cargo test -- --ignored real`
#[tokio::test]
#[ignore = "needs an installed NumerixWeave"]
async fn a_bad_change_shows_as_bad_with_the_real_case_tools() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("cases")).unwrap();
    let case = root.join("cases/a.yaml");
    std::fs::copy(std::env::var("NW_CASE").unwrap(), &case).unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let tools = CaseTools::new(Launch {
        program: std::env::var("NW_CASE_TOOLS").unwrap().into(),
        arguments: vec!["mcp".into()],
        folder: root.join("cases"),
        start_in: None,
        readable: vec![],
        settings: root.join("settings"),
        limit: Duration::from_secs(120),
    });
    let gate = Gate::new(&case, tools, move |event| seen.lock().unwrap().push(event)).unwrap();
    let desk = Desk {
        _folder: folder,
        root,
        case,
        gate,
        events,
    };
    assert_eq!(desk.gate.offer().await.unwrap().tools.len(), 10);
    desk.gate.begin(None).await.unwrap();
    let patch = |desk: &Desk, step: Value| json!({"path": "a.yaml", "sha256": desk.sha256(), "patch": [step]});
    let good = patch(
        &desk,
        json!({"op": "replace", "path": "/name", "value": "changed"}),
    );
    let answer = desk.allow("case_patch", good).await;
    assert!(!answer.is_error, "{}", answer.text);
    let bad = patch(
        &desk,
        json!({"op": "add", "path": "/no_such_block", "value": 1}),
    );
    let answer = desk.allow("case_patch", bad).await;
    println!("{}", answer.text);
    assert_ne!(desk.outcomes()[1], Outcome::Written);
    println!("{:?}", desk.outcomes());
    let mut old = patch(
        &desk,
        json!({"op": "replace", "path": "/name", "value": "old"}),
    );
    old["sha256"] = json!("0".repeat(64));
    assert!(desk.ask("case_patch", old).await.is_error);
    desk.gate.close().await;
}
