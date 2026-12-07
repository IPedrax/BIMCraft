//! The control port with no window: real sockets on this machine's own address, an agent on a thread of its own, and the test answering
//! as the window does in its frames. Nothing here leaves the machine.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

use bimcraft_core::bridge::Access;
use bimcraft_core::engine::Session;
use serde_json::{Value, json};

use super::*;

fn quiet() -> Waker {
    Arc::new(|| {})
}

/// A folder of a test's own: tests run side by side.
fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("bimcraft-rune-control-{name}-{}", std::process::id()))
}

/// An agent's end of a connection, as the CLI's `Window` has it (`apps/bimcraft-cli/src/window.rs`): a line out, a line back.
struct Agent {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl Agent {
    fn connect(port: u16) -> Agent {
        let stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
        stream.set_read_timeout(Some(Duration::from_secs(20))).expect("a timeout");
        Agent { reader: BufReader::new(stream.try_clone().expect("a clone")), writer: stream }
    }

    /// A line to the port; a connection that has closed is no error of the test's.
    fn say(&mut self, line: &str) {
        let _ = writeln!(self.writer, "{line}");
    }

    /// The reply to a line: none where the connection ended instead, or said something that is no reply.
    fn reply(&mut self) -> Option<Value> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(n) if n > 0 => serde_json::from_str(&line).ok(),
            _ => None,
        }
    }

    /// A request with the token, and its reply.
    fn ask(&mut self, token: &str, mut body: Value) -> Option<Value> {
        body["token"] = json!(token);
        self.say(&body.to_string());
        self.reply()
    }
}

/// Answers what has been asked, as the window does in a frame, on a session of the test's own.
fn answer(control: &Control, session: &mut Session) {
    for Asked { request, reply, abandoned } in control.take(PER_FRAME) {
        if !abandoned.load(Ordering::SeqCst) {
            let _ = reply.send(bridge::reply(bridge::run(session, &request, Access::Edit)));
        }
    }
}

/// Answers until the thread of the agent has finished, and gives what it came to.
fn serve_until<T>(control: &Control, session: &mut Session, agent: std::thread::JoinHandle<T>) -> T {
    while !agent.is_finished() {
        answer(control, session);
        std::thread::sleep(Duration::from_millis(2));
    }
    agent.join().expect("the agent's thread")
}

/// How long the port takes to close `stream` from `start`, which the test reads (and, trickling, writes a byte to now and then).
fn closed_after(stream: &mut TcpStream, start: Instant, trickle: bool) -> Duration {
    stream.set_read_timeout(Some(Duration::from_millis(100))).expect("a timeout");
    loop {
        let mut byte = [0u8; 1];
        match stream.read(&mut byte) {
            Ok(0) => return start.elapsed(),
            Ok(_) => panic!("nothing is said to a connection that has not said a request"),
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            Err(_) => return start.elapsed(),
        }
        assert!(start.elapsed() < Duration::from_secs(20), "never closed");
        if trickle {
            let _ = stream.write_all(b" ");
        }
    }
}

fn app_name(reply: &Option<Value>) -> Option<Value> {
    reply.as_ref().map(|r| r["ok"]["app"].clone())
}

fn error_of(reply: &Option<Value>) -> String {
    reply.as_ref().and_then(|r| r["error"].as_str()).unwrap_or_default().to_string()
}

/// Waits, up to ten seconds, for something the port's threads do in their own time.
fn wait_for(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn hello_and_execute_are_answered_over_a_real_socket_on_the_port_the_bridge_file_names() {
    let file = scratch("hello").join("bridge.json");
    let control = Control::start(0, Some(file.clone()), quiet()).expect("listens on any free port");
    // What `bimcraft-cli mcp --connect` reads: this window's port, and a token nobody could guess.
    let entry = bridge::read_entry(&file).expect("the bridge file");
    assert_eq!(entry, control.entry);
    assert!(entry.port != 0 && entry.token.len() >= 32, "{entry:?}");
    let mut session = Session::new();
    let agent = std::thread::spawn(move || {
        let mut a = Agent::connect(entry.port);
        [
            json!({"op": "hello"}),
            json!({"op": "execute", "command": "wall", "params": {"points": [[0, 0], [4000, 0]]}}),
            json!({"op": "execute", "command": "inspect"}),
        ]
        .into_iter()
        .map(|body| a.ask(&entry.token, body))
        .collect::<Vec<_>>()
    });
    let replies = serve_until(&control, &mut session, agent);
    let ok = |i: usize| replies[i].as_ref().map_or(Value::Null, |r| r["ok"].clone());
    assert_eq!(ok(0)["app"], "bimcraft");
    assert_eq!(ok(0)["read_only"], false);
    assert!(ok(1).is_object(), "{replies:?}");
    assert_eq!(ok(2)["counts"]["wall"], 1, "the agent works on the session the window answers on");
    assert_eq!(session.history(), ["Wall"], "and what it made is a step of its history");
    let port = control.entry.port;
    drop(control);
    assert!(!file.exists(), "the file goes with the port");
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(10), "port {port} still listens");
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(file.parent().expect("a folder"));
}

