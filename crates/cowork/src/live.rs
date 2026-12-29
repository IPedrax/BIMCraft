//! A Co-Work session on a [`Session`]: the host's ([`Hosting`]: its guests' commands run on it, and what changes goes out to
//! them) and a guest's ([`Joined`]: its copy, kept the host's model; what reads runs on it, what edits goes to the host). A window
//! calls `pump` once a pass and lets these do the rest, so the desktop and the tests drive the same thing. Each also keeps the
//! others in the session ([`Other`]: their name, colour and [`Presence`]) and sends its own window's presence (`present`).
//!
//! The assistant's chat is the host's: a guest's message comes to it as [`Happened::ChatSay`], the window sends everyone the chat as
//! it is ([`Hosting::chat`], JSON the desktop builds), and a turn that runs on a guest's key asks that guest's window through a
//! [`Lend`], which waits on the assistant's thread while the guest's machine makes the request with its own key. No key is ever sent:
//! a guest says only that it has one, for which provider and model, and whether it lends it ([`AiKey`]).

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::SocketAddr;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bimcraft_core::cowork::{self, Delta, Place, Presence};
use bimcraft_core::engine::{MadeIn, Session};
use bimcraft_core::ids::Guid;
use bimcraft_core::memory::Budget;
use bimcraft_core::model::{Id, Model};
use serde_json::{Value, json};

use crate::host::clean;
use crate::wire;
use crate::{Code, Guest, GuestEvent, Host, HostConfig, HostEvent, MAX_NAME, Mailer, Timing, Wake};

/// A message packed once for every guest it goes to, or why it couldn't be.
type Packed = Result<Arc<[u8]>, String>;

/// The version a guest must share with its host.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How long a guest's window waits for the host's answer to a command.
const ANSWER: Duration = Duration::from_secs(10);
/// The most commands in a guest's batch, and the longest command name and label taken.
const MAX_BATCH: usize = 10_000;
const MAX_LABEL: usize = 100;
/// How long after someone's last edit of an element it stays theirs when they don't have it selected (slice 11).
pub const LET_GO: Duration = Duration::from_secs(10);
/// How long an element stays someone's while it is selected and they edit nothing.
pub const IDLE: Duration = Duration::from_secs(300);
/// The longest anyone has the whole project for a moment (slice 13) before it is anyone's again.
pub const TAKE_MAX: Duration = Duration::from_secs(120);
/// The most guests' edits that wait while someone has the project; past it, an edit is refused.
const MAX_WAITING: usize = 256;
/// How many of its last deltas a host keeps, and how many bytes of them at most, for a guest that comes back after losing its
/// line (slice 14): one whose last delta is among them takes only those after it, not the whole model.
const MAX_RECENT: usize = 512;
const MAX_RECENT_BYTES: usize = 64 << 20;
/// How long a guest that lost its line tries to come back before its session is over, and how long between tries.
pub const REJOIN_FOR: Duration = Duration::from_secs(30);
const REJOIN_EVERY: Duration = Duration::from_secs(1);
/// The longest error from the host a guest keeps, in characters.
const MAX_ERROR: usize = 2_000;
/// How long a turn on a guest's key waits for that guest's window: its owner may be asked first, and the provider may take a while.
pub const LENT_WAIT: Duration = Duration::from_secs(300);

/// What happened that the window says.
#[derive(Clone, Debug, PartialEq)]
pub enum Happened {
    Joined(String),
    /// Who left, and why.
    Left(String, String),
    /// The session is over for this window, and why: the host ended it or went.
    Over(String),
    /// Something went wrong that the window should say.
    Failed(String),
    /// The host's window: a guest who lost the line came back, from the last delta it had. A guest's: this window is back in the
    /// session, with the host's name.
    Rejoined(String),
    /// A guest's window: the line to the host broke, and why; the window is coming back ([`REJOIN_FOR`]).
    Rejoining(String),
    /// A guest's window: how much of what the host sends in the background (a project, a scan) has come, in bytes, of how much.
    Receiving {
        done: u64,
        total: u64,
    },
    /// Someone else changed these elements: the window lights them in their colour for a moment.
    Edited(u32, Vec<Id>),
    /// The host's window: a guest's message for the assistant, with its files as the guest sent them (to read strictly).
    ChatSay {
        peer: u32,
        name: String,
        text: String,
        files: Value,
    },
    /// The host's window: a guest stopped the assistant's turn.
    ChatStop(String),
    /// A guest's window: the chat as the host's window sent it (JSON that window builds).
    Chat(Value),
    /// The host's window: someone without the code knocks, as `name`; let in only once they read out the same `digits`
    /// ([`Hosting::answer_knock`]).
    Knock {
        knock: u32,
        name: String,
        digits: String,
    },
    /// The host's window: a knock nobody answered is over.
    KnockGone(u32),
    /// The host's window: the guest the session was handed to hosts it now, and the others are on their way there: this window's
    /// session is over.
    HandedOver(String),
    /// A guest's window: the host hands the session to this window, which hosts it from its copy and answers with
    /// [`Joined::hosting`]; with the host's AI chat, as the host's window keeps a chat (null for none), to go on with.
    HandOver(Value),
    /// A guest's window: the session moved to `host`, at `addr` with `code`: the window joins it there.
    Moved {
        host: String,
        addr: SocketAddr,
        code: Code,
    },
    /// A guest's window: the host asks for a request on this window's key, for a message of its own (`own`) or another's; the
    /// window answers with [`Joined::ai_reply`].
    AiRequest {
        reference: u64,
        own: bool,
        provider: String,
        model: String,
        history: Value,
    },
}

/// A step in a guest's Undo or Redo list, as the host names it: the command's label and the elements it made and took away, by
/// category, which the window names in its own language.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Named {
    pub label: String,
    pub made: Vec<(String, usize)>,
    pub removed: Vec<(String, usize)>,
}

/// What `who`'s undo and redo take back, as the host sends it.
fn history(session: &Session, who: &str) -> Value {
    let list = |redo: bool| -> Vec<Value> {
        let steps = session.own_steps(who, redo);
        steps.iter().map(|st| json!({"label": st.label, "made": st.made, "removed": st.removed})).collect()
    };
    json!({"undo": list(false), "redo": list(true)})
}

/// A list of [`Named`] read strictly: none when any of it isn't one.
fn named(v: &Value) -> Option<Vec<Named>> {
    let tally = |v: &Value| -> Option<Vec<(String, usize)>> {
        let list = v.as_array().filter(|l| l.len() <= MAX_LABEL)?;
        list.iter().map(|p| Some((text(&p[0])?, usize::try_from(p[1].as_u64()?).ok()?))).collect()
    };
    let list = v.as_array().filter(|l| l.len() <= bimcraft_core::engine::UNDO_LIMIT)?;
    list.iter().map(|s| Some(Named { label: text(&s["label"])?, made: tally(&s["made"])?, removed: tally(&s["removed"])? })).collect()
}

/// A guest's AI key as it tells the host, which never has the key itself: the provider and model it is for, and whether it pays for
/// others' messages (its owner said Always, or Ask and hasn't said no).
#[derive(Clone, Debug, PartialEq)]
pub struct AiKey {
    pub provider: String,
    pub model: String,
    pub lends: bool,
}

/// Whose key pays for a message of `sender`'s (0, the host): the sender's own when it has one; for one who has none, a key lent to
/// it: the host's (0) while the host lends it (`own_keys` false), else the first guest in join order who lends. None when nobody can.
pub fn payer(sender: u32, host_key: bool, own_keys: bool, keys: &BTreeMap<u32, AiKey>) -> Option<u32> {
    let has = if sender == 0 { host_key } else { keys.contains_key(&sender) };
    if has {
        return Some(sender);
    }
    if host_key && !own_keys {
        return Some(0);
    }
    keys.iter().find(|(_, k)| k.lends).map(|(id, _)| *id)
}

/// The requests asked of guests' windows that are waiting for an answer, by reference: whose they are and where the answer goes.
#[derive(Default)]
struct Asks {
    next: u64,
    waiting: BTreeMap<u64, (u32, Sender<Result<Value, String>>)>,
}

fn lock(asks: &Mutex<Asks>) -> std::sync::MutexGuard<'_, Asks> {
    asks.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A guest's key, lent for one turn: [`Lend::ask`] runs on the assistant's thread.
#[derive(Clone)]
pub struct Lend {
    mailer: Mailer,
    asks: Arc<Mutex<Asks>>,
    peer: u32,
    name: String,
    own: bool,
}

