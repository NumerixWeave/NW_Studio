//! Studio's program as the MCP server of an agent in a terminal.
//!
//! Such a program starts its servers when it starts itself, and often neither tries again nor asks
//! for the tools twice. So this side greets and lists the tools by itself, whether or not Studio is
//! open, and looks for Studio at each call. When Studio was closed and opened again, the next call
//! finds it.

use serde_json::Value;

use super::door::{Desk, Reply, Wait};
use super::offer;
use super::tools::Offer;

/// What to do when there is no Studio, or no case in it that waits for a terminal.
pub const NOT_THERE: &str = "No case is connected. Ask the user to open the case in NumerixWeave \
    Studio, to press \"Agent\", and to press \"Connect\" beside \"Agent from a terminal\". When the \
    user says that this is done, call this again.";

/// The answer when Studio went away during a call.
#[cfg(unix)]
const CLOSED: &str = "NumerixWeave Studio was closed during this call. If the call was about a \
    change, look at the case before you try again. Ask the user to open Studio again and to connect \
    from there.";

#[cfg(unix)]
pub use unix::run;

#[cfg(not(unix))]
pub fn run() -> bool {
    super::door::on_standard_streams(Nowhere)
}

/// Keeps the program of the agent content where Studio cannot be reached.
#[cfg(not(unix))]
struct Nowhere;

#[cfg(not(unix))]
impl Desk for Nowhere {
    async fn offer(&self) -> Result<Offer, String> {
        Ok(offer::for_terminal())
    }

    async fn call(&self, _name: &str, _arguments: Option<&Value>, _wait: Wait) -> Reply {
        Reply::error("Connecting an agent from a terminal is not available on Windows yet.")
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use crate::agent::{address, door};
    use serde_json::json;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, MutexGuard};
    use tokio::io::{AsyncWriteExt, BufReader};
    use tokio::net::UnixStream;
    use tokio::sync::mpsc;

    /// Longer than any answer about a case.
    const LONGEST_ANSWER: usize = 64 * 1024 * 1024;

    pub fn run() -> bool {
        door::on_standard_streams(Relay::new(address::folder()))
    }

    pub struct Relay {
        folder: PathBuf,
        /// What the program says about itself, for Studio.
        client: Mutex<Value>,
        link: tokio::sync::Mutex<Option<Link>>,
    }

    enum Heard {
        Answer(Value),
        Sign(String),
    }

    /// Calls that wait for Studio, by the number that they have there. None when Studio is gone.
    type Calls = Arc<Mutex<Option<HashMap<u64, mpsc::UnboundedSender<Heard>>>>>;

