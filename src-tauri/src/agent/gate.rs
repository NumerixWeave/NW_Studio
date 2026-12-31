//! Decides about every call of an agent.
//!
//! The gate is open only while an agent works on a message of the user, which is called a turn
//! here. It keeps the call that waits for a click, so what the user has seen is what is carried
//! out, and the window can answer only yes or no.

use serde::Serialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{oneshot, watch, RwLock};

use super::experimental;
use super::table::{self, Call, Kind};
use super::tools::{is_deceptive, resolved, Answer, CaseTools, Lost, Offer};
use crate::documents;

/// Calls that an agent may make for one message of the user.
const MOST_CALLS: u32 = 60;
/// So many refused calls, or so many calls that are the same, end the turn.
const MOST_REFUSED: u32 = 3;
const MOST_SAME: u32 = 3;
/// How long a change that is being written may keep the conversation from closing.
const CLOSE_LIMIT: Duration = Duration::from_secs(10);
/// How often an open card looks whether the case is still the one that it shows.
const LOOK: Duration = Duration::from_millis(500);

/// Why a turn has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// The agent has given its answer.
    Finished,
    /// The agent program ended without an answer.
    NoAnswer,
    /// The agent could not go on, and the window has been told why.
    Failed,
    StoppedByUser,
    /// The case changed, but not through a call that the user allowed.
    ChangedOutside,
    TooManyRefused,
    Repeated,
    LimitReached,
    /// The model had no room or no leave to finish its answer.
    CutOff,
    /// It is not known whether an allowed change was carried out as shown.
    NotCertain,
    /// The agent program has tools that Studio does not expect.
    UnexpectedTools,
    /// An agent in a terminal has asked for nothing more for a while.
    Silent,
    /// The program in the terminal is gone.
    ConnectionLost,
}

/// What became of an allowed call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Written,
    /// Written, and the check of the case has findings that block a run.
    WrittenNotReady,
    NotWritten,
    NotCertain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Closed {
    Yes,
    No,
    /// The card ended before the user answered.
    Void,
}

/// A call that waits for the user.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub id: String,
    pub turn: u64,
    pub tool: &'static str,
    pub arguments: Map<String, Value>,
    /// The file that is read or written.
    pub file: PathBuf,
    /// What a workflow would change, from the case tools.
    pub preview: Option<Value>,
    /// Files and folders that the agent could not read so far, and could read after a yes. A mesh
    /// or a case can name further files, which are read with it.
    pub opens: Vec<PathBuf>,
    /// The open case that the card is about, so that the window can compare it with its own.
    pub text: Option<String>,
}

/// What the window is told. Nothing that happens in the window changes an answer to the agent.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Call {
        turn: u64,
        id: u32,
        tool: &'static str,
        file: Option<PathBuf>,
    },
    /// The call with this number is over. `done` is false when it was refused or failed.
    CallEnded {
        turn: u64,
        id: u32,
        done: bool,
    },
    Card(Card),
    CardClosed {
        id: String,
        how: Closed,
    },
    Outcome {
        id: String,
        outcome: Outcome,
        /// Files that were made beside a new case.
        files: Vec<PathBuf>,
        /// sha256 of the open case before the call and now.
        before: Option<String>,
        after: Option<String>,
    },
    TurnEnded {
        turn: u64,
        end: End,
    },
}

type Show = Box<dyn Fn(Event) + Send + Sync>;

struct OpenCard {
    id: String,
    answer: oneshot::Sender<bool>,
}

struct Turn {
    id: u64,
    /// Becomes true when the turn ends.
    stop: watch::Sender<bool>,
    /// What the agent can read without a click: the case, its input files and what was allowed.
    files: HashSet<PathBuf>,
    /// Frozen cases and runs, readable with everything in them.
    folders: Vec<PathBuf>,
    calls: u32,
    refused: u32,
    same: HashMap<String, u32>,
    /// Answers to calls that the agent has announced and not made yet, by what they ask for.
    ahead: Vec<(String, Answer)>,
    said_no: HashSet<String>,
    card: Option<OpenCard>,
}

/// The case at the start of the latest turn, and as the last allowed change left it.
struct Kept {
    before: String,
    now: String,
}

/// Equal for two calls that ask for the same.
pub(super) fn signature(name: &str, arguments: Option<&Value>) -> String {
    match table::read(name, arguments) {
        Ok(call) => call.signature(),
        Err(_) => format!("{name} {}", arguments.unwrap_or(&Value::Null)),
    }
}

/// What was used since the user has done something. An agent in a terminal begins turns by itself,
/// and would have fresh limits with each of them.
#[derive(Default)]
struct Since {
    calls: u32,
    refused: u32,
}

impl Turn {
    /// Count a refusal. True when it was the last one that is allowed.
    fn refuse(&mut self, since: &mut Since) -> bool {
        self.refused += 1;
        since.refused += 1;
        self.refused.max(since.refused) >= MOST_REFUSED
    }
}

#[derive(Default)]
struct State {
    turn: Option<Turn>,
    since: Since,
    last_turn: u64,
    kept: Option<Kept>,
    /// Input files that came with an allowed change without being on its card, because another
    /// file names them.
    unseen: HashSet<PathBuf>,
    /// What the agent could read in the latest turn.
    known: HashSet<PathBuf>,
    /// Nobody knows what the last change of the latest turn did.
    uncertain: bool,
    /// The agent has not heard that its last change was made.
    untold: bool,
    closed: bool,
}

