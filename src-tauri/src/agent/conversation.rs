//! One conversation between the user, an agent and the open case.
//!
//! Everything that happens passes through one queue, from which the history is written and the
//! window is told, so both have the same order.

use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager};
use tokio::sync::{mpsc, watch, Mutex};
use tokio::time::Instant;

#[cfg(unix)]
use super::address;
#[cfg(unix)]
use super::agy::{self, Agy};
#[cfg(unix)]
use super::codex::{self, Codex};
use super::earlier;
use super::gate::{Closed, End, Event, Gate};
use super::history::{new_id, Before, Entry, History, Point, Writer};
use super::local::{self, Chat, Model, ModelServer};
use super::stand_in;
#[cfg(unix)]
use super::terminal::{Admission, Limits, Link, LinkState, Reception, Terminal};
use super::tools::{CaseTools, Launch};
use crate::documents::ChosenFiles;
use crate::results::{load_settings, save_settings, SETTINGS};
use crate::{folders, workspace};

/// The window hears of new text at this pace. A model can send hundreds of pieces in a second.
const PACE: Duration = Duration::from_millis(100);
/// The longest time for one call of the case tools. Building a mesh can take minutes.
const CALL_LIMIT: Duration = Duration::from_secs(600);
/// How long an agent may take to stop.
const STOP_LIMIT: Duration = Duration::from_secs(5);
/// How long an agent may take to end its program and to delete what that has saved. Longer than its
/// steps take together, because what is left after this stays.
const CLOSE_LIMIT: Duration = Duration::from_secs(20);
const EVENT: &str = "agent://event";
pub(super) const CHANGED: &str =
    "(Studio: the case was changed since your last answer. Read it again.)";

/// In the place of a message of the user whose words Studio does not know.
#[cfg(unix)]
const ASKED_IN_TERMINAL: &str = "(Asked in the terminal)";

/// What an agent says during a turn.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    Text(String),
    /// Tokens in the context after the last call of the model, as the agent reports them.
    Context {
        used: u64,
        window: Option<u64>,
    },
    /// The agent is at work without words to show.
    Thinking,
    /// Why the agent cannot answer, in the words of Studio.
    Problem(String),
}

/// What an agent gets for one message of the user.
pub struct Turn<'a> {
    pub text: &'a str,
    /// The record of an earlier conversation, for an agent that remembers nothing yet.
    earlier: Option<&'a str>,
    pub case: &'a Path,
    pub gate: &'a Arc<Gate>,
    pub say: &'a (dyn Fn(Said) + Send + Sync),
    id: u64,
    ended: watch::Receiver<u64>,
}

impl Turn<'_> {
    pub(super) fn id(&self) -> u64 {
        self.id
    }

    /// The text for an agent. One that `is_new` has nothing in its memory, also when its program had
    /// to be started again, and is told the earlier conversation first.
    pub fn text_for(&self, is_new: bool) -> String {
        match self.earlier.filter(|_| is_new) {
            Some(record) => format!("{record}\n\n{}", self.text),
            None => self.text.into(),
        }
    }

    /// What the user is told when the program of an agent had to be started again.
    pub fn forgotten(&self, name: &str) -> Said {
        Said::Problem(match self.earlier {
            None => format!(
                "{name} had to be started again, so it does not know the conversation before this \
                 message."
            ),
            Some(_) => format!(
                "{name} had to be started again. It is told the earlier conversation again, but \
                 does not know what was said in this one before this message."
            ),
        })
    }

    /// The user, or the gate, has ended the turn.
    pub async fn ended(&self) {
        let _ = self.ended.clone().wait_for(|turn| *turn >= self.id).await;
    }

    pub fn has_ended(&self) -> bool {
        *self.ended.borrow() >= self.id
    }
}

pub enum Agent {
    StandIn,
    Local(Chat),
    #[cfg(unix)]
    Terminal(Arc<Terminal>),
    #[cfg(unix)]
    Codex(Codex),
    #[cfg(unix)]
    Agy(Agy),
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    /// Where the content of the case goes.
    pub place: String,
    /// What the user should know before choosing it; "" for nothing.
    pub note: String,
    /// How far it was tried; "" for an agent that belongs to the normal use.
    pub label: &'static str,
    /// Studio's program as a terminal starts it, for an agent that the user starts there.
    pub program: Option<String>,
}

const EXPERIMENTAL: &str = "experimental";

const STAND_IN: &str = "stand-in";
const LOCAL: &str = "local:";
#[cfg(unix)]
const TERMINAL: &str = "terminal";
#[cfg(unix)]
const CODEX: &str = "codex";
#[cfg(unix)]
const AGY: &str = "agy";

fn stand_in_info() -> AgentInfo {
    AgentInfo {
        id: STAND_IN.into(),
        name: "Stand-in without a model".into(),
        place: "Stays on this computer".into(),
        note: String::new(),
        label: "",
        program: None,
    }
}

/// The user starts this one, so there is nothing to look for but Studio's own program.
#[cfg(unix)]
fn terminal_info() -> Result<AgentInfo, String> {
    Ok(AgentInfo {
        id: TERMINAL.into(),
        name: "Agent from a terminal".into(),
        place: "Case content goes to the provider of the program that you connect".into(),
        note: "Claude Code, Codex and others, which you start in a terminal as always. Such a \
               program has its own tools for files and commands, so it can also change the case \
               without asking you here. Studio notices that, but cannot prevent it."
            .into(),
        label: "",
        program: Some(own_program()?),
    })
}