impl Lend {
    /// The guest's window makes the request with its key (`provider`, `model` and the conversation, `history`) and the provider's
    /// reply comes back, or why not: it refused, left, or took longer than [`LENT_WAIT`].
    pub fn ask(&self, provider: &str, model: &str, history: Value) -> Result<Value, String> {
        let (tx, rx) = channel();
        let reference = {
            let mut asks = lock(&self.asks);
            asks.next += 1;
            let n = asks.next;
            asks.waiting.insert(n, (self.peer, tx));
            n
        };
        let msg = json!({"op": "ai_request", "ref": reference, "own": self.own, "provider": provider, "model": model, "history": history});
        let got = if self.mailer.send(self.peer, &msg) {
            rx.recv_timeout(LENT_WAIT).unwrap_or_else(|_| Err(format!("{} didn't answer in time: ask again", self.name)))
        } else {
            Err(format!("{} left: ask again", self.name))
        };
        lock(&self.asks).waiting.remove(&reference);
        got
    }
}

/// Someone else in the session, as this window sees them: the host is number 0, the guests their numbers in join order.
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    pub name: String,
    /// Which of the session's colours is theirs: the host's is 0, a guest's the first free after.
    pub colour: usize,
    pub presence: Presence,
}

/// A presence another window sent, read strictly: none when it isn't one that can be drawn.
fn presence(v: &Value) -> Option<Presence> {
    serde_json::from_value::<Presence>(v.clone()).ok().filter(|p| p.check().is_ok())
}

/// The host's side of a session.
pub struct Hosting {
    host: Host,
    name: String,
    /// Whether guests may edit, or only look.
    pub edit: bool,
    /// The guests by number, which is join order, with the names their steps carry (no two the same, nor the host's), their
    /// colours and where they are.
    people: BTreeMap<u32, Other>,
    /// The host window's own presence, as last sent.
    mine: Option<Presence>,
    /// The model the guests have, and its number.
    sent: Arc<Model>,
    seq: u64,
    /// The project hosted, by its uid.
    project: u64,
    /// The guests' AI keys, as they told them, and the chat as the window last sent it (a newcomer has it at once).
    keys: BTreeMap<u32, AiKey>,
    chat: Value,
    asks: Arc<Mutex<Asks>>,
    /// Each guest's Undo and Redo lists as last sent.
    histories: BTreeMap<u32, Value>,
    /// The guest the session is being handed to, and where it connects from (it may be gone by the time it answers).
    handing: Option<(u32, std::net::IpAddr)>,
    /// What each person is editing (0, the host): an element is theirs from their edit until they let it go, which they do when
    /// it isn't selected [`Hosting::let_go`] after their last edit of it, or [`IDLE`] after it when it is.
    leases: BTreeMap<Guid, Lease>,
    /// The leases as the guests were last told them.
    told: BTreeMap<Guid, u32>,
    /// How long an element someone edited stays theirs once it isn't selected ([`LET_GO`]; the tests shorten it).
    pub let_go: Duration,
    /// Who has the whole project for a moment, what they are changing, and since when; the guests' edits that wait meanwhile.
    taken: Option<Taken>,
    waiting: std::collections::VecDeque<(u32, Value)>,
    /// The longest anyone has the project ([`TAKE_MAX`]; the tests shorten it).
    pub take_max: Duration,
    /// The guests' edits answered lately, by the guest's token and the edit's number, with their answers: one sent again (after
    /// a reconnect) is answered again, never made twice (slice 12). At most [`MAX_ANSWERED`], the oldest let go first.
    answered: BTreeMap<(u64, u64), Value>,
    answered_order: std::collections::VecDeque<(u64, u64)>,
    /// Whether guests may edit, as they were last told: a guest's copy refuses an edit at once when they may only look.
    told_edit: bool,
    /// The last deltas sent, by number, packed as they went, and their bytes: a guest that comes back takes those after its own.
    recent: std::collections::VecDeque<(u64, Arc<[u8]>)>,
    recent_bytes: usize,
    /// Each guest's window's token: the same window back on another line is known by it.
    tokens: BTreeMap<u32, u64>,
    /// How many guests came back from their last delta, not the whole model.
    pub resumed: usize,
}

/// How many answers to guests' edits a host keeps, so an edit sent again isn't made twice.
const MAX_ANSWERED: usize = 1024;

/// The whole project, someone's for a moment.
#[derive(Clone, Debug)]
struct Taken {
    peer: u32,
    what: String,
    since: Instant,
}

/// An element someone is editing: whose it is, and when they last edited it.
#[derive(Clone, Copy, Debug)]
struct Lease {
    peer: u32,
    edited: Instant,
}

impl Hosting {
    /// Starts hosting `session`'s project: the host's own steps are `config.name`'s from now on, so its undo is its own.
    pub fn start(config: HostConfig, session: &mut Session) -> io::Result<Hosting> {
        let name = config.name.clone();
        let host = Host::start(config)?;
        session.author = Some(name.clone());
        let project = session.model.uid;
        let sent = Arc::clone(&session.model);
        let (keys, chat, asks) = (BTreeMap::new(), Value::Null, Arc::default());
        let histories = BTreeMap::new();
        let (people, handing) = (BTreeMap::new(), None);
        let (leases, told) = (BTreeMap::new(), BTreeMap::new());
        Ok(Hosting {
            host,
            name,
            edit: true,
            people,
            mine: None,
            sent,
            seq: 0,
            project,
            keys,
            chat,
            asks,
            histories,
            handing,
            leases,
            told,
            let_go: LET_GO,
            taken: None,
            waiting: Default::default(),
            take_max: TAKE_MAX,
            answered: BTreeMap::new(),
            answered_order: Default::default(),
            told_edit: true,
            recent: Default::default(),
            recent_bytes: 0,
            tokens: BTreeMap::new(),
            resumed: 0,
        })
    }

