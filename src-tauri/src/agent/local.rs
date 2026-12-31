//! A model on this computer, served by LM Studio, or by another server with the same requests.
//!
//! The model only writes text and asks for calls. Studio carries the calls to the gate and the
//! answers back, so the model has no other way to a file.

use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::{watch, Mutex};
use tokio::time::Instant;

use super::conversation::{Said, Turn};
use super::gate::End;

/// Where LM Studio listens unless the user has changed it.
pub const SERVER: &str = "http://127.0.0.1:1234";
const LM_STUDIO: &str = "LM Studio";
/// The description of the tools and one look at a case take about half of this.
const LEAST_WINDOW: u64 = 8192;
/// Ends a model that never stops writing.
const MOST_TOKENS: u32 = 8000;
/// The same when the room of the model is not known. Some servers refuse more than there is.
const FEW_TOKENS: u32 = 4000;
/// More models than anybody wants to read through.
const MOST_MODELS: usize = 200;
const LOOK_LIMIT: Duration = Duration::from_secs(2);
/// The window hears at this pace that the model is thinking.
const SIGN: Duration = Duration::from_secs(5);
/// A line of the answer that is longer than this is not from a model.
const MOST_BYTES: usize = 4 << 20;
/// How models write a call. LM Studio turns this into a call for the models that it knows.
const CALL_MARKS: [&str; 2] = ["<tool_call>", "<function="];
const FULL: &str = "The conversation may be too long. A new one gives the model room again.";
pub(super) const RULES: &str = "\
You help the user with one simulation case in NumerixWeave Studio, only with the tools given.\n\
- Copy numbers exactly as they are in the answers of the tools, with the sign of the exponent.\n\
- Do not propose terminal commands. For what the tools cannot do, say so.\n\
- After a no of the user, do not ask for the same again.\n\
- Answer briefly in plain text, without Markdown or LaTeX.\n";

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub id: String,
    /// Tokens that the model was loaded with. Only LM Studio says that.
    pub window: Option<u64>,
}

/// Where models are asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelServer {
    /// Without a slash at the end.
    address: String,
    is_lm_studio: bool,
}

impl ModelServer {
    /// The one at the usual address, or at another one for tests.
    pub fn lm_studio(address: &str) -> Self {
        Self {
            address: address.into(),
            is_lm_studio: true,
        }
    }

    /// The one in the settings; LM Studio without one.
    pub fn chosen(address: Option<&str>) -> Result<Self, String> {
        match address {
            Some(address) => Self::other(address),
            None => Ok(Self::lm_studio(SERVER)),
        }
    }

    /// Read an address that the user has typed.
    pub fn other(address: &str) -> Result<Self, String> {
        const FORM: &str = "Give the address of the server with http:// in front, for example \
                            http://127.0.0.1:8080.";
        let url = reqwest::Url::parse(address.trim()).map_err(|_| FORM)?;
        match url.scheme() {
            "http" => {}
            // The program has no TLS, so every request would fail later without a reason.
            "https" => {
                return Err(
                    "This version of Studio cannot use an address with https yet. A server on \
                     this computer has one with http."
                        .into(),
                )
            }
            _ => return Err(FORM.into()),
        }
        if url.host_str().is_none_or(str::is_empty) {
            return Err(FORM.into());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("Studio keeps no names or keys, so leave them out of the address.".into());
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err(FORM.into());
        }
        // Many programs show their address with this at the end.
        let address = url.as_str().trim_end_matches('/');
        let address = address.strip_suffix("/v1").unwrap_or(address);
        let address = address.trim_end_matches('/').to_string();
        Ok(Self {
            is_lm_studio: address == SERVER,
            address,
        })
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// The computer and its port.
    fn host(&self) -> &str {
        let rest = self.address.split("://").nth(1).unwrap_or(&self.address);
        rest.split('/').next().unwrap_or(rest)
    }

    fn is_on_this_computer(&self) -> bool {
        let url = reqwest::Url::parse(&self.address).ok();
        let host = url.as_ref().and_then(|url| url.host_str()).unwrap_or("");
        let number = host.trim_start_matches('[').trim_end_matches(']');
        host == "localhost"
            || number
                .parse::<std::net::IpAddr>()
                .is_ok_and(|number| number.is_loopback())
    }

    /// Where the content of a case goes.
    pub fn place(&self) -> String {
        if self.is_lm_studio {
            return "Case content goes to LM Studio on this computer".into();
        }
        match self.is_on_this_computer() {
            true => format!(
                "Case content stays on this computer: it goes to {}",
                self.host()
            ),
            false => format!(
                "Case content goes to {}, which is another computer, and is not encrypted on the \
                 way",
                self.host()
            ),
        }
    }

    /// How far it was tried.
    pub fn label(&self) -> &'static str {
        match self.is_lm_studio {
            true => "",
            false => "experimental, not tested",
        }
    }

