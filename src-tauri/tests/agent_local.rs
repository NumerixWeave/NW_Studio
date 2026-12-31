//! A local model in a conversation, against a stand-in for LM Studio with prepared answers.

#![cfg(unix)]

use numerixweave_studio_lib::agent::conversation::{Agent, Conversation, News, Own};
use numerixweave_studio_lib::agent::gate::{End, Event};
use numerixweave_studio_lib::agent::history::Writer;
use numerixweave_studio_lib::agent::local::{find, Chat, Model, ModelServer};
use numerixweave_studio_lib::agent::tools::{CaseTools, Launch};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const START: &str = "name: a\nvalue: 1\n";

/// Gives one prepared answer to each request, and keeps what was asked.
struct Server {
    address: String,
    asked: Arc<Mutex<Vec<Value>>>,
    /// The loaded models; without it, a question for them takes a prepared answer too.
    loaded: Arc<Mutex<Option<Value>>>,
}

impl Server {
    /// An answer is the status and the body. One that ends with "hold" keeps the connection open.
    async fn start(answers: Vec<(u16, String)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let loaded = Arc::new(Mutex::new(None::<Value>));
        let models = loaded.clone();
        let (kept, answers) = (asked.clone(), Mutex::new(VecDeque::from(answers)));
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = Vec::new();
                let body = loop {
                    let mut piece = [0; 4096];
                    let length = stream.read(&mut piece).await.unwrap_or(0);
                    request.extend_from_slice(&piece[..length]);
                    let text = String::from_utf8_lossy(&request).to_string();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        assert!(length > 0, "the request ended early");
                        continue;
                    };
                    let wanted = head
                        .to_lowercase()
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok());
                    if body.len() >= wanted.unwrap_or(0) {
                        break body.to_string();
                    }
                };
                let is_list = request.starts_with(b"GET /api/v0/models");
                let list = models.lock().unwrap().clone().filter(|_| is_list);
                if let Some(list) = list {
                    let answer = format!("HTTP/1.1 200 x\r\nConnection: close\r\n\r\n{list}");
                    let _ = stream.write_all(answer.as_bytes()).await;
                    continue;
                }
                kept.lock()
                    .unwrap()
                    .push(serde_json::from_str(&body).unwrap_or(Value::Null));
                let (status, body) = answers.lock().unwrap().pop_front().unwrap();
                let head = format!("HTTP/1.1 {status} x\r\nConnection: close\r\n\r\n");
                let hold = body.strip_suffix("hold");
                let sent = head + hold.unwrap_or(&body);
                let _ = stream.write_all(sent.as_bytes()).await;
                if hold.is_some() {
                    // Until the other side gives up.
                    let _ = stream.read(&mut [0; 1]).await;
                }
            }
        });
        Self {
            address,
            asked,
            loaded,
        }
    }

    fn load(&self, window: Option<u64>) {
        let model = window.map(|window| {
            json!({"id": "m", "state": "loaded", "capabilities": ["tool_use"],
                "loaded_context_length": window})
        });
        let list = json!({"data": Vec::from_iter(model)});
        *self.loaded.lock().unwrap() = Some(list);
    }

    fn asked(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }
}

