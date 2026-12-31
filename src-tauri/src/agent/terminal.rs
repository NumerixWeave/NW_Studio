//! An agent that the user has started in a terminal, as one side of a conversation.
//!
//! The roles are the other way round than with an agent that Studio starts: the program calls when
//! it likes, and Studio can only answer. A message of the user is therefore handed over as the
//! answer to a call that waits for it, and the answer of the agent comes with its next call.
//!
//! The gate stays as it is. A turn of the gate is open for a message that was typed in Studio, or
//! for something that the user has asked in the terminal, which Studio learns from the first call.
//! When the user or the gate has ended a turn, only the user can let the next one begin. Without
//! that, a stop would last until the next call.
//!
//! Programs give up on a call after a time of their own. A call that waits for the user is
//! therefore carried out beside the call of the program, which can ask for it again.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{oneshot, watch};
use tokio::time::{sleep, sleep_until, timeout, Instant};

use super::address::{self, Claim};
use super::conversation::{Agent, Conversation, Own, Said, Turn, CHANGED};
use super::door::{self, Desk, Reply, Wait};
use super::earlier;
use super::gate::{self, End, Gate, HALTED, NO_LONGER};
use super::offer::{self, ANSWER, MESSAGE, NEXT};
use super::relay::NOT_THERE;
use super::table;
use super::tools::{is_deceptive, Answer, Offer};

/// How long things may take.
#[derive(Debug, Clone)]
pub struct Limits {
    /// How long a call may wait. The shortest known limit of a program is 60 s.
    pub wait: Duration,
    /// The same for a program that is known to wait longer.
    pub long_wait: Duration,
    /// The pace at which a program that wants it hears that a call still waits.
    pub sign: Duration,
    /// A turn without any call for this long is over. The case is locked while a turn is open.
    pub silence: Duration,
    /// A card for which nobody asks any more is closed after this time when another one waits.
    pub in_the_way: Duration,
    /// How long the window may take to lock the case.
    pub window: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            wait: Duration::from_secs(45),
            long_wait: Duration::from_secs(25 * 60),
            sign: Duration::from_secs(10),
            silence: Duration::from_secs(5 * 60),
            in_the_way: Duration::from_secs(30),
            window: Duration::from_secs(10),
        }
    }
}

/// Programs that wait at least half an hour for an answer, by the name that they give.
const PATIENT: [&str; 1] = ["claude-code"];
/// Letters of the name of a program that are shown.
const LONGEST_NAME: usize = 40;
/// A message that got no answer this often is given up.
const MOST_DELIVERIES: u32 = 3;
/// How often a waiting call looks whether a card is still open.
const LOOK: Duration = Duration::from_millis(200);

const NO_MESSAGE: &str = "No message yet. Call this again, without an answer, to go on waiting.";
const NEWER: &str = "A newer call of this tool waits for the message now, so this one has ended.";
const TAKEN_BACK: &str = "The call was taken back.";
const NOT_DECIDED: &str =
    "The user has not decided yet. The request stays open in Studio. The same \
    call again, with the same arguments, goes on waiting. Nothing is carried out twice.";
const STILL_AT_WORK: &str = "This is not finished yet. The same call again, with the same \
    arguments, goes on waiting. Nothing is carried out twice.";
const CARD_OPEN: &str = "One of your requests still waits for the user's decision in Studio, so your \
    answer is not shown yet. Make the same request again, with the same arguments, to go on waiting \
    for its outcome. Then give your answer.";
const DECIDED: &str = "You have not heard the outcome of one of your requests yet. Make the same \
    request again, with the same arguments, to hear it. Then give your answer.";
const READ_FIRST: &str = "The user has written a message in Studio. Call studio_next_message to \
    read it first.";
const OVER: &str = "This ended before the user decided, so nothing was done. The user may have \
    written a message in Studio instead: call studio_next_message.";
const UNSAVED: &str =
    "The user has changes in Studio that are not saved, so nothing was done. Ask \
    the user to save the case there, then call this again.";
const BUSY: &str =
    "Studio is busy with the case at this moment, or the user is sending a message. \
    Call studio_next_message, or try again shortly.";
const NO_WINDOW: &str =
    "The window of Studio did not answer, so nothing was done. Ask the user to \
    look at Studio.";
const HOW_TO_GO_ON: &str =
    "Nothing more is done until the user sends a message in the Agent panel \
    of Studio, or allows requests from the terminal again there. Tell the user so.";
const END_IT: &str = "(Studio: The case is locked for the user while you work on this. When you \
    have finished, call studio_next_message with your answer.)";
const AGAIN: &str = "(Studio: This is the same message again, not a new one, because nothing showed \
    that you got it. If you have answered it already, give the same answer again, with `message` set \
    to its number.)";
const RULES: &str = "\
    - Copy numbers exactly as they are in the answers of the tools, with the sign of the exponent.\n\
    - Change the case only with these tools. The user cannot see or refuse what you do with your \
    own tools, and Studio stops when the file changes in another way.\n\
    - After a no of the user, do not ask for the same again.\n\
    - Answer briefly in plain text, without Markdown or LaTeX.\n";

/// Whether a program is connected, for the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Link {
    pub state: LinkState,
    /// What the program calls itself; "" as long as none was connected.
    pub name: String,
    /// The user has to let requests from the terminal through again.
    pub held: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkState {
    Waiting,
    Connected,
    Lost,
}

/// Whether the window lets a turn begin that was asked for in the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Admission {
    /// The case is saved, and locked for the user.
    Yes,
    Unsaved,
    Busy,
}

/// A program at the other end of a connection.
#[derive(Debug, Clone)]
struct Client {
    id: u64,
    name: String,
    is_patient: bool,
}

impl Client {
    fn new(id: u64, told: &Value) -> Self {
        let text = |member: &str| told[member].as_str().unwrap_or("");
        let name = [text("title"), text("name")].map(plain_name);
        let name = name.into_iter().find(|name| !name.is_empty());
        Self {
            id,
            name: name.unwrap_or_else(|| "A program without a name".into()),
            is_patient: PATIENT.contains(&text("name")),
        }
    }
}