    pub fn host(&self) -> &Host {
        &self.host
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The project hosted, by its uid: another put in the session's place ends the session.
    pub fn project(&self) -> u64 {
        self.project
    }

    /// The guests in join order, by number and name.
    pub fn people(&self) -> Vec<(u32, String)> {
        self.people.iter().map(|(id, o)| (*id, o.name.clone())).collect()
    }

    /// The guests, with their colours and where they are.
    pub fn others(&self) -> &BTreeMap<u32, Other> {
        &self.people
    }

    /// The host window's presence, sent to the guests when it changed.
    pub fn present(&mut self, p: Presence) {
        if self.mine.as_ref() != Some(&p) {
            self.host.present(&json!({"op": "presence", "from": 0, "presence": p}));
            self.mine = Some(p);
        }
    }

    pub fn kick(&self, peer: u32, why: &str) {
        self.host.kick(peer, why);
    }

    /// The window's answer to a knock: let in (told the code) or turned away.
    pub fn answer_knock(&self, knock: u32, let_in: bool) {
        self.host.answer_knock(knock, let_in);
    }

    /// Hands the session to guest `peer`, with the AI chat `chat` (as the window keeps one): its window hosts it from its copy,
    /// which has everything the host's has, and the others are sent there. This window's session is over once it says it hosts
    /// ([`Happened::HandedOver`]).
    pub fn hand_over(&mut self, session: &mut Session, peer: u32, chat: Value) -> Result<(), String> {
        if !self.people.contains_key(&peer) {
            return Err("that guest is no longer in the session".into());
        }
        let mut said = Vec::new();
        self.flush(session, 0, &mut said);
        let gone = || "that guest is no longer in the session".to_string();
        let ip = self.host.ip_of(peer).ok_or_else(gone)?;
        if !self.host.send(peer, &json!({"op": "handover", "chat": chat})) {
            return Err(gone());
        }
        self.handing = Some((peer, ip));
        Ok(())
    }

    /// What each person is editing for the moment, by GUID: whose it is (0, the host).
    pub fn leases(&self) -> BTreeMap<Guid, u32> {
        self.leases.iter().map(|(g, l)| (*g, l.peer)).collect()
    }

    /// The leases kept: each let go when its holder left, or isn't editing it any more; the session told who holds what, so a
    /// command of anyone else's that would change it is refused, and the guests told when it changed.
    fn keep_leases(&mut self, session: &mut Session) {
        let now = Instant::now();
        let none = Vec::new();
        let selected = |peer: u32| match peer {
            0 => self.mine.as_ref().map_or(&none, |p| &p.selection),
            _ => self.people.get(&peer).map_or(&none, |o| &o.presence.selection),
        };
        let (let_go, people) = (self.let_go, &self.people);
        let keep = |g: &Guid, l: &Lease| {
            let since = now.saturating_duration_since(l.edited);
            (l.peer == 0 || people.contains_key(&l.peer)) && (since < let_go || (since < IDLE && selected(l.peer).contains(g)))
        };
        let kept: BTreeMap<Guid, Lease> = self.leases.iter().filter(|(g, l)| keep(g, l)).map(|(g, l)| (*g, *l)).collect();
        self.leases = kept;
        let names =
            |peer: u32| if peer == 0 { self.name.clone() } else { self.people.get(&peer).map_or_else(String::new, |o| o.name.clone()) };
        session.held = self.leases.iter().map(|(g, l)| (*g, names(l.peer))).collect();
        let now = self.leases();
        if now != self.told {
            self.host.broadcast(&leases_msg(&now), None);
            self.told = now;
        }
    }

    /// Who has the whole project for a moment (0, the host), and what they are changing.
    pub fn taken(&self) -> Option<(u32, String)> {
        self.taken.as_ref().map(|t| (t.peer, t.what.clone()))
    }

    /// The host takes the whole project for a moment, changing `what` ("the levels"): the others' edits wait until it gives it
    /// back ([`Hosting::release_project`]) or [`Hosting::take_max`] runs out. Refused while someone else has it.
    pub fn take_project(&mut self, session: &mut Session, what: &str) -> Result<(), String> {
        self.take(session, 0, what)
    }

    /// The host gives the project back: the edits that waited run.
    pub fn release_project(&mut self, session: &mut Session) {
        if self.taken.as_ref().is_some_and(|t| t.peer == 0) {
            self.release(session);
        }
    }

    fn who(&self, peer: u32) -> String {
        if peer == 0 { self.name.clone() } else { self.people.get(&peer).map_or_else(|| "a guest".into(), |o| o.name.clone()) }
    }

    fn take(&mut self, session: &mut Session, peer: u32, what: &str) -> Result<(), String> {
        if let Some(t) = self.taken.as_ref().filter(|t| t.peer != peer) {
            let who = self.who(t.peer);
            return Err(format!("{who} has the project for a moment, changing {}: take it once {who} is done", t.what));
        }
        let what: String = what.chars().take(MAX_LABEL).collect();
        session.project_held = Some((self.who(peer), what.clone()));
        self.host.broadcast(&json!({"op": "taken", "by": peer, "what": what}), None);
        self.taken = Some(Taken { peer, what, since: Instant::now() });
        Ok(())
    }

    fn release(&mut self, session: &mut Session) {
        self.taken = None;
        session.project_held = None;
        self.host.broadcast(&json!({"op": "taken"}), None);
    }

    /// The project given back when its holder left or its moment ran out; then the edits that waited, in the order they came.
    fn keep_taken(&mut self, session: &mut Session, said: &mut Vec<Happened>) {
        let over =
            self.taken.as_ref().is_some_and(|t| t.since.elapsed() >= self.take_max || (t.peer != 0 && !self.people.contains_key(&t.peer)));
        if over {
            self.release(session);
        }
        while self.taken.is_none() {
            let Some((peer, msg)) = self.waiting.pop_front() else { break };
            self.answer(session, peer, &msg, said);
        }
    }

    /// The guests' AI keys, by number, as they said (join order).
    pub fn keys(&self) -> &BTreeMap<u32, AiKey> {
        &self.keys
    }

    /// Sends everyone the chat as it is now (JSON the window builds), and keeps it for whoever joins next.
    pub fn chat(&mut self, state: Value) {
        self.host.broadcast(&json!({"op": "chat", "state": state}), None);
        self.chat = state;
    }

    /// Tells guest `peer` its message to the assistant wasn't taken, and why.
    pub fn refuse(&self, peer: u32, why: &str) {
        self.host.send(peer, &json!({"op": "chat_refused", "why": why}));
    }

    /// Guest `peer`'s key for one turn, for a message of its own (`own`) or someone else's.
    pub fn lend(&self, peer: u32, own: bool) -> Lend {
        let name = self.people.get(&peer).map_or_else(|| "the guest".into(), |o| o.name.clone());
        Lend { mailer: self.host.mailer(), asks: Arc::clone(&self.asks), peer, name, own }
    }

    /// Ends the session, telling the guests `why`; the session's steps are nobody's again.
    pub fn end(self, session: &mut Session, why: &str) {
        session.author = None;
        session.held.clear();
        session.project_held = None;
        self.host.end(why);
    }

    /// Once a pass: guests let in with the project as it is, their commands done and answered, and what changed since the last
    /// pass, however it changed (the window's own commands, its agents, the assistant), sent to every guest.
    pub fn pump(&mut self, session: &mut Session) -> Vec<Happened> {
        let mut said = Vec::new();
        // Another project in the session's place is not the guests' to have: the window ends the session.
        if session.model.uid != self.project {
            return said;
        }
        // The host's own changes since the last pass go out as its own, before a guest's command can be taken for them.
        self.flush(session, 0, &mut said);
        // The welcome, the whole model, made once for everyone who comes in on the same model and number.
        let mut welcome: Option<(u64, Packed)> = None;
        while let Some(e) = self.host.try_event() {
            match e {
                HostEvent::Joined { peer, name, colour, hello } => {
                    // The same window back on another line: its old line goes, and its name and token with it.
                    let token = hello["token"].as_u64();
                    let back = token.and_then(|t| self.tokens.iter().find(|(p, tt)| **tt == t && **p != peer).map(|(p, _)| *p));
                    if let Some(old) = back {
                        self.host.dismiss(old, "this window came back on another line");
                        self.forget(old);
                    }
                    let name = self.unique(&name);
                    // What the others have first, so the welcome and the deltas after it agree on the number.
                    self.flush(session, 0, &mut said);
                    let resumed = self.resume(peer, &hello["resume"]);
                    self.resumed += usize::from(resumed);
                    if !resumed && !welcome.as_ref().is_some_and(|(seq, _)| *seq == self.seq && Arc::ptr_eq(&self.sent, &session.model)) {
                        welcome = Some((self.seq, self.whole(session, "welcome")));
                    }
                    match welcome.as_ref().map(|(_, w)| w) {
                        _ if resumed => {}
                        Some(Ok(bytes)) => {
                            // Who it is first, since the welcome is the same for everyone.
                            self.host.send(peer, &json!({"op": "you", "you": peer}));
                            self.host.send_packed(peer, Arc::clone(bytes));
                        }
                        Some(Err(e)) => {
                            // The host's own trouble, not the guest's: it may try again.
                            self.host.dismiss(peer, &format!("the host couldn't send its project: {e}"));
                            said.push(Happened::Failed(e.clone()));
                            continue;
                        }
                        None => continue,
                    }
                    if let Some(t) = token {
                        self.tokens.insert(peer, t);
                    }
                    self.people.insert(peer, Other { name: name.clone(), colour, presence: Presence::default() });
                    self.send_people();
                    // Then where everyone is (once the newcomer knows who they are), so it sees them before they next move.
                    let seen = self.people.iter().filter(|(id, _)| **id != peer).map(|(id, o)| (*id, &o.presence));
                    for (id, p) in seen.chain(self.mine.as_ref().map(|p| (0, p))) {
                        self.host.send(peer, &json!({"op": "presence", "from": id, "presence": p}));
                    }
                    if !self.chat.is_null() {
                        self.host.send(peer, &json!({"op": "chat", "state": self.chat}));
                    }
                    if !self.told.is_empty() {
                        self.host.send(peer, &leases_msg(&self.told));
                    }
                    if let Some(t) = &self.taken {
                        self.host.send(peer, &json!({"op": "taken", "by": t.peer, "what": t.what}));
                    }
                    said.push(if back.is_some() || resumed { Happened::Rejoined(name) } else { Happened::Joined(name) });
                }
                HostEvent::Left { peer, why } => {
                    self.keys.remove(&peer);
                    self.tokens.remove(&peer);
                    if let Some(o) = self.people.remove(&peer) {
                        // A turn on this guest's key can't go on.
                        for (who, tx) in lock(&self.asks).waiting.values() {
                            if *who == peer {
                                let _ = tx.send(Err(format!("{} left: ask again", o.name)));
                            }
                        }
                        self.send_people();
                        said.push(Happened::Left(o.name, why));
                    }
                }
                HostEvent::Message { peer, msg } => self.answer(session, peer, &msg, &mut said),
                HostEvent::Knock { knock, name, digits } => said.push(Happened::Knock { knock, name, digits }),
                HostEvent::KnockGone { knock } => said.push(Happened::KnockGone(knock)),
            }
        }
        if self.edit != self.told_edit {
            self.send_people();
        }
        self.flush(session, 0, &mut said);
        self.keep_taken(session, &mut said);
        self.flush(session, 0, &mut said);
        self.keep_leases(session);
        // Each guest's own Undo and Redo lists, when they changed.
        self.histories.retain(|id, _| self.people.contains_key(id));
        for (id, o) in &self.people {
            let now = history(session, &o.name);
            if self.histories.get(id) != Some(&now) {
                self.host.send(*id, &json!({"op": "history", "history": now}));
                self.histories.insert(*id, now);
            }
        }
        said
    }

    /// A guest that comes back (`resume`: the project and the number of the last delta it had) told so in a small welcome and sent
    /// the deltas after its own, when this project's and still kept; false when it needs the whole model.
    fn resume(&self, peer: u32, resume: &Value) -> bool {
        let (Some(seq), Some(project)) = (resume["seq"].as_u64(), resume["project"].as_u64()) else { return false };
        let kept = seq == self.seq || self.recent.front().is_some_and(|(first, _)| *first <= seq + 1);
        if project != self.project || seq > self.seq || !kept {
            return false;
        }
        self.host.send(peer, &json!({"op": "you", "you": peer}));
        self.host.send(peer, &json!({"op": "welcome", "resume": true, "host": self.name, "seq": seq, "edit": self.edit}));
        for (_, bytes) in self.recent.iter().filter(|(n, _)| *n > seq) {
            self.host.send_packed(peer, Arc::clone(bytes));
        }
        true
    }

    /// A guest's old line, gone without a word to the window: it came back on another.
    fn forget(&mut self, old: u32) {
        self.people.remove(&old);
        self.keys.remove(&old);
        self.tokens.remove(&old);
        self.histories.remove(&old);
    }

    /// `name`, or with a number after it when another in the session has it.
    fn unique(&self, name: &str) -> String {
        let taken = |n: &str| n == self.name || self.people.values().any(|p| p.name == n);
        (1..=MAX_NAME_TRIES)
            .map(|k| if k == 1 { name.to_string() } else { format!("{name} ({k})") })
            .find(|n| !taken(n))
            .unwrap_or_else(|| name.to_string())
    }

    fn send_people(&mut self) {
        let people: Vec<Value> = self.people.iter().map(|(id, o)| json!({"id": id, "name": o.name, "colour": o.colour})).collect();
        self.host.broadcast(&json!({"op": "people", "host": self.name, "people": people, "edit": self.edit}), None);
        self.told_edit = self.edit;
    }

    /// What changed since the guests were last sent the model, sent as `by`'s (0, the host's).
    /// The whole model as an `op` message, packed once to go to any guest: refused when packing it would take more memory than
    /// this machine has free (it takes up to twice the model's text again), so a host never runs out sending its project.
    fn whole(&self, session: &Session, op: &str) -> Packed {
        let d = cowork::whole(&session.model)?;
        let size = match &d {
            Delta::Whole { model, links } => model.len() + links.values().map(String::len).sum::<usize>(),
            Delta::Elements { .. } | Delta::Settings { .. } => 0,
        };
        Budget::start(size as u64, 2).map_err(|e| format!("the project couldn't go to a guest: {e}"))?;
        Ok(wire::packed(&json!({"op": op, "host": self.name, "seq": self.seq, "edit": self.edit, "delta": d})))
    }

    fn flush(&mut self, session: &Session, by: u32, said: &mut Vec<Happened>) {
        self.flush_for(session, by, &Value::Null, said);
    }

    /// [`Hosting::flush`] of what guest `by`'s edit numbered `reference` changed: the guest's copy knows its own by the number.
    fn flush_for(&mut self, session: &Session, by: u32, reference: &Value, said: &mut Vec<Happened>) {
        if Arc::ptr_eq(&self.sent, &session.model) {
            return;
        }
        match cowork::delta(&self.sent, &session.model) {
            Ok(d) => {
                self.seq += 1;
                // What someone changed is theirs for the moment; what is gone is nobody's.
                let edited = Instant::now();
                let worked = cowork::worked_on(&self.sent, &d);
                if let Delta::Elements { put, gone, .. } | Delta::Settings { put, gone, .. } = &d {
                    for g in gone.iter().filter_map(|id| self.sent.elements.guid(*id)) {
                        self.leases.remove(&g);
                    }
                    let theirs: BTreeSet<Id> = worked.iter().copied().collect();
                    for p in put.iter().filter(|p| theirs.contains(&p.id)) {
                        self.leases.insert(p.guid, Lease { peer: by, edited });
                    }
                }
                if by != 0 {
                    said.push(Happened::Edited(by, worked));
                }
                let bytes = wire::packed(&json!({"op": "delta", "seq": self.seq, "by": by, "ref": reference, "delta": d}));
                self.host.broadcast_packed(&bytes, None);
                self.recent_bytes += bytes.len();
                self.recent.push_back((self.seq, bytes));
                while self.recent.len() > MAX_RECENT || self.recent_bytes > MAX_RECENT_BYTES {
                    match self.recent.pop_front() {
                        Some((_, b)) => self.recent_bytes -= b.len(),
                        None => break,
                    }
                }
                self.sent = Arc::clone(&session.model);
            }
            Err(e) => said.push(Happened::Failed(e)),
        }
    }

    /// A guest's message: a command or a batch run as the guest and answered after what it changed has gone out, or the whole
    /// model again for a guest that lost step.
    fn answer(&mut self, session: &mut Session, peer: u32, msg: &Value, said: &mut Vec<Happened>) {
        let Some(name) = self.people.get(&peer).map(|o| o.name.clone()) else { return };
        let edits = matches!(msg["op"].as_str(), Some("execute" | "batch" | "import" | "script"));
        // An edit sent again is answered as it was, never made twice.
        let key = msg["token"].as_u64().zip(msg["ref"].as_u64()).filter(|_| edits);
        if let Some(done) = key.and_then(|k| self.answered.get(&k)) {
            self.host.send(peer, done);
            return;
        }
        // While someone else has the project, an edit waits for it (slice 13).
        if edits && self.taken.as_ref().is_some_and(|t| t.peer != peer) {
            if self.waiting.len() < MAX_WAITING {
                self.waiting.push_back((peer, msg.clone()));
            } else {
                let why = "too many edits wait for the project: edit again in a moment";
                self.host.send(peer, &json!({"op": "done", "ref": msg["ref"], "error": why}));
            }
            return;
        }
        let made_in = MadeIn { phase: text(&msg["phase"]), option: text(&msg["option"]), demolish: text(&msg["demolish"]) };
        let result = match msg["op"].as_str() {
            Some("take") => match text(&msg["what"]) {
                Some(what) => self.take(session, peer, &what).map(|()| Value::Null),
                None => Err("a `take` says `what` it changes".into()),
            },
            Some("release") => {
                if self.taken.as_ref().is_some_and(|t| t.peer == peer) {
                    self.release(session);
                }
                return;
            }
            Some("execute") => match (msg["command"].as_str().filter(|c| c.len() <= MAX_LABEL), params(&msg["params"])) {
                (Some(command), Some(params)) => cowork::run_for_guest(session, &name, command, &params, made_in, self.edit),
                _ => Err("an `execute` has a `command` and its `params`, an object".into()),
            },
            Some("batch") => batch(&msg["commands"]).and_then(|commands| {
                let label = msg["label"].as_str().unwrap_or("Co-Work").chars().take(MAX_LABEL).collect::<String>();
                cowork::batch_for_guest(session, &name, &label, &commands, made_in, self.edit).map(Value::from)
            }),
            Some("import") => match (msg["command"].as_str(), params(&msg["params"]), msg["name"].as_str(), msg["bytes"].as_str()) {
                (Some(c), Some(p), Some(n), Some(b)) => cowork::import_for_guest(session, &name, c, &p, n, b, made_in, self.edit),
                _ => Err("an `import` has a `command`, its `params`, the file's `name` and its `bytes`".into()),
            },
            Some("script") => match msg["text"].as_str() {
                Some(text) => cowork::script_for_guest(session, &name, text, made_in, self.edit).map(Value::from),
                None => Err("a `script` has its `text`".into()),
            },
            Some("resync") => {
                self.flush(session, 0, said);
                match self.whole(session, "delta") {
                    Ok(bytes) => {
                        self.host.send_packed(peer, bytes);
                    }
                    // Unanswered, the guest would wait on a stale copy for good: its session is over, and it hears why.
                    Err(e) => {
                        self.host.dismiss(peer, &format!("the host couldn't send its project again: {e}"));
                        said.push(Happened::Failed(e));
                    }
                }
                return;
            }
            Some("presence") => {
                if let (Some(p), Some(o)) = (presence(&msg["presence"]), self.people.get_mut(&peer)) {
                    o.presence = p;
                }
                return;
            }
            Some("chat_say") => {
                if let Some(text) = msg["text"].as_str() {
                    said.push(Happened::ChatSay { peer, name, text: text.into(), files: msg["files"].clone() });
                }
                return;
            }
            Some("chat_stop") => return said.push(Happened::ChatStop(name)),
            Some("hosting") if self.handing.is_some_and(|(p, _)| p == peer) => {
                let ip = self.handing.take().map(|(_, ip)| ip);
                let port = msg["port"].as_u64().and_then(|p| u16::try_from(p).ok()).filter(|p| *p != 0);
                let code = msg["code"].as_str().and_then(|c| Code::parse(c).ok());
                match (port, code, ip) {
                    (Some(port), Some(code), Some(ip)) => {
                        let addr = SocketAddr::new(ip, port);
                        let moved = json!({"op": "moved", "host": name, "addr": addr.to_string(), "code": code.to_string()});
                        self.host.broadcast(&moved, Some(peer));
                        said.push(Happened::HandedOver(name));
                    }
                    _ => {
                        let why = msg["error"].as_str().unwrap_or("it didn't say where");
                        said.push(Happened::Failed(format!(
                            "{name} couldn't host the session: {}",
                            why.chars().take(MAX_ERROR).collect::<String>()
                        )));
                    }
                }
                return;
            }
            Some("ai_key") => {
                match (text(&msg["provider"]), text(&msg["model"])) {
                    (Some(provider), Some(model)) => {
                        self.keys.insert(peer, AiKey { provider, model, lends: msg["lends"] == json!(true) });
                    }
                    _ => {
                        self.keys.remove(&peer);
                    }
                }
                return;
            }
            Some("ai_reply") => {
                let reference = msg["ref"].as_u64().unwrap_or(0);
                // Only the guest that was asked answers.
                if let Some((_, tx)) = lock(&self.asks).waiting.get(&reference).filter(|(who, _)| *who == peer) {
                    let _ = tx.send(match msg["error"].as_str() {
                        Some(e) => Err(e.chars().take(MAX_ERROR).collect()),
                        None => Ok(msg["reply"].clone()),
                    });
                }
                return;
            }
            _ => return,
        };
        self.flush_for(session, peer, &msg["ref"], said);
        // The answer says which delta it follows: one in the background may come after it, and the guest waits for that.
        let mut done = json!({"op": "done", "ref": msg["ref"], "seq": self.seq});
        match result {
            Ok(v) => done["ok"] = v,
            Err(e) => done["error"] = json!(e),
        }
        self.host.send(peer, &done);
        if let Some(k) = key {
            self.answered.insert(k, done);
            self.answered_order.push_back(k);
            while self.answered_order.len() > MAX_ANSWERED {
                if let Some(old) = self.answered_order.pop_front() {
                    self.answered.remove(&old);
                }
            }
        }
    }
}

/// The leases as they go to the guests: each element's GUID and whose it is.
fn leases_msg(leases: &BTreeMap<Guid, u32>) -> Value {
    json!({"op": "leases", "leases": leases.iter().map(|(g, p)| json!([g, p])).collect::<Vec<_>>()})
}

/// A token for a guest's window in a session: random enough that two windows never share one.
fn token() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.finish()
}

