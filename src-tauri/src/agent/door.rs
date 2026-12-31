//! The side of the gate that an agent program talks to: an MCP server with the tools of the table.
//!
//! The server speaks for itself. It answers what it knows and passes on only calls that the
//! [`Gate`] has read, never a line as the agent wrote it.
//!
//! An agent program starts its MCP servers itself. The one that it is told to start is Studio's
//! own program with [`RELAY`], which connects it to the running Studio over a local socket. With the
//! name of a socket it is for an agent that Studio has started; without one, for an agent in a
//! terminal, see [`super::relay`].

use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, watch};

use super::gate::Gate;
use super::tools::{Answer, Offer};

/// The argument that turns Studio's program into the connection of an agent.
pub const RELAY: &str = "--agent-relay";

/// Versions that begin with a greeting, newest first.
const GREETED: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// The version in which every request says for itself who asks.
const SELF_CONTAINED: &str = "2026-07-28";
/// Longer than any call that makes sense for a case.
const LONGEST_LINE: usize = 4 * 1024 * 1024;

const NO_METHOD: i64 = -32601;
const BAD_REQUEST: i64 = -32600;
const BAD_ARGUMENTS: i64 = -32602;
const UNREADABLE: i64 = -32700;
const FAILED: i64 = -32603;

/// Who answers the requests of a connection.
pub trait Desk: Send + Sync + 'static {
    /// The other side has said who it is.
    fn greet(&self, _client: &Value) {}

    /// The tools and the words about them; else why there are none.
    fn offer(&self) -> impl Future<Output = Result<Offer, String>> + Send;

    fn call(
        &self,
        name: &str,
        arguments: Option<&Value>,
        wait: Wait,
    ) -> impl Future<Output = Reply> + Send;
}

impl Desk for Gate {
    async fn offer(&self) -> Result<Offer, String> {
        Gate::offer(self).await.map_err(|lost| lost.why)
    }

    async fn call(&self, name: &str, arguments: Option<&Value>, wait: Wait) -> Reply {
        Gate::call(self, name, arguments, wait.cancelled)
            .await
            .into()
    }
}

/// The answer to a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// The first one is the answer itself, the others are notes of Studio.
    pub texts: Vec<String>,
    pub is_error: bool,
}

impl Reply {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            texts: vec![text.into()],
            is_error: false,
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Answer::error(text).into()
    }
}

impl From<Answer> for Reply {
    fn from(answer: Answer) -> Self {
        Self {
            texts: vec![answer.text],
            is_error: answer.is_error,
        }
    }
}

/// How a call can wait.
pub struct Wait {
    /// Becomes true when the agent takes the call back or is gone.
    pub cancelled: watch::Receiver<bool>,
    signs: Option<Signs>,
}

/// Where the agent wants to hear that a call still waits.
struct Signs {
    token: Value,
    count: u64,
    answers: mpsc::UnboundedSender<Value>,
}

impl Wait {
    /// For a test: nobody takes the call back as long as the first part is kept.
    #[cfg(test)]
    pub(super) fn silent() -> (watch::Sender<bool>, Self) {
        let (open, cancelled) = watch::channel(false);
        let signs = None;
        (open, Self { cancelled, signs })
    }

    pub fn wants_signs(&self) -> bool {
        self.signs.is_some()
    }

    /// Tell the agent that the call still waits, if it wants to hear that.
    pub fn sign(&mut self, text: &str) {
        let Some(signs) = &mut self.signs else {
            return;
        };
        signs.count += 1;
        let _ = signs.answers.send(json!({
            "jsonrpc": "2.0", "method": "notifications/progress",
            "params": {"progressToken": signs.token, "progress": signs.count, "message": text},
        }));
    }
}

/// Serve one agent until it hangs up. Its open questions end with it.
pub async fn serve<D: Desk>(
    desk: Arc<D>,
    input: impl AsyncRead + Unpin,
    output: impl AsyncWrite + Unpin,
) {
    let (answers, mut outgoing) = mpsc::unbounded_channel::<Value>();
    let reading = async move {
        let mut input = BufReader::new(input);
        let (gone, _) = watch::channel(false);
        let calls = Calls::default();
        while let Some(line) = next_line(&mut input, LONGEST_LINE).await {
            if !line.trim_ascii().is_empty() {
                receive(&desk, &line, &answers, &gone, &calls);
            }
        }
        gone.send_replace(true);
    };
    let writing = async move {
        let mut output = output;
        while let Some(message) = outgoing.recv().await {
            let line = format!("{message}\n");
            // An agent that no longer listens is noticed when it closes its side.
            let _ = output.write_all(line.as_bytes()).await;
            let _ = output.flush().await;
        }
    };
    tokio::join!(reading, writing);
}

/// The calls that an agent can still take back, by the identifier that it gave them.
type Calls = Arc<Mutex<HashMap<String, watch::Sender<bool>>>>;