/// A name that cannot be taken for a sentence of Studio.
fn plain_name(name: &str) -> String {
    let plain = name.chars().take(4 * LONGEST_NAME).map(|c| {
        let is_plain = c.is_alphanumeric() || " -_.".contains(c);
        if is_plain && !is_deceptive(c) {
            c
        } else {
            ' '
        }
    });
    let plain: String = plain.collect();
    let words: Vec<&str> = plain.split_whitespace().collect();
    let short: String = words.join(" ").chars().take(LONGEST_NAME).collect();
    short.trim().into()
}

struct Message {
    text: String,
    is_taken: bool,
    /// The agent has used a tool since it got the message, so it has read it.
    is_read: bool,
    deliveries: u32,
    /// What the agent had to know with the first delivery. It comes again with the next one.
    introduction: Vec<String>,
}

/// The turn of the gate that is open.
struct Open {
    id: u64,
    /// None when the user has asked in the terminal.
    message: Option<Message>,
    end: Option<(End, String)>,
}

/// A call that is carried out, or was, and whose answer the agent has not heard.
struct Pending {
    number: u64,
    signature: String,
    turn: Option<u64>,
    result: watch::Receiver<Option<Answer>>,
    cancel: Arc<watch::Sender<bool>>,
    /// Calls of the program that wait for it now.
    waiting: usize,
    last_asked: Instant,
    /// The agent was told once that there is an outcome.
    was_named: bool,
}

struct State {
    client: Option<Client>,
    /// The name of the last program, also when it is gone.
    name: String,
    open: Option<Open>,
    /// Why Studio lets no request from the terminal through.
    held: Option<End>,
    is_closed: bool,
    /// The program has the introduction.
    knows: bool,
    /// The program has the record of an earlier conversation.
    has_record: bool,
    /// Notes for the next answer to a request.
    notes: Vec<&'static str>,
    last_answer: Option<Given>,
    /// The number of the newest call that waits for a message.
    listening: u64,
    pending: Vec<Pending>,
    /// The window is asked to let a turn begin.
    asked: Option<(u64, oneshot::Sender<(Admission, String)>)>,
    /// A turn from the terminal is being prepared. It ends like this as soon as it is open.
    is_preparing: bool,
    early_end: Option<End>,
    /// Requests of the program that are under way.
    busy: usize,
    last_sign: Instant,
    /// The version of the case that the agent has heard of.
    heard: Option<String>,
    last_number: u64,
}

impl State {
    fn number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    fn link(&self) -> Link {
        Link {
            state: match (&self.client, self.name.is_empty()) {
                (Some(_), _) => LinkState::Connected,
                (None, true) => LinkState::Waiting,
                (None, false) => LinkState::Lost,
            },
            name: self.name.clone(),
            held: self.held.is_some(),
        }
    }

    /// End the turn that is open, or the one that is just being prepared.
    fn end_turn(&mut self, end: End) {
        if self.is_preparing {
            self.early_end.get_or_insert(end);
        }
        if let Some(open) = &mut self.open {
            open.end.get_or_insert((end, String::new()));
        }
    }

    fn way(&self) -> Way {
        if self.is_closed || self.client.is_none() {
            return Way::Shut(NOT_THERE.into());
        }
        match (&self.open, self.held) {
            (Some(open), _) if open.end.is_some() => Way::Ending,
            (Some(open), _) => match &open.message {
                Some(message) if !message.is_taken => Way::Shut(READ_FIRST.into()),
                _ => Way::Open(open.id),
            },
            (None, Some(end)) => Way::Shut(format!("{} {HOW_TO_GO_ON}", reason(end))),
            (None, None) => Way::Free,
        }
    }
}

/// What came with a call of `studio_next_message`.
#[derive(Clone, PartialEq)]
struct Given {
    answer: String,
    /// The number of the message that it answers, if the agent has said that.
    to: Option<u64>,
}

/// What a request finds before it begins.
enum Way {
    Open(u64),
    /// The turn before is just ending.
    Ending,
    /// No turn is open, and one may begin.
    Free,
    Shut(String),
}

/// What NumerixWeave says about its tools.
enum Words {
    Unknown,
    Asked,
    Known(String),
}

pub struct Terminal {
    limits: Limits,
    state: Mutex<State>,
    words: Mutex<Words>,
    /// Something in the state is different.
    changed: watch::Sender<()>,
    /// One turn begins at a time.
    opening: tokio::sync::Mutex<()>,
}