/// How many numbered names are tried for a guest whose name is taken.
const MAX_NAME_TRIES: usize = 100;

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| s.chars().count() <= MAX_LABEL).map(String::from)
}

fn params(v: &Value) -> Option<Value> {
    match v {
        Value::Null => Some(json!({})),
        Value::Object(_) => Some(v.clone()),
        _ => None,
    }
}

/// A batch's commands, each `[command, params]`.
fn batch(v: &Value) -> Result<Vec<(String, Value)>, String> {
    let bad = || "a `batch` has `commands`, each [command, params]".to_string();
    let list = v.as_array().filter(|l| l.len() <= MAX_BATCH).ok_or_else(bad)?;
    list.iter()
        .map(|c| match (c[0].as_str().filter(|n| n.len() <= MAX_LABEL), params(&c[1])) {
            (Some(n), Some(p)) => Ok((n.to_string(), p)),
            _ => Err(bad()),
        })
        .collect()
}

/// Edit Group is a session's, so in a session the host's: a guest's copy follows the edit its window started there (`ok`, the
/// host's answer), so that it shows the edit and picks the group's members as the host does. A Cancel the host refused had no
/// edit there to cancel, so none is followed either.
fn follow_group_edit(session: &mut Session, command: &str, params: &Value, ok: bool) {
    match bimcraft_core::engine::find(command).map(|c| c.id) {
        // shortcut: what the host's session adds to the edit by itself (what is drawn meanwhile) isn't followed, so the copy
        // picks it only after Finish; the host would send its edit, were that wanted.
        Some("edit_group" | "add_to_group" | "remove_from_group") if ok => {
            let _ = session.execute(command, params);
        }
        Some("finish_group") if ok => session.end_group_edit(),
        Some("cancel_group") => session.end_group_edit(),
        _ => {}
    }
}