pub struct Gate {
    case: PathBuf,
    folder: PathBuf,
    tools: CaseTools,
    state: Mutex<State>,
    /// One card at a time.
    asking: tokio::sync::Mutex<()>,
    /// Calls that wait until they can show their card.
    queue: AtomicUsize,
    /// Held for writing while an allowed change is carried out, so that no other call takes it for
    /// a change from outside.
    changing: RwLock<()>,
    /// Becomes true when the user stops a turn that is still being prepared.
    halt: watch::Sender<bool>,
    show: Show,
}

/// What a call needs to know of its turn.
struct Admitted {
    turn: u64,
    number: u32,
    signature: String,
    stop: watch::Receiver<bool>,
}

enum Held {
    Yes,
    No,
    Void,
}

fn hash(content: &[u8]) -> String {
    Sha256::digest(content)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl Gate {
    /// `case` is the open file, in the folder that `tools` were started for.
    pub fn new(
        case: &Path,
        tools: CaseTools,
        show: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Arc<Self>, String> {
        let case = case.canonicalize().map_err(|e| e.to_string())?;
        let folder = case
            .parent()
            .ok_or("The case has no folder.")?
            .to_path_buf();
        Ok(Arc::new(Self {
            case,
            folder,
            tools,
            state: Mutex::default(),
            asking: tokio::sync::Mutex::default(),
            queue: AtomicUsize::new(0),
            changing: RwLock::default(),
            halt: watch::channel(false).0,
            show: Box::new(show),
        }))
    }

    /// A panic elsewhere leaves the state usable: every change of it is complete in itself.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn case_hash(&self) -> Option<String> {
        std::fs::read(&self.case).ok().map(|content| hash(&content))
    }

    pub async fn offer(&self) -> Result<Offer, Lost> {
        let mut offer = self.tools.offer().await?;
        offer.tools.push(json!({
            "name": table::ALLOW_EXPERIMENTAL,
            "description": "Ask the user to allow experimental options in the open case. Say first \
                            what needs them. The user sees a warning and decides.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "The open case."},
                    "sha256": {
                        "type": "string",
                        "description": "sha256 of the case from your latest answer about this file.",
                    },
                },
                "required": ["path", "sha256"],
            },
        }));
        offer.instructions += &format!(
            "\nIn NumerixWeave Studio:\n\
             - The open case is {}. Only this case can be changed; the user opens another one.\n\
             - Every change waits for the user's click. After a no, ask what they want instead.\n\
             - For experimental options call {} instead of asking the user to edit the file.\n",
            self.case.display(),
            table::ALLOW_EXPERIMENTAL,
        );
        if self.tools.start_in().is_none() {
            offer.instructions += "- These tools look for input files only beside the case, and \
                                   Studio also in the folder of NumerixWeave. If a file is \
                                   reported missing, say that Studio may still find it.\n";
        }
        Ok(offer)
    }

    // --- Turns --------------------------------------------------------------------------------

    /// Open the gate for one message of the user. `run` is the run that the window shows.
    pub async fn begin(&self, run: Option<&Path>) -> Result<u64, String> {
        self.open(run, None, true).await
    }

    /// The same from the window. `shown` is the case as it has it: the user decides about what they
    /// see. An agent in a terminal also begins without a message, which is not `by_user`.
    pub(super) async fn begin_shown(&self, shown: &str, by_user: bool) -> Result<u64, String> {
        self.open(None, Some(shown), by_user).await
    }

    /// The user has let the agent go on.
    pub(super) fn let_go_on(&self) {
        self.state().since = Since::default();
    }

    async fn open(
        &self,
        run: Option<&Path>,
        shown: Option<&str>,
        by_user: bool,
    ) -> Result<u64, String> {
        self.halt.send_replace(false);
        let _still = self.changing.read().await;
        if self.state().turn.is_some() {
            return Err("The agent is still working on the message before.".into());
        }
        let before = std::fs::read_to_string(&self.case).map_err(|e| e.to_string())?;
        if shown.is_some_and(|shown| shown != before) {
            return Err(NOT_SHOWN.into());
        }
        let mut files = self.input_files().await?;
        files.insert(self.case.clone());
        let folders = run.and_then(|run| run.canonicalize().ok());
        let mut state = self.state();
        if state.closed {
            return Err("The conversation was closed.".into());
        }
        if *self.halt.borrow() {
            return Err(HALTED.into());
        }
        if state.turn.is_some() {
            return Err("The agent is still working on the message before.".into());
        }
        if by_user {
            state.since = Since::default();
        }
        state.last_turn += 1;
        state.known = files.clone();
        state.uncertain = false;
        state.untold = false;
        let id = state.last_turn;
        state.kept = Some(Kept {
            now: hash(before.as_bytes()),
            before,
        });
        state.turn = Some(Turn {
            id,
            stop: watch::channel(false).0,
            files,
            folders: folders.into_iter().collect(),
            calls: 0,
            refused: 0,
            same: HashMap::new(),
            ahead: vec![],
            said_no: HashSet::new(),
            card: None,
        });
        Ok(id)
    }

    /// The input files that the case names now. A file that the agent adds later is not among them.
    async fn input_files(&self) -> Result<HashSet<PathBuf>, String> {
        let arguments = json!({"path": self.case});
        let arguments = arguments.as_object().cloned().unwrap_or_default();
        let mut halt = self.halt.subscribe();
        let answer = self.tools.read("case_check", &arguments, &mut halt).await;
        let answer = answer.map_err(|lost| match *halt.borrow() {
            true => HALTED.to_string(),
            false => lost.why,
        })?;
        let mut files = inputs(&answer.data().unwrap_or_default());
        let state = self.state();
        files.retain(|file| !state.unseen.contains(file));
        Ok(files)
    }

    /// Close the gate. A change that is being written is completed and reported first.
    ///
    /// `Finished` becomes `ChangedOutside` when the case is not as the last allowed change left it.
    pub async fn end(&self, turn: u64, end: End) {
        let card = {
            let mut state = self.state();
            let Some(open) = state.turn.take_if(|open| open.id == turn) else {
                return;
            };
            open.stop.send_replace(true);
            open.card
        };
        if let Some(card) = card {
            (self.show)(Event::CardClosed {
                id: card.id,
                how: Closed::Void,
            });
        }
        let _still = self.changing.read().await;
        let end = if end == End::Finished && self.state().uncertain {
            End::NotCertain
        } else if end == End::Finished && !self.is_unchanged() {
            End::ChangedOutside
        } else {
            end
        };
        (self.show)(Event::TurnEnded { turn, end });
    }

    /// The user stops the turn that is under way or being prepared.
    pub async fn stop(&self) {
        let turn = {
            let state = self.state();
            if state.turn.is_none() {
                self.halt.send_replace(true);
            }
            state.turn.as_ref().map(|open| open.id)
        };
        if let Some(turn) = turn {
            self.end(turn, End::StoppedByUser).await;
        }
    }

    /// Close the gate for good and end the case tools. A change that takes too long is cut off, and
    /// its outcome is found out from the file.
    pub async fn close(&self) {
        let turn = {
            let mut state = self.state();
            state.closed = true;
            state.turn.as_ref().map(|open| open.id)
        };
        if let Some(turn) = turn {
            let end = self.end(turn, End::StoppedByUser);
            tokio::pin!(end);
            if tokio::time::timeout(CLOSE_LIMIT, &mut end).await.is_err() {
                self.tools.close().await;
                end.await;
            }
        }
        self.tools.close().await;
    }

    /// The case is not as the agent knows it from the turn before. False before the first turn.
    pub fn changed_since_last_turn(&self) -> bool {
        let untold = self.state().untold;
        untold || (self.kept_hash().is_some() && !self.is_unchanged())
    }

    /// The text that the case had before the latest turn, for the user to look at and save.
    pub fn text_before(&self) -> Result<String, String> {
        if self.state().turn.is_some() {
            return Err("The agent is still working.".into());
        }
        if !self.is_unchanged() {
            return Err("The case was changed after the agent had finished.".into());
        }
        let state = self.state();
        let kept = state.kept.as_ref().ok_or("There is nothing to undo.")?;
        Ok(kept.before.clone())
    }

    fn is_unchanged(&self) -> bool {
        let now = self.case_hash();
        self.state()
            .kept
            .as_ref()
            .is_some_and(|kept| now.as_ref() == Some(&kept.now))
    }

    /// A card waits for the user.
    pub fn is_asking(&self) -> bool {
        let state = self.state();
        state.turn.as_ref().is_some_and(|open| open.card.is_some())
    }

    /// Another call waits until the open card is gone.
    pub(super) fn is_card_in_the_way(&self) -> bool {
        self.queue.load(Ordering::SeqCst) > 0
    }

    /// The agent has not heard of the last change that was made for it.
    pub(super) fn leave_untold(&self) {
        self.state().untold = true;
    }

    fn is_open(&self, turn: u64) -> bool {
        self.state()
            .turn
            .as_ref()
            .is_some_and(|open| open.id == turn)
    }

    // --- Calls --------------------------------------------------------------------------------

    /// Decide about a call that the agent program has announced, and carry it out. When the call
    /// itself comes in the same turn, it gets this answer. This is for a program that gives up on a
    /// call sooner than a user may need for a card, but not on its question whether it may call.
    pub async fn call_ahead(
        &self,
        name: &str,
        arguments: Option<&Value>,
        cancelled: watch::Receiver<bool>,
    ) {
        let before = self.kept_hash();
        let turn = self.state().turn.as_ref().map(|turn| turn.id);
        let answer = self.call(name, arguments, cancelled).await;
        let mut state = self.state();
        if let Some(open) = state.turn.as_mut().filter(|open| Some(open.id) == turn) {
            open.ahead.push((signature(name, arguments), answer));
            return;
        }
        drop(state);
        // The turn was stopped while the change was written, so nobody hears of it any more.
        if self.kept_hash() != before {
            self.state().untold = true;
        }
    }

    fn take_ahead(&self, signature: &str) -> Option<Answer> {
        let mut state = self.state();
        let ahead = &mut state.turn.as_mut()?.ahead;
        let place = ahead.iter().position(|(known, _)| known == signature)?;
        Some(ahead.remove(place).1)
    }

    /// Decide about one call and carry it out. `cancelled` becomes true when the agent takes the
    /// call back or is gone; a change that was allowed by then is still completed.
    pub async fn call(
        &self,
        name: &str,
        arguments: Option<&Value>,
        mut cancelled: watch::Receiver<bool>,
    ) -> Answer {
        let signature = signature(name, arguments);
        if let Some(answer) = self.take_ahead(&signature) {
            return answer;
        }
        let call = table::read(name, arguments);
        let mut admitted = match self.admit(signature) {
            Ok(admitted) => admitted,
            Err((answer, end)) => {
                if let Some((turn, end)) = end {
                    self.end(turn, end).await;
                }
                return answer;
            }
        };
        let turn = admitted.turn;
        let answer = match call {
            Ok(call) => {
                let answer = self.decide(call, &mut admitted, &mut cancelled).await;
                (self.show)(Event::CallEnded {
                    turn,
                    id: admitted.number,
                    done: answer.as_ref().is_ok_and(|answer| !answer.is_error),
                });
                answer
            }
            Err(why) => Err(Refused::ByGate(why)),
        };
        match answer {
            Ok(answer) => answer,
            Err(Refused::Ended(end, why)) => {
                self.end(turn, end).await;
                Answer::error(why)
            }
            Err(Refused::Void) => Answer::error(NO_LONGER),
            // Not a fault of the agent when it asks for two changes at once.
            Err(Refused::OldVersion) => Answer::error(
                "This is not the sha256 of the case as it is now. Check the case again and use the \
                 sha256 from that answer.",
            ),
            Err(refused) => {
                let too_many = {
                    let state = &mut *self.state();
                    let Some(open) = state.turn.as_mut().filter(|open| open.id == turn) else {
                        return Answer::error(NO_LONGER);
                    };
                    if matches!(refused, Refused::ByUser) {
                        open.said_no.insert(admitted.signature);
                    }
                    open.refuse(&mut state.since)
                };
                if too_many {
                    self.end(turn, End::TooManyRefused).await;
                }
                Answer::error(match refused {
                    Refused::ByGate(why) => why,
                    _ => "The user said no. Do not ask for the same again; ask the user what they \
                          want instead."
                        .into(),
                })
            }
        }
    }

    #[allow(clippy::type_complexity)]
    fn admit(&self, signature: String) -> Result<Admitted, (Answer, Option<(u64, End)>)> {
        let state = &mut *self.state();
        let (Some(open), since) = (state.turn.as_mut(), &mut state.since) else {
            return Err((Answer::error(NO_LONGER), None));
        };
        let stopped = |end, why: &str| Err((Answer::error(why), Some((open.id, end))));
        open.calls += 1;
        since.calls += 1;
        if open.calls.max(since.calls) > MOST_CALLS {
            return stopped(
                End::LimitReached,
                "This was the last call for one message. Tell the user how far you came.",
            );
        }
        let same = open.same.entry(signature.clone()).or_default();
        *same += 1;
        if *same >= MOST_SAME {
            return stopped(
                End::Repeated,
                "You asked for the same three times, so Studio stopped here.",
            );
        }
        if open.said_no.contains(&signature) {
            let is_last = open.refuse(since);
            let end = is_last.then_some((open.id, End::TooManyRefused));
            return Err((Answer::error("The user has already said no to this."), end));
        }
        Ok(Admitted {
            turn: open.id,
            number: open.calls,
            signature,
            stop: open.stop.subscribe(),
        })
    }

    async fn decide(
        &self,
        mut call: Call,
        admitted: &mut Admitted,
        cancelled: &mut watch::Receiver<bool>,
    ) -> Result<Answer, Refused> {
        let file = match call.tool.kind {
            Kind::LookUp => None,
            _ => {
                let file = resolved(&self.folder, call.text("path"))
                    .ok_or_else(|| Refused::ByGate("This path cannot be used.".into()))?;
                // The case tools get the path that was judged and shown, not the one as written.
                call.arguments
                    .insert("path".into(), Value::from(file.to_string_lossy()));
                Some(file)
            }
        };
        (self.show)(Event::Call {
            turn: admitted.turn,
            id: admitted.number,
            tool: call.tool.name,
            file: file.clone(),
        });
        {
            let _still = self.changing.read().await;
            self.confirm_unchanged(admitted.turn)?;
        }
        let Some(file) = file else {
            return self.pass(&call, admitted).await;
        };
        match call.tool.kind {
            Kind::LookUp | Kind::Read | Kind::Results => {
                let is_free = if call.tool.kind == Kind::Results {
                    self.is_open_run(admitted.turn, run_folder(&file)?)
                } else {
                    self.may_read(admitted.turn, &file)
                };
                if !is_free {
                    self.confirm_reachable(&file, admitted).await?;
                    // From a lock file every run of the frozen case can be read.
                    let opens = vec![match call.tool.kind {
                        Kind::Results => run_folder(&file)?.to_path_buf(),
                        _ => file.clone(),
                    }];
                    let asked = self
                        .ask(&call, &file, None, opens.clone(), admitted, cancelled)
                        .await?;
                    if call.tool.kind == Kind::Results {
                        self.may_now_read_below(admitted.turn, run_folder(&file)?);
                    } else {
                        self.may_now_read(admitted.turn, opens);
                    }
                    drop(asked);
                }
                self.pass(&call, admitted).await
            }
            Kind::Create => self.create(call, file, admitted, cancelled).await,
            _ => self.change(call, file, admitted, cancelled).await,
        }
    }

    /// Carry out a call that only reads.
    async fn pass(&self, call: &Call, admitted: &mut Admitted) -> Result<Answer, Refused> {
        let answer = self
            .tools
            .read(call.tool.name, &call.arguments, &mut admitted.stop)
            .await;
        if *admitted.stop.borrow() {
            return Err(Refused::Void);
        }
        let mut answer = answer.unwrap_or_else(|lost| Answer::error(lost.why));
        // The case tools name the list of folders of this process, which is not for the user.
        if let Some(mut data) = answer.data().filter(|_| call.tool.name == "apps_list") {
            data.remove("folder_list");
            answer.text = Value::Object(data).to_string();
        }
        Ok(answer)
    }

    /// Without this the user would allow something that the case tools then refuse.
    async fn confirm_reachable(&self, file: &Path, admitted: &mut Admitted) -> Result<(), Refused> {
        if !file.exists() {
            let why = format!("{} does not exist.", file.display());
            return Err(Refused::ByGate(why));
        }
        if self.tools.can_open(file) {
            return Ok(());
        }
        // The case tools can read more by themselves, such as the examples of a checkout.
        let none = Map::new();
        let apps = self
            .tools
            .read("apps_list", &none, &mut admitted.stop)
            .await;
        let apps = apps.ok().and_then(|apps| apps.data()).unwrap_or_default();
        let is_readable = apps
            .get("readable_folders")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|folder| Path::new(folder.as_str()?).canonicalize().ok())
            .any(|folder| file.starts_with(folder));
        if !is_readable {
            return Err(Refused::ByGate(format!(
                "{} is outside the folders that Studio may read. The user can add its folder in \
                 Studio's settings.",
                file.display()
            )));
        }
        Ok(())
    }

    fn confirm_unchanged(&self, turn: u64) -> Result<(), Refused> {
        if !self.is_open(turn) {
            return Err(Refused::Void);
        }
        if self.is_unchanged() {
            return Ok(());
        }
        Err(Refused::Ended(
            End::ChangedOutside,
            "The case was changed, but not by a call that the user allowed. Studio stopped here."
                .into(),
        ))
    }

    /// The case tools compare the version too; here it saves the user a card that cannot succeed.
    fn confirm_version(&self, call: &Call) -> Result<(), Refused> {
        let named = call.text("sha256").trim().to_lowercase();
        if !call.tool.knows("sha256") || self.kept_hash() == Some(named) {
            return Ok(());
        }
        Err(Refused::OldVersion)
    }

    fn may_read(&self, turn: u64, file: &Path) -> bool {
        self.state()
            .turn
            .as_ref()
            .filter(|open| open.id == turn)
            .is_some_and(|open| {
                open.files.contains(file)
                    || open.folders.iter().any(|folder| file.starts_with(folder))
            })
    }

    fn is_open_run(&self, turn: u64, folder: &Path) -> bool {
        self.state()
            .turn
            .as_ref()
            .filter(|open| open.id == turn)
            .is_some_and(|open| open.folders.iter().any(|open| folder.starts_with(open)))
    }

    fn may_now_read_below(&self, turn: u64, folder: &Path) {
        let mut state = self.state();
        if let Some(open) = state.turn.as_mut().filter(|open| open.id == turn) {
            open.folders.push(folder.to_path_buf());
        }
    }

    fn may_now_read(&self, turn: u64, files: Vec<PathBuf>) {
        let mut state = self.state();
        for file in &files {
            state.unseen.remove(file);
        }
        state.known.extend(files.iter().cloned());
        if let Some(open) = state.turn.as_mut().filter(|open| open.id == turn) {
            open.files.extend(files);
        }
    }

    /// The existing files and folders that a value names and that the agent cannot read yet.
    /// `folder` is where the case stands. A name that Studio cannot show truly is refused.
    fn opens(&self, turn: u64, folder: &Path, value: &Value) -> Result<Vec<PathBuf>, Refused> {
        fn texts<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
            match value {
                Value::String(text) => found.push(text),
                Value::Array(items) => items.iter().for_each(|item| texts(item, found)),
                Value::Object(map) => map.values().for_each(|item| texts(item, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        texts(value, &mut found);
        // Line breaks and tabs belong to descriptions.
        let hides = |c: char| is_deceptive(c) && !matches!(c, '\n' | '\r' | '\t');
        if let Some(text) = found.iter().find(|text| text.chars().any(hides)) {
            return Err(Refused::ByGate(format!(
                "{text:?} has characters that cannot be seen. Leave them out."
            )));
        }
        let mut files: Vec<PathBuf> = found
            .into_iter()
            .filter_map(|text| {
                let beside = resolved(folder, text).filter(|file| file != folder && file.exists());
                beside.or_else(|| {
                    let start = self.tools.start_in()?;
                    resolved(start, text).filter(|file| file.is_file())
                })
            })
            .filter(|file| !self.may_read(turn, file))
            .collect();
        files.sort();
        files.dedup();
        Ok(files)
    }

    /// Show a card and wait for the click. The turn, the agent and the case can end it.
    async fn ask(
        &self,
        call: &Call,
        file: &Path,
        preview: Option<Value>,
        opens: Vec<PathBuf>,
        admitted: &mut Admitted,
        cancelled: &mut watch::Receiver<bool>,
    ) -> Result<Asked<'_>, Refused> {
        let turn = admitted.turn;
        let over = async {
            tokio::select! {
                _ = admitted.stop.wait_for(|stop| *stop) => {}
                _ = cancelled.wait_for(|cancelled| *cancelled) => {}
            }
        };
        tokio::pin!(over);
        let slot = {
            let _place = Queued::new(&self.queue);
            tokio::select! {
                biased;
                _ = &mut over => return Err(Refused::Void),
                slot = self.asking.lock() => slot,
            }
        };
        self.confirm_unchanged(turn)?;
        // The card before may have changed the case.
        self.confirm_version(call)?;
        let (answer, mut answered) = oneshot::channel();
        let id = format!("{:016x}", rand::random::<u64>());
        {
            let mut state = self.state();
            let Some(open) = state.turn.as_mut().filter(|open| open.id == turn) else {
                return Err(Refused::Void);
            };
            open.card = Some(OpenCard {
                id: id.clone(),
                answer,
            });
        }
        let text = std::fs::read_to_string(&self.case).ok();
        let text = text.filter(|text| self.kept_hash() == Some(hash(text.as_bytes())));
        (self.show)(Event::Card(Card {
            id: id.clone(),
            turn,
            tool: call.tool.name,
            arguments: call.arguments.clone(),
            file: file.to_path_buf(),
            preview,
            opens,
            text,
        }));
        let mut outside = None;
        let held = loop {
            tokio::select! {
                biased;
                answer = &mut answered => break match answer {
                    Ok(true) => Held::Yes,
                    Ok(false) => Held::No,
                    Err(_) => Held::Void,
                },
                _ = &mut over => break Held::Void,
                _ = tokio::time::sleep(LOOK) => {
                    if let Err(refused) = self.confirm_unchanged(turn) {
                        outside = Some(refused);
                        break Held::Void;
                    }
                }
            }
        };
        // Whoever takes the card out of the turn tells the window that it is closed.
        let card = self
            .state()
            .turn
            .as_mut()
            .and_then(|open| open.card.take_if(|card| card.id == id));
        let mut held = held;
        if card.is_some() {
            (self.show)(Event::CardClosed {
                id: id.clone(),
                how: Closed::Void,
            });
        } else if matches!(held, Held::Void) && !answered.is_terminated() {
            // A click came while this was deciding otherwise, or the turn has ended.
            held = match answered.await {
                Ok(true) => Held::Yes,
                Ok(false) => Held::No,
                Err(_) => Held::Void,
            };
        }
        match held {
            Held::Yes => Ok(Asked { id, _slot: slot }),
            Held::No => Err(Refused::ByUser),
            Held::Void => Err(outside.unwrap_or(Refused::Void)),
        }
    }

    /// The click of the user. False when the card is no longer open.
    pub fn answer(&self, id: &str, yes: bool) -> bool {
        let card = {
            let mut state = self.state();
            let open = state.turn.as_mut();
            let card = open.and_then(|open| open.card.take_if(|card| card.id == id));
            if yes && card.is_some() {
                state.since = Since::default();
            }
            card
        };
        let Some(card) = card else {
            return false;
        };
        (self.show)(Event::CardClosed {
            id: card.id,
            how: if yes { Closed::Yes } else { Closed::No },
        });
        card.answer.send(yes).is_ok()
    }

    // --- Changes ------------------------------------------------------------------------------

    /// Change or freeze the open case.
    async fn change(
        &self,
        call: Call,
        file: PathBuf,
        admitted: &mut Admitted,
        cancelled: &mut watch::Receiver<bool>,
    ) -> Result<Answer, Refused> {
        let turn = admitted.turn;
        if file != self.case {
            return Err(Refused::ByGate(format!(
                "Only the open case, {}, can be changed. The user can open the other one in \
                 Studio.",
                self.case.display()
            )));
        }
        self.confirm_version(&call)?;
        let mut preview = None;
        let mut opens = Vec::new();
        match call.tool.kind {
            Kind::Workflow => {
                let mut look = call.clone();
                look.arguments.insert("write".into(), Value::Bool(false));
                let answer = self.pass(&look, admitted).await?;
                let data = Value::Object(answer.data().unwrap_or_default());
                let changes = [&data["replaced"], &data["added"]];
                let is_empty = changes
                    .iter()
                    .all(|part| part.as_array().is_none_or(Vec::is_empty));
                if !call.is_on("write") || data["possible"] != true || is_empty {
                    return Ok(answer);
                }
                opens = self.opens(turn, &self.folder, &json!(changes))?;
                preview = Some(data);
            }
            Kind::Change => {
                if switches_on_experimental(&call) {
                    return Err(Refused::ByGate(format!(
                        "Call {} for this.",
                        table::ALLOW_EXPERIMENTAL
                    )));
                }
                opens = self.opens(turn, &self.folder, &call.arguments["patch"])?;
            }
            Kind::AllowExperimental => {
                let text = std::fs::read_to_string(&self.case)
                    .map_err(|e| Refused::ByGate(e.to_string()))?;
                experimental::switch_on(&text).map_err(|why| Refused::ByGate(why.into()))?;
            }
            _ => {}
        }
        let asked = self
            .ask(&call, &file, preview, opens.clone(), admitted, cancelled)
            .await?;
        let (answer, outcome) = {
            let _changing = self.changing.write().await;
            if let Err(refused) = self.confirm_unchanged(turn) {
                self.tell(&asked, Outcome::NotWritten, vec![], None);
                return Err(refused);
            }
            let before = self.kept_hash();
            let reply = match call.tool.kind {
                Kind::AllowExperimental => Ok(self.allow_experimental().await),
                _ => self.tools.call(call.tool.name, &call.arguments).await,
            };
            let outcome = match call.tool.kind {
                Kind::Freeze => self.judge_freeze(turn, &reply),
                kind => self.judge_change(turn, kind, &reply, opens),
            };
            self.tell(&asked, outcome, vec![], before);
            (told(reply, outcome), outcome)
        };
        self.stop_if_uncertain(turn, outcome).await;
        Ok(answer)
    }

    async fn create(
        &self,
        call: Call,
        file: PathBuf,
        admitted: &mut Admitted,
        cancelled: &mut watch::Receiver<bool>,
    ) -> Result<Answer, Refused> {
        let turn = admitted.turn;
        if !file.starts_with(&self.folder) {
            return Err(Refused::ByGate(format!(
                "A new case has to be in {} or below.",
                self.folder.display()
            )));
        }
        if file.exists() {
            return Err(Refused::ByGate(
                "This file exists already. Choose another name.".into(),
            ));
        }
        let parameters = call.arguments.get("parameters").unwrap_or(&Value::Null);
        // The generators look beside the new case.
        let beside = file.parent().unwrap_or(&self.folder);
        let opens = self.opens(turn, beside, parameters)?;
        let asked = self
            .ask(&call, &file, None, opens.clone(), admitted, cancelled)
            .await?;
        let (answer, outcome) = {
            let _changing = self.changing.write().await;
            if let Err(refused) = self.confirm_unchanged(turn) {
                self.tell(&asked, Outcome::NotWritten, vec![], None);
                return Err(refused);
            }
            let before = self.kept_hash();
            let reply = self.tools.call(call.tool.name, &call.arguments).await;
            let data = reply.as_ref().ok().and_then(Answer::data);
            let outcome = match (&reply, &data, file.is_file()) {
                (Ok(_), Some(data), true) => written(data),
                (Ok(_), _, false) => Outcome::NotWritten,
                // Input files are written before the case.
                (Err(lost), _, false) if !lost.was_sent => Outcome::NotWritten,
                _ => Outcome::NotCertain,
            };
            let mut made = Vec::new();
            if let Some(data) = data {
                made = ["files", "copied_inputs"]
                    .iter()
                    .filter_map(|member| data.get(*member)?.as_array())
                    .flatten()
                    .filter_map(|made| Path::new(made.as_str()?).canonicalize().ok())
                    .collect();
                let files = opens.into_iter().chain([file]).chain(made.clone());
                self.may_now_read(turn, files.collect());
            }
            self.tell(&asked, outcome, made, before);
            (told(reply, outcome), outcome)
        };
        self.stop_if_uncertain(turn, outcome).await;
        Ok(answer)
    }

    pub(super) fn kept_hash(&self) -> Option<String> {
        self.state().kept.as_ref().map(|kept| kept.now.clone())
    }

    /// Compare what the case tools say with the file itself.
    fn judge_change(
        &self,
        turn: u64,
        kind: Kind,
        reply: &Result<Answer, Lost>,
        opens: Vec<PathBuf>,
    ) -> Outcome {
        let data = reply.as_ref().ok().and_then(Answer::data);
        let now = self.case_hash();
        let mut state = self.state();
        let Some(kept) = state.kept.as_mut() else {
            return Outcome::NotCertain;
        };
        let done = data.filter(|data| data.get("written") == Some(&Value::Bool(true)));
        if let (Some(data), Some(now)) = (&done, &now) {
            if data.get("sha256").and_then(Value::as_str) == Some(now) {
                kept.now = now.clone();
                if let Some(open) = state.turn.as_mut().filter(|open| open.id == turn) {
                    open.files.extend(opens.iter().cloned());
                    // The same question about another version is a new one.
                    open.same.clear();
                }
                for file in &opens {
                    state.unseen.remove(file);
                }
                state.known.extend(opens);
                // The switch for experimental options names no file; with it, the check only sees
                // the inputs that the case had before.
                if kind != Kind::AllowExperimental {
                    let mut came = inputs(data);
                    came.retain(|file| !state.known.contains(file));
                    state.unseen.extend(came);
                }
                return written(data);
            }
        }
        if now.as_ref() == Some(&kept.now) && done.is_none() {
            return Outcome::NotWritten;
        }
        // The turn ends here. The text from before it stays within reach.
        if let Some(now) = now {
            kept.now = now;
        }
        Outcome::NotCertain
    }

    fn judge_freeze(&self, turn: u64, reply: &Result<Answer, Lost>) -> Outcome {
        let answer = match reply {
            Ok(answer) => answer,
            Err(lost) if lost.was_sent => return Outcome::NotCertain,
            Err(_) => return Outcome::NotWritten,
        };
        let data = answer.data().unwrap_or_default();
        let lock = data
            .get("lock_file")
            .and_then(Value::as_str)
            .and_then(|lock| Path::new(lock).canonicalize().ok());
        let Some(folder) = lock.as_deref().and_then(Path::parent) else {
            return Outcome::NotWritten;
        };
        let mut state = self.state();
        if let Some(open) = state.turn.as_mut().filter(|open| open.id == turn) {
            open.folders.push(folder.to_path_buf());
        }
        Outcome::Written
    }

    async fn allow_experimental(&self) -> Answer {
        let written = std::fs::read_to_string(&self.case)
            .map_err(|e| e.to_string())
            .and_then(|text| {
                let changed = experimental::switch_on(&text)?;
                documents::write(&self.case, &changed, Some(&text))?;
                Ok(hash(changed.as_bytes()))
            });
        let sha256 = match written {
            Ok(sha256) => sha256,
            Err(why) => return Answer::error(why),
        };
        let path = json!({"path": self.case});
        let path = path.as_object().cloned().unwrap_or_default();
        let check = self.tools.call("case_check", &path).await.ok();
        let mut data = check.and_then(|check| check.data()).unwrap_or_default();
        data.insert("file".into(), json!(self.case));
        data.insert("written".into(), json!(true));
        data.insert("sha256".into(), json!(sha256));
        Answer {
            text: Value::Object(data).to_string(),
            is_error: false,
        }
    }

    /// `before` is missing when nothing was tried. Called while the change is still locked, so that the end of the turn comes after it.
    fn tell(
        &self,
        asked: &Asked<'_>,
        outcome: Outcome,
        files: Vec<PathBuf>,
        before: Option<String>,
    ) {
        if outcome == Outcome::NotCertain {
            self.state().uncertain = true;
        }
        (self.show)(Event::Outcome {
            id: asked.id.clone(),
            outcome,
            files,
            before,
            after: self.case_hash(),
        });
    }

    async fn stop_if_uncertain(&self, turn: u64, outcome: Outcome) {
        if outcome == Outcome::NotCertain {
            self.end(turn, End::NotCertain).await;
        }
    }
}

/// A card that was answered with yes. The next card waits until this one is dropped.
struct Asked<'a> {
    id: String,
    _slot: tokio::sync::MutexGuard<'a, ()>,
}

