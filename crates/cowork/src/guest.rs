//! The guest's side: one connection to the host, a thread that reads it and a writer thread. [`Guest::join`] returns once the
//! host's window has said its welcome, or with why it didn't.

use std::io;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};

use crate::noise::{self, Cipher, PROLOGUE};
use crate::wire::{self, Latest, Out, QUEUE};
use crate::{Code, Timing, Wake};

/// How long a guest waits for the window's welcome once it is in: the window builds it, the whole model with it. Once a
/// welcome in parts is coming, as long as it takes while the line lives (the reader's `silence` ends a dead one).
const WELCOME: Duration = Duration::from_secs(30);
/// What the reader thread says when a message in parts begins: never one of the host's ops, which are read before it.
use crate::wire::COMING;
/// The longest reason for an ending kept, in characters.
const MAX_WHY: usize = 300;

/// What happened, for the guest's window.
#[derive(Debug)]
pub enum GuestEvent {
    /// The host said something.
    Message(Value),
    /// The host ended the session, closed, or sent this guest away, and why.
    Ended(String),
    /// The host went without a word: the line broke, or it stopped.
    Lost(String),
}

pub struct Guest {
    tx: SyncSender<Out>,
    /// This window's presence waiting for the writer, the latest only.
    latest: Arc<Latest>,
    events: Receiver<GuestEvent>,
    /// What came after the welcome began in the background and before it was in: the host sent it after the welcome, so it
    /// comes first after it.
    early: std::sync::Mutex<std::collections::VecDeque<GuestEvent>>,
    stream: TcpStream,
    writer: Option<JoinHandle<()>>,
}

impl Guest {
    /// Joins the host at `addr` with `code`, says `hello` (the window's: its version, the person's name and the rest), and waits
    /// for the welcome. The error says why not, in words for the person joining.
    pub fn join(addr: SocketAddr, code: &Code, hello: Value, timing: Timing, wake: Wake) -> Result<(Guest, Value), String> {
        let mut s = TcpStream::connect_timeout(&addr, timing.handshake).map_err(|e| format!("couldn't reach {addr}: {e}"))?;
        let (guest, first) = Guest::on(&mut s, code, &hello, timing, wake).map_err(|e| format!("lost {addr} while joining: {e}"))?;
        let first = first.map_err(|why| why.to_string())?;
        match first {
            GuestEvent::Message(welcome) => Ok((guest, welcome)),
            GuestEvent::Ended(why) | GuestEvent::Lost(why) => Err(why),
        }
    }