/// Studio's program at a place that stays the same.
#[cfg(unix)]
fn own_program() -> Result<String, String> {
    // An AppImage unpacks itself to another folder at each start.
    let image = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let program = match image.filter(|image| image.is_file()) {
        Some(image) => image,
        None => std::env::current_exe().map_err(|e| e.to_string())?,
    };
    let program = program.to_str().ok_or(
        "Studio is in a folder whose name has unusual characters, so no terminal can connect to it.",
    )?;
    // macOS runs a program that was downloaded and not moved from a folder of its own.
    if program.contains("/AppTranslocation/") {
        return Err(
            "To connect an agent from a terminal, move Studio to the folder Applications and start \
             it from there."
                .into(),
        );
    }
    Ok(program.into())
}

#[cfg(unix)]
fn codex_info() -> AgentInfo {
    AgentInfo {
        id: CODEX.into(),
        name: "Codex".into(),
        place: "Case content goes to OpenAI, through your own Codex".into(),
        note: "Studio cannot switch off everything of its own: it keeps a few small tools, which \
               its sandbox keeps from changing files, and it reads your AGENTS.md."
            .into(),
        label: EXPERIMENTAL,
        program: None,
    }
}

#[cfg(unix)]
fn agy_info() -> AgentInfo {
    AgentInfo {
        id: AGY.into(),
        name: "Antigravity".into(),
        place: "Case content goes to Google, through your own Antigravity".into(),
        note: "It saves each conversation on this computer. Studio deletes that at the end, but \
               not after a crash, and a small file that cannot be read may stay. It also starts \
               servers from your own settings, which it cannot use here."
            .into(),
        label: EXPERIMENTAL,
        program: None,
    }
}

fn local_info(server: &ModelServer, model: &Model) -> AgentInfo {
    AgentInfo {
        // With the address, or a choice made before a change in Settings would go to another place.
        id: format!("{LOCAL}{} {}", server.address(), model.id),
        name: model.id.clone(),
        place: server.place(),
        note: String::new(),
        label: server.label(),
        program: None,
    }
}

impl Agent {
    async fn turn(&self, turn: &Turn<'_>) -> End {
        match self {
            Self::StandIn => stand_in::turn(turn).await,
            Self::Local(chat) => chat.turn(turn).await,
            #[cfg(unix)]
            Self::Terminal(terminal) => terminal.turn(turn).await,
            #[cfg(unix)]
            Self::Codex(codex) => codex.turn(turn).await,
            #[cfg(unix)]
            Self::Agy(agy) => agy.turn(turn).await,
        }
    }

    /// End the program of the agent, if it has one.
    async fn close(&self) {
        match self {
            #[cfg(unix)]
            Self::Codex(codex) => codex.close().await,
            #[cfg(unix)]
            Self::Agy(agy) => agy.close().await,
            _ => {}
        }
    }
}

/// What the window is told beside the events of the gate.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum News {
    Gate(Event),
    Own(Own),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Own {
    Text {
        text: String,
    },
    Context {
        used: u64,
        window: Option<u64>,
    },
    Thinking,
    Problem {
        text: String,
    },
    /// The agent is ready for the next message.
    Ready,
    /// Whether a program in a terminal is connected.
    #[cfg(unix)]
    Link(Link),
    /// A program in the terminal wants to begin. The window locks the case and admits it.
    Asked {
        id: u64,
    },
    /// The turn that was asked for in the terminal has begun.
    Begun,
    /// The turn ended before the agent has seen the message.
    NotTaken {
        text: String,
    },
}

/// What a turn is for.
enum Ask {
    Message {
        text: String,
        /// The case as the window shows it, if there is a window.
        shown: Option<String>,
    },
    /// The user has asked in the terminal. Studio does not know the words.
    #[cfg(unix)]
    InTerminal {
        /// The case as the window shows it.
        shown: String,
    },
}

enum Post {
    User(String),
    #[cfg(unix)]
    AskedInTerminal,
    Said(Said),
    /// An answer to a turn that has ended.
    #[cfg(unix)]
    Late(String),
    Gate(Event),
    Own(Own),
    Close,
}

type Tell = Box<dyn Fn(News) + Send + Sync>;