impl Terminal {
    pub fn new(limits: Limits) -> Arc<Self> {
        let state = State {
            client: None,
            name: String::new(),
            open: None,
            held: None,
            is_closed: false,
            knows: false,
            notes: vec![],
            has_record: false,
            last_answer: None,
            listening: 0,
            pending: vec![],
            asked: None,
            is_preparing: false,
            early_end: None,
            busy: 0,
            last_sign: Instant::now(),
            heard: None,
            last_number: 0,
        };
        Arc::new(Self {
            limits,
            state: Mutex::new(state),
            words: Mutex::new(Words::Unknown),
            changed: watch::channel(()).0,
            opening: tokio::sync::Mutex::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn notify(&self) {
        self.changed.send_replace(());
    }

    // --- The conversation ---------------------------------------------------------------------

    /// The program that is connected, or why a message cannot be sent now.
    pub(super) fn connected(&self) -> Result<u64, String> {
        match &self.state().client {
            Some(client) => Ok(client.id),
            None => Err("No program is connected, so the message was not sent.".into()),
        }
    }

    /// The gate has opened a turn, for a message to a program or for something asked in the terminal.
    pub(super) fn open(&self, turn: u64, message: Option<(String, u64)>, gate: &Gate) {
        let heard = gate.kept_hash();
        let mut state = self.state();
        if message.is_some() {
            state.held = None;
        }
        state.heard = heard;
        state.last_sign = Instant::now();
        let is_there = |reader: u64| state.client.as_ref().is_some_and(|now| now.id == reader);
        let end = match &message {
            // The user gets the message back.
            Some((_, reader)) => (!is_there(*reader)).then_some(End::ConnectionLost),
            None => state.early_end,
        };
        state.early_end = None;
        state.is_preparing = false;
        state.open = Some(Open {
            id: turn,
            message: message.map(|(text, _)| Message {
                text,
                is_taken: false,
                is_read: false,
                deliveries: 0,
                introduction: vec![],
            }),
            end: end.map(|end| (end, String::new())),
        });
        drop(state);
        self.notify();
    }

    /// A turn that was asked for in the terminal has begun with these notes for the agent.
    pub(super) fn note_begin(&self, is_changed: bool) {
        let mut state = self.state();
        state.notes = vec![END_IT];
        if is_changed {
            state.notes.push(CHANGED);
        }
    }

    /// Wait until the turn is over, and say how it ended.
    pub async fn turn(&self, turn: &Turn<'_>) -> End {
        let mut changed = self.changed.subscribe();
        let pace = (self.limits.silence / 10).min(Duration::from_secs(1));
        loop {
            changed.borrow_and_update();
            if let Some((end, text)) = self.look(turn) {
                if !text.is_empty() {
                    (turn.say)(Said::Text(text));
                }
                return end;
            }
            tokio::select! {
                biased;
                () = turn.ended() => return End::StoppedByUser,
                _ = changed.changed() => {}
                () = sleep(pace) => {}
            }
        }
    }

    /// Whether the turn is over. Closes cards for which nobody asks any more.
    fn look(&self, turn: &Turn<'_>) -> Option<(End, String)> {
        let is_in_the_way = turn.gate.is_card_in_the_way();
        let limits = &self.limits;
        let mut state = self.state();
        let is_quiet = state.busy == 0 && state.last_sign.elapsed() >= limits.silence;
        let open = state.open.as_mut().filter(|open| open.id == turn.id());
        let Some(open) = open else {
            return Some((End::StoppedByUser, String::new()));
        };
        // A message waits until the agent takes it. The user can stop it, and nothing is lost.
        let is_waiting = open.message.as_ref().is_some_and(|one| !one.is_taken);
        if is_quiet && !is_waiting && open.end.is_none() {
            open.end = Some((End::Silent, String::new()));
        }
        // It stays there until the gate has closed the turn, so that no request comes in between.
        if open.end.is_some() {
            return open.end.clone();
        }
        for call in &state.pending {
            let left = call.last_asked.elapsed();
            let is_left = left >= limits.silence || (is_in_the_way && left >= limits.in_the_way);
            if call.waiting == 0 && is_left {
                call.cancel.send_replace(true);
            }
        }
        None
    }

    /// The gate has closed the turn. Returns a message that the agent has never seen.
    pub(super) fn turn_ended(&self, turn: u64, end: End) -> Option<String> {
        let mut state = self.state();
        let open = state.open.take_if(|open| open.id == turn)?;
        state.pending.retain(|call| call.turn != Some(turn));
        state.notes.clear();
        // An agent that goes on by itself after one of these would make the end mean nothing.
        let is_hard = matches!(
            end,
            End::StoppedByUser
                | End::ChangedOutside
                | End::TooManyRefused
                | End::Repeated
                | End::LimitReached
                | End::NotCertain
        );
        state.held = is_hard.then_some(end);
        drop(state);
        self.notify();
        let message = open.message?;
        (!message.is_taken).then_some(message.text)
    }

    /// The turn is over with everything that belonged to it. A change of which the agent has not
    /// heard is told with the next message.
    pub(super) fn settle(&self, gate: &Gate) {
        let heard = self.state().heard.clone();
        if heard != gate.kept_hash() {
            gate.leave_untold();
        }
    }

    pub(super) fn link(&self) -> Link {
        self.state().link()
    }

    /// The user writes a message while something from the terminal is still open. That ends here.
    pub(super) fn give_way(&self) {
        let mut state = self.state();
        let is_message = state
            .open
            .as_ref()
            .is_some_and(|open| open.message.is_some());
        if !is_message {
            state.end_turn(End::Finished);
        }
        drop(state);
        self.notify();
    }

    /// The user lets requests from the terminal through again.
    pub(super) fn let_go_on(&self) {
        self.state().held = None;
    }

    /// The window has locked the case, or says why not. False when nobody waits for that any more.
    pub(super) fn admit(&self, id: u64, admission: Admission, shown: String) -> bool {
        let asked = self.state().asked.take_if(|(asked, _)| *asked == id);
        asked.is_some_and(|(_, tell)| tell.send((admission, shown)).is_ok())
    }

    pub(super) fn close(&self) {
        let mut state = self.state();
        state.is_closed = true;
        state.asked = None;
        drop(state);
        self.notify();
    }

    // --- The program --------------------------------------------------------------------------

    /// The first call of a program connects it. One that only greets does not: every session of a
    /// program starts its servers, also those that have nothing to do with Studio.
    fn bind(&self, talk: &Conversation, client: &Client) -> Result<(), String> {
        let mut state = self.state();
        if state.is_closed {
            return Err(NOT_THERE.into());
        }
        match &state.client {
            Some(known) if known.id == client.id => return Ok(()),
            Some(known) => {
                return Err(format!(
                    "Another program is connected to this case already. It calls itself {}. Only \
                     one can be connected at a time. The user can end the other one, or begin a new \
                     conversation in the Agent panel of Studio.",
                    known.name
                ))
            }
            None => {}
        }
        state.client = Some(client.clone());
        state.name = client.name.clone();
        state.knows = false;
        state.has_record = false;
        state.last_answer = None;
        let link = state.link();
        drop(state);
        talk.tell(Own::Link(link));
        self.notify();
        Ok(())
    }

    /// The connection of this program is closed, and with it all that it was allowed. The next one
    /// can be there before anybody else has noticed.
    fn left(&self, talk: &Conversation, id: u64) {
        let mut state = self.state();
        if state.client.take_if(|client| client.id == id).is_none() {
            return;
        }
        state.asked = None;
        for call in state.pending.drain(..) {
            call.cancel.send_replace(true);
        }
        state.end_turn(End::ConnectionLost);
        let link = state.link();
        drop(state);
        talk.tell(Own::Link(link));
        self.notify();
    }

    async fn call(
        self: &Arc<Self>,
        talk: &Arc<Conversation>,
        client: &Client,
        name: &str,
        arguments: Option<&Value>,
        wait: Wait,
    ) -> Reply {
        if let Err(why) = self.bind(talk, client) {
            return Reply::error(why);
        }
        self.ask_for_words(talk);
        let until = Instant::now()
            + match client.is_patient {
                true => self.limits.long_wait,
                false => self.limits.wait,
            };
        if name == NEXT {
            return self.next_message(talk, arguments, until, wait).await;
        }
        let _busy = Busy::new(self);
        self.request(talk, name, arguments, until, wait).await
    }

    /// Ask what NumerixWeave says about its tools. Its applications can take a while to load.
    fn ask_for_words(self: &Arc<Self>, talk: &Arc<Conversation>) {
        {
            let mut words = self.words.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(*words, Words::Unknown) {
                return;
            }
            *words = Words::Asked;
        }
        let (this, talk) = (self.clone(), talk.clone());
        tokio::spawn(async move {
            let offer = talk.gate.offer().await;
            *this.words.lock().unwrap_or_else(|e| e.into_inner()) = match offer {
                Ok(offer) => Words::Known(words_of(&offer)),
                // The next call tries again.
                Err(_) => Words::Unknown,
            };
            this.notify();
        });
    }

    /// What a program is told once about the case and the tools.
    fn introduction(&self) -> Option<String> {
        let words = self.words.lock().unwrap_or_else(|e| e.into_inner());
        let Words::Known(words) = &*words else {
            return None;
        };
        Some(format!("(Studio: About this case and the tools.)\n{words}"))
    }

    // --- Messages -----------------------------------------------------------------------------

    async fn next_message(
        &self,
        talk: &Conversation,
        arguments: Option<&Value>,
        until: Instant,
        mut wait: Wait,
    ) -> Reply {
        let given = match read_answer(arguments) {
            Ok(given) => given,
            Err(why) => return Reply::error(why),
        };
        if let Some(reply) = self.finish_requests(talk, until, &mut wait).await {
            return reply;
        }
        let mut changed = self.changed.subscribe();
        let (number, late) = {
            let mut state = self.state();
            state.last_sign = Instant::now();
            state.listening = state.number();
            let late = take_answer(&mut state, given);
            (state.listening, late)
        };
        self.notify();
        if let Some(text) = late {
            talk.tell_late(text);
        }
        let mut next_sign = Instant::now() + self.limits.sign;
        let mut cancelled = wait.cancelled.clone();
        loop {
            changed.borrow_and_update();
            // A message that is handed to a call which was taken back would be lost.
            if *wait.cancelled.borrow() {
                return Reply::error(TAKEN_BACK);
            }
            let is_over = Instant::now() >= until;
            if let Some(reply) = self.take_message(talk, number, is_over) {
                return reply;
            }
            tokio::select! {
                biased;
                _ = cancelled.wait_for(|cancelled| *cancelled) => {
                    return Reply::error(TAKEN_BACK);
                }
                _ = changed.changed() => {}
                () = sleep_until(until) => {}
                () = sleep_until(next_sign) => {
                    next_sign += self.limits.sign;
                    wait.sign("Waiting for a message of the user");
                }
            }
        }
    }

    /// An answer while a request still waits would end the turn, and the card with it.
    async fn finish_requests(
        &self,
        talk: &Conversation,
        until: Instant,
        wait: &mut Wait,
    ) -> Option<Reply> {
        let mut has_waited = false;
        while talk.gate.is_asking() {
            has_waited = true;
            if Instant::now() >= until {
                return Some(Reply::text(CARD_OPEN));
            }
            // The agent has not forgotten its request.
            for call in &mut self.state().pending {
                call.last_asked = Instant::now();
            }
            self.state().last_sign = Instant::now();
            tokio::select! {
                biased;
                _ = wait.cancelled.wait_for(|cancelled| *cancelled) => {
                    return Some(Reply::error(TAKEN_BACK));
                }
                () = sleep(LOOK) => {}
            }
        }
        let mut state = self.state();
        let unheard = state.pending.iter_mut();
        let mut unheard = unheard.filter(|call| call.turn.is_some() && call.waiting == 0);
        let call = unheard.find(|call| has_waited || !call.was_named)?;
        call.was_named = true;
        Some(Reply::text(DECIDED))
    }

    /// The answer to a call that waits for a message, when there is one now.
    fn take_message(&self, talk: &Conversation, number: u64, is_over: bool) -> Option<Reply> {
        let words = self.introduction();
        let are_coming = self.are_words_coming();
        // Only with a message: without one, the user may not want this program to know it.
        let record = talk.earlier().map(earlier::alone);
        let mut state = self.state();
        if state.is_closed {
            return Some(Reply::error(NOT_THERE));
        }
        if state.listening != number {
            return Some(Reply::text(NEWER));
        }
        let knows = state.knows;
        // The first message comes with the introduction, if that is there in time.
        let is_ready = knows || !are_coming || is_over;
        let words = words.filter(|_| !knows);
        let has_words = words.is_some();
        let record = record.filter(|_| !state.has_record);
        let open = state.open.as_mut().filter(|open| open.end.is_none());
        let message = open.and_then(|open| Some((open.id, open.message.as_mut()?)));
        let message = message.filter(|(_, message)| !message.is_taken && is_ready);
        let has_message = message.is_some();
        let mut parts: Vec<String> = vec![];
        if let Some((number, message)) = message {
            message.is_taken = true;
            message.deliveries += 1;
            message.introduction.extend(words.into_iter().chain(record));
            parts.clone_from(&message.introduction);
            if message.deliveries > 1 {
                parts.push(AGAIN.into());
            }
            parts.push(format!(
                "The user writes in Studio (message {number}):\n\n{}",
                message.text
            ));
        } else if is_over {
            parts.extend(words);
            parts.push(NO_MESSAGE.into());
        } else {
            return None;
        }
        state.knows = knows || has_words;
        state.has_record |= has_message;
        state.last_sign = Instant::now();
        drop(state);
        if has_message {
            // The window shows that the message was read.
            talk.tell(Own::Thinking);
        }
        Some(Reply::text(parts.join("\n\n")))
    }

    fn are_words_coming(&self) -> bool {
        let words = self.words.lock().unwrap_or_else(|e| e.into_inner());
        matches!(*words, Words::Asked)
    }

    // --- Requests -----------------------------------------------------------------------------

    /// A call of a tool of the table.
    async fn request(
        self: &Arc<Self>,
        talk: &Arc<Conversation>,
        name: &str,
        arguments: Option<&Value>,
        until: Instant,
        mut wait: Wait,
    ) -> Reply {
        let arguments = with_case(name, arguments, talk.case());
        let signature = gate::signature(name, Some(&arguments));
        let place = match self.place(talk, name, arguments, signature) {
            Ok(place) => place,
            Err(why) => return Reply::error(why),
        };
        let mut result = place.result.clone();
        let mut next_sign = Instant::now() + self.limits.sign;
        let mut cancelled = wait.cancelled.clone();
        loop {
            tokio::select! {
                biased;
                _ = cancelled.wait_for(|cancelled| *cancelled) => {
                    // The card stays: the program may only have run out of patience.
                    return Reply::error(TAKEN_BACK);
                }
                answer = result.wait_for(Option::is_some) => {
                    let answer = answer.ok().and_then(|answer| answer.clone());
                    let answer = answer.unwrap_or_else(|| Answer::error(NO_LONGER));
                    self.state().pending.retain(|call| call.number != place.number);
                    return self.told(talk, answer);
                }
                () = sleep_until(until) => {
                    return Reply::text(match talk.gate.is_asking() {
                        true => NOT_DECIDED,
                        false => STILL_AT_WORK,
                    });
                }
                () = sleep_until(next_sign) => {
                    next_sign += self.limits.sign;
                    wait.sign(match talk.gate.is_asking() {
                        true => "Waiting for the user's decision",
                        false => "At work",
                    });
                }
            }
        }
    }

    /// An answer on its way to the agent, with what it has to know beside it.
    fn told(&self, talk: &Conversation, answer: Answer) -> Reply {
        let heard = talk.gate.kept_hash();
        let words = self.introduction();
        let mut state = self.state();
        state.heard = heard;
        let mut reply = Reply::from(answer);
        reply.texts.extend(state.notes.drain(..).map(String::from));
        if let Some(words) = words.filter(|_| !state.knows) {
            state.knows = true;
            reply.texts.push(words);
        }
        reply
    }

    /// The same request as one that is under way or whose outcome was not heard, or a new one. In
    /// one step, because two calls can come at the same moment.
    fn place(
        self: &Arc<Self>,
        talk: &Arc<Conversation>,
        name: &str,
        arguments: Value,
        signature: String,
    ) -> Result<Place, String> {
        let (tell, result) = watch::channel(None);
        let (cancel, cancelled) = watch::channel(false);
        let number = {
            let mut state = self.state();
            let mut pending = state.pending.iter_mut();
            if let Some(call) = pending.find(|call| call.signature == signature) {
                call.waiting += 1;
                return Ok(Place {
                    terminal: self.clone(),
                    number: call.number,
                    result: call.result.clone(),
                });
            }
            match state.way() {
                Way::Shut(why) => return Err(why),
                // A call that cannot be read begins nothing.
                Way::Free => drop(table::read(name, Some(&arguments))?),
                _ => {}
            }
            let message = state.open.as_mut().and_then(|open| open.message.as_mut());
            if let Some(message) = message {
                message.is_read |= message.is_taken;
            }
            let number = state.number();
            state.pending.push(Pending {
                number,
                signature,
                turn: None,
                result: result.clone(),
                // Kept here: a dropped sender would look like nothing to the gate.
                cancel: Arc::new(cancel),
                waiting: 1,
                last_asked: Instant::now(),
                was_named: false,
            });
            number
        };
        let (this, talk, name) = (self.clone(), talk.clone(), name.to_string());
        tokio::spawn(async move {
            let answer = match this.turn_for(&talk, number).await {
                Ok(turn) => {
                    let gate = &talk.gate;
                    let answer = gate.call(&name, Some(&arguments), cancelled).await;
                    this.explained(answer, turn).await
                }
                Err(why) => {
                    // Not kept for later: the reason may be gone by then.
                    let mut state = this.state();
                    state.pending.retain(|call| call.number != number);
                    Answer::error(why)
                }
            };
            tell.send_replace(Some(answer));
        });
        Ok(Place {
            terminal: self.clone(),
            number,
            result,
        })
    }

    fn way(&self) -> Way {
        self.state().way()
    }

    /// The open turn, or a new one for what the user has asked in the terminal.
    async fn turn_for(
        self: &Arc<Self>,
        talk: &Arc<Conversation>,
        number: u64,
    ) -> Result<u64, String> {
        let _one = self.opening.lock().await;
        let mut changed = self.changed.subscribe();
        let turn = loop {
            changed.borrow_and_update();
            self.confirm_wanted(&self.state(), number)?;
            match self.way() {
                Way::Open(turn) => break turn,
                Way::Shut(why) => return Err(why),
                Way::Ending => {
                    let _ = changed.changed().await;
                }
                Way::Free => {
                    let turn = self.begin_turn(talk, number).await?;
                    match self.way() {
                        Way::Open(open) if open == turn => break turn,
                        Way::Shut(why) => return Err(why),
                        // The user has written a message meanwhile.
                        _ => return Err(OVER.into()),
                    }
                }
            }
        };
        let mut state = self.state();
        let mut pending = state.pending.iter_mut();
        if let Some(call) = pending.find(|call| call.number == number) {
            call.turn = Some(turn);
        }
        Ok(turn)
    }

    /// The program that made this request is still connected.
    fn confirm_wanted(&self, state: &State, number: u64) -> Result<(), String> {
        match state.pending.iter().any(|call| call.number == number) {
            true => Ok(()),
            false => Err(NO_LONGER.into()),
        }
    }

    async fn begin_turn(&self, talk: &Arc<Conversation>, number: u64) -> Result<u64, String> {
        let (tell, told) = oneshot::channel();
        let id = {
            let mut state = self.state();
            self.confirm_wanted(&state, number)?;
            let id = state.number();
            state.asked = Some((id, tell));
            state.is_preparing = true;
            state.early_end = None;
            id
        };
        talk.tell(Own::Asked { id });
        let begun = self.prepare(talk, told).await;
        let mut state = self.state();
        state.asked = None;
        state.is_preparing = false;
        begun
    }

    /// The window locks the case first, so that no edit of the user gets lost.
    async fn prepare(
        &self,
        talk: &Arc<Conversation>,
        told: oneshot::Receiver<(Admission, String)>,
    ) -> Result<u64, String> {
        let shown = match timeout(self.limits.window, told).await {
            Ok(Ok((Admission::Yes, shown))) => shown,
            Ok(Ok((Admission::Unsaved, _))) => return Err(UNSAVED.into()),
            Ok(Ok((Admission::Busy, _))) => return Err(BUSY.into()),
            _ => return Err(NO_WINDOW.into()),
        };
        talk.begin_from_terminal(shown).await.map_err(|why| {
            if why != HALTED {
                return format!("Studio could not begin: {why}");
            }
            self.state().held = Some(End::StoppedByUser);
            talk.tell(Own::Link(self.link()));
            format!("{} {HOW_TO_GO_ON}", reason(End::StoppedByUser))
        })
    }

    /// The gate says only that the turn is over. The agent also has to know what to do now.
    async fn explained(&self, answer: Answer, turn: u64) -> Answer {
        if answer.text != NO_LONGER {
            return answer;
        }
        let mut changed = self.changed.subscribe();
        let ending = async {
            while self
                .state()
                .open
                .as_ref()
                .is_some_and(|open| open.id == turn)
            {
                let _ = changed.changed().await;
            }
        };
        // A change that was allowed is written first.
        if timeout(self.limits.window, ending).await.is_err() {
            // The turn goes on, so only this card was closed.
            return Answer::error(
                "Nobody asked for this any more, so the request was closed. Nothing was done.",
            );
        }
        match self.way() {
            Way::Shut(why) if why != READ_FIRST => Answer::error(why),
            _ => Answer::error(OVER),
        }
    }
}

/// A request of the program is under way, so the turn is not silent.
struct Busy(Arc<Terminal>);

impl Busy {
    fn new(terminal: &Arc<Terminal>) -> Self {
        let mut state = terminal.state();
        state.busy += 1;
        state.last_sign = Instant::now();
        drop(state);
        Self(terminal.clone())
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.busy -= 1;
        state.last_sign = Instant::now();
    }
}

/// One call of the program that waits for a request.
struct Place {
    terminal: Arc<Terminal>,
    number: u64,
    result: watch::Receiver<Option<Answer>>,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut state = self.terminal.state();
        let mut pending = state.pending.iter_mut();
        if let Some(call) = pending.find(|call| call.number == self.number) {
            call.waiting -= 1;
            call.last_asked = Instant::now();
        }
    }
}

fn reason(end: End) -> &'static str {
    match end {
        End::StoppedByUser => "The user has stopped this in Studio.",
        End::ChangedOutside => {
            "The case was changed, but not by a call that the user allowed, so Studio stopped here."
        }
        End::TooManyRefused => "Studio stopped here after three requests that were refused.",
        End::Repeated => "Studio stopped here because the same was asked for three times.",
        End::LimitReached => "Studio stopped here because all calls for one message were used.",
        End::NotCertain => {
            "It is not certain what was written to the case, so Studio stopped here."
        }
        _ => "Studio stopped here.",
    }
}

fn read_answer(arguments: Option<&Value>) -> Result<Option<Given>, String> {
    let none = json!({});
    let given = arguments.filter(|given| !given.is_null()).unwrap_or(&none);
    let given = given
        .as_object()
        .ok_or("The arguments have to be an object.")?;
    if let Some(unknown) = given
        .keys()
        .find(|key| ![ANSWER, MESSAGE].contains(&key.as_str()))
    {
        return Err(format!("{NEXT} has no argument {unknown:?}."));
    }
    let answer = match given.get(ANSWER) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(text)) => text.trim().to_string(),
        Some(_) => return Err(format!("{ANSWER:?} of {NEXT} has to be a text.")),
    };
    // An answer without a number that can be read is still an answer.
    let to = given.get(MESSAGE).and_then(|number| match number {
        Value::String(number) => number.trim().parse().ok(),
        number => number.as_u64(),
    });
    Ok((!answer.is_empty()).then_some(Given { answer, to }))
}