#[test]
fn what_is_no_request_is_an_error_reply_and_before_the_token_it_ends_the_connection() {
    let control = Control::start(0, None, quiet()).expect("listens");
    let (port, token) = (control.entry.port, control.entry.token.clone());
    let mut session = Session::new();
    let agent = std::thread::spawn(move || {
        // Before the token is said the reply says what is wrong and the connection is closed, so the same line again is not answered.
        let before: Vec<(Option<Value>, bool)> = ["{not json", "[1, 2]", r#"{"op": "hello"}"#, r#"{"token": "guess", "op": "hello"}"#, ""]
            .iter()
            .map(|first| {
                let mut a = Agent::connect(port);
                a.say(first);
                let said = a.reply();
                a.say(first);
                (said, a.reply().is_none())
            })
            .collect();
        // Once it is known, what is no request is an error reply, and the agent stays.
        let mut a = Agent::connect(port);
        let hello = a.ask(&token, json!({"op": "hello"}));
        let wrong: Vec<Option<Value>> = [
            json!({"op": "teleport"}),
            json!({"op": "execute"}),
            json!({"op": "execute", "command": 7}),
            json!({"op": "execute", "command": "wall", "params": [1]}),
            json!({"op": "script", "text": "x", "atomic": "yes"}),
            json!({"op": "execute", "command": "wall", "read_only": "yes"}),
        ]
        .into_iter()
        .map(|body| a.ask(&token, body))
        .collect();
        a.say("{not json");
        let garbage = a.reply();
        let still = a.ask(&token, json!({"op": "hello"}));
        (before, hello, wrong, garbage, still)
    });
    let (before, hello, wrong, garbage, still) = serve_until(&control, &mut session, agent);
    assert!(error_of(&before[0].0).starts_with("not JSON") && error_of(&before[1].0).contains("object"), "{before:?}");
    assert!(error_of(&before[2].0).contains("token") && error_of(&before[3].0).contains("token"), "{before:?}");
    assert!(error_of(&before[4].0).starts_with("not JSON"), "{before:?}");
    assert!(before.iter().all(|(_, closed)| *closed), "{before:?}");
    assert_eq!(app_name(&hello), Some(json!("bimcraft")));
    for (reply, part) in wrong.iter().zip(["unknown op `teleport`", "`command`", "`command`", "`params`", "`atomic`", "`read_only`"]) {
        assert!(error_of(reply).contains(part), "{reply:?} should say {part}");
    }
    assert!(error_of(&garbage).starts_with("not JSON"), "{garbage:?}");
    assert_eq!(app_name(&still), Some(json!("bimcraft")), "a known agent that says a wrong line is kept");
    assert!(session.history().is_empty(), "nothing of it was run");
}

#[test]
fn a_line_at_the_limit_is_read_and_one_past_it_or_without_an_end_closes_the_connection() {
    let limits = Limits { max_line: 4096, ..Limits::default() };
    let control = Control::start_with(0, None, quiet(), limits).expect("listens");
    let (port, token) = (control.entry.port, control.entry.token.clone());
    let mut session = Session::new();
    let agent = std::thread::spawn(move || {
        let hello = json!({"token": token, "op": "hello"}).to_string();
        let wall = json!({"token": token, "op": "execute", "command": "wall", "params": {"points": [[0, 0], [4000, 0]]}}).to_string();
        // The newline counts: 4095 bytes and it make a line of the limit, which is read.
        let mut at = Agent::connect(port);
        at.say(&format!("{hello}{}", " ".repeat(4095 - hello.len())));
        let at_limit = at.reply();
        // One byte more is too long, though it asks for what would make a wall: the connection ends and nothing is run.
        let mut over = Agent::connect(port);
        over.say(&format!("{wall}{}", " ".repeat(4096 - wall.len())));
        let past = over.reply();
        // The same of an agent that is known by then, and of a line that never ends.
        let mut known = Agent::connect(port);
        let first = known.ask(&token, json!({"op": "hello"}));
        known.say(&format!("{wall}{}", " ".repeat(5000)));
        let known_past = known.reply();
        let mut endless = Agent::connect(port);
        let _ = endless.writer.write_all(&[b'a'; 100_000]);
        let never = endless.reply();
        (at_limit, past, first, known_past, never)
    });
    let (at_limit, past, first, known_past, never) = serve_until(&control, &mut session, agent);
    assert_eq!(app_name(&at_limit), Some(json!("bimcraft")), "a line of the limit is read");
    assert_eq!(app_name(&first), Some(json!("bimcraft")));
    assert!(past.is_none() && known_past.is_none() && never.is_none(), "{past:?} {known_past:?} {never:?}");
    assert!(session.history().is_empty(), "no wall was made by a line that was too long");
}

/// How much earlier than its limit a closed connection may be seen to close: the limit is the least it can take (the port's clock begins
/// after the test's), so this is room for a clock that is coarse, not for a machine that is slow.
const EARLY: Duration = Duration::from_millis(300);

#[test]
fn a_connection_that_says_no_request_in_time_is_closed_whether_it_is_silent_or_trickles_or_is_a_web_page() {
    // A short time, so that the test is short.
    let first_line = Duration::from_millis(1000);
    let control = Control::start_with(0, None, quiet(), Limits { first_line, ..Limits::default() }).expect("listens");
    let port = control.entry.port;
    // A connection that says nothing is closed `first_line` from its start, and so is one that says a byte now and then: the byte does
    // not make a line. The port's clock begins when it accepts, so the clock here begins before the test connects.
    let start = Instant::now();
    let mut silent = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    let silent_for = closed_after(&mut silent, start, false);
    assert!(silent_for >= first_line - EARLY && silent_for < Duration::from_secs(10), "closed after {silent_for:?}");
    let start = Instant::now();
    let mut trickling = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    trickling.write_all(b"{").expect("a byte");
    let trickled_for = closed_after(&mut trickling, start, true);
    assert!(trickled_for >= first_line - EARLY && trickled_for < Duration::from_secs(10), "closed after {trickled_for:?}");
    // A web page's HTTP is not a request: it is told so and closed, rather than held reading its headers.
    let mut http = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    http.set_read_timeout(Some(Duration::from_secs(5))).expect("a timeout");
    http.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nOrigin: http://evil.example\r\n\r\n").expect("written");
    let mut said = String::new();
    match http.read_to_string(&mut said) {
        Ok(_) => assert!(said.lines().count() == 1 && said.contains("not JSON"), "{said}"),
        Err(e) => assert!(!matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut), "held open: {e}"),
    }
}