pub struct Conversation {
    pub id: String,
    pub gate: Arc<Gate>,
    case: PathBuf,
    agent: Agent,
    is_working: AtomicBool,
    /// The record of an earlier conversation.
    earlier: std::sync::OnceLock<String>,
    post: mpsc::UnboundedSender<Post>,
    /// The number of the last turn that has ended.
    ended: watch::Receiver<u64>,
    recording: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Conversation {
    pub fn start(
        id: String,
        case: &Path,
        agent: Agent,
        tools: CaseTools,
        writer: Writer,
        tell: impl Fn(News) + Send + Sync + 'static,
    ) -> Result<Arc<Self>, String> {
        let (post, posts) = mpsc::unbounded_channel();
        let (end, ended) = watch::channel(0);
        let gate_post = post.clone();
        #[cfg(unix)]
        let terminal = match &agent {
            Agent::Terminal(terminal) => Some(terminal.clone()),
            _ => None,
        };
        let gate = Gate::new(case, tools, move |event| {
            let ended = match event {
                Event::TurnEnded { turn, end } => Some((turn, end)),
                _ => None,
            };
            let _ = gate_post.send(Post::Gate(event));
            let Some((turn, how)) = ended else {
                return;
            };
            #[cfg(unix)]
            if let Some(terminal) = &terminal {
                let text = terminal.turn_ended(turn, how);
                let text = text.map(|text| Own::NotTaken { text });
                for news in text.into_iter().chain([Own::Link(terminal.link())]) {
                    let _ = gate_post.send(Post::Own(news));
                }
            }
            #[cfg(not(unix))]
            let _ = how;
            end.send_replace(turn);
        })?;
        let recording = tokio::spawn(record(posts, writer, Box::new(tell)));
        Ok(Arc::new(Self {
            id,
            gate,
            case: case.to_path_buf(),
            agent,
            is_working: AtomicBool::new(false),
            earlier: std::sync::OnceLock::new(),
            post,
            ended,
            recording: Mutex::new(Some(recording)),
        }))
    }

    /// An agent that remembers nothing is told this before the message. Once, before the first one.
    pub fn go_on_from(&self, record: String) {
        let _ = self.earlier.set(record);
    }

    /// Give a message to the agent. Returns when it has begun; the rest comes as news.
    pub async fn send(self: &Arc<Self>, text: String) -> Result<(), String> {
        self.begin(Ask::Message { text, shown: None })
            .await
            .map(drop)
    }

    /// The same from a window that shows this text of the case. Refused when the file has another
    /// one.
    pub async fn send_about(self: &Arc<Self>, text: String, shown: String) -> Result<(), String> {
        let shown = Some(shown);
        self.begin(Ask::Message { text, shown }).await.map(drop)
    }

    /// Returns the number of the turn.
    async fn begin(self: &Arc<Self>, ask: Ask) -> Result<u64, String> {
        // The program for which the user has written. Another one can be there when the turn opens.
        #[cfg(unix)]
        let reader = match (&self.agent, &ask) {
            (Agent::Terminal(terminal), Ask::Message { .. }) => Some(terminal.connected()?),
            _ => None,
        };
        if self.is_working.swap(true, Ordering::SeqCst) {
            return Err("The agent is still working on the message before.".into());
        }
        let changed = self.gate.changed_since_last_turn();
        let begun = match &ask {
            Ask::Message { shown: None, .. } => self.gate.begin(None).await,
            Ask::Message {
                shown: Some(shown), ..
            } => self.gate.begin_shown(shown, true).await,
            #[cfg(unix)]
            Ask::InTerminal { shown } => self.gate.begin_shown(shown, false).await,
        };
        let turn = match begun {
            Ok(turn) => turn,
            Err(why) => {
                self.is_working.store(false, Ordering::SeqCst);
                return Err(why);
            }
        };
        let text = match ask {
            Ask::Message { text, .. } => {
                let _ = self.post.send(Post::User(text.clone()));
                match changed {
                    true => format!("{CHANGED}\n\n{text}"),
                    false => text,
                }
            }
            #[cfg(unix)]
            Ask::InTerminal { .. } => {
                let _ = self.post.send(Post::AskedInTerminal);
                String::new()
            }
        };
        #[cfg(unix)]
        if let Agent::Terminal(terminal) = &self.agent {
            let message = reader.map(|reader| (text.clone(), reader));
            if message.is_none() {
                terminal.note_begin(changed);
            }
            terminal.open(turn, message, &self.gate);
        }
        let this = self.clone();
        tokio::spawn(async move {
            let own = this.clone();
            // In a task of its own, so that a panic there ends the turn like any other failure.
            let work = tokio::spawn(async move {
                let post = own.post.clone();
                let turn = Turn {
                    text: &text,
                    earlier: own.earlier.get().map(String::as_str),
                    case: &own.case,
                    gate: &own.gate,
                    say: &move |said| {
                        let _ = post.send(Post::Said(said));
                    },
                    id: turn,
                    ended: own.ended.clone(),
                };
                own.agent.turn(&turn).await
            });
            let end = work.await.unwrap_or(End::NoAnswer);
            this.gate.end(turn, end).await;
            // A stop may be ending the turn at this moment, and waits for a change to be written.
            let _ = this.ended.clone().wait_for(|last| *last >= turn).await;
            #[cfg(unix)]
            if let Agent::Terminal(terminal) = &this.agent {
                terminal.settle(&this.gate);
            }
            this.is_working.store(false, Ordering::SeqCst);
            this.tell(Own::Ready);
        });
        Ok(turn)
    }

    pub async fn stop(&self) {
        self.gate.stop().await;
    }

    pub(super) fn tell(&self, news: Own) {
        let _ = self.post.send(Post::Own(news));
    }

    pub fn is_working(&self) -> bool {
        self.is_working.load(Ordering::SeqCst)
    }

    /// End everything. The history is complete when this returns.
    pub async fn close(&self) {
        #[cfg(unix)]
        if let Agent::Terminal(terminal) = &self.agent {
            // First, so that the program hears of this and not of a stop.
            terminal.close();
        }
        self.gate.close().await;
        let Some(recording) = self.recording.lock().await.take() else {
            return;
        };
        let end = async {
            // The agent has been told to stop.
            while self.is_working() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let _ = tokio::time::timeout(STOP_LIMIT, end).await;
        // An agent that is still in a turn ends its program itself, or loses it with Studio.
        let _ = tokio::time::timeout(CLOSE_LIMIT, self.agent.close()).await;
        let _ = self.post.send(Post::Close);
        let _ = recording.await;
    }
}

/// What only an agent in a terminal needs.
#[cfg(unix)]
impl Conversation {
    pub(super) fn agent(&self) -> &Agent {
        &self.agent
    }

    pub(super) fn case(&self) -> &Path {
        &self.case
    }

    pub(super) fn earlier(&self) -> Option<&str> {
        self.earlier.get().map(String::as_str)
    }

    pub(super) fn tell_late(&self, text: String) {
        let _ = self.post.send(Post::Late(text));
    }

    /// Open a turn for what the user has asked in the terminal. The window has locked the case, and
    /// is told also when this fails.
    pub(super) async fn begin_from_terminal(
        self: &Arc<Self>,
        shown: String,
    ) -> Result<u64, String> {
        let begun = self.begin(Ask::InTerminal { shown }).await;
        if let Err(why) = &begun {
            self.tell(Own::Problem { text: why.clone() });
            self.tell(Own::Ready);
        }
        begun
    }

    fn terminal(&self) -> Result<&Terminal, String> {
        match &self.agent {
            Agent::Terminal(terminal) => Ok(terminal),
            _ => Err("This agent was not started in a terminal.".into()),
        }
    }

    /// The window lets a turn begin, or says why not. `shown` is the text of the case that it shows.
    /// False when nobody waits for that any more.
    pub fn admit(&self, id: u64, admission: Admission, shown: String) -> Result<bool, String> {
        Ok(self.terminal()?.admit(id, admission, shown))
    }

    /// End what was asked for in the terminal, because the user writes a message now.
    pub fn take_over(&self) -> Result<(), String> {
        self.terminal()?.give_way();
        Ok(())
    }

    /// Let requests from the terminal through again after a stop.
    pub fn let_go_on(&self) -> Result<(), String> {
        let terminal = self.terminal()?;
        self.gate.let_go_on();
        terminal.let_go_on();
        self.tell(Own::Link(terminal.link()));
        Ok(())
    }
}

/// Write the history and tell the window, in the order in which things happened.
async fn record(mut posts: mpsc::UnboundedReceiver<Post>, mut writer: Writer, tell: Tell) {
    let mut fresh = String::new();
    let mut spoken = String::new();
    let mut due: Option<Instant> = None;
    let mut context = None;
    let mut is_open = false;
    #[cfg(unix)]
    let mut link = LinkState::Waiting;
    loop {
        let post = tokio::select! {
            biased;
            post = posts.recv() => post,
            () = until(due) => {
                due = None;
                tell_text(&tell, &mut fresh);
                continue;
            }
        };
        let Some(post) = post else {
            return;
        };
        if let Post::Said(Said::Text(text)) = post {
            // What an agent says after the end of its turn belongs to no message.
            if is_open {
                fresh += &text;
                spoken += &text;
                due = due.or_else(|| Some(Instant::now() + PACE));
            }
            continue;
        }
        due = None;
        tell_text(&tell, &mut fresh);
        match post {
            Post::User(text) => {
                is_open = true;
                writer.add(json!({"kind": "user", "text": text}), false);
            }
            #[cfg(unix)]
            Post::AskedInTerminal => {
                is_open = true;
                writer.add(
                    json!({"kind": "user", "text": ASKED_IN_TERMINAL, "from": "terminal"}),
                    false,
                );
                tell(News::Own(Own::Begun));
            }
            #[cfg(unix)]
            Post::Late(text) => {
                write_spoken(&mut writer, &mut spoken);
                writer.add(json!({"kind": "agent", "text": text}), false);
                // A paragraph of its own, whatever came before.
                tell(News::Own(Own::Text {
                    text: format!("\n\n{text}"),
                }));
            }
            Post::Said(Said::Context { used, window }) => {
                if is_open {
                    context = Some((used, window));
                    tell(News::Own(Own::Context { used, window }));
                }
            }
            Post::Said(Said::Text(_)) => {}
            Post::Said(Said::Thinking) => {
                if is_open {
                    tell(News::Own(Own::Thinking));
                }
            }
            Post::Said(Said::Problem(text)) => {
                if is_open {
                    write_spoken(&mut writer, &mut spoken);
                    writer.add(json!({"kind": "problem", "text": text}), false);
                    tell(News::Own(Own::Problem { text }));
                }
            }
            Post::Gate(event) => {
                if !matches!(event, Event::CallEnded { .. }) {
                    write_spoken(&mut writer, &mut spoken);
                }
                if let Some((line, keep)) = line_of(&event, context) {
                    writer.add(line, keep);
                }
                is_open &= !matches!(event, Event::TurnEnded { .. });
                tell(News::Gate(event));
            }
            Post::Own(own) => {
                #[cfg(unix)]
                if let Own::Link(now) = &own {
                    if now.state != link {
                        link = now.state;
                        let is_there = link == LinkState::Connected;
                        let kind = if is_there {
                            "connected"
                        } else {
                            "disconnected"
                        };
                        writer.add(json!({"kind": kind, "name": now.name}), false);
                    }
                }
                tell(News::Own(own));
            }
            Post::Close => return,
        }
    }
}

async fn until(due: Option<Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(due).await,
        None => std::future::pending().await,
    }
}

fn tell_text(tell: &Tell, fresh: &mut String) {
    if !fresh.is_empty() {
        let text = std::mem::take(fresh);
        tell(News::Own(Own::Text { text }));
    }
}

fn write_spoken(writer: &mut Writer, spoken: &mut String) {
    if !spoken.trim().is_empty() {
        writer.add(json!({"kind": "agent", "text": spoken}), false);
    }
    spoken.clear();
}

/// The line of the history for an event, and whether it has to be on the disk at once.
fn line_of(event: &Event, context: Option<(u64, Option<u64>)>) -> Option<(Value, bool)> {
    Some(match event {
        Event::Call { tool, file, .. } => {
            (json!({"kind": "call", "tool": tool, "file": file}), false)
        }
        Event::CallEnded { .. } => return None,
        Event::Card(card) => {
            let line = json!({
                "kind": "card", "id": card.id, "tool": card.tool, "file": card.file,
                "arguments": card.arguments, "opens": card.opens,
            });
            (line, false)
        }
        Event::CardClosed { id, how } => (
            json!({"kind": "answer", "id": id, "how": how}),
            *how == Closed::Yes,
        ),
        Event::Outcome {
            id,
            outcome,
            files,
            before,
            after,
        } => {
            let line = json!({
                "kind": "outcome", "id": id, "outcome": outcome, "files": files,
                "before": before, "after": after,
            });
            (line, true)
        }
        Event::TurnEnded { end, .. } => {
            let (used, window) =
                context.map_or((None, None), |(used, window)| (Some(used), window));
            let line = json!({"kind": "end", "end": end, "context": used, "window": window});
            (line, true)
        }
    })
}

// --- For the window ---------------------------------------------------------------------------

/// The conversation that the window shows. There is one at a time.
#[derive(Default)]
pub struct Agents {
    open: Mutex<Option<Open>>,
    /// Where programs in a terminal arrive, from the first time that the user wants one.
    #[cfg(unix)]
    reception: Mutex<Option<Reception>>,
}

struct Open {
    conversation: Arc<Conversation>,
    /// Settings of its case tools; removed with it.
    _settings: tempfile::TempDir,
}

#[derive(Debug, Clone, Serialize)]
struct Message {
    conversation: String,
    #[serde(flatten)]
    news: News,
}

impl Agents {
    async fn conversation(&self) -> Result<Arc<Conversation>, String> {
        let open = self.open.lock().await;
        let open = open.as_ref().ok_or("There is no open conversation.")?;
        Ok(open.conversation.clone())
    }