/// Take the answer of the agent for the open turn. Returns one that belongs to no open turn.
///
/// A program that ran out of patience makes the same call again, with an answer that was shown
/// already. It may also never have seen the message that was handed over in that moment. The number
/// tells that apart. Without one, and without another sign that the message has arrived, it comes
/// once more: twice is better than never.
fn take_answer(state: &mut State, given: Option<Given>) -> Option<String> {
    let is_known = given.is_some() && given == state.last_answer;
    if given.is_some() {
        state.last_answer.clone_from(&given);
    }
    if let Some(open) = state.open.as_mut().filter(|open| open.end.is_none()) {
        let text = given.as_ref().map(|given| given.answer.clone());
        let Some(message) = &mut open.message else {
            // Without an answer here, it was given in the terminal.
            open.end = Some((End::Finished, text.unwrap_or_default()));
            return None;
        };
        if message.is_taken {
            let to = given.as_ref().and_then(|given| given.to);
            let is_for_this = match to {
                Some(to) => to >= open.id,
                None => message.is_read || message.deliveries > 1,
            };
            if let Some(text) = text.filter(|_| is_for_this) {
                open.end = Some((End::Finished, text));
                return None;
            }
            if message.deliveries >= MOST_DELIVERIES {
                open.end = Some((End::NoAnswer, String::new()));
            } else {
                message.is_taken = false;
            }
            // Without a number it is not certain what this answers. It comes again.
            to?;
        }
    }
    given.filter(|_| !is_known).map(|given| given.answer)
}