/// A guest's side of a session.
pub struct Joined {
    guest: Guest,
    host: String,
    /// The project's uid: another put in the window's place leaves the session.
    project: u64,
    /// This guest's number, the guests' names in join order, and everyone else with where they are (the host is 0).
    you: u32,
    people: Vec<String>,
    others: BTreeMap<u32, Other>,
    mine: Option<Presence>,
    /// What others changed since the window last looked.
    edited: Vec<(u32, Vec<Id>)>,
    /// The number of the last delta taken in, and whether the whole model was asked for again.
    seq: u64,
    resyncing: bool,
    asked: u64,
    /// Why the session is over, once it is.
    over: Option<String>,
    /// This window's AI key as last told.
    key: Option<AiKey>,
    /// What this guest's undo and redo would take back, as the host last said.
    undo: Vec<Named>,
    redo: Vec<Named>,
    /// What else the host said that the window hears at its next pass.
    said: Vec<Happened>,
    /// What each person is editing for the moment, as the host last said: whose each element is (0, the host).
    leases: BTreeMap<Guid, u32>,
    /// Who has the whole project for a moment, and what they are changing, as the host last said.
    taken: Option<(u32, String)>,
    /// Whether the host lets guests edit, as it last said.
    may_edit: bool,
    /// The host's model as this window last had it, at `seq`; the window shows it with this window's own edits the host hasn't
    /// answered yet made on it ([`Pending`]), so a guest never waits for the host (slice 12).
    confirmed: Arc<Model>,
    pending: std::collections::VecDeque<Pending>,
    /// This window's token in the session, with which the host knows an edit sent again.
    token: u64,
    /// Where the host is and how this window joined it, to come back when the line breaks; and the coming back, while it is under
    /// way.
    way: Box<Way>,
    rejoining: Option<Rejoin>,
    /// How many of the host's messages are on their way in the background, and the deltas that came past them, by number, to
    /// take in once the ones before them are in (slice 10).
    behind: usize,
    held: BTreeMap<u64, Value>,
    /// The host's answers that came before the delta they follow (it came in the background): taken once it is in.
    early_answers: Vec<Value>,
}

/// The most deltas a guest holds while one before them comes in the background; past it, it asks for the whole model.
const MAX_HELD: usize = 1024;

/// Where a guest's host is and how it joined: what it comes back with.
struct Way {
    addr: SocketAddr,
    code: Code,
    name: String,
    timing: Timing,
    wake: Wake,
}

/// A guest coming back after its line broke: since when, why it broke, the try under way (on a thread of its own, so the
/// window never waits), and when the next may start.
struct Rejoin {
    since: Instant,
    why: String,
    trying: Option<Receiver<Result<(Guest, Value), String>>>,
    next: Instant,
}

/// An edit of this window's the host hasn't answered: its number, what it runs, and in which phase and option.
#[derive(Clone, Debug)]
struct Pending {
    reference: u64,
    run: Replay,
    made_in: MadeIn,
    /// The message as it was sent, to send again after a reconnect.
    msg: Value,
}

/// What an edit runs: one command, or several as one step.
#[derive(Clone, Debug)]
enum Replay {
    One(String, Value),
    Many(String, Vec<(String, Value)>),
}

impl Replay {
    fn on(&self, session: &mut Session) -> Result<Value, String> {
        match self {
            Replay::One(c, p) => session.execute(c, p),
            Replay::Many(label, list) => {
                session.transaction(label, |s| list.iter().map(|(c, p)| s.execute(c, p)).collect::<Result<Vec<_>, _>>()).map(Value::from)
            }
        }
    }
}

