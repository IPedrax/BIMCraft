//! What goes on a connection: the two handshake messages, each a 2-byte length and the message, then frames, each a 4-byte
//! length and the sealed message. A length is checked before anything is read; a message is a JSON object with an `op`. One
//! longer than [`DEFLATE_OVER`] goes deflated, marked by a first byte JSON never starts with, and is inflated no further than
//! [`MAX_INFLATED`]. One longer than a frame holds ([`MAX_FRAME`], a whole model) goes in parts, the first saying how long the
//! whole is; only a guest reads those, of its host, held to the memory its machine has free (issue #438).
//! And the writer thread both sides run: what the window queues goes out in order, and a ping when there has been nothing.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

use bimcraft_core::memory::{Budget, bytes};

use crate::noise::Cipher;
use crate::{MAX_FRAME, MAX_INFLATED};

/// The longest handshake message read: a key, a tag and a small payload.
const MAX_RAW: usize = 1024;
/// The longest an `op` may be.
const MAX_OP: usize = 32;
/// How many messages may wait for a peer's writer: past it, the peer isn't keeping up and is dropped.
pub(crate) const QUEUE: usize = 1024;
/// A message longer than this goes deflated.
const DEFLATE_OVER: usize = 64 << 10;
/// The first byte of a deflated message.
const DEFLATED: u8 = 1;
/// The first byte of the first part of a message in parts; the whole's length in bytes follows, eight of them.
const PARTS: u8 = 2;
/// The first byte of each part after the first.
const PART: u8 = 3;
/// The first byte of a message going in the background (slice 10): its number and its whole length follow, in order with what
/// is live, and its parts come later, between the live messages ([`BG_PART`]).
const BG_START: u8 = 4;
/// The first byte of a part of a message in the background; its number follows, then the part.
pub(crate) const BG_PART: u8 = 5;
/// A host's message longer than this goes in the background, as is one longer than a frame.
const BACKGROUND_OVER: usize = 1 << 20;
/// How much of a message in the background goes between two looks at what is live.
const CHUNK: usize = 256 << 10;
/// The most messages in the background a guest gathers at once.
const MAX_GATHERING: usize = 4;
/// What a guest's reader says as a message in the background comes: that one began, how far it has got (about every
/// [`PROGRESS_EVERY`] bytes), and that it is in (after it).
pub(crate) const COMING: &str = "parts coming";
pub(crate) const PROGRESS: &str = "parts progress";
pub(crate) const DONE: &str = "parts done";
const PROGRESS_EVERY: usize = 1 << 20;

/// What [`pack`] deflates, for the tests to measure.
#[cfg(test)]
pub(crate) fn deflate(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(bytes)?;
    e.finish()
}

/// `msg` as it goes on the wire: deflated when it's long, marked so. Done once for a message, whoever it goes to.
fn pack(msg: Vec<u8>) -> Vec<u8> {
    if msg.len() <= DEFLATE_OVER {
        return msg;
    }
    let mut e = flate2::write::DeflateEncoder::new(vec![DEFLATED], flate2::Compression::fast());
    match e.write_all(&msg).and_then(|()| e.finish()) {
        Ok(packed) => packed,
        Err(_) => msg,
    }
}

/// `msg` packed, to queue for one guest or several: their writers share it.
pub(crate) fn packed(msg: &Value) -> Arc<[u8]> {
    pack(msg.to_string().into_bytes()).into()
}

/// `bytes` inflated, or an error past `limit` bytes: a small message may not unpack into a huge one.
pub(crate) fn inflate(bytes: &[u8], limit: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(bytes).take(limit as u64 + 1).read_to_end(&mut out)?;
    if out.len() > limit {
        return Err(io::Error::new(io::ErrorKind::OutOfMemory, "a message that unpacks past any a session sends"));
    }
    Ok(out)
}

/// Why a message from the host is too big for this machine, as the guest's window says it.
fn too_big(why: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::OutOfMemory, format!("the host's project: {why}"))
}

fn invalid(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.into())
}

pub(crate) fn write_raw(w: &mut impl Write, msg: &[u8]) -> io::Result<()> {
    let len = u16::try_from(msg.len()).map_err(|_| invalid("a handshake message too long"))?;
    w.write_all(&len.to_be_bytes())?;
    w.write_all(msg)?;
    w.flush()
}