    pub async fn close(&self) {
        let open = self.open.lock().await.take();
        #[cfg(unix)]
        if let Some(reception) = &*self.reception.lock().await {
            reception.lead_to(None);
        }
        if let Some(open) = open {
            open.conversation.close().await;
        }
    }

    /// Take the address for programs in a terminal, unless this Studio has it.
    #[cfg(unix)]
    async fn open_reception(&self, folder: &Path) -> Result<(), String> {
        let mut reception = self.reception.lock().await;
        if !reception.as_ref().is_some_and(Reception::is_there) {
            // The old one goes first: it may still hold the lock.
            *reception = None;
            *reception = Some(Reception::open(folder)?);
        }
        Ok(())
    }
}

type Shared<'a> = tauri::State<'a, Agents>;

fn data_folder(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

fn history(app: &tauri::AppHandle) -> Result<History, String> {
    Ok(History::new(data_folder(app)?.join("conversations")))
}

fn keeps(app: &tauri::AppHandle) -> Result<bool, String> {
    let settings = load_settings(&data_folder(app)?.join("settings.toml"))?;
    Ok(!settings.forget_conversations)
}

fn model_server(app: &tauri::AppHandle) -> Result<ModelServer, String> {
    let settings = load_settings(&data_folder(app)?.join("settings.toml"))?;
    ModelServer::chosen(settings.local_server.as_deref())
}

/// The server for local models, as the settings show it.
#[derive(Debug, Serialize)]
pub struct LocalServer {
    address: String,
    usual: &'static str,
    /// Where the content of a case goes.
    place: String,
    label: &'static str,
}

impl From<ModelServer> for LocalServer {
    fn from(server: ModelServer) -> Self {
        Self {
            address: server.address().into(),
            usual: local::SERVER,
            place: server.place(),
            label: server.label(),
        }
    }
}

#[tauri::command]
pub fn local_server(app: tauri::AppHandle) -> Result<LocalServer, String> {
    model_server(&app).map(Into::into)
}

/// Use the server at this address from now on; "" for LM Studio at its usual one.
#[tauri::command]
pub fn save_local_server(app: tauri::AppHandle, address: String) -> Result<LocalServer, String> {
    let address = Some(address.trim()).filter(|address| !address.is_empty());
    let server = ModelServer::chosen(address)?;
    let _one_at_a_time = SETTINGS.lock().map_err(|_| "state poisoned".to_string())?;
    let file = data_folder(&app)?.join("settings.toml");
    let mut settings = load_settings(&file)?;
    let is_usual = server.address() == local::SERVER;
    settings.local_server = (!is_usual).then(|| server.address().into());
    save_settings(&file, &settings)?;
    Ok(server.into())
}

/// The agents that the user can choose.
#[tauri::command]
pub async fn agent_list(app: tauri::AppHandle) -> Offered {
    let server = model_server(&app);
    let local = async {
        match &server {
            Ok(server) => local::find(server).await,
            Err(why) => local::Found {
                models: vec![],
                hint: format!("The server for local models cannot be used: {why}"),
            },
        }
    };
    let mut agents: Vec<AgentInfo> = vec![];
    let mut hints: Vec<String> = vec![];
    #[cfg(unix)]
    let (found, codex, agy) = tokio::join!(local, codex::find(), agy::find());
    #[cfg(not(unix))]
    let found = local.await;
    // First, because it is what most users look for.
    #[cfg(unix)]
    match terminal_info() {
        Ok(info) => agents.push(info),
        Err(why) => hints.push(why),
    }
    #[cfg(not(unix))]
    hints.push("Connecting an agent from a terminal is not available on Windows yet.".into());
    if let Ok(server) = &server {
        agents.extend(found.models.iter().map(|model| local_info(server, model)));
    }
    hints.push(found.hint);
    #[cfg(unix)]
    match codex {
        Ok(_) => agents.push(codex_info()),
        Err(hint) => hints.push(hint),
    }
    #[cfg(unix)]
    match agy {
        Ok(_) => agents.push(agy_info()),
        Err(hint) => hints.push(hint),
    }
    if cfg!(feature = "stand-in-agent") {
        agents.push(stand_in_info());
    }
    hints.retain(|hint| !hint.is_empty());
    Offered {
        agents,
        hint: hints.join("\n\n"),
    }
}

#[derive(Debug, Serialize)]
pub struct Offered {
    agents: Vec<AgentInfo>,
    /// What the user can do to have more to choose from; "" for nothing.
    hint: String,
}

/// The agent that the window has named, as it is now.
async fn chosen_agent(app: &tauri::AppHandle, id: &str) -> Result<(Agent, AgentInfo), String> {
    if id == STAND_IN && cfg!(feature = "stand-in-agent") {
        return Ok((Agent::StandIn, stand_in_info()));
    }
    #[cfg(unix)]
    if id == TERMINAL {
        let terminal = Terminal::new(Limits::default());
        return Ok((Agent::Terminal(terminal), terminal_info()?));
    }
    #[cfg(unix)]
    if id == CODEX {
        let program = codex::find().await?;
        let studio = std::env::current_exe().map_err(|e| e.to_string())?;
        return Ok((Agent::Codex(Codex::new(program, studio)), codex_info()));
    }
    #[cfg(unix)]
    if id == AGY {
        let program = agy::find().await?;
        let studio = std::env::current_exe().map_err(|e| e.to_string())?;
        let agy = Agy::new(program, studio, agy::data_folder()?);
        return Ok((Agent::Agy(agy), agy_info()));
    }
    let server = model_server(app)?;
    let (model, info) = chosen_model(&server, local::find(&server).await.models, id)?;
    Ok((Agent::Local(Chat::new(server, model)), info))
}

fn chosen_model(
    server: &ModelServer,
    models: Vec<Model>,
    id: &str,
) -> Result<(Model, AgentInfo), String> {
    let mut models = models.into_iter().map(|model| {
        let info = local_info(server, &model);
        (model, info)
    });
    let model = models.find(|(_, info)| info.id == id);
    model.ok_or("This agent cannot be used now. Press \"New conversation\" or \"Look again\", and choose again.".into())
}

/// The record of an earlier conversation for this agent, and what the user should know about it.
fn earlier_of(before: &Before, case: &Path, agent: &Agent) -> Result<(String, String), String> {
    let is_same = match (before.case.canonicalize(), case.canonicalize()) {
        (Ok(then), Ok(now)) => then == now,
        _ => false,
    };
    if !is_same {
        return Err("That conversation was about another case. Open that case first.".into());
    }
    let window = match agent {
        Agent::Local(chat) => Some(chat.window()),
        _ => None,
    };
    let record = earlier::record(&before.lines, earlier::room(window));
    let record = record.ok_or("There is no message before this place in the conversation.")?;
    let mut notice = String::from(
        "The agent gets the earlier messages together with your first one. The case stays as it \
         is now.",
    );
    if record.kept < record.all {
        notice += &format!(
            " Only the last {} of {} messages fit; the agent does not know the older ones.",
            record.kept, record.all
        );
    }
    if record.is_cut {
        notice += " The last message with its answers was too long, so parts of it are left out.";
    }
    if !before.is_whole {
        notice += " An earlier part was deleted, so the agent does not know it.";
    }
    Ok((record.text, notice))
}

/// What the installed case tools can do for an agent.
#[derive(Debug, PartialEq)]
enum CaseToolsAge {
    /// They have no server for an agent at all.
    TooOld,
    /// They do not take a second folder for input files, or did not say so in time.
    Old,
    Current,
}

async fn age_of(program: &Path) -> CaseToolsAge {
    let mut help = tokio::process::Command::new(program);
    help.args(["mcp", "--help"])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let help = tokio::time::timeout(Duration::from_secs(10), help.output()).await;
    match help {
        Ok(Ok(help)) if !help.status.success() => CaseToolsAge::TooOld,
        Ok(Ok(help)) if String::from_utf8_lossy(&help.stdout).contains("--start-in") => {
            CaseToolsAge::Current
        }
        _ => CaseToolsAge::Old,
    }
}

/// A conversation that has begun.
#[derive(Debug, Serialize)]
pub struct Started {
    id: String,
    /// What the user should know about it; "" for nothing.
    notice: String,
}

const TOO_OLD_CASE_TOOLS: &str = "This version of NumerixWeave has no tools for an agent yet. \
                                  Install a newer version of NumerixWeave to use this panel.";
const OLD_CASE_TOOLS: &str = "This version of NumerixWeave tells the agent only about input files \
                              beside the case. The agent may call a file missing that Studio \
                              finds. A newer version of NumerixWeave does not have this problem.";

/// Begin a conversation about a file that the user has opened.
#[tauri::command]
pub async fn agent_start(
    app: tauri::AppHandle,
    agents: Shared<'_>,
    chosen: tauri::State<'_, ChosenFiles>,
    case: String,
    agent: String,
    from: Option<Point>,
) -> Result<Started, String> {
    let case = PathBuf::from(case);
    // Studio changes the case itself for experimental options, so the same rule holds as for saving.
    chosen.check(&case)?;
    let (kind, info) = chosen_agent(&app, &agent).await?;
    let earlier = match &from {
        Some(point) => Some(earlier_of(&history(&app)?.until(point)?, &case, &kind)?),
        None => None,
    };
    let ws = workspace::discover(&data_folder(&app)?).map_err(|e| e.to_string())?;
    let name = format!("numerixweave-capabilities{}", std::env::consts::EXE_SUFFIX);
    let program = ws.python.with_file_name(name);
    if !program.is_file() {
        return Err(
            "The case tools are not installed. Settings, \"AI assistant\", says how.".into(),
        );
    }
    let age = age_of(&program).await;
    if age == CaseToolsAge::TooOld {
        return Err(TOO_OLD_CASE_TOOLS.into());
    }
    let settings = tempfile::tempdir().map_err(|e| e.to_string())?;
    let real = case.canonicalize().map_err(|e| e.to_string())?;
    let readable = folders::prepare_for_start(&app, &ws).await;
    // The service looks for input files there after the folder of the case. Without the option the
    // case tools do not, and could miss a file that Studio's own check finds.
    let start_in = (age == CaseToolsAge::Current).then_some(readable.start_in);
    let mut notices = vec![];
    if start_in.is_none() {
        notices.push(OLD_CASE_TOOLS.to_string());
    }
    let tools = CaseTools::new(Launch {
        program,
        arguments: vec!["mcp".into()],
        start_in,
        folder: real.parent().unwrap_or(&real).to_path_buf(),
        readable: readable.folders,
        settings: settings.path().to_path_buf(),
        limit: CALL_LIMIT,
    });
    let id = new_id();
    let writer = if keeps(&app)? {
        history(&app)?.start(&id, &case, &info.name, from.as_ref())?
    } else {
        Writer::none()
    };
    let (window, conversation) = (app.clone(), id.clone());
    let conversation = Conversation::start(id.clone(), &real, kind, tools, writer, move |news| {
        let message = Message {
            conversation: conversation.clone(),
            news,
        };
        let _ = window.emit(EVENT, message);
    })?;
    if let Some((record, notice)) = earlier {
        conversation.go_on_from(record);
        notices.insert(0, notice);
    }
    #[cfg(unix)]
    if matches!(conversation.agent(), Agent::Terminal(_)) {
        agents.open_reception(&address::folder()).await?;
    }
    // Not before the new one stands: until then the user can go on with the open one.
    agents.close().await;
    #[cfg(unix)]
    if let (Agent::Terminal(_), Some(reception)) =
        (conversation.agent(), &*agents.reception.lock().await)
    {
        reception.lead_to(Some(conversation.clone()));
    }
    *agents.open.lock().await = Some(Open {
        conversation,
        _settings: settings,
    });
    Ok(Started {
        id,
        notice: notices.join("\n\n"),
    })
}

#[tauri::command]
pub async fn agent_send(
    agents: Shared<'_>,
    text: String,
    shown: Option<String>,
) -> Result<(), String> {
    let shown = shown.unwrap_or_default();
    agents.conversation().await?.send_about(text, shown).await
}

/// The click on a card. False when the card is no longer open.
#[tauri::command]
pub async fn agent_answer(agents: Shared<'_>, card: String, yes: bool) -> Result<bool, String> {
    Ok(agents.conversation().await?.gate.answer(&card, yes))
}

#[tauri::command]
pub async fn agent_stop(agents: Shared<'_>) -> Result<(), String> {
    agents.conversation().await?.stop().await;
    Ok(())
}

/// The window lets a turn begin that was asked for in the terminal, or says why not.
#[cfg(unix)]
#[tauri::command]
pub async fn agent_admit(
    agents: Shared<'_>,
    id: u64,
    admission: Admission,
    shown: Option<String>,
) -> Result<bool, String> {
    let shown = shown.unwrap_or_default();
    agents.conversation().await?.admit(id, admission, shown)
}

/// The user writes a message now, so what was asked for in the terminal ends.
#[cfg(unix)]
#[tauri::command]
pub async fn agent_take_over(agents: Shared<'_>) -> Result<(), String> {
    agents.conversation().await?.take_over()
}

/// Let requests from the terminal through again after a stop.
#[cfg(unix)]
#[tauri::command]
pub async fn agent_let_go_on(agents: Shared<'_>) -> Result<(), String> {
    agents.conversation().await?.let_go_on()
}

#[tauri::command]
pub async fn agent_close(agents: Shared<'_>) -> Result<(), String> {
    agents.close().await;
    Ok(())
}

/// The case as it was before the latest message.
#[tauri::command]
pub async fn agent_text_before(agents: Shared<'_>) -> Result<String, String> {
    agents.conversation().await?.gate.text_before()
}

#[derive(Debug, Serialize)]
pub struct Kept {
    /// New conversations are kept.
    keep: bool,
    conversations: Vec<Entry>,
}

#[tauri::command]
pub fn agent_history(app: tauri::AppHandle) -> Result<Kept, String> {
    Ok(Kept {
        keep: keeps(&app)?,
        conversations: history(&app)?.list()?,
    })
}

#[tauri::command]
pub fn agent_history_read(app: tauri::AppHandle, id: String) -> Result<Vec<Value>, String> {
    history(&app)?.read(&id)
}

/// All that an agent would be told from this place on, also of the conversations before.
#[tauri::command]
pub fn agent_history_until(app: tauri::AppHandle, from: Point) -> Result<Before, String> {
    history(&app)?.until(&from)
}

/// Delete one conversation, or all of them. The one that is open is closed first.
#[tauri::command]
pub async fn agent_history_delete(
    app: tauri::AppHandle,
    agents: Shared<'_>,
    id: Option<String>,
) -> Result<(), String> {
    let open = agents.conversation().await.ok().map(|open| open.id.clone());
    if open.is_some() && (id.is_none() || id == open) {
        agents.close().await;
    }
    let history = history(&app)?;
    match id {
        Some(id) => history.delete(&id),
        None => {
            for entry in history.list()? {
                history.delete(&entry.id)?;
            }
            Ok(())
        }
    }
}

/// Used from the next conversation on.
#[tauri::command]
pub fn agent_history_keep(app: tauri::AppHandle, keep: bool) -> Result<(), String> {
    let _one_at_a_time = SETTINGS.lock().map_err(|_| "state poisoned".to_string())?;
    let file = data_folder(&app)?.join("settings.toml");
    let mut settings = load_settings(&file)?;
    settings.forget_conversations = !keep;
    save_settings(&file, &settings)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_age_of_the_case_tools_is_read_from_their_help() {
        let folder = tempfile::tempdir().unwrap();
        for (name, text, age) in [
            ("new", "echo '  --start-in FOLDER'", CaseToolsAge::Current),
            ("old", "echo '  --root FOLDER'", CaseToolsAge::Old),
            (
                "too_old",
                "echo 'invalid choice: mcp' >&2; exit 2",
                CaseToolsAge::TooOld,
            ),
        ] {
            let program = folder.path().join(name);
            crate::process::written::program(&program, format!("#!/bin/sh\n{text}\n"));
            assert_eq!(age_of(&program).await, age, "{name}");
        }
    }

    #[test]
    fn a_local_model_is_chosen_with_the_address_that_the_list_showed() {
        let model = Model {
            id: "m".into(),
            window: None,
        };
        let here = local_info(
            &ModelServer::other("http://127.0.0.1:8080").unwrap(),
            &model,
        );
        let there = local_info(&ModelServer::other("http://10.0.0.1:8080").unwrap(), &model);
        assert_ne!(here.id, there.id);
        let server = ModelServer::other("http://10.0.0.1:8080").unwrap();
        assert!(chosen_model(&server, vec![model.clone()], &here.id).is_err());
        assert!(chosen_model(&server, vec![model], &there.id).is_ok());
    }

    #[test]
    fn an_earlier_conversation_is_for_the_same_case_only() {
        let folder = tempfile::tempdir().unwrap();
        let (case, other) = (folder.path().join("a.yaml"), folder.path().join("b.yaml"));
        for file in [&case, &other] {
            std::fs::write(file, "name: a\n").unwrap();
        }
        let user = |n: usize| json!({"kind": "user", "text": format!("{n} {}", "x".repeat(5000))});
        let mut before = Before {
            case: case.clone(),
            lines: (0..4).map(user).collect(),
            is_whole: true,
        };
        assert!(earlier_of(&before, &other, &Agent::StandIn).is_err());
        let (record, notice) = earlier_of(&before, &case, &Agent::StandIn).unwrap();
        assert!(record.contains("0 xxx") && !notice.contains("fit"));
        assert!(!notice.contains("too long"));
        let small = Model {
            id: "m".into(),
            window: Some(8192),
        };
        let server = ModelServer::lm_studio(local::SERVER);
        let small = Agent::Local(Chat::new(server, small));
        before.is_whole = false;
        let (record, notice) = earlier_of(&before, &case, &small).unwrap();
        assert!(!record.contains("0 xxx") && record.contains("3 xxx"));
        assert!(notice.contains("last 1 of 4") && notice.contains("was deleted"));
        before.lines.clear();
        assert!(earlier_of(&before, &case, &small).is_err());
    }
}