    fn name(&self) -> String {
        match self.is_lm_studio {
            true => LM_STUDIO.into(),
            false => format!("The server at {}", self.host()),
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Found {
    pub models: Vec<Model>,
    /// Why there is none, or why one is left out, for the user.
    pub hint: String,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        // The content of a case must not leave for a proxy or another server.
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(LOOK_LIMIT)
        .build()
        .map_err(|e| e.to_string())
}

fn nothing(hint: impl Into<String>) -> Found {
    Found {
        models: vec![],
        hint: hint.into(),
    }
}

/// The status and the text at a place of the server; none when nobody answers.
async fn look(address: String) -> Option<(u16, String)> {
    let look = async {
        let response = client().ok()?.get(address).send().await.ok()?;
        let status = response.status().as_u16();
        Some((status, response.text().await.ok()?))
    };
    tokio::time::timeout(LOOK_LIMIT, look).await.ok()?
}

/// The models that can be used now. Studio loads none itself: that can take most of the memory of
/// the computer.
pub async fn find(server: &ModelServer) -> Found {
    let loaded = look(format!("{}/api/v0/models", server.address)).await;
    if server.is_lm_studio {
        return loaded_models(server, loaded);
    }
    // LM Studio at another address says more than other servers.
    let is_lm_studio = loaded.as_ref().is_some_and(|(_, text)| {
        let listed: Value = serde_json::from_str(text).unwrap_or_default();
        listed["data"][0]["state"].is_string()
    });
    if is_lm_studio {
        return loaded_models(server, loaded);
    }
    let host = server.host();
    let Some((status, text)) = look(format!("{}/v1/models", server.address)).await else {
        return nothing(format!(
            "The server for local models at {host} does not answer. Start it, or change its \
             address in Settings, \"Local models\"."
        ));
    };
    if status == 401 || status == 403 {
        return nothing(format!(
            "The server at {host} asks for a key, which Studio does not support yet."
        ));
    }
    let listed: Value = serde_json::from_str(&text).unwrap_or_default();
    let Some(listed) = listed["data"].as_array() else {
        return nothing(format!("The server at {host} gave no list of models."));
    };
    let names = listed.iter().filter_map(|model| model["id"].as_str());
    let models: Vec<Model> = names
        .take(MOST_MODELS)
        .map(|id| Model {
            id: id.into(),
            window: None,
        })
        .collect();
    match models.is_empty() {
        true => nothing(format!("The server at {host} has no model.")),
        false => Found {
            models,
            hint: String::new(),
        },
    }
}

/// The models that LM Studio has loaded and that can use tools.
fn loaded_models(server: &ModelServer, answer: Option<(u16, String)>) -> Found {
    let Some((status, text)) = answer else {
        return nothing(format!(
            "For a model on this computer, start the server of LM Studio and load a model that \
             can use tools. Studio looks for the server at {}.",
            server.host()
        ));
    };
    if status == 401 || status == 403 {
        return nothing("LM Studio asks for a token, which Studio does not support yet.");
    }
    let listed: Value = serde_json::from_str(&text).unwrap_or_default();
    let Some(listed) = listed["data"].as_array() else {
        return nothing("The program at the address of LM Studio gave no list of models.");
    };
    let mut found = Found::default();
    for model in listed.iter().filter(|model| model["state"] == "loaded") {
        let tools = model["capabilities"].as_array();
        let uses_tools = tools.is_some_and(|all| all.iter().any(|one| one == "tool_use"));
        let (Some(id), true) = (model["id"].as_str(), uses_tools) else {
            continue;
        };
        let window = model["loaded_context_length"].as_u64().unwrap_or(0);
        if window < LEAST_WINDOW {
            found.hint = format!(
                "{id} is loaded with room for {window} tokens only. Load it in LM Studio with a \
                 context length of at least {LEAST_WINDOW}, better 32768."
            );
            continue;
        }
        found.models.push(Model {
            id: id.into(),
            window: Some(window),
        });
    }
    if found.models.is_empty() && found.hint.is_empty() {
        found.hint = "LM Studio runs, but no model that can use tools is loaded. Load one there \
                      with a context length of 32768."
            .into();
    }
    found
}

/// The conversation as the model gets it, whole with every request.
#[derive(Default)]
struct Memory {
    messages: Vec<Value>,
    tools: Vec<Value>,
    /// Tokens of the last request with its answer, and the room that the model has now.
    used: u64,
    window: Option<u64>,
}

pub struct Chat {
    server: ModelServer,
    model: String,
    window: Option<u64>,
    memory: Mutex<Memory>,
}

/// What one request gave.
#[derive(Default)]
struct Reply {
    text: String,
    calls: Vec<Asked>,
    finish: String,
    /// An earlier reply of the turn had text.
    follows: bool,
}

#[derive(Default, Clone)]
struct Asked {
    id: String,
    name: String,
    arguments: String,
}

impl Chat {
    /// Tokens for which the model surely has room.
    pub fn window(&self) -> u64 {
        self.window.unwrap_or(LEAST_WINDOW)
    }

    pub fn new(server: ModelServer, model: Model) -> Self {
        Self {
            server,
            model: model.id,
            window: model.window,
            memory: Mutex::default(),
        }
    }

    pub async fn turn(&self, turn: &Turn<'_>) -> End {
        let mut memory = self.memory.lock().await;
        match self.work(turn, &mut memory).await {
            Ok(end) => end,
            Err(why) => {
                (turn.say)(Said::Problem(why));
                End::Failed
            }
        }
    }

    async fn work(&self, turn: &Turn<'_>, memory: &mut Memory) -> Result<End, String> {
        // A request for a model that was unloaded meanwhile makes LM Studio load it again.
        let models = tokio::select! {
            () = turn.ended() => return Ok(End::StoppedByUser),
            found = find(&self.server) => found.models,
        };
        let model = models.into_iter().find(|model| model.id == self.model);
        let gone = || match self.server.is_lm_studio {
            true => format!(
                "{} is not loaded any more, or has too little room. Load it in LM Studio with a \
                 context length of 32768, and send the message again.",
                self.model
            ),
            false => format!("{} does not offer {} now.", self.server.name(), self.model),
        };
        memory.window = model.map(|model| model.window).ok_or_else(gone)?;
        if memory.messages.is_empty() {
            let offer = turn.gate.offer().await.map_err(|lost| lost.why)?;
            memory.tools = offer.tools.iter().map(function).collect();
            let system = format!("{RULES}{}", offer.instructions);
            memory
                .messages
                .push(json!({"role": "system", "content": system}));
        }
        // Only the rules of Studio so far.
        let text = turn.text_for(memory.messages.len() == 1);
        memory
            .messages
            .push(json!({"role": "user", "content": text}));
        let begin = memory.messages.len();
        let mut spoke = false;
        loop {
            // The texts before and after a call are two paragraphs.
            let mut reply = Reply {
                follows: spoke,
                ..Reply::default()
            };
            let done = tokio::select! {
                biased;
                () = turn.ended() => None,
                done = self.ask(memory, turn, &mut reply) => Some(done),
            };
            let Some(done) = done else {
                // Calls of a reply that was cut off are not complete.
                memory
                    .messages
                    .push(spoken(&reply.text, "(The user stopped this answer.)"));
                return Ok(End::StoppedByUser);
            };
            spoke |= !reply.text.is_empty();
            if let Err(why) = done {
                if memory.messages.len() == begin {
                    // Nothing came of this message, so it can be sent again.
                    memory.messages.pop();
                } else {
                    memory.messages.push(spoken(&reply.text, "(No answer.)"));
                }
                let is_full = |window: u64| memory.used * 10 > window * 7;
                return Err(match memory.window.is_some_and(is_full) {
                    true => format!("{why} {FULL}"),
                    false => why,
                });
            }
            if reply.finish == "length" {
                memory.messages.push(spoken(&reply.text, "(Cut off.)"));
                return Ok(End::CutOff);
            }
            if reply.calls.is_empty() {
                memory.messages.push(spoken(&reply.text, "(No answer.)"));
                if CALL_MARKS.iter().any(|mark| reply.text.contains(mark)) {
                    return Err(match self.server.is_lm_studio {
                        true => "The model asked for a tool in a form that LM Studio did not \
                                 understand, so nothing was done. Update LM Studio, or choose \
                                 another model."
                            .into(),
                        false => "The model asked for a tool in a form that its server did not \
                                  understand, so nothing was done. Look whether the server needs \
                                  a setting for tools, or choose another model."
                            .into(),
                    });
                }
                return Ok(match reply.text.trim() {
                    "" => End::NoAnswer,
                    _ => End::Finished,
                });
            }
            let calls: Vec<Value> = reply.calls.iter().map(Asked::to_message).collect();
            memory.messages.push(json!({
                "role": "assistant", "content": reply.text, "tool_calls": calls,
            }));
            // Every call gets an answer, also after a stop: without one the next request is refused.
            for call in &reply.calls {
                let (_open, cancelled) = watch::channel(false);
                // What is not JSON goes to the gate as text, which refuses and counts it.
                let arguments = call.read().unwrap_or_else(|| json!(call.arguments));
                let answer = turn
                    .gate
                    .call(&call.name, Some(&arguments), cancelled)
                    .await;
                memory.messages.push(json!({
                    "role": "tool", "tool_call_id": call.id, "content": answer.text,
                }));
            }
            if turn.has_ended() {
                return Ok(End::StoppedByUser);
            }
        }
    }

    async fn ask(
        &self,
        memory: &mut Memory,
        turn: &Turn<'_>,
        reply: &mut Reply,
    ) -> Result<(), String> {
        let name = self.server.name();
        let gone = || match self.server.is_lm_studio {
            true => "LM Studio does not answer. Is its server still running?".to_string(),
            false => format!("{name} does not answer. Is it still running?"),
        };
        let body = json!({
            "model": self.model,
            "messages": memory.messages,
            "tools": memory.tools,
            "stream": true,
            "stream_options": {"include_usage": true},
            "max_tokens": memory.window.map_or(FEW_TOKENS, |_| MOST_TOKENS),
        });
        let mut response = client()?
            .post(format!("{}/v1/chat/completions", self.server.address))
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|_| gone())?;
        if !response.status().is_success() {
            let text = response.text().await.unwrap_or_default();
            let body = serde_json::from_str(&text).unwrap_or(Value::Null);
            return Err(fault(&name, &body["error"]));
        }
        let mut rest: Vec<u8> = Vec::new();
        let mut sign: Option<Instant> = None;
        while let Some(piece) = response.chunk().await.map_err(|_| gone())? {
            rest.extend_from_slice(&piece);
            while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = rest.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line);
                let Some(data) = line.trim().strip_prefix("data:") else {
                    continue;
                };
                let data = data.trim();
                if data == "[DONE]" {
                    return complete(&name, reply);
                }
                let part: Value = serde_json::from_str(data)
                    .map_err(|_| format!("{name} sent something unreadable."))?;
                if part.get("error").is_some() {
                    return Err(fault(&name, &part["error"]));
                }
                take(&part, turn, memory, reply, &mut sign);
            }
            if rest.len() > MOST_BYTES {
                return Err(format!("{name} sent something unreadable."));
            }
        }
        complete(&name, reply)
    }
}