/// `None` at the end, and for a line that is too long to be meant.
pub(super) async fn next_line(
    input: &mut (impl AsyncBufRead + Unpin),
    longest: usize,
) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    loop {
        let part = input.fill_buf().await.ok()?;
        if part.is_empty() {
            return (!line.is_empty()).then_some(line);
        }
        let end = part.iter().position(|byte| *byte == b'\n');
        let used = end.map_or(part.len(), |end| end + 1);
        line.extend_from_slice(&part[..used]);
        input.consume(used);
        if line.len() > longest {
            return None;
        }
        if end.is_some() {
            return Some(line);
        }
    }
}

fn receive<D: Desk>(
    desk: &Arc<D>,
    line: &[u8],
    answers: &mpsc::UnboundedSender<Value>,
    gone: &watch::Sender<bool>,
    calls: &Calls,
) {
    let send = |id: &Value, result: Result<Value, (i64, String)>| {
        let _ = answers.send(reply(id, result));
    };
    let message = match serde_json::from_slice::<Value>(line) {
        Ok(Value::Object(message)) => message,
        Ok(_) => {
            return send(
                &Value::Null,
                Err((BAD_REQUEST, "Send one request in a line.".into())),
            )
        }
        Err(_) => return send(&Value::Null, Err((UNREADABLE, "This is not JSON.".into()))),
    };
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        // Studio asks the agent nothing, so there is no answer to expect either.
        return;
    };
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let id = match message.get("id") {
        Some(id) if id.is_string() || id.is_number() => id.clone(),
        Some(_) => {
            return send(
                &Value::Null,
                Err((BAD_REQUEST, "The id has to be a text or a number.".into())),
            )
        }
        None => {
            if method == "notifications/cancelled" {
                if let Some(call) = lock(calls).get(&params["requestId"].to_string()) {
                    call.send_replace(true);
                }
            }
            return;
        }
    };
    let (cancel, cancelled) = watch::channel(false);
    let key = id.to_string();
    if method == "tools/call" && lock(calls).insert(key.clone(), cancel.clone()).is_some() {
        lock(calls).remove(&key);
        return send(&id, Err((BAD_REQUEST, "This id is in use.".into())));
    }
    // Here and not in the task, so that a call which follows is known to come from this one.
    let clients = [
        &params["clientInfo"],
        &params["_meta"]["io.modelcontextprotocol/clientInfo"],
    ];
    if let Some(client) = clients.into_iter().find(|client| client.is_object()) {
        desk.greet(client);
    }
    let (desk, answers, calls) = (desk.clone(), answers.clone(), calls.clone());
    let mut gone = gone.subscribe();
    let token = &params["_meta"]["progressToken"];
    let wait = Wait {
        cancelled,
        signs: (token.is_string() || token.is_number()).then(|| Signs {
            token: token.clone(),
            count: 0,
            answers: answers.clone(),
        }),
    };
    let method = method.to_string();
    // Every request has a task of its own: one that waits for the user holds up no other, and an
    // allowed change is completed after the agent has gone.
    tokio::spawn(async move {
        let answer = answer(&*desk, &method, params, wait);
        tokio::pin!(answer);
        let result = tokio::select! {
            result = &mut answer => result,
            () = async { let _ = gone.wait_for(|gone| *gone).await; } => {
                cancel.send_replace(true);
                answer.await
            }
        };
        lock(&calls).remove(&key);
        let _ = answers.send(reply(&id, result));
    });
}

fn lock(calls: &Calls) -> std::sync::MutexGuard<'_, HashMap<String, watch::Sender<bool>>> {
    calls.lock().unwrap_or_else(|e| e.into_inner())
}

fn reply(id: &Value, result: Result<Value, (i64, String)>) -> Value {
    match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
        }
    }
}

async fn answer(
    desk: &impl Desk,
    method: &str,
    params: Value,
    wait: Wait,
) -> Result<Value, (i64, String)> {
    let offer = || async { desk.offer().await.map_err(|why| (FAILED, why)) };
    let result = match method {
        "initialize" => greeting(&params, offer().await?),
        "server/discover" => {
            let instructions = offer().await?.instructions;
            json!({
                "supportedVersions": [SELF_CONTAINED],
                "capabilities": {"tools": {}},
                "instructions": instructions,
            })
        }
        "tools/list" => json!({"tools": offer().await?.tools}),
        "tools/call" => call(desk, &params, wait).await?,
        "ping" => json!({}),
        // Some agents ask for these although they are not offered.
        "resources/list" => json!({"resources": []}),
        "resources/templates/list" => json!({"resourceTemplates": []}),
        "prompts/list" => json!({"prompts": []}),
        _ => return Err((NO_METHOD, "Method not found".into())),
    };
    Ok(in_form(method, &params, result))
}

fn greeting(params: &Value, offer: Offer) -> Value {
    let asked = params["protocolVersion"].as_str().unwrap_or("");
    let version = GREETED
        .into_iter()
        .find(|known| *known == asked)
        .unwrap_or(GREETED[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {}},
        "serverInfo": server_info(),
        "instructions": offer.instructions,
    })
}

