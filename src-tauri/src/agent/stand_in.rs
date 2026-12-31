//! An agent without a model, to try the window and the gate out. It does what the lines of the
//! message say, also what a real agent should not do.

use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::watch;

use super::conversation::{Said, Turn};
use super::gate::End;

/// Carry out one order in each line:
///
/// `say TEXT`, `wait SECONDS`, `check`, `patch POINTER VALUE`, `read FILE`, `new FILE`, `freeze`,
/// `experimental`, `workflow ID`, `context USED WINDOW`, `silence` (end without an answer),
/// `crash`.
/// Any other line is repeated as the answer.
pub async fn turn(turn: &Turn<'_>) -> End {
    let mut spoke = false;
    for line in turn.text.lines().filter(|line| !line.trim().is_empty()) {
        if turn.has_ended() {
            return End::StoppedByUser;
        }
        let (order, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        match order {
            "wait" => {
                let time = rest.parse().ok();
                let time = time.and_then(|time| Duration::try_from_secs_f64(time).ok());
                let time = time.unwrap_or(Duration::from_secs(1));
                tokio::select! {
                    () = turn.ended() => return End::StoppedByUser,
                    () = tokio::time::sleep(time) => {}
                }
            }
            "context" => {
                let mut numbers = rest.split(' ').map_while(|text| text.parse().ok());
                if let Some(used) = numbers.next() {
                    let window = numbers.next();
                    (turn.say)(Said::Context { used, window });
                }
            }
            "silence" => return End::NoAnswer,
            "crash" => panic!("The stand-in was told to crash."),
            "check" | "patch" | "read" | "new" | "freeze" | "experimental" | "workflow" => {
                let answer = call(turn, order, rest).await;
                spoke = true;
                (turn.say)(Said::Text(format!("{answer}\n")));
            }
            _ => {
                spoke = true;
                let text = if order == "say" { rest } else { line };
                // In pieces, as models speak.
                for word in text.split_inclusive(' ') {
                    (turn.say)(Said::Text(word.to_string()));
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                (turn.say)(Said::Text("\n".into()));
            }
        }
    }
    if spoke {
        End::Finished
    } else {
        End::NoAnswer
    }
}

async fn call(turn: &Turn<'_>, order: &str, rest: &str) -> String {
    let case = turn.case.to_string_lossy();
    // Each call can be taken back, which this agent never does.
    let (_cancel, cancelled) = watch::channel(false);
    let ask = |tool: &'static str, arguments: Value| {
        let cancelled = cancelled.clone();
        async move { turn.gate.call(tool, Some(&arguments), cancelled).await }
    };
    let look = json!({"path": case});
    if order == "read" {
        return first_words(&ask("resource_inspect", json!({"path": rest})).await.text);
    }
    if order == "new" {
        let new = json!({"app": "tipf", "template": "tipf.schema-v2.guided", "path": rest});
        return first_words(&ask("case_new", new).await.text);
    }
    let check = ask("case_check", look).await;
    let sha256 = check
        .data()
        .map_or(Value::Null, |data| data["sha256"].clone());
    let answer = match order {
        "patch" => {
            let (pointer, value) = rest.split_once(' ').unwrap_or((rest, "null"));
            let value = serde_json::from_str(value).unwrap_or_else(|_| Value::from(value));
            let step = json!({"op": "add", "path": pointer, "value": value});
            ask(
                "case_patch",
                json!({"path": case, "sha256": sha256, "patch": [step]}),
            )
            .await
        }
        "workflow" => {
            let write = json!({"path": case, "sha256": sha256, "workflow": rest, "write": true});
            ask("case_workflow", write).await
        }
        "freeze" => ask("case_freeze", json!({"path": case, "sha256": sha256})).await,
        "experimental" => {
            let tool = super::table::ALLOW_EXPERIMENTAL;
            ask(tool, json!({"path": case, "sha256": sha256})).await
        }
        _ => check,
    };
    first_words(&answer.text)
}

fn first_words(text: &str) -> String {
    text.chars().take(200).collect()
}