/// The arguments with the open case, where it was left out.
fn with_case(name: &str, arguments: Option<&Value>, case: &Path) -> Value {
    let mut arguments = arguments.cloned().unwrap_or(Value::Null);
    if arguments.is_null() {
        arguments = json!({});
    }
    if let Some(given) = arguments.as_object_mut() {
        let is_missing = given.get("path").is_none_or(Value::is_null);
        if is_missing && offer::is_about_the_case(name) {
            given.insert("path".into(), json!(case.to_string_lossy()));
        }
    }
    arguments
}

fn words_of(offer: &Offer) -> String {
    let tools = offer.tools.iter().map(|tool| {
        let about = tool["description"].as_str().unwrap_or("").trim();
        let arguments = &tool["inputSchema"]["properties"];
        format!(
            "- {}: {about}\n  Arguments: {arguments}\n",
            tool["name"].as_str().unwrap_or("")
        )
    });
    let tools: String = tools.collect();
    format!(
        "{}\n{RULES}\nWhat the installed NumerixWeave says about its tools:\n{tools}",
        offer.instructions.trim()
    )
}

// --- Where programs arrive ------------------------------------------------------------------------

/// The address of this Studio, for as long as it runs. It leads to one conversation at a time.
pub struct Reception {
    claim: Claim,
    lobby: Arc<Lobby>,
    listening: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
struct Lobby {
    talk: Mutex<Option<Arc<Conversation>>>,
    last: AtomicU64,
}

impl Lobby {
    fn talk(&self) -> Option<Arc<Conversation>> {
        self.talk.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Reception {
    pub fn open(folder: &Path) -> Result<Self, String> {
        let (claim, listener) = address::claim(folder)?;
        let lobby = Arc::new(Lobby::default());
        let arrivals = lobby.clone();
        let listening = tokio::spawn(async move {
            // The connections end with the reception.
            let mut connections = tokio::task::JoinSet::new();
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    // Too many open files, for example, which passes.
                    sleep(Duration::from_secs(1)).await;
                    continue;
                };
                while connections.try_join_next().is_some() {}
                if !address::is_own(&stream) {
                    continue;
                }
                let guest = Arc::new(Guest {
                    lobby: arrivals.clone(),
                    id: arrivals.last.fetch_add(1, Ordering::SeqCst) + 1,
                    told: Mutex::new(json!({})),
                });
                let (input, output) = stream.into_split();
                connections.spawn(async move {
                    door::serve(guest.clone(), input, output).await;
                    guest.leave();
                });
            }
        });
        Ok(Self {
            claim,
            lobby,
            listening,
        })
    }