pub(crate) fn read_raw(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut len = [0u8; 2];
    r.read_exact(&mut len)?;
    let len = usize::from(u16::from_be_bytes(len));
    if len > MAX_RAW {
        return Err(invalid("not a handshake"));
    }
    let mut msg = vec![0u8; len];
    r.read_exact(&mut msg)?;
    Ok(msg)
}

pub(crate) fn write_bytes(w: &mut impl Write, cipher: &mut Cipher, msg: &[u8]) -> io::Result<()> {
    write_in(w, cipher, msg, MAX_FRAME)
}

/// [`write_bytes`] in frames of at most `most` bytes (the tests' are small): a message longer goes in parts.
pub(crate) fn write_in(w: &mut impl Write, cipher: &mut Cipher, msg: &[u8], most: usize) -> io::Result<()> {
    write_packed(w, cipher, &pack(msg.to_vec()), most)
}

/// A message already packed ([`packed`]), in frames of at most `most` bytes.
fn write_packed(w: &mut impl Write, cipher: &mut Cipher, msg: &[u8], most: usize) -> io::Result<()> {
    if msg.len() <= most {
        return write_sealed(w, cipher, msg);
    }
    let (first, rest) = msg.split_at(most.saturating_sub(9).max(1).min(msg.len()));
    write_sealed(w, cipher, &[&[PARTS][..], &(msg.len() as u64).to_be_bytes(), first].concat())?;
    for part in rest.chunks(most.saturating_sub(1).max(1)) {
        write_sealed(w, cipher, &[&[PART][..], part].concat())?;
    }
    Ok(())
}

fn write_sealed(w: &mut impl Write, cipher: &mut Cipher, msg: &[u8]) -> io::Result<()> {
    let sealed = cipher.seal(msg).map_err(invalid)?;
    let len = u32::try_from(sealed.len()).map_err(|_| invalid("a message too long"))?;
    w.write_all(&len.to_be_bytes())?;
    w.write_all(&sealed)?;
    w.flush()
}

pub(crate) fn write_frame(w: &mut impl Write, cipher: &mut Cipher, msg: &Value) -> io::Result<()> {
    write_bytes(w, cipher, msg.to_string().as_bytes())
}

/// The next message: a frame no longer than [`MAX_FRAME`], that opens, and holds a message.
pub(crate) fn read_frame(r: &mut impl Read, cipher: &mut Cipher) -> io::Result<Value> {
    read_message(r, cipher, None)
}

/// The next message, where it may come in parts and be as large as this machine has memory free for (the core's `memory.rs`):
/// a guest reading its host, told by `coming` when a message in parts begins. Without `coming`, [`read_frame`].
pub(crate) fn read_message(r: &mut impl Read, cipher: &mut Cipher, coming: Option<&mut dyn FnMut()>) -> io::Result<Value> {
    let plain = read_sealed(r, cipher)?;
    message_from(r, cipher, plain, coming)
}

/// The messages in the background a guest is gathering, by number: what has come, how long each is, what it may take of the
/// machine's memory, and where its progress was last said.
#[derive(Default)]
pub(crate) struct Gathering(BTreeMap<u32, (Vec<u8>, usize, Option<Budget>, usize)>);