#[test]
fn a_known_agent_may_wait_between_lines_but_a_line_it_has_begun_it_finishes_in_time() {
    // Short times, so that the test is short. The first line has room, since the agent must make it on a machine that may be busy; the
    // agent then waits longer than either limit, which a known agent may.
    let (first_line, stall) = (Duration::from_millis(1200), Duration::from_millis(700));
    let control = Control::start_with(0, None, quiet(), Limits { first_line, stall, ..Limits::default() }).expect("listens");
    let (port, token) = (control.entry.port, control.entry.token.clone());
    let mut session = Session::new();
    let agent = std::thread::spawn(move || {
        let mut a = Agent::connect(port);
        let first = a.ask(&token, json!({"op": "hello"}));
        std::thread::sleep(first_line + Duration::from_millis(400));
        let after_waiting = a.ask(&token, json!({"op": "hello"}));
        // A line begun and left, with no newline to end it (`say` ends its line, so it is not that).
        let start = Instant::now();
        let _ = a.writer.write_all(br#"{"token":"#);
        let ended = closed_after(&mut a.writer, start, false);
        (first, after_waiting, ended)
    });
    let (first, after_waiting, ended) = serve_until(&control, &mut session, agent);
    assert!(
        app_name(&first).is_some() && app_name(&after_waiting).is_some(),
        "an agent that only waits is answered: {first:?} {after_waiting:?}"
    );
    assert!(ended >= stall - EARLY && ended < Duration::from_secs(10), "a line begun and left was closed after {ended:?}");
}

#[test]
fn a_connection_that_has_not_said_the_token_is_held_to_a_shorter_first_line_than_an_agent_that_has() {
    let limits = Limits { first_max_line: 1024, max_line: 8192, ..Limits::default() };
    let control = Control::start_with(0, None, quiet(), limits).expect("listens");
    let (port, token) = (control.entry.port, control.entry.token.clone());
    let mut session = Session::new();
    let agent = std::thread::spawn(move || {
        let hello = json!({"token": token, "op": "hello"}).to_string();
        // A line of `n` bytes with its newline: the request, and spaces after it.
        let padded = |n: usize| format!("{hello}{}", " ".repeat(n - 1 - hello.len()));
        // The newline counts: 1023 bytes and it make the longest first line, which is read.
        let mut at = Agent::connect(port);
        at.say(&padded(1024));
        let at_limit = at.reply();
        // One byte more is too long for a first line, though what it asks is good: the connection ends, nothing is answered.
        let mut over = Agent::connect(port);
        over.say(&padded(1025));
        let past = over.reply();
        // An agent that has said a request with the token has the whole limit: a line of 5000 is read, and one past 8192 is not.
        let mut known = Agent::connect(port);
        let first = known.ask(&token, json!({"op": "hello"}));
        known.say(&padded(5000));
        let long = known.reply();
        known.say(&padded(8193));
        let too_long = known.reply();
        (at_limit, past, first, long, too_long)
    });
    let (at_limit, past, first, long, too_long) = serve_until(&control, &mut session, agent);
    assert_eq!(app_name(&at_limit), Some(json!("bimcraft")), "a first line of the limit is read");
    assert!(past.is_none(), "a first line past it closes the connection: {past:?}");
    assert_eq!((app_name(&first), app_name(&long)), (Some(json!("bimcraft")), Some(json!("bimcraft"))), "a known agent's line is longer");
    assert!(too_long.is_none(), "and has its limit: {too_long:?}");
    assert_eq!(Limits::default().first_max_line, 1 << 20, "a stranger's first line is held to a megabyte");
}

#[test]
fn only_a_few_agents_are_held_at_once_and_a_place_is_free_again_when_one_lets_go() {
    let control = Control::start(0, None, quiet()).expect("listens");
    let (port, token) = (control.entry.port, control.entry.token.clone());
    let live = || control.shared.live.load(Ordering::SeqCst);
    // Eight connections that say nothing hold the eight places; the ninth is closed at once.
    let held: Vec<TcpStream> = (0..MAX_CONNECTIONS).map(|_| TcpStream::connect(("127.0.0.1", port)).expect("connects")).collect();
    wait_for("the eight were never all taken", || live() == MAX_CONNECTIONS);
    let mut ninth = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    ninth.set_read_timeout(Some(Duration::from_secs(10))).expect("a timeout");
    let mut byte = [0u8; 1];
    let closed = match ninth.read(&mut byte) {
        Ok(n) => n == 0,
        Err(e) => !matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut),
    };
    assert!(closed, "closed on the ninth, not held");
    assert_eq!(live(), MAX_CONNECTIONS, "and the ninth took no place");
    // Let go of them: the places are free, and an agent is answered again.
    drop(held);
    wait_for("the places were never given back", || live() == 0);
    let mut session = Session::new();
    let agent = std::thread::spawn(move || Agent::connect(port).ask(&token, json!({"op": "hello"})));
    assert_eq!(app_name(&serve_until(&control, &mut session, agent)), Some(json!("bimcraft")));
}