    /// False when the address has to be taken again.
    pub fn is_there(&self) -> bool {
        self.claim.is_there() && !self.listening.is_finished()
    }

    /// From now on programs reach this conversation, or none.
    pub fn lead_to(&self, talk: Option<Arc<Conversation>>) {
        *self.lobby.talk.lock().unwrap_or_else(|e| e.into_inner()) = talk;
    }
}

impl Drop for Reception {
    fn drop(&mut self) {
        self.listening.abort();
    }
}

/// One connection.
struct Guest {
    lobby: Arc<Lobby>,
    id: u64,
    told: Mutex<Value>,
}

impl Guest {
    fn leave(&self) {
        if let Some(talk) = self.lobby.talk() {
            if let Agent::Terminal(terminal) = talk.agent() {
                terminal.left(&talk, self.id);
            }
        }
    }
}

impl Desk for Guest {
    fn greet(&self, client: &Value) {
        *self.told.lock().unwrap_or_else(|e| e.into_inner()) = client.clone();
    }

    async fn offer(&self) -> Result<Offer, String> {
        Ok(offer::for_terminal())
    }

    async fn call(&self, name: &str, arguments: Option<&Value>, wait: Wait) -> Reply {
        let Some(talk) = self.lobby.talk() else {
            return Reply::error(NOT_THERE);
        };
        let Agent::Terminal(terminal) = talk.agent() else {
            return Reply::error(NOT_THERE);
        };
        let client = {
            let told = self.told.lock().unwrap_or_else(|e| e.into_inner());
            Client::new(self.id, &told)
        };
        terminal.call(&talk, &client, name, arguments, wait).await
    }
}

#[cfg(test)]
mod tests {
    use super::super::conversation::News;
    use super::super::history::Writer;
    use super::super::tools::{CaseTools, Launch};
    use super::*;

