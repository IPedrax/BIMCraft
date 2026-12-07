//! The control port (issue 41), after egui's `control.rs`: a window started with `--control PORT`, or whose user opened it in Settings >
//! Agents, listens on its own machine's address, and an agent that `bimcraft-cli mcp --connect` works on the project the window has
//! open, as the user does, rather than on a headless copy of its own. The protocol, what an agent may and may not ask, and the file
//! that has the port and the token are `bimcraft_core::bridge`. This is the threads that listen ([`Control`]), what Settings keeps of
//! the port ([`kept`]) and the state the window holds for it ([`State`]); what a request becomes in the window is `app/control.rs`.
//!
//! What comes in is hostile. Only the machine's own address is bound ([`bind`] refuses any other), a connection that does not say a
//! request with the token in its first line, whole and soon, is dropped, a line is read to a limit (a shorter one until the token has
//! been said, so that nothing big is parsed for a peer that does not know it) and a line begun is finished in time, a few connections
//! are held at once, and what is no request is an error reply. A request waits in a channel for the window, which runs it in its frame
//! on the window's own session, so the thread that listens never touches the project.
//!
//! Nothing here uses the interface's language: it is spoken by threads, and the language is a thread's own. The messages an agent reads
//! are the core's, in English.

use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bimcraft_core::bridge::{self, Entry, Error, MAX_LINE, Request};
use bimcraft_core::ids::Guid;
use rune::{TextEdit, Waker};

pub mod kept;

pub use kept::Kept;

/// The most agents connected at once.
pub const MAX_CONNECTIONS: usize = 8;
/// How many requests a frame answers.
pub const PER_FRAME: usize = 16;
/// How long a connection has, from the start, to say its first line whole, with the token in it.
const FIRST_LINE: Duration = Duration::from_secs(10);
/// How long an agent that has begun a line has to finish it. Between lines it may take as long as it likes.
const STALL: Duration = Duration::from_secs(30);
/// The longest first line, its newline counted, from a connection that has not yet said the token. The CLI's first line is a `hello`,
/// a hundred bytes; the whole of the bridge's limit is for an agent that has shown it knows the token.
const FIRST_LINE_MAX: usize = 1 << 20;
/// How long a reply may take to be taken by an agent that does not read it.
const WRITE: Duration = Duration::from_secs(60);
/// How long a request waits for the window to answer: a render or an import of a big model takes a while.
const ANSWER: Duration = Duration::from_secs(600);

/// What a connection is held to. A test makes them small, so that it is short.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub first_line: Duration,
    pub stall: Duration,
    /// The longest line, its newline counted.
    pub max_line: usize,
    /// The longest line, its newline counted, until a request has come with the token (never more than `max_line`).
    pub first_max_line: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { first_line: FIRST_LINE, stall: STALL, max_line: MAX_LINE, first_max_line: FIRST_LINE_MAX }
    }
}

/// What the window holds for the agents' door: the port when it is open, what Settings keeps of it, and what the Settings page shows.
pub struct State {
    pub control: Option<Control>,
    /// Whether the window opens the port at its start, on which port, and whether agents may edit (`settings.json`, `agents`).
    pub kept: Kept,
    /// Where the window writes the bridge file when it opens the port itself: beside the favorites (`App::control_setup` says), none in a test.
    pub file: Option<PathBuf>,
    /// Why the port could not be opened, the last time it was asked to: said in Settings.
    pub failed: Option<String>,
    /// What wakes the window when a request has come in (`AppSpec::setup` gives it); a window made by a test has one that does nothing.
    pub waker: Waker,
    /// The Port box of Settings: the text being typed.
    pub port_edit: TextEdit,
    /// How many agents were connected when the window last looked: it draws again when that changes.
    pub seen: usize,
}

impl Default for State {
    fn default() -> State {
        State {
            control: None,
            kept: Kept::default(),
            file: None,
            failed: None,
            waker: Arc::new(|| {}),
            port_edit: TextEdit::new(Kept::default().port.to_string()),
            seen: 0,
        }
    }
}

/// A request on its way to the window, and where its reply goes. An agent that has given up waiting says so, and the window does not
/// do a request nobody is waiting for any more.
pub struct Asked {
    pub request: Request,
    pub reply: Sender<String>,
    pub abandoned: Arc<AtomicBool>,
}

/// What the threads of a port share with it: whether it is closing, the connections held, and the agents connected.
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// The connections that have a thread, agents or not: at most [`MAX_CONNECTIONS`].
    live: AtomicUsize,
    /// The connections that have said a request with the token, by a number of their own: hung up on when the port closes.
    agents: Mutex<Vec<(u64, TcpStream)>>,
    next: AtomicU64,
}

