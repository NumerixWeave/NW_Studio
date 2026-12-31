//! Codex in a conversation, against a stand-in that speaks its lines without a model. The
//! way to the gate is the real one: Studio's own program as the server.

#![cfg(unix)]

use numerixweave_studio_lib::agent::codex::{look, Codex};
use numerixweave_studio_lib::agent::conversation::{Agent, Conversation, News, Own};
use numerixweave_studio_lib::agent::gate::{End, Event};
use numerixweave_studio_lib::agent::history::Writer;
use numerixweave_studio_lib::agent::program::Program;
use numerixweave_studio_lib::agent::tools::{CaseTools, Launch};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const START: &str = "name: a\nvalue: 1\n";

fn stub(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(name)
}

struct Desk {
    _folder: tempfile::TempDir,
    root: PathBuf,
    case: PathBuf,
    talk: Arc<Conversation>,
    news: Arc<Mutex<Vec<News>>>,
}

impl Desk {
    fn new() -> Self {
        Self::with(None)
    }

    /// `kind` is a way in which the program behaves.
    fn with(kind: Option<&str>) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("cases")).unwrap();
        let case = root.join("cases/a.yaml");
        std::fs::write(&case, START).unwrap();
        let tools = CaseTools::new(Launch {
            program: "python3".into(),
            arguments: vec![
                stub("stub_case_tools.py").into(),
                "--log".into(),
                root.join("log").into(),
            ],
            start_in: None,
            folder: root.join("cases"),
            readable: vec![],
            settings: root.join("settings"),
            limit: Duration::from_secs(20),
        });
        let studio = env!("CARGO_BIN_EXE_numerixweave-studio").into();
        let agent = Agent::Codex(Codex::new(program(&root, kind), studio));
        let news = Arc::new(Mutex::new(Vec::new()));
        let heard = news.clone();
        let tell = move |item| heard.lock().unwrap().push(item);
        let talk =
            Conversation::start("t".into(), &case, agent, tools, Writer::none(), tell).unwrap();
        Self {
            _folder: folder,
            root,
            case,
            talk,
            news,
        }
    }

    async fn wait_for<T>(&self, find: impl Fn(&News) -> Option<T>) -> T {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            if let Some(found) = self.news.lock().unwrap().iter().find_map(&find) {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("not heard: {:?}", self.news.lock().unwrap());
    }

    async fn send(&self, text: &str) {
        self.news.lock().unwrap().clear();
        self.talk.send(text.into()).await.unwrap();
    }

    async fn say(&self, text: &str) -> End {
        self.send(text).await;
        self.end().await
    }

    async fn end(&self) -> End {
        let end = self.wait_for(|item| match item {
            News::Gate(Event::TurnEnded { end, .. }) => Some(*end),
            _ => None,
        });
        let end = end.await;
        self.wait_for(|item| matches!(item, News::Own(Own::Ready)).then_some(()))
            .await;
        end
    }

    fn texts(&self) -> String {
        let news = self.news.lock().unwrap();
        let texts = news.iter().filter_map(|item| match item {
            News::Own(Own::Text { text }) => Some(text.as_str()),
            _ => None,
        });
        texts.collect()
    }

    fn problem(&self) -> String {
        let news = self.news.lock().unwrap();
        let texts = news.iter().filter_map(|item| match item {
            News::Own(Own::Problem { text }) => Some(text.as_str()),
            _ => None,
        });
        texts.collect()
    }

    fn change(&self) -> String {
        use sha2::{Digest, Sha256};
        let hash = Sha256::digest(START);
        let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        let patch = json!([{"op": "replace", "path": "/value", "value": "two"}]);
        let arguments = json!({"path": self.case, "sha256": hash, "patch": patch});
        format!("call case_patch {arguments}")
    }

    /// What the program has noted under this name.
    fn noted(&self, name: &str) -> Vec<Value> {
        let log = std::fs::read_to_string(self.root.join("codex.log")).unwrap_or_default();
        log.lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter_map(|mut entry| entry.get_mut(name).map(Value::take))
            .collect()
    }

    fn is_alive(&self) -> bool {
        let id = self.noted("id").last().unwrap().to_string();
        let look = std::process::Command::new("ps").args(["-p", &id]).output();
        look.unwrap().status.success()
    }
}

fn program(root: &Path, kind: Option<&str>) -> Program {
    let mut arguments = vec![
        stub("stub_codex.py").into(),
        "--log".into(),
        root.join("codex.log").into(),
    ];
    arguments.extend(kind.map(Into::into));
    Program {
        path: "python3".into(),
        arguments,
    }
}

