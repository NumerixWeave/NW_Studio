//! A conversation with the stand-in agent: what the window hears, and what the history keeps.

#![cfg(unix)]

use numerixweave_studio_lib::agent::conversation::{Agent, Conversation, News, Own};
use numerixweave_studio_lib::agent::gate::{End, Event};
use numerixweave_studio_lib::agent::history::{new_id, History};
use numerixweave_studio_lib::agent::tools::{CaseTools, Launch};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const START: &str = "name: a\nvalue: 1\n";

struct Desk {
    _folder: tempfile::TempDir,
    case: PathBuf,
    history: History,
    talk: Arc<Conversation>,
    news: Arc<Mutex<Vec<News>>>,
}

impl Desk {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("cases")).unwrap();
        let case = root.join("cases/a.yaml");
        std::fs::write(&case, START).unwrap();
        let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub_case_tools.py");
        let tools = CaseTools::new(Launch {
            program: "python3".into(),
            arguments: vec![stub.into(), "--log".into(), root.join("log").into()],
            folder: root.join("cases"),
            start_in: None,
            readable: vec![],
            settings: root.join("settings"),
            limit: Duration::from_secs(20),
        });
        let history = History::new(root.join("conversations"));
        let id = new_id();
        let writer = history.start(&id, &case, "stand-in", None).unwrap();
        let news = Arc::new(Mutex::new(Vec::new()));
        let heard = news.clone();
        let tell = move |item| heard.lock().unwrap().push(item);
        let talk = Conversation::start(id, &case, Agent::StandIn, tools, writer, tell).unwrap();
        Self {
            _folder: folder,
            case,
            history,
            talk,
            news,
        }
    }

    async fn wait_for<T>(&self, find: impl Fn(&[News]) -> Option<T>) -> T {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            if let Some(found) = find(&self.news.lock().unwrap()) {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("not heard: {:?}", self.news.lock().unwrap());
    }

    async fn card(&self) -> String {
        self.wait_for(|news| {
            news.iter().rev().find_map(|item| match item {
                News::Gate(Event::Card(card)) => Some(card.id.clone()),
                _ => None,
            })
        })
        .await
    }

    async fn end(&self) -> End {
        let ended = self.wait_for(|news| {
            news.iter().rev().find_map(|item| match item {
                News::Gate(Event::TurnEnded { end, .. }) => Some(*end),
                _ => None,
            })
        });
        let end = ended.await;
        self.wait_for(|news| (news.last() == Some(&News::Own(Own::Ready))).then_some(()))
            .await;
        end
    }

    fn said(&self) -> String {
        let news = self.news.lock().unwrap();
        news.iter()
            .filter_map(|item| match item {
                News::Own(Own::Text { text }) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    async fn kept(&self) -> Vec<Value> {
        self.talk.close().await;
        self.history.read(&self.talk.id).unwrap()
    }
}

fn kinds(lines: &[Value]) -> Vec<&str> {
    lines
        .iter()
        .map(|line| line["kind"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn the_history_tells_who_said_and_allowed_what_but_not_what_the_tools_answered() {
    let desk = Desk::new();
    let message = "say I change it now.\ncontext 1200 8000\npatch /value two\nsay Done.";
    desk.talk.send(message.into()).await.unwrap();
    assert!(desk.talk.send("again".into()).await.is_err());
    let card = desk.card().await;
    assert!(
        desk.said().starts_with("I change it now.\n"),
        "text comes before the card"
    );
    assert!(desk.talk.gate.answer(&card, true));
    assert_eq!(desk.end().await, End::Finished);
    let lines = desk.kept().await;
    // The change looks at the case first, which is a call of its own.
    let expected = [
        "start", "user", "agent", "call", "call", "card", "answer", "outcome", "agent", "end",
    ];
    assert_eq!(kinds(&lines), expected);
    let line = |kind: &str| lines.iter().find(|line| line["kind"] == kind).unwrap();
    assert_eq!(line("user")["text"], message);
    assert_eq!(line("card")["arguments"]["patch"][0]["value"], "two");
    assert_eq!(line("outcome")["outcome"], "written");
    assert_ne!(line("outcome")["before"], line("outcome")["after"]);
    assert_eq!(
        (&line("end")["end"], &line("end")["context"]),
        (&"finished".into(), &1200.into())
    );
}

#[tokio::test]
async fn a_stop_ends_the_turn_and_the_agent_can_go_on_afterwards() {
    let desk = Desk::new();
    let message = "say One.\nwait 30\nsay Two.";
    desk.talk.send(message.into()).await.unwrap();
    desk.wait_for(|news| (!news.is_empty()).then_some(())).await;
    let start = Instant::now();
    desk.talk.stop().await;
    assert_eq!(desk.end().await, End::StoppedByUser);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(!desk.said().contains("Two."));
    desk.news.lock().unwrap().clear();
    desk.talk.send("hello".into()).await.unwrap();
    assert_eq!(desk.end().await, End::Finished);
}

#[tokio::test]
async fn an_agent_that_says_nothing_has_not_finished() {
    let desk = Desk::new();
    desk.talk.send("silence".into()).await.unwrap();
    assert_eq!(desk.end().await, End::NoAnswer);
}

#[tokio::test]
async fn the_agent_hears_that_the_case_was_changed_between_two_messages() {
    let desk = Desk::new();
    desk.talk.send("first".into()).await.unwrap();
    desk.end().await;
    assert_eq!(desk.said(), "first\n");
    std::fs::write(&desk.case, "name: mine\n").unwrap();
    desk.news.lock().unwrap().clear();
    desk.talk.send("second".into()).await.unwrap();
    desk.end().await;
    let said = desk.said();
    assert!(
        said.contains("the case was changed since your last answer") && said.ends_with("second\n")
    );
    let lines = desk.kept().await;
    let mut users = lines.iter().filter(|line| line["kind"] == "user");
    assert_eq!(users.next_back().unwrap()["text"], "second");
}

#[tokio::test]
async fn closing_in_the_middle_keeps_a_complete_history() {
    let desk = Desk::new();
    desk.talk.send("patch /value two".into()).await.unwrap();
    desk.card().await;
    let lines = desk.kept().await;
    let last = lines.last().unwrap();
    assert_eq!(
        (&last["kind"], &last["end"]),
        (&"end".into(), &"stopped_by_user".into())
    );
    assert!(desk.talk.send("more".into()).await.is_err());
    assert_eq!(std::fs::read_to_string(&desk.case).unwrap(), START);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_agent_is_ready_only_after_a_change_that_was_stopped_is_reported() {
    let desk = Desk::new();
    desk.talk.send("patch /value slow".into()).await.unwrap();
    let card = desk.card().await;
    assert!(desk.talk.gate.answer(&card, true));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let talk = desk.talk.clone();
    let stop = tokio::spawn(async move { talk.stop().await });
    // Checks that `Ready` is the last news.
    assert_eq!(desk.end().await, End::StoppedByUser);
    stop.await.unwrap();
    let news = desk.news.lock().unwrap().clone();
    let place = |find: fn(&News) -> bool| news.iter().position(find).unwrap();
    let outcome = place(|item| matches!(item, News::Gate(Event::Outcome { .. })));
    let end = place(|item| matches!(item, News::Gate(Event::TurnEnded { .. })));
    let ready = place(|item| matches!(item, News::Own(Own::Ready)));
    assert!(outcome < end && end < ready, "{news:?}");
}

#[tokio::test]
async fn an_agent_that_crashes_leaves_the_conversation_usable() {
    let desk = Desk::new();
    desk.talk.send("crash".into()).await.unwrap();
    assert_eq!(desk.end().await, End::NoAnswer);
    desk.news.lock().unwrap().clear();
    desk.talk.send("hello".into()).await.unwrap();
    assert_eq!(desk.end().await, End::Finished);
}