fn take(
    part: &Value,
    turn: &Turn<'_>,
    memory: &mut Memory,
    reply: &mut Reply,
    sign: &mut Option<Instant>,
) {
    if let Some(prompt) = part["usage"]["prompt_tokens"].as_u64() {
        let written = part["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        memory.used = prompt + written;
        (turn.say)(Said::Context {
            used: memory.used,
            window: memory.window,
        });
    }
    let choice = &part["choices"][0];
    if let Some(finish) = choice["finish_reason"].as_str() {
        reply.finish = finish.into();
    }
    let delta = &choice["delta"];
    let mut text = delta["content"].as_str().unwrap_or("");
    if reply.text.is_empty() {
        text = text.trim_start();
    }
    if !text.is_empty() {
        if reply.text.is_empty() && reply.follows {
            (turn.say)(Said::Text("\n\n".into()));
        }
        reply.text += text;
        (turn.say)(Said::Text(text.into()));
    } else if sign.is_none_or(|last| last.elapsed() >= SIGN) {
        // Thoughts are not shown or kept, and a long call is written without a word.
        *sign = Some(Instant::now());
        (turn.say)(Said::Thinking);
    }
    for piece in delta["tool_calls"].as_array().into_iter().flatten() {
        let index = piece["index"].as_u64().unwrap_or(0) as usize;
        // The gate allows fewer calls than this for a whole turn.
        if index >= 64 {
            continue;
        }
        if reply.calls.len() <= index {
            reply.calls.resize(index + 1, Asked::default());
        }
        let call = &mut reply.calls[index];
        if let Some(id) = piece["id"].as_str().filter(|id| !id.is_empty()) {
            call.id = id.into();
        }
        call.name += piece["function"]["name"].as_str().unwrap_or("");
        call.arguments += piece["function"]["arguments"].as_str().unwrap_or("");
    }
}

/// A connection that closed in the middle is no answer, and none of its calls is carried out.
fn complete(server: &str, reply: &mut Reply) -> Result<(), String> {
    if reply.finish.is_empty() {
        return Err(match server == LM_STUDIO {
            true => "The answer of LM Studio ended in the middle.".into(),
            false => format!("{server} ended its answer in the middle."),
        });
    }
    reply.calls.retain(|call| !call.name.is_empty());
    for (index, call) in reply.calls.iter_mut().enumerate() {
        if call.id.is_empty() {
            call.id = format!("call-{index}");
        }
    }
    Ok(())
}

impl Asked {
    /// The arguments; none are an empty object.
    fn read(&self) -> Option<Value> {
        match self.arguments.trim() {
            "" => Some(json!({})),
            text => serde_json::from_str(text).ok(),
        }
    }

    /// The server reads the arguments of every earlier call again. One that it cannot read would
    /// make it refuse all later requests.
    fn to_message(&self) -> Value {
        let arguments = self.read().filter(Value::is_object);
        let arguments = arguments.unwrap_or_else(|| json!({"unreadable": self.arguments}));
        json!({
            "id": self.id, "type": "function",
            "function": {"name": self.name, "arguments": arguments.to_string()},
        })
    }
}

fn function(tool: &Value) -> Value {
    json!({"type": "function", "function": {
        "name": tool["name"], "description": tool["description"], "parameters": tool["inputSchema"],
    }})
}

/// Something has to stand between two messages of the user.
fn spoken(text: &str, otherwise: &str) -> Value {
    let text = if text.trim().is_empty() {
        otherwise
    } else {
        text
    };
    json!({"role": "assistant", "content": text})
}

fn fault(server: &str, error: &Value) -> String {
    let text = error["message"].as_str().or(error.as_str()).unwrap_or("");
    let text: String = text.chars().take(300).collect();
    match text.is_empty() {
        true => format!("{server} could not answer."),
        false => format!("{server} could not answer: {text}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_http_and_names_no_key() {
        for (typed, address) in [
            (" http://localhost:8080/ ", "http://localhost:8080"),
            ("http://127.0.0.1:11434/v1", "http://127.0.0.1:11434"),
            ("http://[::1]:8000/v1/", "http://[::1]:8000"),
            (
                "http://box.example:8000/models/v1",
                "http://box.example:8000/models",
            ),
        ] {
            assert_eq!(ModelServer::other(typed).unwrap().address(), address);
        }
        for bad in [
            "",
            "localhost:8080",
            "127.0.0.1:8080",
            "ftp://localhost",
            "file:///tmp/a",
            "https://localhost:8080",
            "http://",
            "http://me:key@localhost:8080",
            "http://localhost:8080?key=1",
        ] {
            assert!(ModelServer::other(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_user_is_told_where_the_case_goes() {
        let place = |address| ModelServer::other(address).unwrap().place();
        for own in ["http://localhost:1", "http://127.9.0.1:1", "http://[::1]:1"] {
            assert!(place(own).contains("stays on this computer"), "{own}");
        }
        for far in [
            "http://10.0.0.5:8000",
            "http://localhost.example:1",
            "http://0.0.0.0:1",
        ] {
            let place = place(far);
            assert!(place.contains("another computer"), "{place}");
        }
        assert!(place("http://10.0.0.5:8000/x").contains("goes to 10.0.0.5:8000,"));
        assert_eq!(
            ModelServer::other(SERVER).unwrap(),
            ModelServer::chosen(None).unwrap()
        );
        assert_eq!(ModelServer::chosen(None).unwrap().label(), "");
    }
}