fn part(delta: Value, finish: Option<&str>) -> String {
    let part = json!({"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
    format!("data: {part}\n\n")
}

fn says(text: &str) -> (u16, String) {
    let (first, second) = text.split_at(text.len() / 2);
    let usage = json!({"choices": [], "usage": {"prompt_tokens": 900, "completion_tokens": 50}});
    let body = part(json!({"reasoning_content": "hm"}), None)
        + &part(json!({"content": format!("\n\n{first}")}), None)
        + &part(json!({"content": second}), Some("stop"))
        + &format!("data: {usage}\n\ndata: [DONE]\n\n");
    (200, body)
}

/// The arguments come in two pieces, as from a real server.
fn calls(name: &str, arguments: &str) -> (u16, String) {
    let (first, second) = arguments.split_at(arguments.len() / 2);
    let begin = json!({"index": 0, "id": "c1", "function": {"name": name, "arguments": first}});
    let rest = json!({"index": 0, "function": {"arguments": second}});
    let body = part(json!({"tool_calls": [begin]}), None)
        + &part(json!({"tool_calls": [rest]}), Some("tool_calls"))
        + "data: [DONE]\n\n";
    (200, body)
}

struct Desk {
    _folder: tempfile::TempDir,
    case: PathBuf,
    talk: Arc<Conversation>,
    news: Arc<Mutex<Vec<News>>>,
    server: Server,
}

impl Desk {
    async fn new(answers: impl FnOnce(&Path) -> Vec<(u16, String)>) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("cases")).unwrap();
        let case = root.join("cases/a.yaml");
        std::fs::write(&case, START).unwrap();
        let server = Server::start(answers(&case)).await;
        server.load(Some(32768));
        let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub_case_tools.py");
        let tools = CaseTools::new(Launch {
            program: "python3".into(),
            arguments: vec![stub.into(), "--log".into(), root.join("log").into()],
            start_in: None,
            folder: root.join("cases"),
            readable: vec![],
            settings: root.join("settings"),
            limit: Duration::from_secs(20),
        });
        let news = Arc::new(Mutex::new(Vec::new()));
        let heard = news.clone();
        let model = Model {
            id: "m".into(),
            window: Some(32768),
        };
        let agent = Agent::Local(Chat::new(ModelServer::lm_studio(&server.address), model));
        let tell = move |item| heard.lock().unwrap().push(item);
        let talk =
            Conversation::start("t".into(), &case, agent, tools, Writer::none(), tell).unwrap();
        Self {
            _folder: folder,
            case,
            talk,
            news,
            server,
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

    /// Send a message and wait for the end of the turn.
    async fn say(&self, text: &str) -> End {
        self.news.lock().unwrap().clear();
        self.talk.send(text.into()).await.unwrap();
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

    async fn problem(&self) -> String {
        self.wait_for(|item| match item {
            News::Own(Own::Problem { text }) => Some(text.clone()),
            _ => None,
        })
        .await
    }
}

/// Each call has its answer, and the user never speaks twice in a row.
fn assert_in_order(messages: &Value) {
    let messages = messages.as_array().unwrap();
    assert_eq!(messages[0]["role"], "system");
    for (index, message) in messages.iter().enumerate() {
        if let Some(calls) = message["tool_calls"].as_array() {
            for (offset, call) in calls.iter().enumerate() {
                let arguments = call["function"]["arguments"].as_str().unwrap();
                let arguments: Value = serde_json::from_str(arguments).unwrap();
                assert!(arguments.is_object(), "{arguments}");
                assert_eq!(
                    messages[index + 1 + offset]["tool_call_id"],
                    call["id"],
                    "{messages:?}"
                );
            }
        }
        if message["role"] == "user" {
            assert_ne!(messages[index - 1]["role"], "user", "{messages:?}");
        }
    }
}

fn hash(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(text);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn change(case: &Path, value: &str) -> (u16, String) {
    let patch = json!([{"op": "replace", "path": "/value", "value": value}]);
    let arguments = json!({"path": case, "sha256": hash(START), "patch": patch});
    calls("case_patch", &arguments.to_string())
}

#[tokio::test]
async fn a_change_of_the_model_waits_for_the_click_and_its_answer_goes_back() {
    let desk = Desk::new(|case| vec![change(case, "two"), says("It is done."), says("Yes.")]).await;
    desk.talk.send("change it".into()).await.unwrap();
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
    let used = desk.wait_for(|item| match item {
        News::Own(Own::Context { used, window }) => Some((*used, *window)),
        _ => None,
    });
    assert_eq!(used.await, (950, Some(32768)));
    assert_eq!(desk.say("sure?").await, End::Finished);
    let asked = desk.server.asked();
    assert_eq!(asked.len(), 3);
    let last = &asked[2]["messages"];
    assert_in_order(last);
    assert!(last[3]["content"].as_str().unwrap().contains("\"written\""));
    assert_eq!(last[4]["content"], "It is done.");
    let tools = asked[0]["tools"].as_array().unwrap();
    let names: Vec<_> = tools.iter().map(|tool| &tool["function"]["name"]).collect();
    assert!(names.iter().any(|name| *name == "case_patch"));
    assert!(names.iter().all(|name| *name != "run_start"));
}

#[tokio::test]
async fn a_stop_leaves_a_conversation_that_can_go_on() {
    let held = part(json!({"content": "I begin"}), None) + "hold";
    let desk = Desk::new(|case| vec![(200, held), change(case, "two"), says("Good.")]).await;
    desk.talk.send("one".into()).await.unwrap();
    desk.wait_for(|item| matches!(item, News::Own(Own::Text { .. })).then_some(()))
        .await;
    desk.talk.stop().await;
    assert_eq!(desk.end().await, End::StoppedByUser);
    desk.news.lock().unwrap().clear();
    desk.talk.send("two".into()).await.unwrap();
    desk.wait_for(|item| matches!(item, News::Gate(Event::Card(_))).then_some(()))
        .await;
    desk.talk.stop().await;
    assert_eq!(desk.end().await, End::StoppedByUser);
    assert_eq!(desk.say("three").await, End::Finished);
    assert_in_order(&desk.server.asked()[2]["messages"]);
    assert_eq!(std::fs::read_to_string(&desk.case).unwrap(), START);
}

#[tokio::test]
async fn a_reply_that_is_not_whole_carries_out_nothing() {
    let cut = |(status, body): (u16, String)| {
        let end = body.find("\"finish_reason\":\"tool_calls\"").unwrap();
        let start = body[..end].rfind("data:").unwrap();
        (status, body[..start].to_string())
    };
    let long = part(json!({"content": "and so on"}), Some("length")) + "data: [DONE]\n\n";
    let desk = Desk::new(|case| {
        vec![
            cut(change(case, "two")),
            (200, long),
            says(""),
            (400, json!({"error": {"message": "too long"}}).to_string()),
            (200, "data: {\"error\": {\"message\": \"lost\"}}\n\n".into()),
            says("Fine."),
        ]
    })
    .await;
    assert_eq!(desk.say("a").await, End::Failed);
    assert!(desk.problem().await.contains("ended in the middle"));
    assert_eq!(desk.say("b").await, End::CutOff);
    assert_eq!(desk.say("c").await, End::NoAnswer);
    assert_eq!(desk.say("d").await, End::Failed);
    assert!(desk.problem().await.contains("too long"));
    assert_eq!(desk.say("e").await, End::Failed);
    assert!(desk.problem().await.contains("lost"));
    assert_eq!(desk.say("f").await, End::Finished);
    assert_in_order(&desk.server.asked()[5]["messages"]);
    assert_eq!(std::fs::read_to_string(&desk.case).unwrap(), START);
}

#[tokio::test]
async fn unreadable_calls_end_the_turn() {
    let bad = || calls("case_check", "{\"path\": ");
    let desk = Desk::new(|_| vec![bad(), calls("run_start", "{}"), calls("shell", "ls")]).await;
    assert_eq!(desk.say("go").await, End::TooManyRefused);
    assert_eq!(desk.server.asked().len(), 3);
}

#[tokio::test]
async fn only_loaded_models_with_tools_and_room_are_offered() {
    let model = |id: &str, state: &str, tools: Value, window: u64| json!({"id": id, "state": state, "capabilities": tools, "loaded_context_length": window});
    let list = json!({"data": [
        model("good", "loaded", json!(["tool_use"]), 32768),
        model("asleep", "not-loaded", json!(["tool_use"]), 0),
        model("plain", "loaded", json!([]), 32768),
        model("small", "loaded", json!(["tool_use"]), 4096),
    ]});
    let none = json!({"data": [model("asleep", "not-loaded", json!(["tool_use"]), 0)]});
    let answers = vec![
        (200, list.to_string()),
        (200, none.to_string()),
        (401, "{}".into()),
        (200, "<html>".into()),
    ];
    let server = Server::start(answers).await;
    let place = ModelServer::lm_studio(&server.address);
    let found = find(&place).await;
    assert_eq!(found.models.len(), 1);
    assert_eq!(
        (found.models[0].id.as_str(), found.models[0].window),
        ("good", Some(32768))
    );
    assert!(found.hint.starts_with("small is loaded with room for 4096"));
    for hint in ["no model that can use tools is loaded", "token", "no list"] {
        let found = find(&place).await;
        assert!(
            found.models.is_empty() && found.hint.contains(hint),
            "{found:?}"
        );
    }
    let nobody = find(&ModelServer::lm_studio("http://127.0.0.1:9")).await;
    assert!(nobody.hint.contains("start the server of LM Studio"));
    assert!(nobody.hint.contains("127.0.0.1:9"));
}

#[tokio::test]
async fn another_server_is_asked_in_the_common_way() {
    let nothing = || (404, "not found".to_string());
    let list = || {
        (
            200,
            json!({"object": "list", "data": [{"id": "m"}, {"id": "n"}]}).to_string(),
        )
    };
    let desk = Desk::new(|_| vec![]).await;
    let answers = vec![nothing(), list(), nothing(), list(), says("One.")];
    let server = Server::start(answers).await;
    let place = ModelServer::other(&format!("{}/v1/", server.address)).unwrap();
    let found = find(&place).await;
    let named = |id: &str| Model {
        id: id.into(),
        window: None,
    };
    assert_eq!(found.models, [named("m"), named("n")]);
    let agent = Agent::Local(Chat::new(place, named("m")));
    let news = Arc::new(Mutex::new(Vec::new()));
    let heard = news.clone();
    let tell = move |item| heard.lock().unwrap().push(item);
    let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub_case_tools.py");
    let log = desk.case.with_file_name("log");
    let tools = CaseTools::new(Launch {
        program: "python3".into(),
        arguments: vec![stub.into(), "--log".into(), log.into()],
        start_in: None,
        folder: desk.case.parent().unwrap().into(),
        readable: vec![],
        settings: desk.case.with_file_name("settings"),
        limit: Duration::from_secs(20),
    });
    let talk =
        Conversation::start("o".into(), &desk.case, agent, tools, Writer::none(), tell).unwrap();
    talk.send("a".into()).await.unwrap();
    let start = Instant::now();
    while talk.is_working() && start.elapsed() < Duration::from_secs(20) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let news = news.lock().unwrap();
    let is_end = |item: &News| match item {
        News::Gate(Event::TurnEnded { end, .. }) => Some(*end),
        _ => None,
    };
    assert_eq!(
        news.iter().find_map(is_end),
        Some(End::Finished),
        "{news:?}"
    );
    assert_eq!(server.asked().last().unwrap()["model"], "m");
}

#[tokio::test]
async fn another_server_says_why_it_offers_nothing() {
    let nothing = || (404, String::new());
    let answers = vec![
        nothing(),
        (401, String::new()),
        nothing(),
        (200, "<html>".into()),
        nothing(),
        (200, json!({"data": []}).to_string()),
    ];
    let server = Server::start(answers).await;
    let place = ModelServer::other(&server.address).unwrap();
    for hint in ["asks for a key", "no list of models", "has no model"] {
        let found = find(&place).await;
        assert!(
            found.models.is_empty() && found.hint.contains(hint),
            "{found:?}"
        );
    }
    // LM Studio at another address still says what is loaded.
    server.load(Some(4096));
    assert!(find(&place).await.hint.contains("room for 4096"));
    let nobody = ModelServer::other("http://127.0.0.1:9").unwrap();
    assert!(find(&nobody).await.hint.contains("does not answer"));
}

#[tokio::test]
async fn a_model_that_was_unloaded_is_not_asked() {
    let desk = Desk::new(|_| vec![says("One."), says("Two.")]).await;
    assert_eq!(desk.say("a").await, End::Finished);
    for gone in [None, Some(4096)] {
        desk.server.load(gone);
        assert_eq!(desk.say("b").await, End::Failed);
        assert!(desk.problem().await.contains("m is not loaded any more"));
        assert_eq!(desk.server.asked().len(), 1);
    }
    desk.server.load(Some(16384));
    assert_eq!(desk.say("c").await, End::Finished);
    let window = desk.wait_for(|item| match item {
        News::Own(Own::Context { window, .. }) => *window,
        _ => None,
    });
    assert_eq!(window.await, 16384);
    assert_in_order(&desk.server.asked()[1]["messages"]);
}

#[tokio::test]
async fn a_full_model_is_told_apart_and_the_failed_message_is_not_kept() {
    let refuse = || (400, json!({"error": "no room"}).to_string());
    let mut long = says("A lot.");
    long.1 = long.1.replace("900", "7900");
    let desk = Desk::new(|_| vec![refuse(), says("One."), long, refuse()]).await;
    assert_eq!(desk.say("a").await, End::Failed);
    assert!(!desk.problem().await.contains("too long"));
    assert_eq!(desk.say("b").await, End::Finished);
    {
        let messages = desk.server.asked()[1]["messages"].clone();
        assert_eq!(messages.as_array().unwrap().len(), 2, "{messages}");
    }
    desk.server.load(Some(8192));
    assert_eq!(desk.say("c").await, End::Finished);
    assert_eq!(desk.say("d").await, End::Failed);
    assert!(desk.problem().await.contains("may be too long"));
}

/// Two calls in one reply, whose pieces come mixed.
fn two_calls(case: &Path) -> (u16, String) {
    let patch = |value: &str| {
        let patch = json!([{"op": "replace", "path": "/value", "value": value}]);
        json!({"path": case, "sha256": hash(START), "patch": patch}).to_string()
    };
    let (one, two) = (patch("one"), patch("two"));
    let piece = |index: u64, name: &str, id: &str, arguments: &str| {
        let function = json!({"name": name, "arguments": arguments});
        json!({"index": index, "id": id, "function": function})
    };
    let begin = [
        piece(0, "case_patch", "c1", &one[..9]),
        piece(1, "case_patch", "c2", &two[..5]),
    ];
    let rest = [piece(1, "", "", &two[5..]), piece(0, "", "", &one[9..])];
    let body = part(
        json!({"content": "Two at once.", "tool_calls": begin}),
        None,
    ) + &part(json!({"tool_calls": rest}), Some("tool_calls"))
        + "data: [DONE]\n\n";
    (200, body)
}

#[tokio::test]
async fn every_call_of_a_reply_has_its_answer_also_after_a_stop() {
    let desk = Desk::new(|case| vec![two_calls(case), two_calls(case), says("Done.")]).await;
    desk.talk.send("a".into()).await.unwrap();
    desk.wait_for(|item| matches!(item, News::Gate(Event::Card(_))).then_some(()))
        .await;
    desk.talk.stop().await;
    assert_eq!(desk.end().await, End::StoppedByUser);
    assert_eq!(std::fs::read_to_string(&desk.case).unwrap(), START);
    desk.news.lock().unwrap().clear();
    desk.talk.send("b".into()).await.unwrap();
    let card = desk
        .wait_for(|item| match item {
            News::Gate(Event::Card(card)) => Some(card.id.clone()),
            _ => None,
        })
        .await;
    desk.talk.gate.answer(&card, true);
    // The second change is about the version before the first one.
    assert_eq!(desk.end().await, End::Finished);
    let asked = desk.server.asked();
    assert_in_order(&asked[1]["messages"]);
    let last = asked[2]["messages"].as_array().unwrap();
    assert_in_order(&asked[2]["messages"]);
    let answers = &last[last.len() - 2..];
    assert!(answers[0]["content"].as_str().unwrap().contains("written"));
    assert!(answers[1]["content"]
        .as_str()
        .unwrap()
        .contains("not the sha256"));
}

#[tokio::test]
async fn texts_around_a_refused_call_are_two_paragraphs() {
    let mut refused = calls("shell", "{}");
    refused.1 = part(json!({"content": "First."}), None) + &refused.1;
    let desk = Desk::new(|_| vec![refused, says("Second.")]).await;
    assert_eq!(desk.say("go").await, End::Finished);
    let news = desk.news.lock().unwrap().clone();
    let texts = news.iter().filter_map(|item| match item {
        News::Own(Own::Text { text }) => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(texts.collect::<String>(), "First.\n\nSecond.");
    assert_in_order(&desk.server.asked()[1]["messages"]);
}

#[tokio::test]
async fn a_call_that_arrives_as_text_is_not_an_answer() {
    let text = "I check it. <tool_call><function=case_check></function></tool_call>";
    let desk = Desk::new(|_| vec![says(text), says("Fine.")]).await;
    assert_eq!(desk.say("go").await, End::Failed);
    assert!(desk.problem().await.contains("nothing was done"));
    assert_eq!(desk.say("again").await, End::Finished);
    assert_in_order(&desk.server.asked()[1]["messages"]);
}

#[tokio::test]
async fn a_model_is_told_the_earlier_conversation_exactly_once() {
    // The first request is refused, so nothing of it stays. The second stops after a call.
    let refused = || (500, "{\"error\": \"busy\"}".to_string());
    let desk = Desk::new(|case| {
        let look = json!({"path": case}).to_string();
        vec![
            refused(),
            calls("case_check", &look),
            refused(),
            says("Fine."),
        ]
    })
    .await;
    desk.talk.go_on_from("The record.".into());
    assert_eq!(desk.say("First!").await, End::Failed);
    assert_eq!(desk.say("Second!").await, End::Failed);
    assert_eq!(desk.say("Third!").await, End::Finished);
    for request in desk.server.asked() {
        let text = request["messages"].to_string();
        assert_eq!(text.matches("The record.").count(), 1, "{text}");
    }
    let last = desk.server.asked().pop().unwrap()["messages"].to_string();
    assert!(!last.contains("First!") && last.contains("Second!") && last.contains("Third!"));
}