impl Shared {
    /// An agent that has said its first request, and the number to forget it by.
    fn arrived(&self, stream: &TcpStream) -> io::Result<u64> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let held = stream.try_clone()?;
        if let Ok(mut agents) = self.agents.lock() {
            agents.push((id, held));
        }
        Ok(id)
    }

    fn left(&self, id: u64) {
        if let Ok(mut agents) = self.agents.lock() {
            agents.retain(|(n, _)| *n != id);
        }
    }

    fn connected(&self) -> usize {
        self.agents.lock().map_or(0, |a| a.len())
    }
}

/// What a connection holds of the port: its place among the live connections and, once it has said a request with the token, its count
/// among the agents. It gives both back when it is dropped, which is when the thread ends, by a panic as much as by its end, and when no
/// thread could be made (the closure that holds it is dropped without running).
struct Slot {
    shared: Arc<Shared>,
    wake: Waker,
    /// The number the agent is counted by, once it is known.
    id: Option<u64>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            self.shared.left(id);
            // The window counts the agents. A waker that fails must not bring down a thread that is already unwinding.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.wake)()));
        }
        self.shared.live.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The listening port and what it has taken.
pub struct Control {
    /// Where agents find it: the port, and the token that lets them in.
    pub entry: Entry,
    asked: Receiver<Asked>,
    /// The bridge file written for it, taken away when the port closes.
    file: Option<PathBuf>,
    shared: Arc<Shared>,
    /// Whether a thread listens: a test's detached control has none.
    listening: bool,
}

/// Listens on `addr`, which must be this machine's own: a port that anything else could reach is refused, however it was asked for.
pub(crate) fn bind(addr: SocketAddr) -> io::Result<TcpListener> {
    if !addr.ip().is_loopback() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "agents come in on this machine's own address only"));
    }
    TcpListener::bind(addr)
}

impl Control {
    /// Listens on `port` of this machine's own address (0: any that is free) and writes the bridge `file` with the port and a token (a
    /// version 4 GUID: 122 random bits), for the user alone. `wake` is called when a request has come in, and when an agent has gone.
    pub fn start(port: u16, file: Option<PathBuf>, wake: Waker) -> io::Result<Control> {
        Control::start_with(port, file, wake, Limits::default())
    }

    /// [`Control::start`] held to `limits`.
    pub(crate) fn start_with(port: u16, file: Option<PathBuf>, wake: Waker, limits: Limits) -> io::Result<Control> {
        // Bound before the file is written: a port that is taken leaves the file of the window that has it.
        let listener = bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
        let entry = Entry { port: listener.local_addr()?.port(), token: Guid::new().to_string() };
        if let Some(file) = &file {
            bridge::write_entry(file, &entry)?;
        }
        let (tx, asked) = channel();
        let shared = Arc::new(Shared::default());
        let (token, held) = (entry.token.clone(), Arc::clone(&shared));
        let accepted = std::thread::Builder::new().name("control-accept".into()).spawn(move || {
            for stream in listener.incoming() {
                // The port is closing: the listener goes with this thread.
                if held.stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else {
                    // A failing accept (no file descriptors left, say) is waited out, not spun on.
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                // A ninth agent is turned away, not queued: it was dropped, which closes it.
                if held.live.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    held.live.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                // The place is the slot's from here. A thread that cannot be made (none left) drops the closure, the slot and the
                // connection with it: the place is free again and the port goes on listening.
                let mut slot = Slot { shared: Arc::clone(&held), wake: Arc::clone(&wake), id: None };
                let (token, tx) = (token.clone(), tx.clone());
                let _ = std::thread::Builder::new().name("control-agent".into()).spawn(move || {
                    let _ = serve(stream, &token, &tx, limits, &mut slot);
                });
            }
        });
        if let Err(e) = accepted {
            // No thread to listen: the file that was written says a port nothing answers on.
            if let Some(file) = &file {
                bridge::remove_entry(file, &entry);
            }
            return Err(e);
        }
        Ok(Control { entry, asked, file, shared, listening: true })
    }

    /// How many agents are connected: those that have said a request with the token and not hung up.
    pub fn agents(&self) -> usize {
        self.shared.connected()
    }

    /// Up to `n` of the requests that have come in, oldest first.
    pub fn take(&self, n: usize) -> Vec<Asked> {
        std::iter::from_fn(|| self.asked.try_recv().ok()).take(n).collect()
    }
}

#[cfg(test)]
impl Control {
    /// A control with no port: the requests are put in by the test.
    pub(crate) fn detached() -> (Control, Sender<Asked>) {
        let (tx, asked) = channel();
        let entry = Entry { port: 0, token: String::new() };
        (Control { entry, asked, file: None, shared: Arc::new(Shared::default()), listening: false }, tx)
    }
}

impl Drop for Control {
    /// Closes the port: the agents are hung up on, and the thread that listens is woken by a connection of its own to see that it
    /// is to stop, which lets the port go.
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Ok(agents) = self.shared.agents.lock() {
            for (_, stream) in agents.iter() {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
        if self.listening {
            let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.entry.port)), Duration::from_millis(500));
        }
        if let Some(file) = &self.file {
            bridge::remove_entry(file, &self.entry);
        }
    }
}