#[tokio::test]
async fn a_change_waits_for_the_click_and_one_program_serves_all_messages() {
    let desk = Desk::new();
    let message = format!("say I change it.\n{}\nsay Done.", desk.change());
    desk.send(&message).await;
    let card = desk
        .wait_for(|item| match item {
            News::Gate(Event::Card(card)) => Some(card.id.clone()),
            _ => None,
        })
        .await;
    assert_eq!(std::fs::read_to_string(&desk.case).unwrap(), START);
    assert!(desk.talk.gate.answer(&card, true));
    assert_eq!(desk.end().await, End::Finished);
    assert_ne!(std::fs::read_to_string(&desk.case).unwrap(), START);
    assert_eq!(desk.texts(), "I change it. \n\nDone. ");
    let context = desk.wait_for(|item| match item {
        News::Own(Own::Context { used, window }) => Some((*used, *window)),
        _ => None,
    });
    assert_eq!(context.await, (9000, Some(258_400)));
    assert_eq!(desk.say("say Again.").await, End::Finished);
    assert_eq!(desk.noted("id").len(), 1);
    assert!(desk.is_alive());
    desk.talk.close().await;
    assert!(!desk.is_alive());
}

#[tokio::test]
async fn everything_that_can_be_switched_off_is_off() {
    let desk = Desk::new();
    std::env::set_var("OPENAI_API_KEY", "x");
    assert_eq!(desk.say("say Hello.").await, End::Finished);
    let thread = &desk.noted("thread")[0];
    assert_eq!(thread["sandbox"], "read-only");
    assert_eq!(thread["approvalPolicy"], "never");
    assert_eq!(thread["ephemeral"], true);
    let config = &thread["config"];
    assert_eq!(config["agents"]["enabled"], false);
    assert_eq!(config["web_search"], "disabled");
    assert_eq!(config["notify"], json!([]));
    let scripts = &config["features"]["code_mode"];
    assert_eq!(scripts["enabled"], false);
    assert_eq!(scripts["default_exec_yield_time_ms"], 86_400_000);
    let arguments = desk.noted("arguments")[0].to_string();
    for setting in ["notify=[]", "otel.exporter", "analytics.enabled=false"] {
        assert!(arguments.contains(setting), "{setting}");
    }
    // Also one that this version of Studio has never heard of.
    for name in ["new_thing", "memories", "shell_tool", "apps", "multi_agent"] {
        assert_eq!(config["features"][name], false, "{name}");
    }
    assert!(config["features"].get("old_thing").is_none());
    let servers = config["mcp_servers"].as_object().unwrap();
    for (name, server) in servers {
        let is_gate = name == "numerixweave_studio";
        assert_eq!(server["enabled"] == false, !is_gate, "{name}");
    }
    assert_eq!(servers.len(), 4);
    // Keys of the user's servers are not passed around.
    assert!(!thread.to_string().contains("secret"));
    let names = desk.noted("names")[0].to_string();
    assert!(!names.contains("OPENAI_API_KEY"));
}

#[tokio::test]
async fn a_stop_keeps_the_program_and_its_conversation() {
    let desk = Desk::new();
    desk.send("say One.\nhang").await;
    desk.wait_for(|item| matches!(item, News::Own(Own::Text { .. })).then_some(()))
        .await;
    desk.talk.stop().await;
    assert_eq!(desk.end().await, End::StoppedByUser);
    desk.send(&desk.change()).await;
    desk.wait_for(|item| matches!(item, News::Gate(Event::Card(_))).then_some(()))
        .await;
    desk.talk.stop().await;
    assert_eq!(desk.end().await, End::StoppedByUser);
    assert_eq!(desk.say("say Two.").await, End::Finished);
    assert_eq!(desk.texts(), "Two. ");
    assert_eq!(desk.noted("id").len(), 1);
    assert_eq!(std::fs::read_to_string(&desk.case).unwrap(), START);
}

#[tokio::test]
async fn a_program_that_does_not_stop_or_dies_is_started_anew() {
    let desk = Desk::new();
    desk.send("say One.\ndeaf").await;
    desk.wait_for(|item| matches!(item, News::Own(Own::Text { .. })).then_some(()))
        .await;
    desk.talk.stop().await;
    assert_eq!(desk.end().await, End::StoppedByUser);
    assert!(!desk.is_alive());
    assert_eq!(desk.say("say Two.\ndie").await, End::Failed);
    assert!(desk.problem().contains("does not know the conversation"));
    assert!(desk.problem().contains("Codex has ended"));
    assert_eq!(desk.say("say Three.").await, End::Finished);
    assert_eq!(desk.say("say Four.").await, End::Finished);
    assert_eq!(desk.problem(), "");
    assert_eq!(desk.noted("id").len(), 3);
}