/// Whether a guest's window makes `command` on its copy at once while the host runs it: an edit, not undo, redo nor Edit
/// Group's, which are the session's, nor anything while a group is being edited there.
fn at_once(session: &Session, command: &str) -> bool {
    session.editing_group().is_none()
        && bimcraft_core::engine::find(command).is_some_and(|c| c.undoable && !cowork::ON_HOST.contains(&c.id) && c.id != "finish_group")
}

impl Joined {
    /// Joins the host at `addr` as `name`: the session and the copy of its project to put in the window's.
    pub fn join(addr: SocketAddr, code: &Code, name: &str, wake: Wake) -> Result<(Joined, Model), String> {
        Joined::join_with(addr, code, name, Timing::default(), wake)
    }

    pub fn join_with(addr: SocketAddr, code: &Code, name: &str, timing: Timing, wake: Wake) -> Result<(Joined, Model), String> {
        let token = token();
        let hello = json!({"op": "hello", "version": VERSION, "name": name, "token": token});
        let (guest, welcome) = Guest::join(addr, code, hello, timing, Arc::clone(&wake))?;
        let delta: Delta =
            serde_json::from_value(welcome["delta"].clone()).map_err(|e| format!("the host's project didn't come whole: {e}"))?;
        let model = cowork::apply(&Model::new("Project"), &delta)?;
        let confirmed = Arc::new(model.clone());
        let host = clean(welcome["host"].as_str(), MAX_NAME, "the host");
        let seq = welcome["seq"].as_u64().unwrap_or(0);
        let you = welcome["you"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        let host_other = Other { name: String::clone(&host), colour: 0, presence: Presence::default() };
        let joined = Joined {
            guest,
            host,
            project: model.uid,
            you,
            people: Vec::new(),
            others: BTreeMap::from([(0, host_other)]),
            mine: None,
            edited: Vec::new(),
            seq,
            resyncing: false,
            asked: 0,
            over: None,
            key: None,
            said: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            leases: BTreeMap::new(),
            taken: None,
            may_edit: welcome["edit"].as_bool().unwrap_or(true),
            confirmed,
            pending: Default::default(),
            token,
            way: Box::new(Way { addr, code: code.clone(), name: name.into(), timing, wake }),
            rejoining: None,
            behind: 0,
            held: BTreeMap::new(),
            early_answers: Vec::new(),
        };
        Ok((joined, model))
    }

    /// The host's name.
    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn project(&self) -> u64 {
        self.project
    }

    /// The guests, in join order (this one among them).
    pub fn people(&self) -> &[String] {
        &self.people
    }

    /// Everyone else in the session, the host first, with their colours and where they are.
    pub fn others(&self) -> &BTreeMap<u32, Other> {
        &self.others
    }

    /// This window's presence, sent to the host (which hands it on) when it changed.
    pub fn present(&mut self, p: Presence) {
        if self.mine.as_ref() != Some(&p) && self.guest.present(&json!({"op": "presence", "presence": p})) {
            self.mine = Some(p);
        }
    }

    /// What each person is editing for the moment, by GUID: whose it is (0, the host; this window's own among them).
    pub fn leases(&self) -> &BTreeMap<Guid, u32> {
        &self.leases
    }

    /// This guest's number in the session.
    pub fn you(&self) -> u32 {
        self.you
    }

    /// Who has the whole project for a moment (0, the host; maybe this window), and what they are changing.
    pub fn taken(&self) -> Option<(u32, String)> {
        self.taken.clone()
    }

    /// Takes the whole project for a moment, changing `what`: the others' edits wait until this window gives it back
    /// ([`Joined::release_project`]) or the host's limit runs out. Refused while someone else has it.
    pub fn take_project(&mut self, session: &mut Session, what: &str) -> Result<(), String> {
        self.ask(session, json!({"op": "take", "what": what})).map(|_| ())
    }

    /// Gives the project back.
    pub fn release_project(&mut self) {
        if self.taken.as_ref().is_some_and(|(by, _)| *by == self.you) {
            self.guest.send(&json!({"op": "release"}));
        }
    }

    /// The answer to [`Happened::HandOver`]: the port and code this window hosts the session on now, or why it couldn't.
    pub fn hosting(&self, result: Result<(u16, Code), String>) {
        let msg = match result {
            Ok((port, code)) => json!({"op": "hosting", "port": port, "code": code.to_string()}),
            Err(e) => json!({"op": "hosting", "error": e}),
        };
        self.guest.send(&msg);
    }

    /// What this guest's undo (or with `redo`, redo) would take back, the next first: its Undo and Redo lists.
    pub fn history(&self, redo: bool) -> &[Named] {
        if redo { &self.redo } else { &self.undo }
    }

    /// Sends a message for the assistant, with its files (JSON the window builds).
    pub fn say(&self, text: &str, files: Value) -> bool {
        self.guest.send(&json!({"op": "chat_say", "text": text, "files": files}))
    }

    /// Stops the assistant's turn.
    pub fn stop_chat(&self) {
        self.guest.send(&json!({"op": "chat_stop"}));
    }

    /// Tells the host this window's AI key, when it changed: none, or which provider and model it is for and whether it lends it.
    pub fn ai_key(&mut self, key: Option<AiKey>) {
        if self.key == key {
            return;
        }
        let msg = match &key {
            Some(k) => json!({"op": "ai_key", "provider": k.provider, "model": k.model, "lends": k.lends}),
            None => json!({"op": "ai_key"}),
        };
        if self.guest.send(&msg) {
            self.key = key;
        }
    }

    /// The answer to the host's [`Happened::AiRequest`]: the provider's reply, or why there is none.
    pub fn ai_reply(&self, reference: u64, result: Result<Value, String>) {
        let msg = match result {
            Ok(reply) => json!({"op": "ai_reply", "ref": reference, "reply": reply}),
            Err(e) => json!({"op": "ai_reply", "ref": reference, "error": e}),
        };
        self.guest.send(&msg);
    }

    /// Runs a command as the window's [`Session::execute`] would: on the copy when it only reads, on the host's model when it
    /// changes it (waiting for the answer, and taking in what changed first), or not at all.
    pub fn exec(&mut self, session: &mut Session, command: &str, params: &Value) -> Result<Value, String> {
        match cowork::place(command, params) {
            Place::Here => session.execute(command, params),
            // A file of this guest's own goes to the host with the command, which imports it there.
            Place::Refused(why) => match cowork::guest_import(command, params) {
                Some(path) => self.import(session, command, params, &path),
                None => Err(why),
            },
            Place::Host if at_once(session, command) => {
                let msg = json!({"op": "execute", "command": command, "params": params, "phase": session.phase, "option": session.option, "demolish": session.demolish});
                self.edit(session, Replay::One(command.into(), params.clone()), msg)
            }
            Place::Host => {
                let msg = json!({"op": "execute", "command": command, "params": params, "phase": session.phase, "option": session.option, "demolish": session.demolish});
                let answer = self.ask(session, msg);
                follow_group_edit(session, command, params, answer.is_ok());
                answer
            }
        }
    }

    /// Several commands as one undo step named `label`, as [`Session::transaction`] runs them.
    pub fn batch(&mut self, session: &mut Session, label: &str, commands: &[(&str, Value)]) -> Result<Vec<Value>, String> {
        let places: Vec<Place> = commands.iter().map(|(c, p)| cowork::place(c, p)).collect();
        if let Some(Place::Refused(why)) = places.iter().find(|p| matches!(p, Place::Refused(_))) {
            return Err(why.clone());
        }
        if places.iter().all(|p| *p == Place::Here) {
            return session.transaction(label, |s| commands.iter().map(|(c, p)| s.execute(c, p)).collect());
        }
        let list: Vec<Value> = commands.iter().map(|(c, p)| json!([c, p])).collect();
        let msg = json!({"op": "batch", "label": label, "commands": list, "phase": session.phase, "option": session.option, "demolish": session.demolish});
        if commands.iter().all(|(c, p)| at_once(session, c) || cowork::place(c, p) == Place::Here) {
            let run = Replay::Many(label.into(), commands.iter().map(|(c, p)| (c.to_string(), p.clone())).collect());
            return Ok(self.edit(session, run, msg)?.as_array().cloned().unwrap_or_default());
        }
        Ok(self.ask(session, msg)?.as_array().cloned().unwrap_or_default())
    }

    /// An import of a file on this guest's machine: its bytes go to the host with the command, at most [`cowork::MAX_IMPORT`].
    fn import(&mut self, session: &mut Session, command: &str, params: &Value, path: &str) -> Result<Value, String> {
        let too_big = || format!("{path} is bigger than the {} MB a guest sends the host to import", cowork::MAX_IMPORT >> 20);
        if std::fs::metadata(path).map_err(|e| format!("couldn't read {path}: {e}"))?.len() > cowork::MAX_IMPORT as u64 {
            return Err(too_big());
        }
        // Read once more within the cap: the file may have grown since.
        let bytes = std::fs::read(path).map_err(|e| format!("couldn't read {path}: {e}"))?;
        if bytes.len() > cowork::MAX_IMPORT {
            return Err(too_big());
        }
        let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let msg = json!({"op": "import", "command": command, "params": params, "name": name,
            "bytes": cowork::base64(&bytes), "phase": session.phase, "option": session.option, "demolish": session.demolish});
        self.ask(session, msg)
    }

    /// A script (Manage > Run Script) run on the host's model as one undo step of this guest's, once its dry run passes there.
    pub fn script(&mut self, session: &mut Session, text: &str) -> Result<Vec<Value>, String> {
        let msg = json!({"op": "script", "text": text, "phase": session.phase, "option": session.option, "demolish": session.demolish});
        Ok(self.ask(session, msg)?.as_array().cloned().unwrap_or_default())
    }

    /// An edit made on the copy at once, as the host would make it, and sent to the host without waiting: the copy shows it until
    /// the host's answer puts it right (the host's model always wins). Refused here, it isn't sent.
    fn edit(&mut self, session: &mut Session, run: Replay, mut msg: Value) -> Result<Value, String> {
        if let Some(why) = &self.over {
            return Err(why.clone());
        }
        if !self.may_edit {
            let what = match &run {
                Replay::One(c, _) => c.clone(),
                Replay::Many(label, _) => label.clone(),
            };
            return Err(format!("`{what}` would change the project, and {}", cowork::LOOK));
        }
        let read_only = session.read_only.take();
        let made = run.on(session);
        session.read_only = read_only;
        let made = made?;
        self.asked += 1;
        (msg["ref"], msg["token"]) = (json!(self.asked), json!(self.token));
        // Unsent while the line is down, it goes when the window is back.
        if self.rejoining.is_none() {
            self.guest.send(&msg);
        }
        self.pending.push_back(Pending { reference: self.asked, run, made_in: session.made_in(), msg });
        Ok(made)
    }

    /// The last message this window sent, sent again, as a reconnect would.
    #[cfg(test)]
    pub(crate) fn send_last_again(&mut self) {
        if let Some(p) = self.pending.back() {
            self.guest.send(&p.msg);
        }
    }

    /// The line to the host broken, as a network would break it.
    #[cfg(test)]
    pub(crate) fn cut(&self) {
        self.guest.cut();
    }

    /// Whether the host lets guests edit, as it last said.
    pub fn may_edit(&self) -> bool {
        self.may_edit
    }

    /// Whether the host has answered every edit of this window's, so the copy is the host's model.
    pub fn settled(&self) -> bool {
        self.pending.is_empty()
    }

    /// The copy shown: the host's model as last had, with this window's edits the host hasn't answered made on it again.
    fn show(&mut self, session: &mut Session) {
        if self.pending.is_empty() {
            if !Arc::ptr_eq(&session.model, &self.confirmed) {
                session.adopt_shared(Arc::clone(&self.confirmed));
            }
            return;
        }
        let mut s = Session::new();
        s.adopt_shared(Arc::clone(&self.confirmed));
        s.held = session.held.clone();
        for p in &self.pending {
            s.make_in(p.made_in.clone());
            // One the host's model no longer takes is the host's to refuse: its answer says so.
            let _ = p.run.on(&mut s);
        }
        session.adopt_shared(s.model);
    }

    /// Sends `msg` and waits for its answer, taking in the deltas that come before it.
    fn ask(&mut self, session: &mut Session, mut msg: Value) -> Result<Value, String> {
        if let Some(why) = &self.over {
            return Err(why.clone());
        }
        self.asked += 1;
        (msg["ref"], msg["token"]) = (json!(self.asked), json!(self.token));
        if !self.guest.send(&msg) {
            return Err("the connection to the host is gone".into());
        }
        let until = Instant::now() + ANSWER;
        let mut answer: Option<Value> = None;
        loop {
            // The answer, once the delta it follows is in the copy.
            if let Some(m) = answer.as_ref().filter(|m| m["seq"].as_u64().is_none_or(|n| n <= self.seq)) {
                return match m["error"].as_str() {
                    Some(e) => Err(e.chars().take(MAX_ERROR).collect()),
                    None => Ok(m["ok"].clone()),
                };
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("{} didn't answer in time: the change may still come", self.host));
            }
            match self.guest.wait_event(left) {
                Some(GuestEvent::Message(m)) if m["op"] == "done" && m["ref"] == json!(self.asked) => answer = Some(m),
                Some(GuestEvent::Message(m)) => {
                    self.take(session, &m);
                    if let Some(why) = &self.over {
                        return Err(why.clone());
                    }
                }
                Some(GuestEvent::Ended(why)) => {
                    self.over = Some(why.clone());
                    return Err(why);
                }
                Some(GuestEvent::Lost(why)) => {
                    self.lost(why);
                    return Err("the line to the host broke: the window is coming back, so try again in a moment".into());
                }
                None => {}
            }
        }
    }