/// The next message of a host's, as a guest reads it ([`read_message`]), with the parts of messages in the background gathered
/// between the live ones: `note` hears when one begins and how far it has got. True with a message that came in the background.
pub(crate) fn read_host(
    r: &mut impl Read,
    cipher: &mut Cipher,
    gathering: &mut Gathering,
    note: &mut dyn FnMut(Value),
) -> io::Result<(Value, bool)> {
    loop {
        let plain = read_sealed(r, cipher)?;
        match plain.first() {
            Some(&BG_START) => {
                let id = plain.get(1..5).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
                let total = plain.get(5..13).and_then(|b| b.try_into().ok()).map(u64::from_be_bytes);
                let (Some(id), Some(total)) = (id, total) else { return Err(invalid("a message in the background of no length")) };
                if gathering.0.len() >= MAX_GATHERING || gathering.0.contains_key(&id) {
                    return Err(invalid("more messages in the background than a host sends"));
                }
                let budget = Budget::start(total, 1).map_err(too_big)?;
                if budget.is_none() && total > MAX_INFLATED as u64 {
                    let most = MAX_INFLATED as u64;
                    return Err(too_big(format!("it is {} to receive, past the {} a session sends", bytes(total), bytes(most))));
                }
                let size = usize::try_from(total).map_err(|_| too_big(format!("it is {} to receive", bytes(total))))?;
                let mut whole = Vec::new();
                whole
                    .try_reserve_exact(size)
                    .map_err(|_| too_big(format!("this machine can't hold the {} it is to receive", bytes(total))))?;
                gathering.0.insert(id, (whole, size, budget, 0));
                note(json!({"op": COMING, "id": id, "total": total}));
            }
            Some(&BG_PART) => {
                let id = plain.get(1..5).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
                let (Some(id), Some(part)) = (id, plain.get(5..)) else { return Err(invalid("a part of no message")) };
                let Some((whole, size, budget, said)) = gathering.0.get_mut(&id) else {
                    return Err(invalid("a part of no message in the background"));
                };
                if whole.len() + part.len() > *size {
                    return Err(invalid("a message's parts that don't add up"));
                }
                whole.extend_from_slice(part);
                if let Some(b) = budget {
                    b.check().map_err(too_big)?;
                }
                if whole.len() < *size {
                    if whole.len() - *said >= PROGRESS_EVERY {
                        *said = whole.len();
                        note(json!({"op": PROGRESS, "id": id, "done": whole.len(), "total": *size}));
                    }
                    continue;
                }
                let Some((whole, _, budget, _)) = gathering.0.remove(&id) else { continue };
                let most = budget.as_ref().and_then(Budget::left).unwrap_or(MAX_INFLATED as u64);
                return Ok((decode(whole, most)?, true));
            }
            _ => return Ok((message_from(r, cipher, plain, None)?, false)),
        }
    }
}

/// A message from its first frame, opened: [`read_message`]'s rest.
fn message_from(r: &mut impl Read, cipher: &mut Cipher, mut plain: Vec<u8>, coming: Option<&mut dyn FnMut()>) -> io::Result<Value> {
    let mut most = MAX_INFLATED as u64;
    // Only a big message is measured: one in parts, or deflated.
    if let Some(coming) = coming
        && matches!(plain.first(), Some(&PARTS | &DEFLATED))
    {
        let total = match plain.first() {
            Some(&PARTS) => {
                plain.get(1..9).and_then(|b| b.try_into().ok()).map(u64::from_be_bytes).ok_or_else(|| invalid("parts of no length"))?
            }
            _ => plain.len() as u64,
        };
        let budget = Budget::start(total, 1).map_err(too_big)?;
        if budget.is_none() && total > most {
            return Err(too_big(format!("it is {} to receive, past the {} a session sends", bytes(total), bytes(most))));
        }
        if plain.first() == Some(&PARTS) {
            coming();
            plain = gather(r, cipher, &plain, total, budget.as_ref())?;
        }
        if let Some(left) = budget.as_ref().and_then(Budget::left) {
            most = left;
        }
    }
    if matches!(plain.first(), Some(&PARTS | &PART | &BG_START | &BG_PART)) {
        return Err(invalid("a message in parts, which only a host sends"));
    }
    decode(plain, most)
}

/// A whole message opened: inflated, no further than `most` bytes, when it came deflated, and read as a message.
fn decode(mut plain: Vec<u8>, most: u64) -> io::Result<Value> {
    if plain.first() == Some(&DEFLATED) {
        plain = inflate(&plain[1..], usize::try_from(most).unwrap_or(usize::MAX)).map_err(|e| match e.kind() {
            io::ErrorKind::OutOfMemory => too_big(format!("it unpacks to more than the {} of memory this machine has free", bytes(most))),
            _ => e,
        })?;
    }
    let msg: Value = serde_json::from_slice(&plain).map_err(|e| invalid(format!("not JSON: {e}")))?;
    match msg.get("op").and_then(Value::as_str) {
        Some(op) if !op.is_empty() && op.len() <= MAX_OP => Ok(msg),
        _ => Err(invalid("not a message: an object with an `op`")),
    }
}

/// A frame no longer than [`MAX_FRAME`], opened.
fn read_sealed(r: &mut impl Read, cipher: &mut Cipher) -> io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME + 16 {
        return Err(invalid("a message longer than any may be"));
    }
    let mut sealed = vec![0u8; len];
    r.read_exact(&mut sealed)?;
    cipher.open(&sealed).map_err(invalid)
}