#[tokio::test]
async fn other_tools_end_the_turn_and_the_program() {
    let items = [
        json!({"type": "commandExecution"}),
        json!({"type": "fileChange"}),
        json!({"type": "webSearch"}),
        json!({"type": "something new"}),
        json!({"type": "mcpToolCall", "server": "mail", "tool": "send"}),
        json!({"type": "mcpToolCall", "server": "codex", "tool": "read_mcp_resource"}),
    ];
    for item in items {
        let desk = Desk::new();
        let message = format!("item {item}\n{}", desk.change());
        assert_eq!(desk.say(&message).await, End::UnexpectedTools, "{item}");
        assert!(!desk.is_alive());
        assert_eq!(std::fs::read_to_string(&desk.case).unwrap(), START);
    }
    let desk = Desk::with(Some("extra server"));
    assert_eq!(desk.say("say One.").await, End::UnexpectedTools);
    assert_eq!(desk.texts(), "");
    for kind in ["no sandbox", "other provider", "other address"] {
        let desk = Desk::with(Some(kind));
        assert_eq!(desk.say("say One.").await, End::Failed, "{kind}");
        assert_eq!(desk.texts(), "");
        assert!(!desk.is_alive());
    }
}

#[tokio::test]
async fn an_end_without_an_answer_is_told_apart() {
    let desk = Desk::new();
    assert_eq!(desk.say("say One.\nlimit").await, End::Failed);
    assert!(desk.problem().contains("You've hit your usage limit."));
    assert_eq!(desk.say("say One.\nfull").await, End::CutOff);
    assert_eq!(desk.say("nothing").await, End::NoAnswer);
    assert_eq!(desk.say("refuse").await, End::Failed);
    assert!(desk.problem().contains("Not now."));
    assert_eq!(desk.say("impatient").await, End::Failed);
    assert!(desk.problem().contains("still waiting for you"));
    let look =
        json!({"type": "mcpToolCall", "id": "i3", "server": "codex", "tool": "list_mcp_resources"});
    let done = json!({"type": "mcpToolCall", "id": "i3"});
    let message = format!("item {look}\ndone {done}\nquestion\nsay Done.");
    assert_eq!(desk.say(&message).await, End::Finished);
    assert!(desk.noted("answer")[0].get("error").is_some());
    assert_eq!(desk.noted("id").len(), 1);
}

#[tokio::test]
async fn what_is_missing_is_named() {
    let folder = tempfile::tempdir().unwrap();
    let with = |kind| program(folder.path(), kind);
    assert_eq!(look(&with(None)).await, Ok(()));
    let hint = |kind| async move { look(&with(Some(kind))).await.unwrap_err() };
    assert!(hint("signed-out").await.contains("not signed in"));
    assert!(hint("old").await.contains("too old"));
    assert!(hint("mute").await.contains("did not answer"));
}

#[tokio::test]
async fn a_program_that_cannot_begin_says_so_each_time() {
    let desk = Desk::with(Some("mute"));
    for _ in 0..2 {
        assert_eq!(desk.say("say One.").await, End::Failed);
        assert!(desk
            .problem()
            .starts_with("Codex did not say which servers"));
    }
}

#[tokio::test]
async fn a_program_is_told_the_earlier_conversation_each_time_it_starts() {
    let desk = Desk::new();
    desk.talk.go_on_from("say The record.".into());
    assert_eq!(desk.say("nothing").await, End::Finished);
    assert_eq!(desk.texts(), "The record. ");
    assert_eq!(desk.say("say Two.").await, End::Finished);
    assert_eq!(desk.texts(), "Two. ");
    assert_eq!(desk.say("say Three.\ndie").await, End::Failed);
    assert_eq!(desk.texts(), "Three. ");
    desk.send("say Four.").await;
    assert_eq!(desk.end().await, End::Finished);
    assert!(desk.texts().contains("The record. ") && desk.texts().ends_with("Four. "));
    assert!(desk
        .problem()
        .contains("told the earlier conversation again"));
}

#[tokio::test]
async fn a_message_refused_during_a_stop_is_not_taken_for_heard() {
    let desk = Desk::new();
    desk.talk.go_on_from("say The record.".into());
    desk.send("refuse late").await;
    while desk.noted("waits").is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    desk.talk.stop().await;
    assert_eq!(desk.end().await, End::StoppedByUser);
    assert_eq!(desk.say("say Two.").await, End::Finished);
    assert!(desk.texts().contains("The record. "));
    assert_eq!(desk.noted("id").len(), 1);
}