    /// The handshake, the hello and the threads on a connection; then the first thing the host said.
    #[allow(clippy::type_complexity)]
    fn on(
        s: &mut TcpStream,
        code: &Code,
        hello: &Value,
        timing: Timing,
        wake: Wake,
    ) -> io::Result<(Guest, Result<GuestEvent, &'static str>)> {
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(timing.handshake))?;
        s.set_write_timeout(Some(timing.handshake))?;
        let (initiator, msg1) = noise::initiate(&code.psk(), PROLOGUE, b"", &ring::rand::SystemRandom::new()).map_err(io::Error::other)?;
        // The host hangs up on a wrong code, a kicked guest or a locked-out address before or after the first message is out.
        let Ok(msg2) = wire::write_raw(s, &msg1).and_then(|()| wire::read_raw(s)) else {
            return Err(io::Error::other(
                "the host closed the connection during the handshake: check the code (after five wrong ones, wait a moment)",
            ));
        };
        let (_, t) = initiator.finish(&msg2).map_err(|e| io::Error::other(format!("{e}: check the code")))?;
        let (mut send, recv) = (t.send, t.recv);
        wire::write_frame(s, &mut send, hello)?;
        s.set_read_timeout(Some(timing.silence))?;
        s.set_write_timeout(Some(timing.silence))?;
        let (tx, rx) = sync_channel(QUEUE);
        let w = s.try_clone()?;
        let latest = Arc::new(Latest::default());
        let held = Arc::clone(&latest);
        let writer = std::thread::Builder::new()
            .name("cowork-writer".into())
            .spawn(move || wire::writer(w, send, rx, &held, timing.ping, crate::MAX_FRAME, false))?;
        let (etx, events) = channel();
        let r = s.try_clone()?;
        std::thread::Builder::new().name("cowork-host".into()).spawn(move || {
            // A reader that fails says how, rather than leaving the window with a line that closed for no reason.
            let said = etx.clone();
            let woken = Arc::clone(&wake);
            if let Err(p) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read(r, recv, &etx, &wake))) {
                let what = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned());
                let why = format!("reading the host failed: {}", what.as_deref().unwrap_or("no reason given"));
                let _ = said.send(GuestEvent::Lost(why.chars().take(MAX_WHY).collect()));
                woken();
            }
        })?;
        let guest = Guest { tx, latest, events, early: Default::default(), stream: s.try_clone()?, writer: Some(writer) };
        // What the host sent before its welcome (a change being made as this guest came in) is in the welcome.
        let mut until = Some(std::time::Instant::now() + WELCOME);
        // Who this guest is comes before the welcome, which is the same for everyone who comes in on it.
        let mut you = Value::Null;
        let first = loop {
            let next = match until {
                Some(t) => guest.events.recv_timeout(t.saturating_duration_since(std::time::Instant::now())),
                None => guest.events.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(GuestEvent::Message(m)) if m["op"] == COMING && until.is_some() => until = None,
                Ok(GuestEvent::Message(m)) if m["op"] == "you" && you.is_null() => you = m["you"].clone(),
                // Once the welcome is on its way in the background, what comes is after it.
                Ok(GuestEvent::Message(m)) if m["op"] != "welcome" && until.is_none() => guest.later(GuestEvent::Message(m)),
                Ok(GuestEvent::Message(m)) if m["op"] != "welcome" => {}
                Ok(GuestEvent::Message(mut m)) => {
                    if let Some(o) = m.as_object_mut() {
                        o.entry("you").or_insert_with(|| std::mem::take(&mut you));
                    }
                    break Ok(GuestEvent::Message(m));
                }
                Ok(e) => break Ok(e),
                Err(RecvTimeoutError::Timeout) => break Err("the host's window didn't answer"),
                Err(RecvTimeoutError::Disconnected) => break Err("the connection to the host closed: this window stopped reading it"),
            }
        };
        Ok((guest, first))
    }

    /// Sends `msg` to the host; false once the connection is gone.
    pub fn send(&self, msg: &Value) -> bool {
        self.tx.try_send(Out::of(msg)).is_ok()
    }

    /// Sends this window's presence (`msg`) as its latest: it waits for the writer in place of the one before, so a big message
    /// going out ahead (an import) never has pointers pile up behind it. False once the connection is gone.
    pub fn present(&self, msg: &Value) -> bool {
        self.latest.put(0, wire::packed(msg), &self.tx)
    }

    /// The next thing that happened, if any.
    /// The line broken, as a network would break it.
    #[cfg(test)]
    pub(crate) fn cut(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }

    pub fn try_event(&self) -> Option<GuestEvent> {
        self.first().or_else(|| self.events.try_recv().ok())
    }

    /// The next thing that happens within `wait`: a window waiting for the host's answer to a command.
    pub fn wait_event(&self, wait: Duration) -> Option<GuestEvent> {
        self.first().or_else(|| self.events.recv_timeout(wait).ok())
    }

    fn later(&self, e: GuestEvent) {
        self.early.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(e);
    }

    fn first(&self) -> Option<GuestEvent> {
        self.early.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pop_front()
    }
}

impl Drop for Guest {
    /// Says it leaves, and hangs up once that is out.
    fn drop(&mut self) {
        let _ = self.tx.try_send(Out::of(&json!({"op": "bye"})));
        let _ = self.tx.try_send(Out::End);
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// What the host says, until it ends or goes.
fn read(mut s: TcpStream, mut recv: Cipher, events: &Sender<GuestEvent>, wake: &Wake) {
    let mut gathering = wire::Gathering::default();
    let last = loop {
        let mut note = |m: Value| {
            let _ = events.send(GuestEvent::Message(m));
            wake();
        };
        match wire::read_host(&mut s, &mut recv, &mut gathering, &mut note) {
            Ok((msg, behind)) => match msg["op"].as_str() {
                Some("ping") => {}
                Some("ended") => {
                    let why = msg["why"].as_str().unwrap_or("the host ended the session");
                    break GuestEvent::Ended(why.chars().filter(|c| !c.is_control()).take(MAX_WHY).collect());
                }
                _ => {
                    if events.send(GuestEvent::Message(msg)).is_err() {
                        return;
                    }
                    if behind {
                        let _ = events.send(GuestEvent::Message(json!({"op": wire::DONE})));
                    }
                    wake();
                }
            },
            Err(e) if wire::timed_out(&e) => break GuestEvent::Lost("no word from the host for a while: the line may have broken".into()),
            Err(e) if e.kind() == io::ErrorKind::OutOfMemory => break GuestEvent::Lost(e.to_string()),
            // Why, too: a line that closed and a message this side can't read look alike to the person joining.
            Err(e) => break GuestEvent::Lost(format!("the connection to the host closed: {e}").chars().take(MAX_WHY).collect()),
        }
    };
    let _ = events.send(last);
    wake();
}