/// A message in parts, from its `first` part: `total` bytes in all, held to `budget` as each part comes.
fn gather(r: &mut impl Read, cipher: &mut Cipher, first: &[u8], total: u64, budget: Option<&Budget>) -> io::Result<Vec<u8>> {
    let total = usize::try_from(total).map_err(|_| too_big(format!("it is {} to receive", bytes(total))))?;
    let mut whole = Vec::new();
    whole.try_reserve_exact(total).map_err(|_| too_big(format!("this machine can't hold the {} it is to receive", bytes(total as u64))))?;
    whole.extend_from_slice(first.get(9..).unwrap_or_default());
    if whole.len() > total {
        return Err(invalid("a message's parts that don't add up"));
    }
    while whole.len() < total {
        let part = read_sealed(r, cipher)?;
        match part.split_first() {
            Some((&PART, part)) if whole.len() + part.len() <= total => whole.extend_from_slice(part),
            _ => return Err(invalid("a message's parts that don't add up")),
        }
        if let Some(b) = budget {
            b.check().map_err(too_big)?;
        }
    }
    Ok(whole)
}

/// Whether a read stopped because nothing came for the read timeout.
pub(crate) fn timed_out(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
}

/// What a writer thread is given.
pub(crate) enum Out {
    /// A message, packed ([`packed`]): made once for every peer it goes to.
    Frame(Arc<[u8]>),
    /// The latest presence of this sender (0, the host or this window) is waiting in the writer's [`Latest`].
    Latest(u32),
    /// Hang up, after what was queued before.
    End,
}

/// Presence waiting for a writer: the latest of each sender, which the next overwrites. A sender takes one place in the queue
/// however often it moves ([`Out::Latest`]), so pointers never fill a queue, however slow the line or big what goes ahead.
#[derive(Default)]
pub(crate) struct Latest(Mutex<BTreeMap<u32, Arc<[u8]>>>);

impl Latest {
    /// Keeps `msg` (packed) as `from`'s latest, marking the queue when nothing of `from`'s was waiting. False when the queue
    /// has no room for the mark: then nothing waits, so the next presence marks it again.
    pub(crate) fn put(&self, from: u32, msg: Arc<[u8]>, tx: &SyncSender<Out>) -> bool {
        let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if slots.insert(from, msg).is_some() {
            return true;
        }
        if tx.try_send(Out::Latest(from)).is_ok() {
            return true;
        }
        slots.remove(&from);
        false
    }

    /// `from`'s latest presence, once.
    pub(crate) fn take(&self, from: u32) -> Option<Arc<[u8]>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&from)
    }
}

impl Out {
    pub(crate) fn of(msg: &Value) -> Out {
        Out::Frame(packed(msg))
    }
}