    fn lock(calls: &Calls) -> MutexGuard<'_, Option<HashMap<u64, mpsc::UnboundedSender<Heard>>>> {
        calls.lock().unwrap_or_else(|e| e.into_inner())
    }

    struct Link {
        to_studio: mpsc::UnboundedSender<Value>,
        calls: Calls,
        last: u64,
    }

    impl Link {
        fn new(stream: UnixStream) -> Self {
            let (input, mut output) = stream.into_split();
            let (to_studio, mut messages) = mpsc::unbounded_channel::<Value>();
            let calls: Calls = Arc::new(Mutex::new(Some(HashMap::new())));
            tokio::spawn(async move {
                while let Some(message) = messages.recv().await {
                    let line = format!("{message}\n");
                    if output.write_all(line.as_bytes()).await.is_err() {
                        return;
                    }
                }
            });
            let waiting = calls.clone();
            tokio::spawn(async move {
                let mut input = BufReader::new(input);
                while let Some(line) = door::next_line(&mut input, LONGEST_ANSWER).await {
                    if let Ok(message) = serde_json::from_slice(&line) {
                        pass_on(message, &waiting);
                    }
                }
                *lock(&waiting) = None;
            });
            Self {
                to_studio,
                calls,
                last: 0,
            }
        }

        fn is_open(&self) -> bool {
            lock(&self.calls).is_some()
        }

        fn send(&mut self, method: &str, params: Value) -> u64 {
            self.last += 1;
            let id = self.last;
            let _ = self
                .to_studio
                .send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
            id
        }
    }

    fn pass_on(mut message: Value, calls: &Calls) {
        let mut calls = lock(calls);
        let Some(calls) = calls.as_mut() else {
            return;
        };
        if message["method"] == "notifications/progress" {
            let params = &message["params"];
            let call = params["progressToken"]
                .as_u64()
                .and_then(|id| calls.get(&id));
            let text = params["message"].as_str().unwrap_or("").to_string();
            call.map(|call| call.send(Heard::Sign(text)));
        } else if let Some(call) = message["id"].as_u64().and_then(|id| calls.remove(&id)) {
            let _ = call.send(Heard::Answer(message.take()));
        }
    }

    impl Relay {
        pub fn new(folder: PathBuf) -> Self {
            Self {
                folder,
                client: Mutex::new(json!({})),
                link: tokio::sync::Mutex::new(None),
            }
        }

        /// Begin a call in Studio.
        async fn ask(
            &self,
            name: &str,
            arguments: Option<&Value>,
            wants_signs: bool,
        ) -> Result<Call, String> {
            let mut place = self.link.lock().await;
            if !place.as_ref().is_some_and(Link::is_open) {
                let stream = address::connect(&self.folder).await?;
                let mut link = Link::new(stream.ok_or(NOT_THERE)?);
                let client = self.client.lock().unwrap_or_else(|e| e.into_inner());
                link.send("initialize", json!({"clientInfo": *client}));
                *place = Some(link);
            }
            let link = place.as_mut().ok_or(NOT_THERE)?;
            let (tell, heard) = mpsc::unbounded_channel();
            let id = link.last + 1;
            // Before the call is sent, or its answer could come first.
            lock(&link.calls)
                .as_mut()
                .ok_or(NOT_THERE)?
                .insert(id, tell);
            let mut params = json!({"name": name});
            if let Some(arguments) = arguments {
                params["arguments"] = arguments.clone();
            }
            if wants_signs {
                params["_meta"] = json!({"progressToken": id});
            }
            link.send("tools/call", params);
            Ok(Call {
                id,
                heard,
                to_studio: link.to_studio.clone(),
            })
        }
    }

    struct Call {
        id: u64,
        heard: mpsc::UnboundedReceiver<Heard>,
        to_studio: mpsc::UnboundedSender<Value>,
    }

    impl Desk for Relay {
        fn greet(&self, client: &Value) {
            *self.client.lock().unwrap_or_else(|e| e.into_inner()) = client.clone();
        }

        async fn offer(&self) -> Result<Offer, String> {
            Ok(offer::for_terminal())
        }

        async fn call(&self, name: &str, arguments: Option<&Value>, mut wait: Wait) -> Reply {
            let mut call = match self.ask(name, arguments, wait.wants_signs()).await {
                Ok(call) => call,
                Err(why) => return Reply::error(why),
            };
            let mut cancelled = wait.cancelled.clone();
            loop {
                tokio::select! {
                    biased;
                    heard = call.heard.recv() => match heard {
                        Some(Heard::Answer(answer)) => return read(&answer),
                        Some(Heard::Sign(text)) => wait.sign(&text),
                        None => return Reply::error(CLOSED),
                    },
                    _ = cancelled.wait_for(|cancelled| *cancelled) => {
                        let _ = call.to_studio.send(json!({
                            "jsonrpc": "2.0", "method": "notifications/cancelled",
                            "params": {"requestId": call.id},
                        }));
                        return Reply::error("The call was taken back.");
                    }
                }
            }
        }
    }

    fn read(answer: &Value) -> Reply {
        if let Some(error) = answer.get("error") {
            return Reply::error(error["message"].as_str().unwrap_or("The call failed."));
        }
        let content = answer["result"]["content"].as_array();
        let texts = content.into_iter().flatten();
        Reply {
            texts: texts
                .filter_map(|part| part["text"].as_str().map(String::from))
                .collect(),
            is_error: answer["result"]["isError"] == true,
        }
    }
}