    /// The line broke: the window comes back, from the last delta it had, for up to [`REJOIN_FOR`].
    fn lost(&mut self, why: String) {
        if self.rejoining.is_none() {
            self.said.push(Happened::Rejoining(why.clone()));
            let now = Instant::now();
            self.rejoining = Some(Rejoin { since: now, why, trying: None, next: now });
        }
    }

    /// The coming back, a step a pass: a try started on a thread of its own, or its answer taken.
    fn rejoin(&mut self, session: &mut Session) {
        let Some(r) = self.rejoining.as_mut() else { return };
        let now = Instant::now();
        let failed = match r.trying.as_ref().map(Receiver::try_recv) {
            None if now >= r.next => {
                let (tx, rx) = channel();
                let resume = json!({"seq": self.seq, "project": self.project});
                let hello = json!({"op": "hello", "version": VERSION, "name": self.way.name, "token": self.token, "resume": resume});
                let w = &self.way;
                let (addr, code, timing, wake) = (w.addr, w.code.clone(), w.timing, Arc::clone(&w.wake));
                let started = std::thread::Builder::new()
                    .name("cowork-rejoin".into())
                    .spawn(move || drop(tx.send(Guest::join(addr, &code, hello, timing, wake))));
                if started.is_ok() {
                    r.trying = Some(rx);
                }
                r.next = now + REJOIN_EVERY;
                None
            }
            Some(Ok(Ok((guest, welcome)))) => return self.back(session, guest, &welcome),
            Some(Ok(Err(e))) => Some(e),
            Some(Err(TryRecvError::Disconnected)) => Some("the try stopped".to_string()),
            _ => None,
        };
        if let Some(e) = failed {
            r.trying = None;
            if r.since.elapsed() >= REJOIN_FOR {
                self.over = Some(format!("{}; coming back failed: {e}", r.why));
            }
        }
        if self.over.is_some() {
            // Over, the edits the host never answered are nobody's: the copy is the host's model as last had.
            self.rejoining = None;
            self.pending.clear();
            self.show(session);
        }
    }