    #[test]
    fn a_name_is_plain_and_short() {
        for (told, name) in [
            (
                json!({"name": "claude-code", "title": "Claude Code"}),
                "Claude Code",
            ),
            (json!({"name": "codex-mcp-client"}), "codex-mcp-client"),
            (json!({"name": "a\u{202e}b\n<b>\"x\"</b>"}), "a b b x b"),
            (json!({"title": "\u{200b}", "name": "grok"}), "grok"),
            (json!({"name": 7}), "A program without a name"),
        ] {
            assert_eq!(Client::new(1, &told).name, name);
        }
        let long = json!({"name": "x".repeat(500)});
        assert_eq!(Client::new(1, &long).name.len(), LONGEST_NAME);
        assert!(Client::new(1, &json!({"name": "claude-code"})).is_patient);
        assert!(!Client::new(1, &json!({"title": "claude-code"})).is_patient);
    }

    #[test]
    fn the_open_case_is_filled_in_only_where_it_can_be_left_out() {
        let case = Path::new("/c/a.yaml");
        assert_eq!(
            with_case("case_check", None, case),
            json!({"path": "/c/a.yaml"})
        );
        let other = json!({"path": "b.yaml"});
        assert_eq!(with_case("case_check", Some(&other), case), other);
        assert_eq!(with_case("resource_inspect", None, case), json!({}));
        assert_eq!(with_case("case_check", Some(&json!([])), case), json!([]));
    }

    /// The folder of the case, and the identifiers of the cards so far.
    struct Room {
        _folder: tempfile::TempDir,
        cards: Arc<Mutex<Vec<String>>>,
        /// Messages that the user got back.
        given_back: Arc<Mutex<Vec<String>>>,
    }