#[test]
fn a_connection_thread_that_panics_still_gives_back_its_place_and_its_count() {
    // The first wake panics, in the thread that serves the agent, once the agent is counted: what the thread held must come back anyway,
    // and the window is told the agent has gone (the second wake, which does not panic).
    let calls = Arc::new(AtomicUsize::new(0));
    let wake: Waker = {
        let calls = Arc::clone(&calls);
        Arc::new(move || {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("a waker that fails");
            }
        })
    };
    let control = Control::start(0, None, wake).expect("listens");
    let (port, token) = (control.entry.port, control.entry.token.clone());
    let mut a = Agent::connect(port);
    a.say(&json!({"token": token, "op": "hello"}).to_string());
    wait_for("the place and the count were never given back", || {
        calls.load(Ordering::SeqCst) >= 2 && control.shared.live.load(Ordering::SeqCst) == 0 && control.agents() == 0
    });
    assert!(a.reply().is_none(), "and the agent was hung up on");
}

#[test]
fn only_this_machines_own_address_is_listened_on() {
    for addr in ["0.0.0.0:0", "192.168.1.20:0", "10.0.0.1:0", "[::]:0", "[2001:db8::1]:0"] {
        let refused = bind(addr.parse().expect("an address")).expect_err(addr);
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied, "{addr}");
    }
    for addr in ["127.0.0.1:0", "[::1]:0"] {
        // A machine with no IPv6 loopback may not bind the second: what must hold is that nothing else is let through.
        if let Ok(listener) = bind(addr.parse().expect("an address")) {
            assert!(listener.local_addr().expect("an address").ip().is_loopback(), "{addr}");
        }
    }
    // A control starts on that address only: a port that is taken there is an error, not a reason to listen somewhere else.
    let taken = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
    let port = taken.local_addr().expect("an address").port();
    assert!(Control::start(port, None, quiet()).is_err());
}