    /// Back in the session on a new line: from the last delta this window had (the deltas after it come next), or from the whole
    /// model; then the edits the host hadn't answered, sent again, which the host makes once.
    fn back(&mut self, session: &mut Session, guest: Guest, welcome: &Value) {
        self.rejoining = None;
        if welcome["resume"] != json!(true) {
            let read = serde_json::from_value::<Delta>(welcome["delta"].clone())
                .map_err(|e| e.to_string())
                .and_then(|d| cowork::apply(&Model::new("Project"), &d))
                .and_then(|m| if m.uid == self.project { Ok(m) } else { Err("the host has another project open".into()) });
            match read {
                Ok(m) => {
                    self.confirmed = Arc::new(m);
                    self.seq = welcome["seq"].as_u64().unwrap_or(0);
                }
                Err(e) => {
                    self.over = Some(format!("this window couldn't take in the host's project again: {e}"));
                    self.pending.clear();
                    self.show(session);
                    return;
                }
            }
        }
        self.guest = guest;
        self.resyncing = false;
        self.you = welcome["you"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(self.you);
        self.may_edit = welcome["edit"].as_bool().unwrap_or(self.may_edit);
        // Said again on the new line: where this window is, and its AI key.
        (self.mine, self.key) = (None, None);
        for p in &self.pending {
            self.guest.send(&p.msg);
        }
        self.show(session);
        self.said.push(Happened::Rejoined(self.host.clone()));
    }

    /// Once a pass: what the host sent taken in. `Over` once the session is.
    pub fn pump(&mut self, session: &mut Session) -> Vec<Happened> {
        while self.over.is_none() {
            if self.rejoining.is_some() {
                self.rejoin(session);
                if self.rejoining.is_some() {
                    break;
                }
                continue;
            }
            match self.guest.try_event() {
                Some(GuestEvent::Message(m)) => self.take(session, &m),
                Some(GuestEvent::Ended(why)) => self.over = Some(why),
                Some(GuestEvent::Lost(why)) => self.lost(why),
                None => break,
            }
        }
        let edited = self.edited.drain(..).map(|(by, ids)| Happened::Edited(by, ids));
        let said = edited.chain(self.said.drain(..)).collect::<Vec<_>>();
        said.into_iter().chain(self.over.iter().map(|why| Happened::Over(why.clone()))).collect()
    }

    /// One message of the host's: a delta taken in, in order, or the whole model asked for again when one is missing or doesn't
    /// fit; the people.
    pub(crate) fn take(&mut self, session: &mut Session, m: &Value) {
        match m["op"].as_str() {
            Some("delta") => {
                let (Some(seq), Ok(d)) = (m["seq"].as_u64(), serde_json::from_value::<Delta>(m["delta"].clone())) else {
                    return self.resync();
                };
                let whole = matches!(d, Delta::Whole { .. });
                if seq <= self.seq && !(whole && self.resyncing) {
                    return;
                }
                if !whole && (self.resyncing || seq != self.seq + 1) {
                    // One before it is still on its way in the background: it waits for it.
                    if self.behind > 0 && self.held.len() < MAX_HELD {
                        self.held.insert(seq, m.clone());
                        return;
                    }
                    return self.resync();
                }
                match cowork::apply(&self.confirmed, &d) {
                    Ok(model) => {
                        let worked = cowork::worked_on(&self.confirmed, &d);
                        self.confirmed = Arc::new(model);
                        (self.seq, self.resyncing) = (seq, false);
                        // This window's own edit, now in the host's model: no longer to be made again on it.
                        if m["by"].as_u64() == Some(u64::from(self.you))
                            && let Some(r) = m["ref"].as_u64()
                        {
                            self.pending.retain(|p| p.reference != r);
                        }
                        self.show(session);
                        if let Some(by) = m["by"].as_u64().and_then(|b| u32::try_from(b).ok()).filter(|b| *b != self.you)
                            && self.others.contains_key(&by)
                        {
                            self.edited.push((by, worked));
                        }
                        // The answers that came before it, now that it is in.
                        let now: Vec<Value> = self.early_answers.extract_if(.., |a| a["seq"].as_u64().is_none_or(|n| n <= seq)).collect();
                        for a in now {
                            self.take(session, &a);
                        }
                        // The deltas that came past it, now in their turn.
                        self.held.retain(|n, _| *n > seq);
                        if let Some(next) = self.held.remove(&(seq + 1)) {
                            self.take(session, &next);
                        }
                    }
                    // The whole model asked for again doesn't fit either: asked once more, it would be the same, and every delta
                    // after it would be let go on a stale copy. The session is over for this window, and it says why.
                    Err(e) if self.resyncing => {
                        let why: String = e.chars().take(MAX_ERROR).collect();
                        self.over = Some(format!("this window couldn't take in the host's project: {why}"));
                    }
                    Err(_) => self.resync(),
                }
            }
            Some(wire::COMING) => {
                self.behind += 1;
                self.said.push(Happened::Receiving { done: 0, total: m["total"].as_u64().unwrap_or(0) });
            }
            Some(wire::PROGRESS) => {
                let (done, total) = (m["done"].as_u64().unwrap_or(0), m["total"].as_u64().unwrap_or(0));
                self.said.push(Happened::Receiving { done, total });
            }
            Some(wire::DONE) => {
                self.behind = self.behind.saturating_sub(1);
                // Nothing more on its way, and still a gap: the deltas held can't be taken in.
                if self.behind == 0 && !self.held.is_empty() {
                    self.held.clear();
                    self.resync();
                }
            }
            Some("people") => {
                let listed: Vec<(u32, String, usize)> = m["people"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(crate::MAX_GUESTS)
                    .filter_map(|p| {
                        let id = p["id"].as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| *n != 0)?;
                        let colour = p["colour"].as_u64().map_or(0, |c| (c as usize).min(crate::MAX_GUESTS));
                        Some((id, clean(Some(p["name"].as_str()?), MAX_NAME, "Guest"), colour))
                    })
                    .collect();
                self.people = listed.iter().map(|(_, n, _)| n.clone()).collect();
                self.may_edit = m["edit"].as_bool().unwrap_or(true);
                // The others now, each keeping where it was.
                let mut others = BTreeMap::from([(
                    0,
                    self.others.remove(&0).unwrap_or(Other { name: self.host.clone(), colour: 0, presence: Presence::default() }),
                )]);
                for (id, name, colour) in listed.into_iter().filter(|(id, ..)| *id != self.you) {
                    let presence = self.others.remove(&id).map(|o| o.presence).unwrap_or_default();
                    others.insert(id, Other { name, colour, presence });
                }
                self.others = others;
            }
            Some("presence") => {
                let from = m["from"].as_u64().and_then(|n| u32::try_from(n).ok());
                if let (Some(p), Some(o)) = (presence(&m["presence"]), from.and_then(|f| self.others.get_mut(&f))) {
                    o.presence = p;
                }
            }
            Some("leases") => {
                let list = m["leases"].as_array().map_or(&[][..], Vec::as_slice);
                self.leases = list
                    .iter()
                    .take(cowork::MAX_SELECTION * crate::MAX_GUESTS)
                    .filter_map(|l| {
                        let g = serde_json::from_value::<Guid>(l[0].clone()).ok().filter(|g| !g.is_nil() && g.pending().is_none())?;
                        Some((g, l[1].as_u64().and_then(|p| u32::try_from(p).ok())?))
                    })
                    .collect();
                // The copy refuses at once what another holds, as the host would.
                session.held = self
                    .leases
                    .iter()
                    .filter(|(_, p)| **p != self.you)
                    .filter_map(|(g, p)| Some((*g, self.others.get(p)?.name.clone())))
                    .collect();
            }
            Some("taken") => {
                // The copy goes on making this window's edits at once: on the host they wait for the project.
                let by = m["by"].as_u64().and_then(|b| u32::try_from(b).ok());
                self.taken = by.zip(text(&m["what"]));
            }
            Some("done") => {
                // The answer to an edit this window didn't wait for: refused, it is taken off the copy, and the window says why.
                let Some(r) = m["ref"].as_u64() else { return };
                // It came past the delta it follows: it waits for it, or the edit would come off the copy before the host's is on.
                if m["seq"].as_u64().is_some_and(|n| n > self.seq) {
                    if self.early_answers.len() < MAX_HELD {
                        self.early_answers.push(m.clone());
                    }
                    return;
                }
                if let Some(at) = self.pending.iter().position(|p| p.reference == r) {
                    self.pending.remove(at);
                    if let Some(e) = m["error"].as_str() {
                        self.said.push(Happened::Failed(e.chars().take(MAX_ERROR).collect()));
                    }
                    self.show(session);
                }
            }
            Some("chat") => self.said.push(Happened::Chat(m["state"].clone())),
            Some("handover") => self.said.push(Happened::HandOver(m["chat"].clone())),
            Some("moved") => {
                let addr = m["addr"].as_str().and_then(|a| a.parse::<SocketAddr>().ok());
                let code = m["code"].as_str().and_then(|c| Code::parse(c).ok());
                if let (Some(addr), Some(code)) = (addr, code) {
                    let host = clean(m["host"].as_str(), MAX_NAME, "the new host");
                    self.said.push(Happened::Moved { host, addr, code });
                }
            }
            Some("history") => {
                if let (Some(undo), Some(redo)) = (named(&m["history"]["undo"]), named(&m["history"]["redo"])) {
                    (self.undo, self.redo) = (undo, redo);
                }
            }
            Some("chat_refused") => {
                let why = m["why"].as_str().unwrap_or("the assistant didn't take the message");
                self.said.push(Happened::Failed(why.chars().take(MAX_ERROR).collect()));
            }
            Some("ai_request") => {
                if let (Some(reference), Some(provider), Some(model)) = (m["ref"].as_u64(), text(&m["provider"]), text(&m["model"])) {
                    let (own, history) = (m["own"] == json!(true), m["history"].clone());
                    self.said.push(Happened::AiRequest { reference, own, provider, model, history });
                }
            }
            _ => {}
        }
    }

    fn resync(&mut self) {
        if !std::mem::replace(&mut self.resyncing, true) {
            self.guest.send(&json!({"op": "resync"}));
        }
    }
}