fn server_info() -> Value {
    json!({"name": "numerixweave", "title": "NumerixWeave", "version": env!("CARGO_PKG_VERSION")})
}

async fn call(desk: &impl Desk, params: &Value, wait: Wait) -> Result<Value, (i64, String)> {
    let empty = Map::new();
    let given = params.as_object().unwrap_or(&empty);
    let unknown = given
        .keys()
        .find(|key| !["name", "arguments", "_meta"].contains(&key.as_str()));
    if let Some(unknown) = unknown {
        return Err((BAD_ARGUMENTS, format!("A call has no member {unknown:?}.")));
    }
    let name = given
        .get("name")
        .and_then(Value::as_str)
        .ok_or((BAD_ARGUMENTS, "A call needs a name.".to_string()))?;
    let reply = desk.call(name, given.get("arguments"), wait).await;
    let content = reply.texts.iter();
    let content: Vec<Value> = content
        .map(|text| json!({"type": "text", "text": text}))
        .collect();
    Ok(json!({"content": content, "isError": reply.is_error}))
}

/// Results of the version without a greeting carry more members.
fn in_form(method: &str, params: &Value, mut result: Value) -> Value {
    let version = &params["_meta"]["io.modelcontextprotocol/protocolVersion"];
    if version != SELF_CONTAINED {
        return result;
    }
    result["resultType"] = json!("complete");
    result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": server_info()});
    if method != "tools/call" {
        result["ttlMs"] = json!(0);
        result["cacheScope"] = json!("private");
    }
    result
}

/// The socket on which agent programs reach the gate. It is gone when this is dropped.
#[cfg(unix)]
pub struct Door {
    folder: tempfile::TempDir,
    listening: tokio::task::JoinHandle<()>,
}

#[cfg(unix)]
impl Door {
    pub fn open(gate: Arc<Gate>) -> std::io::Result<Self> {
        // The folder is readable for this user only, which holds on every Unix; the rights of the
        // socket itself do not count on some.
        let folder = tempfile::Builder::new().prefix("nw-studio-").tempdir()?;
        let listener = tokio::net::UnixListener::bind(folder.path().join(SOCKET))?;
        let listening = tokio::spawn(async move {
            // The connections end with the door.
            let mut connections = tokio::task::JoinSet::new();
            while let Ok((stream, _)) = listener.accept().await {
                while connections.try_join_next().is_some() {}
                let (input, output) = stream.into_split();
                connections.spawn(serve(gate.clone(), input, output));
            }
        });
        Ok(Self { folder, listening })
    }

    /// The command that an agent program is given as its MCP server.
    pub fn command(&self) -> std::io::Result<(std::path::PathBuf, [std::ffi::OsString; 2])> {
        Ok((
            std::env::current_exe()?,
            [RELAY.into(), self.folder.path().join(SOCKET).into()],
        ))
    }
}

#[cfg(unix)]
const SOCKET: &str = "agent";

#[cfg(unix)]
impl Drop for Door {
    fn drop(&mut self) {
        self.listening.abort();
    }
}

/// Serve the program that has started this one, until it hangs up. True when it worked.
pub(super) fn on_standard_streams(desk: impl Desk) -> bool {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return false;
    };
    runtime.block_on(serve(
        Arc::new(desk),
        tokio::io::stdin(),
        tokio::io::stdout(),
    ));
    runtime.shutdown_background();
    true
}

/// Connect standard input and output with the socket until one side closes. True when it worked.
#[cfg(unix)]
pub fn relay(socket: &std::ffi::OsStr) -> bool {
    let work = async {
        let (mut from_gate, mut to_gate) =
            tokio::net::UnixStream::connect(socket).await?.into_split();
        let (mut input, mut output) = (tokio::io::stdin(), tokio::io::stdout());
        let sending = async {
            tokio::io::copy(&mut input, &mut to_gate).await?;
            to_gate.shutdown().await
        };
        let receiving = async {
            let mut buffer = vec![0; 64 * 1024];
            loop {
                let count = tokio::io::AsyncReadExt::read(&mut from_gate, &mut buffer).await?;
                if count == 0 {
                    return Ok(());
                }
                output.write_all(&buffer[..count]).await?;
                output.flush().await?;
            }
        };
        tokio::select! {
            // Answers may still be on their way after the agent has said everything.
            done = async { tokio::try_join!(sending, async { std::future::pending::<std::io::Result<()>>().await }) } => done.map(|_| ()),
            done = receiving => done,
        }
    };
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return false;
    };
    let done: std::io::Result<()> = runtime.block_on(work);
    // A read of standard input that nobody ends would hold up a normal shutdown.
    runtime.shutdown_background();
    done.is_ok()
}

#[cfg(not(unix))]
pub fn relay(_socket: &std::ffi::OsStr) -> bool {
    false
}