/// A side's writer: sends what comes in `rx`, in order, in frames of at most `frame` bytes, and a ping after `ping` with nothing;
/// a presence marked ([`Out::Latest`]) as it is when its turn comes; hangs up at [`Out::End`], when the queue goes, or when the peer stops taking what it is sent (the stream's write timeout).
/// A host's (`background`) sends a message longer than a frame or [`BACKGROUND_OVER`] in the background: its start in order, then
/// its parts a [`CHUNK`] at a time whenever nothing live waits, so a big project never holds up a ping, a pointer or a moved wall.
pub(crate) fn writer(
    mut stream: TcpStream,
    mut cipher: Cipher,
    rx: Receiver<Out>,
    latest: &Latest,
    ping: Duration,
    frame: usize,
    background: bool,
) {
    let pinged: Arc<[u8]> = json!({"op": "ping"}).to_string().into_bytes().into();
    let frame = frame.min(MAX_FRAME);
    let mut behind: std::collections::VecDeque<(u32, Arc<[u8]>, usize)> = Default::default();
    let mut next_id: u32 = 0;
    let chunk = CHUNK.min(frame.saturating_sub(5)).max(1);
    // The next part of the first message in the background; false when the line failed.
    let part = |stream: &mut TcpStream, cipher: &mut Cipher, behind: &mut std::collections::VecDeque<(u32, Arc<[u8]>, usize)>| {
        let Some((id, bytes, at)) = behind.front_mut() else { return true };
        let end = (*at + chunk).min(bytes.len());
        let ok = write_sealed(stream, cipher, &[&[BG_PART][..], &id.to_be_bytes(), &bytes[*at..end]].concat()).is_ok();
        *at = end;
        if *at >= bytes.len() {
            behind.pop_front();
        }
        ok
    };
    loop {
        let next = if behind.is_empty() {
            rx.recv_timeout(ping)
        } else {
            match rx.try_recv() {
                Ok(out) => Ok(out),
                Err(TryRecvError::Empty) => {
                    if !part(&mut stream, &mut cipher, &mut behind) {
                        break;
                    }
                    continue;
                }
                Err(TryRecvError::Disconnected) => Err(RecvTimeoutError::Disconnected),
            }
        };
        let bytes = match next {
            Ok(Out::Frame(bytes)) => bytes,
            Ok(Out::Latest(from)) => match latest.take(from) {
                Some(bytes) => bytes,
                None => continue,
            },
            Err(RecvTimeoutError::Timeout) => Arc::clone(&pinged),
            Ok(Out::End) | Err(RecvTimeoutError::Disconnected) => {
                // What is in the background goes before the line is hung up.
                while !behind.is_empty() {
                    if !part(&mut stream, &mut cipher, &mut behind) {
                        break;
                    }
                }
                break;
            }
        };
        if background && bytes.len() > frame.min(BACKGROUND_OVER) {
            next_id = next_id.wrapping_add(1);
            let start = [&[BG_START][..], &next_id.to_be_bytes(), &(bytes.len() as u64).to_be_bytes()].concat();
            if write_sealed(&mut stream, &mut cipher, &start).is_err() {
                break;
            }
            behind.push_back((next_id, bytes, 0));
            continue;
        }
        if write_packed(&mut stream, &mut cipher, &bytes, frame).is_err() {
            break;
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::sync::mpsc::sync_channel;
    use std::time::Duration;

    /// A line between a writer we drive and ourselves reading it, sealed as a session's. No guest thread drains it behind
    /// us, so what the writer puts on it is what we read, in order. (The writer's cipher, the reader's.)
    fn line() -> (TcpStream, TcpStream, Cipher, Cipher) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let a = TcpStream::connect(addr).unwrap();
        let b = listener.accept().unwrap().0;
        let rng = ring::rand::SystemRandom::new();
        let psk = crate::knock::psk();
        let (i, msg1) = crate::noise::initiate(&psk, crate::noise::PROLOGUE, b"", &rng).unwrap();
        let (_, msg2, theirs) = crate::noise::respond(&psk, crate::noise::PROLOGUE, &msg1, b"", &rng).unwrap();
        let (_, ours) = i.finish(&msg2).unwrap();
        (a, b, ours.send, theirs.recv)
    }

    /// What is live goes past a message in the background while its parts still come, and the big one arrives whole after it.
    #[test]
    fn live_messages_go_past_a_big_one_in_the_background() {
        let (a, mut b, send, mut recv) = line();
        let (tx, rx) = sync_channel(QUEUE);
        let latest = Latest::default();
        let sending = std::thread::spawn(move || writer(a, send, rx, &latest, Duration::from_secs(600), crate::MAX_FRAME, true));
        // Letters at random, which deflate poorly: several MB that go in many parts.
        let mut x = 0x9E37_79B9_7F4A_7C15_u64;
        let text: String = (0..16_000_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                char::from(b'a' + (x % 26) as u8)
            })
            .collect();
        let big = json!({"op": "delta", "seq": 1, "delta": text});
        tx.send(Out::of(&big)).unwrap();
        // Queued at once, while the writer is on the big one's parts: nothing has read them yet, so the line can hold only
        // so much of it, far less than all.
        tx.send(Out::of(&json!({"op": "presence", "n": 1}))).unwrap();
        let mut gathering = Gathering::default();
        let mut notes = Vec::new();
        let mut note = |m: Value| notes.push(m["op"].as_str().unwrap_or("").to_string());
        let (live, behind) = read_host(&mut b, &mut recv, &mut gathering, &mut note).unwrap();
        assert_eq!(live["op"], "presence", "the live one went past the parts");
        assert!(!behind);
        let (whole, behind) = read_host(&mut b, &mut recv, &mut gathering, &mut note).unwrap();
        assert_eq!(whole, big);
        assert!(behind, "the big one came in the background");
        assert!(notes.iter().any(|n| n == COMING), "{notes:?}");
        drop(tx);
        sending.join().unwrap();
    }
}