/// A place in the queue for the next card.
struct Queued<'a>(&'a AtomicUsize);

impl<'a> Queued<'a> {
    fn new(queue: &'a AtomicUsize) -> Self {
        queue.fetch_add(1, Ordering::SeqCst);
        Self(queue)
    }
}

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

enum Refused {
    ByGate(String),
    ByUser,
    /// The call is about an earlier version of the case.
    OldVersion,
    /// The call is over, and nobody refused it.
    Void,
    Ended(End, String),
}

pub(super) const HALTED: &str = "You stopped this before the agent began.";
const NOT_SHOWN: &str =
    "The case was changed outside Studio a moment ago, so nothing has begun yet. \
                         Try again.";
pub(super) const NO_LONGER: &str =
    "Studio is not working on a message of the user now, so nothing was done.";

/// The input files that a check of the case names.
fn inputs(data: &Map<String, Value>) -> HashSet<PathBuf> {
    data.get("inputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|input| Path::new(input["resolved"].as_str()?).canonicalize().ok())
        .collect()
}

/// The folder whose results are read. From any other path the case tools would search for a run
/// themselves, and the card would show something else than what is read.
fn run_folder(file: &Path) -> Result<&Path, Refused> {
    let lock = file
        .file_name()
        .is_some_and(|name| name == "experiment.lock.json");
    match file.parent() {
        Some(folder) if lock && file.is_file() => Ok(folder),
        _ if file.join("config.yaml").is_file() => Ok(file),
        _ => Err(Refused::ByGate(
            "Give the lock_file from case_freeze, or the folder of one run.".into(),
        )),
    }
}

fn written(data: &Map<String, Value>) -> Outcome {
    if data.get("ready") == Some(&Value::Bool(false)) {
        Outcome::WrittenNotReady
    } else {
        Outcome::Written
    }
}

/// The agent gets the words of the case tools, except when nobody knows what happened.
fn told(reply: Result<Answer, Lost>, outcome: Outcome) -> Answer {
    match (reply, outcome) {
        (_, Outcome::NotCertain) => Answer::error(
            "It is not certain what was written. Do not try again. Studio asks the user to look \
             at the case.",
        ),
        (Ok(answer), _) => answer,
        (Err(lost), _) => Answer::error(format!("Nothing was written. {}", lost.why)),
    }
}

fn switches_on_experimental(call: &Call) -> bool {
    call.arguments["patch"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|step| {
            step["path"] == "/allow_experimental"
                && (step["op"] == "add" || step["op"] == "replace")
                && step["value"] != false
        })
}