/// One whole line of at most `max` bytes (its newline counted), as text. A connection not yet known by its token has until `deadline`
/// for all of it, not a byte now and then; a known one has no deadline until its first byte, then `stall` to finish. None where the
/// connection ends before a line.
fn read_line(
    reader: &mut io::BufReader<TcpStream>,
    mut deadline: Option<Instant>,
    max: usize,
    stall: Duration,
) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    loop {
        let wait = match deadline {
            None => None,
            Some(at) => Some(
                at.checked_duration_since(Instant::now())
                    .filter(|left| !left.is_zero())
                    .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "the line did not come in time"))?,
            ),
        };
        reader.get_ref().set_read_timeout(wait)?;
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            return Ok(None);
        }
        deadline.get_or_insert_with(|| Instant::now() + stall);
        let end = buffer.iter().position(|&b| b == b'\n').map_or(buffer.len(), |at| at + 1);
        line.extend_from_slice(&buffer[..end]);
        let whole = buffer[end - 1] == b'\n';
        reader.consume(end);
        if line.len() > max {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a request line is too long"));
        }
        if whole {
            return String::from_utf8(line).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
        }
    }
}

/// An agent's connection: a line in, the window's answer back, until it hangs up or says a wrong token. Until a request has come
/// with the token nothing is allowed that costs anything: the first line comes whole, short and soon, and what is not a request closes
/// the connection (a web page's HTTP, say), after its reply. Once one has, the agent counts as connected (`slot.id`).
fn serve(stream: TcpStream, token: &str, tx: &Sender<Asked>, limits: Limits, slot: &mut Slot) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(WRITE))?;
    let mut reader = io::BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    let mut known = false;
    loop {
        let (deadline, max) = if known {
            (None, limits.max_line)
        } else {
            (Some(Instant::now() + limits.first_line), limits.max_line.min(limits.first_max_line))
        };
        let Some(line) = read_line(&mut reader, deadline, max, limits.stall)? else { return Ok(()) };
        let reply = match bridge::parse(&line, token) {
            Err(e @ Error::Token) => {
                writeln!(writer, "{}", bridge::reply(Err(e.to_string())))?;
                return Ok(());
            }
            Err(e) if !known => {
                writeln!(writer, "{}", bridge::reply(Err(e.to_string())))?;
                return Ok(());
            }
            Err(e) => bridge::reply(Err(e.to_string())),
            Ok(request) => {
                if !std::mem::replace(&mut known, true) {
                    slot.id = Some(slot.shared.arrived(&writer)?);
                }
                let (reply, answer) = channel();
                let abandoned = Arc::new(AtomicBool::new(false));
                if tx.send(Asked { request, reply, abandoned: Arc::clone(&abandoned) }).is_err() {
                    // The window has gone.
                    return Ok(());
                }
                (slot.wake)();
                answer.recv_timeout(ANSWER).unwrap_or_else(|_| {
                    abandoned.store(true, Ordering::SeqCst);
                    bridge::reply(Err("the window did not answer".into()))
                })
            }
        };
        writeln!(writer, "{reply}")?;
        writer.flush()?;
    }
}

/// The port `--control PORT` names among `args` (the program's, without its name): none where the flag is not, an error where it has no
/// port or a wrong one. 0 is any port that is free. The last flag wins, as `cli::parse` has it.
pub fn port_in(args: &[OsString]) -> Result<Option<u16>, String> {
    let Some(at) = args.iter().rposition(|a| a == "--control") else { return Ok(None) };
    let port = args.get(at + 1).ok_or("--control needs a port")?.to_string_lossy();
    port.parse::<u16>().map(Some).map_err(|_| format!("`{port}` is not a port: a number up to 65535, or 0 for one that is free"))
}

#[cfg(test)]
mod tests;