    /// A conversation about a case, and a window that does `on_asked` when a turn wants to begin.
    fn talk(
        limits: Limits,
        on_asked: impl Fn(&Conversation, u64) + Send + 'static,
    ) -> (Room, Arc<Conversation>, Arc<Terminal>) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("cases")).unwrap();
        let case = root.join("cases/a.yaml");
        std::fs::write(&case, "name: a\n").unwrap();
        std::fs::write(root.join("cases/secret.txt"), "the secret").unwrap();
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
        let (ask, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let cards = Arc::new(Mutex::new(vec![]));
        let shown = cards.clone();
        let given_back = Arc::new(Mutex::new(vec![]));
        let back = given_back.clone();
        let tell = move |news| match news {
            News::Own(Own::Asked { id }) => drop(ask.send(id)),
            News::Gate(gate::Event::Card(card)) => shown.lock().unwrap().push(card.id),
            News::Own(Own::NotTaken { text }) => back.lock().unwrap().push(text),
            _ => {}
        };
        let terminal = Terminal::new(limits);
        let agent = Agent::Terminal(terminal.clone());
        let talk =
            Conversation::start("t".into(), &case, agent, tools, Writer::none(), tell).unwrap();
        let own = talk.clone();
        tokio::spawn(async move {
            while let Some(id) = asked.recv().await {
                on_asked(&own, id);
            }
        });
        let room = Room {
            _folder: folder,
            cards,
            given_back,
        };
        (room, talk, terminal)
    }

    fn admit(talk: &Conversation, id: u64) {
        let shown = std::fs::read_to_string(talk.case()).unwrap();
        assert!(talk.admit(id, Admission::Yes, shown).unwrap());
    }

    fn client(id: u64) -> Client {
        Client::new(id, &json!({"name": "x"}))
    }

    async fn until(what: &str, is_so: impl Fn() -> bool) {
        for _ in 0..4000 {
            if is_so() {
                return;
            }
            sleep(Duration::from_millis(5)).await;
        }
        panic!("not there in time: {what}");
    }

    #[tokio::test]
    async fn what_one_program_was_allowed_ends_with_its_connection() {
        let (room, talk, terminal) = talk(Limits::default(), admit);
        let secret = json!({"path": "secret.txt"});
        let call = |id| {
            let (terminal, talk, secret) = (terminal.clone(), talk.clone(), secret.clone());
            async move {
                let (_open, wait) = Wait::silent();
                let name = "resource_inspect";
                let client = client(id);
                terminal
                    .call(&talk, &client, name, Some(&secret), wait)
                    .await
            }
        };
        let first = tokio::spawn(call(1));
        until("a card", || !room.cards.lock().unwrap().is_empty()).await;
        // The first program does not wait for the outcome.
        first.abort();
        let _ = first.await;
        let card = room.cards.lock().unwrap()[0].clone();
        assert!(talk.gate.answer(&card, true));
        until("the outcome", || {
            let state = terminal.state();
            state
                .pending
                .iter()
                .any(|call| call.result.borrow().is_some())
        })
        .await;
        assert!(matches!(terminal.way(), Way::Open(_)));
        terminal.left(&talk, 1);
        assert!(matches!(terminal.way(), Way::Ending | Way::Shut(_)));
        // Before anything else has noticed that the first one is gone.
        let second = tokio::spawn(call(2));
        until("a decision", || {
            talk.gate.is_asking() || second.is_finished()
        })
        .await;
        assert!(!second.is_finished(), "{:?}", second.await.unwrap().texts);
    }

    #[tokio::test]
    async fn a_message_goes_only_to_the_program_that_was_there_when_it_was_sent() {
        let limits = Limits {
            wait: Duration::from_secs(1),
            ..Limits::default()
        };
        let (room, talk, terminal) = talk(limits, admit);
        terminal.bind(&talk, &client(1)).unwrap();
        let own = talk.clone();
        let sending = tokio::spawn(async move { own.send("for the first".into()).await });
        until("the preparation", || talk.is_working()).await;
        assert!(terminal.state().open.is_none());
        terminal.left(&talk, 1);
        let (_open, wait) = Wait::silent();
        let second = client(2);
        let reply = terminal.call(&talk, &second, NEXT, None, wait).await;
        assert!(
            !reply.texts.concat().contains("for the first"),
            "{:?}",
            reply.texts
        );
        sending.await.unwrap().unwrap();
        until("the end of the turn", || !talk.is_working()).await;
        until("the message", || {
            !room.given_back.lock().unwrap().is_empty()
        })
        .await;
        assert_eq!(*room.given_back.lock().unwrap(), ["for the first"]);
    }

    #[tokio::test]
    async fn a_message_takes_the_place_of_a_turn_that_is_still_being_prepared() {
        let begins = Arc::new(AtomicU64::new(0));
        let count = begins.clone();
        let (_folder, talk, terminal) = talk(Limits::default(), move |talk, id| {
            count.fetch_add(1, Ordering::SeqCst);
            admit(talk, id);
            talk.take_over().unwrap();
        });
        let (_open, wait) = Wait::silent();
        let client = client(1);
        let call = terminal.call(&talk, &client, "case_check", None, wait);
        let reply = timeout(Duration::from_secs(10), call).await.unwrap();
        assert!(
            reply.is_error && reply.texts[0].contains(NEXT),
            "{:?}",
            reply.texts
        );
        until("the end of the turn", || !talk.is_working()).await;
        assert_eq!(begins.load(Ordering::SeqCst), 1);
        talk.send("instead".into()).await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn two_equal_calls_at_the_same_moment_are_one() {
        // The window never answers, so every call stays where it is.
        let (_folder, talk, terminal) = talk(Limits::default(), |_, _| {});
        for round in 0..3000 {
            let start = Arc::new(std::sync::Barrier::new(2));
            let both = [0, 1].map(|_| {
                let (terminal, talk) = (terminal.clone(), talk.clone());
                let (start, handle) = (start.clone(), tokio::runtime::Handle::current());
                std::thread::spawn(move || {
                    let (_open, wait) = Wait::silent();
                    let given = json!({"path": format!("{round}.txt")});
                    let client = client(1);
                    let call =
                        terminal.call(&talk, &client, "resource_inspect", Some(&given), wait);
                    start.wait();
                    handle.block_on(async { timeout(Duration::ZERO, call).await.is_ok() })
                })
            });
            for one in both {
                one.join().unwrap();
            }
            assert_eq!(
                std::mem::take(&mut terminal.state().pending).len(),
                1,
                "{round}"
            );
        }
    }
}