#[test]
fn a_port_in_use_leaves_the_bridge_file_alone_and_a_port_removes_only_its_own() {
    let file = scratch("busy").join("bridge.json");
    let first = Control::start(0, Some(file.clone()), quiet()).expect("listens");
    let written = std::fs::read_to_string(&file).expect("the file");
    assert!(Control::start(first.entry.port, Some(file.clone()), quiet()).is_err(), "bound already");
    assert_eq!(std::fs::read_to_string(&file).expect("the file"), written, "the one that listens keeps its file");
    // Another window has written it since: this one leaves it when it goes.
    let other = Entry { port: 1, token: "another".into() };
    bridge::write_entry(&file, &other).expect("written");
    drop(first);
    assert_eq!(bridge::read_entry(&file), Some(other));
    let _ = std::fs::remove_dir_all(file.parent().expect("a folder"));
}

#[test]
fn closing_the_port_hangs_up_on_its_agents_and_counts_them_while_they_stay() {
    let control = Control::start(0, None, quiet()).expect("listens");
    let (port, token) = (control.entry.port, control.entry.token.clone());
    let mut session = Session::new();
    let (said, heard) = std::sync::mpsc::channel();
    let agent = std::thread::spawn(move || {
        let mut a = Agent::connect(port);
        let hello = a.ask(&token, json!({"op": "hello"}));
        said.send(hello.is_some()).expect("the test is listening");
        // Nothing more is said: the next thing that comes is the end.
        a.reply()
    });
    let start = Instant::now();
    let hello = loop {
        answer(&control, &mut session);
        if let Ok(hello) = heard.try_recv() {
            break hello;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "the agent never heard");
        std::thread::sleep(Duration::from_millis(2));
    };
    assert!(hello && control.agents() == 1, "an agent that has said a request with the token is counted while it stays");
    drop(control);
    assert!(agent.join().expect("the agent's thread").is_none(), "hung up on");
}

#[test]
fn the_window_is_woken_for_a_request_and_for_an_agent_that_has_gone() {
    let woken = Arc::new(AtomicUsize::new(0));
    let wake: Waker = {
        let woken = Arc::clone(&woken);
        Arc::new(move || {
            woken.fetch_add(1, Ordering::SeqCst);
        })
    };
    let control = Control::start(0, None, wake).expect("listens");
    let (port, token) = (control.entry.port, control.entry.token.clone());
    let mut session = Session::new();
    let agent = std::thread::spawn(move || {
        let mut a = Agent::connect(port);
        a.ask(&token, json!({"op": "hello"})).map(|_| a)
    });
    let kept = serve_until(&control, &mut session, agent);
    assert!(kept.is_some() && woken.load(Ordering::SeqCst) >= 1, "a request wakes the window");
    let (before, start) = (woken.load(Ordering::SeqCst), Instant::now());
    drop(kept);
    while control.agents() > 0 || woken.load(Ordering::SeqCst) == before {
        assert!(start.elapsed() < Duration::from_secs(10), "the window was not told");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_flag_names_a_port_and_a_wrong_one_is_said() {
    let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
    assert_eq!(port_in(&args(&[])), Ok(None));
    assert_eq!(port_in(&args(&["house.bimc", "--sample"])), Ok(None));
    assert_eq!(port_in(&args(&["--control", "0"])), Ok(Some(0)), "0 is any port that is free");
    assert_eq!(port_in(&args(&["house.bimc", "--control", "5000", "--rev"])), Ok(Some(5000)));
    assert_eq!(port_in(&args(&["--control", "65535"])), Ok(Some(65535)));
    assert_eq!(port_in(&args(&["--control", "1", "--control", "2"])), Ok(Some(2)), "the last flag wins, as the entry's parser has it");
    assert!(port_in(&args(&["--control"])).is_err_and(|e| e.contains("needs a port")));
    for bad in ["65536", "-1", "http", "", "--sample", "80.5"] {
        let said = port_in(&args(&["--control", bad])).expect_err(bad);
        assert!(said.contains("is not a port"), "{bad}: {said}");
    }
    assert_eq!(Limits::default().max_line, MAX_LINE, "an agent is held to the bridge's own limit");
}
