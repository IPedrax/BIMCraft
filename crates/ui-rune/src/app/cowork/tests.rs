//! Co-Work through the app with no window, on this machine's address only: a host window and a guest window pumped by the test, a host on a
//! thread for the guest's commands (they wait for the host's answer), a guest on a thread for the host window's news. Nothing leaves
//! this machine, and discovery stays off.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bimcraft_core::cowork::{On, Presence};
use bimcraft_core::engine::Session;
use bimcraft_core::ids::Id;
use bimcraft_core::model::Element;
use bimcraft_cowork::Code;
use rune::TextEdit;
use serde_json::json;

use super::*;
use crate::project::{Source, load};

const WAIT: Duration = Duration::from_secs(30);

/// Seconds since the first test asked, never going back: a window's clock.
fn clock() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn walls(app: &App) -> Vec<Id> {
    app.session.model.elements.iter().filter_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).collect()
}

/// A window that hosts its project on this machine's address (port 0: any), as nobody's to find on the network.
fn hosting_app() -> App {
    let mut app = App::sample();
    app.cowork.prefs.addr = "127.0.0.1".into();
    app.cowork.prefs.port = 0;
    app.cowork.name = TextEdit::new("Ana");
    app.cowork_start_hosting().expect("hosts on this machine's address");
    app
}

/// What a host gives those who join: its code and where it listens.
fn address_of(app: &App) -> (String, String) {
    let Some(Live::Host(h)) = &app.cowork.live else { panic!("this window is no host") };
    (h.host().code().to_string(), format!("127.0.0.1:{}", h.host().port()))
}

/// A window that has typed what it joins, as the dialog's boxes hold it.
fn typed_guest(name: &str, code: &str, at: &str) -> App {
    let mut app = App::sample();
    app.cowork.name = TextEdit::new(name);
    app.cowork.code = TextEdit::new(code);
    app.cowork.address = TextEdit::new(at);
    app
}

/// Pumps one window, a few milliseconds apart, until `done`.
fn until(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !done(app) {
        assert!(start.elapsed() < WAIT, "gave up waiting: {what}");
        app.tick(clock());
        app.cowork_pump();
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// Pumps two windows together, as their session needs, until `done`.
fn until_both(a: &mut App, b: &mut App, what: &str, done: impl Fn(&App, &App) -> bool) {
    let start = Instant::now();
    while !done(a, b) {
        assert!(start.elapsed() < WAIT, "gave up waiting: {what}");
        let now = clock();
        a.tick(now);
        a.cowork_pump();
        b.tick(now);
        b.cowork_pump();
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// The sample house hosted on a thread of its own, pumped as a window would, until it is dropped.
struct ThreadHost {
    stop: std::sync::Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    addr: String,
    code: String,
}

impl ThreadHost {
    fn start() -> ThreadHost {
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let (ready, info) = channel();
        let flag = std::sync::Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let (mut session, _) = load(&Source::Sample);
            let config = HostConfig {
                addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
                version: VERSION.into(),
                name: "Ana".into(),
                project: "House".into(),
                discovery: None,
                timing: Timing::default(),
                wake: std::sync::Arc::new(|| {}),
            };
            let Ok(mut hosting) = Hosting::start(config, &mut session) else { return };
            let _ = ready.send((hosting.host().port(), hosting.host().code().to_string()));
            while !flag.load(Ordering::Relaxed) {
                hosting.pump(&mut session);
                std::thread::sleep(Duration::from_millis(3));
            }
            hosting.end(&mut session, "the test is over");
        });
        let (port, code) = info.recv_timeout(WAIT).expect("the host's thread is up");
        ThreadHost { stop, thread: Some(thread), addr: format!("127.0.0.1:{port}"), code }
    }
}

impl Drop for ThreadHost {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[test]
fn a_window_that_hosts_gives_a_code_and_a_guest_who_types_it_joins_and_has_the_hosts_project_read_only() {
    let mut host = hosting_app();
    let (code, at) = address_of(&host);
    assert_eq!(code.len(), 19, "sixteen letters in four groups: {code}");
    let mut guest = typed_guest("Bo", &code, &at);
    guest.cowork_join();
    assert!(guest.cowork.joining.is_some(), "{:?}", guest.cowork.error);
    until_both(&mut host, &mut guest, "the guest joins", |_, g| g.cowork_guest());
    assert_eq!(guest.session.read_only, Some(GUEST), "the host makes every change");
    assert_eq!(
        guest.session.model.elements.iter().count(),
        host.session.model.elements.iter().count(),
        "the host's project is the guest's"
    );
    assert!(host.message.as_deref().is_some_and(|m| m.contains("Bo joined")), "{:?}", host.message);
    assert!(guest.message.as_deref().is_some_and(|m| m.contains("Ana")), "{:?}", guest.message);
    let Some(Live::Host(h)) = &host.cowork.live else { panic!("the host's session") };
    assert_eq!(h.people().into_iter().map(|(_, n)| n).collect::<Vec<_>>(), ["Bo"]);
    assert_eq!(guest.cowork_title().as_deref(), Some("Ana's Co-Work"));
    assert_eq!(host.cowork_title().as_deref(), Some("Co-Work"));
}

#[test]
fn a_wrong_code_says_so_and_the_window_stays_as_it_was() {
    let host = hosting_app();
    let (_, at) = address_of(&host);
    let mut guest = typed_guest("Bo", "AAAA-AAAA-AAAA-AAAA", &at);
    let model = std::sync::Arc::clone(&guest.session.model);
    guest.cowork_join();
    let mut host = host;
    until_both(&mut host, &mut guest, "the answer", |_, g| g.cowork.joining.is_none() && g.cowork.error.is_some());
    assert!(!guest.cowork_guest() && std::sync::Arc::ptr_eq(&model, &guest.session.model) && guest.session.read_only.is_none());
    let mut nonsense = typed_guest("Bo", "not a code", &at);
    nonsense.cowork_join();
    assert!(nonsense.cowork.joining.is_none() && nonsense.cowork.error.is_some(), "no thread for what is no code");
    let mut nowhere = typed_guest("Bo", &address_of(&host).0, "");
    nowhere.cowork_join();
    assert!(
        nowhere.cowork.error.as_deref().is_some_and(|e| e.contains("No host")),
        "no address and nobody found: {:?}",
        nowhere.cowork.error
    );
}

#[test]
fn a_project_with_edits_is_not_put_aside_by_a_join() {
    let host = hosting_app();
    let (code, at) = address_of(&host);
    let mut guest = typed_guest("Bo", &code, &at);
    assert!(!guest.cowork_changed(), "the project as it came in");
    guest.run("wall", &json!({"points": [[20000, 0], [22000, 0]]}));
    assert!(guest.cowork_changed());
    guest.cowork_join();
    assert!(
        guest.cowork.joining.is_none() && guest.cowork.error.as_deref().is_some_and(|e| e.contains("changes")),
        "{:?}",
        guest.cowork.error
    );
}

#[test]
fn a_guests_commands_go_to_the_host_which_runs_them_as_the_guests_and_what_it_changed_comes_back() {
    let host = ThreadHost::start();
    let mut guest = typed_guest("Bo", &host.code, &host.addr);
    guest.cowork_join();
    until(&mut guest, "the join", App::cowork_guest);
    let before = walls(&guest).len();
    let made = guest.exec("wall", &json!({"points": [[20000, 0], [22000, 0]]})).expect("the host ran it");
    assert!(made["ids"][0].is_u64(), "{made}");
    assert_eq!(walls(&guest).len(), before + 1, "the answer came with what it changed");
    assert!(guest.undo(), "{:?}", guest.message);
    assert_eq!(walls(&guest).len(), before, "the guest's own undo, run on the host");
    assert!(guest.exec("no_such_command", &json!({})).is_err(), "the host's refusal is the guest's");
    guest.cowork_end();
    assert!(!guest.cowork_guest() && guest.session.read_only == Some(GUEST), "the project stays, read-only");
    let refused = guest.exec("wall", &json!({"points": [[20000, 0], [22000, 0]]})).expect_err("nothing changes it now");
    assert!(refused.contains("host"), "it says whose project it is: {refused}");
}

#[test]
fn the_host_window_hears_a_guest_that_edits_and_says_where_it_is_and_lights_what_it_changed() {
    let mut host = hosting_app();
    let (code, at) = address_of(&host);
    let wall = walls(&host)[0];
    let guid = host.session.model.elements.guid(wall).expect("a guid");
    let before = walls(&host).len();
    let (out, news) = channel();
    let guest = std::thread::spawn(move || {
        let addr: SocketAddr = at.parse().expect("an address");
        let code = Code::parse(&code).expect("a code");
        let (mut joined, model) = Joined::join(addr, &code, "Bo", std::sync::Arc::new(|| {})).expect("joins");
        let mut session = Session::new();
        session.reset(model, None);
        session.read_only = Some(GUEST);
        let made = joined.exec(&mut session, "wall", &json!({"points": [[20000, 0], [22000, 0]]}));
        joined.present(Presence { selection: vec![guid], view: Some(On { kind: "3d".into(), of: None }), ..Presence::default() });
        let _ = out.send(made.is_ok());
        for _ in 0..200 {
            joined.pump(&mut session);
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    until(&mut host, "the guest's wall", |h| walls(h).len() == before + 1);
    assert!(news.recv_timeout(WAIT).expect("the guest's answer"), "the host answered its command");
    assert!(host.cowork.flashes.iter().any(|(_, colour, ids)| *colour == 1 && !ids.is_empty()), "what Bo changed is lit in Bo's colour");
    until(&mut host, "Bo's presence", |h| {
        others_of(&h.cowork.live).is_some_and(|o| o.values().any(|o| o.name == "Bo" && o.presence.selection == [guid]))
    });
    let others = others_of(&host.cowork.live).expect("the people");
    assert!(others.values().any(|o| o.name == "Bo" && o.colour == 1), "Bo is the first guest: colour 1");
    until(&mut host, "the tint", |h| h.cowork.tinted.iter().any(|(id, _)| *id == wall));
    guest.join().expect("the guest's thread ends");
}

#[test]
fn someone_without_the_code_knocks_and_the_host_lets_them_in_once_the_digits_are_read() {
    let mut host = hosting_app();
    let (_, at) = address_of(&host);
    let mut guest = typed_guest("Bo", "", &at);
    guest.cowork_knock();
    assert!(guest.cowork.joining.is_some(), "{:?}", guest.cowork.error);
    until_both(&mut host, &mut guest, "the knock reaches the host", |h, _| !h.cowork.knocks.is_empty());
    assert!(host.cowork_knocking(), "a window of its own over what is open");
    let (_, name, digits) = host.cowork.knocks[0].clone();
    assert_eq!(name, "Bo");
    until_both(&mut host, &mut guest, "the digits reach the guest", |_, g| g.cowork.shown.is_some());
    assert_eq!(guest.cowork.shown.as_deref(), Some(digits.as_str()), "the same six digits on both screens");
    host.cowork_answer_knock(true);
    assert!(host.cowork.knocks.is_empty());
    until_both(&mut host, &mut guest, "the guest is let in", |_, g| g.cowork_guest());
    assert!(guest.cowork.shown.is_none() && guest.cowork.digits.is_none(), "the digits are done with");
}

#[test]
fn a_knock_turned_away_is_refused_and_a_host_that_takes_none_says_so() {
    let mut host = hosting_app();
    let (_, at) = address_of(&host);
    let mut turned = typed_guest("Cy", "", &at);
    turned.cowork_knock();
    until_both(&mut host, &mut turned, "the knock", |h, _| !h.cowork.knocks.is_empty());
    host.cowork_answer_knock(false);
    until_both(&mut host, &mut turned, "the refusal", |_, g| g.cowork.joining.is_none());
    assert!(!turned.cowork_guest() && turned.cowork.error.is_some(), "{:?}", turned.cowork.error);
    host.cowork_set_knocks(false);
    let mut shut = typed_guest("Di", "", &at);
    shut.cowork_knock();
    until_both(&mut host, &mut shut, "the answer", |_, g| g.cowork.joining.is_none());
    assert!(shut.cowork.error.is_some() && host.cowork.knocks.is_empty(), "a window that takes no knocks never shows one");
    let mut nothing = typed_guest("Ed", "", "");
    nothing.cowork_knock();
    assert!(nothing.cowork.error.as_deref().is_some_and(|e| e.contains("Pick a session")), "{:?}", nothing.cowork.error);
}

#[test]
fn a_host_that_kicks_ends_it_for_that_guest_and_ending_the_session_ends_it_for_the_rest() {
    let mut host = hosting_app();
    let (code, at) = address_of(&host);
    let mut guest = typed_guest("Bo", &code, &at);
    guest.cowork_join();
    until_both(&mut host, &mut guest, "the join", |_, g| g.cowork_guest());
    let peer = match &host.cowork.live {
        Some(Live::Host(h)) => h.people()[0].0,
        _ => panic!("the host"),
    };
    host.cowork_kick(peer);
    until_both(&mut host, &mut guest, "the guest is out", |_, g| !g.cowork_guest());
    assert!(guest.message.as_deref().is_some_and(|m| m.contains("asked you to leave")), "{:?}", guest.message);
    assert_eq!(guest.session.read_only, Some(GUEST), "the project stays, read-only");
    host.cowork_end();
    assert!(host.cowork.live.is_none() && host.session.author.is_none(), "the host's steps are nobody's again");
}

#[test]
fn a_host_that_opens_another_project_ends_the_session_and_a_guest_that_does_leaves_it() {
    let mut host = hosting_app();
    assert!(host.cowork.live.is_some());
    assert!(host.start_sample());
    assert!(host.cowork.live.is_none(), "the project its guests have is no longer its own");

    let theirs = ThreadHost::start();
    let mut guest = typed_guest("Bo", &theirs.code, &theirs.addr);
    guest.cowork_join();
    until(&mut guest, "the join", App::cowork_guest);
    assert!(guest.start_sample());
    assert!(!guest.cowork_guest() && guest.session.read_only.is_none(), "a project the user opened is theirs to change");
}

#[test]
fn where_this_window_is_is_what_it_says_and_the_pointer_is_kept_only_in_a_session() {
    let mut host = hosting_app();
    let wall = walls(&host)[0];
    host.select(vec![wall]);
    let level = host.level.expect("a level");
    let p = host.cowork_presence();
    assert_eq!(p.selection, vec![host.session.model.elements.guid(wall).expect("a guid")]);
    assert_eq!(p.view.as_ref().map(|v| v.kind.as_str()), Some("plan"));
    assert_eq!(p.zoom.map(|z| z.2 > 0.0), Some(true), "a plan says its zoom");
    assert!(p.camera.is_none() && p.cursor.is_none(), "no 3D camera on a plan, and no pointer before one moved");
    host.hover(200.0, 150.0);
    let p = host.cowork_presence();
    assert!(p.cursor.is_some() && host.cowork.pointer.is_some_and(|(k, _)| k == level), "the pointer, on the plan it is over");
    host.cowork_end();
    host.hover(210.0, 160.0);
    assert!(host.cowork.pointer.is_none(), "outside a session nothing is kept");
}

#[test]
fn a_guest_follows_the_view_the_host_shows() {
    let mut host = hosting_app();
    let (code, at) = address_of(&host);
    let mut guest = typed_guest("Bo", &code, &at);
    guest.cowork_join();
    until_both(&mut host, &mut guest, "the join", |_, g| g.cowork_guest());
    let section =
        host.session.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Section(_)).then_some(*id)).expect("a section");
    guest.cowork_toggle_follow(0);
    assert_eq!(guest.cowork.following, Some(0));
    host.open_view(ViewKind::Section(section));
    until_both(&mut host, &mut guest, "the guest follows", |_, g| g.view == ViewKind::Section(section));
    guest.cowork_toggle_follow(0);
    assert_eq!(guest.cowork.following, None, "a second press stops it");
}

#[test]
fn every_command_this_window_runs_goes_through_the_funnel() {
    fn walk(dir: &Path, stray: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if path.is_dir() {
                if name != "tests" {
                    walk(&path, stray);
                }
                continue;
            }
            let funnel = name == "cowork.rs" && path.ends_with("app/cowork.rs");
            if !name.ends_with(".rs") || name.ends_with("tests.rs") || name.ends_with("_tests.rs") || funnel {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            // Whitespace goes first, so a call split over lines (`self` / `.session` / `.execute(`) is seen too; comments go before that.
            let code: String =
                text.lines().map(|l| l.split("//").next().unwrap_or_default()).collect::<String>().split_whitespace().collect();
            for call in ["self.session.execute(", "self.session.transaction(", "self.session.script_atomic(", "self.session.script("] {
                if code.contains(call) {
                    stray.push(format!("{} has {call}", path.display()));
                }
            }
        }
    }
    let mut stray = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut stray);
    assert!(
        stray.is_empty(),
        "a command run by hand would never reach the host of a session: use App::exec, exec_batch or exec_script: {stray:?}"
    );
}

// The shared AI chat: the host's chat is everyone's, on a fake network and a typed key.

const KEY: &str = "sk-test-0123456789abcdef";

fn anthropic(content: serde_json::Value) -> String {
    json!({"type": "message", "role": "assistant", "content": content, "stop_reason": "end_turn",
        "usage": {"input_tokens": 10, "output_tokens": 5}})
    .to_string()
}

/// A window with a fake network for the assistant, no environment keys and the key typed (the host's, when it hosts).
fn with_key(mut app: App, net: bimcraft_assistant::testing::Fake) -> App {
    app.attach_assistant(std::sync::Arc::new(net));
    app.assistant.env = |_| None;
    app.assistant.key = TextEdit::new(KEY);
    app
}

#[test]
fn a_guests_message_runs_in_the_hosts_window_as_the_guests_on_the_hosts_key_and_the_chat_goes_out() {
    use bimcraft_assistant::testing::Fake;
    let wall = json!([{"type": "tool_use", "id": "t1", "name": "execute",
        "input": {"command": "wall", "params": {"points": [[30000, 0], [34000, 0]]}}}]);
    let tool = json!({"type": "message", "role": "assistant", "content": wall, "stop_reason": "tool_use",
        "usage": {"input_tokens": 10, "output_tokens": 5}});
    let net = Fake::default().reply(200, tool.to_string()).reply(200, anthropic(json!([{"type": "text", "text": "Drew the wall."}])));
    let mut host = with_key(hosting_app(), net);
    let (code, at) = address_of(&host);
    let before = walls(&host).len();
    let (out, news) = channel();
    let guest = std::thread::spawn(move || {
        let addr: SocketAddr = at.parse().expect("an address");
        let code = Code::parse(&code).expect("a code");
        let (mut joined, model) = Joined::join(addr, &code, "Bo", std::sync::Arc::new(|| {})).expect("joins");
        let mut session = Session::new();
        session.reset(model, None);
        assert!(joined.say("draw a wall", json!([])), "the host is there");
        let mut over = false;
        for _ in 0..1500 {
            for happened in joined.pump(&mut session) {
                if let bimcraft_cowork::live::Happened::Chat(state) = happened {
                    let said = crate::cowork::ai::shown(&state).expect("the chat as the host sends it");
                    over = !said.busy && said.log.iter().any(|l| matches!(l, bimcraft_assistant::Line::Says(w) if w.contains("Drew")));
                    let _ = out.send((said.on, over));
                }
            }
            if over {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    let start = Instant::now();
    while walls(&host).len() == before || host.assistant_busy() {
        assert!(start.elapsed() < WAIT, "the host's chat did not finish");
        host.tick(clock());
        host.cowork_pump();
        host.poll_assistant();
        host.cowork_chat_flush();
        std::thread::sleep(Duration::from_millis(3));
    }
    for _ in 0..50 {
        host.tick(clock());
        host.cowork_pump();
        host.cowork_chat_flush();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(host.session.history().last().is_some_and(|h| h.contains("Bo")), "the undo step is Bo's: {:?}", host.session.history());
    let mut ends = None;
    while let Ok(got) = news.recv_timeout(WAIT) {
        ends = Some(got.clone());
        if got.1 {
            break;
        }
    }
    let (on, over) = ends.expect("the guest heard of the chat");
    assert!(over, "the guest saw the reply");
    assert!(on.contains("Ana"), "the guest is told whose key it ran on: {on}");
    guest.join().expect("the guest's thread ends");
}

#[test]
fn a_guests_message_with_nobody_to_pay_for_it_is_refused_and_a_busy_chat_says_so() {
    let mut host = hosting_app();
    let r = host.cowork_chat_on_host(1, "Bo", "hello", Vec::new());
    assert!(r.is_err_and(|e| e.contains("network")), "a window started without the network has no chat");
    let mut keyless = with_key(hosting_app(), bimcraft_assistant::testing::Fake::default());
    keyless.assistant.key = TextEdit::new("");
    let refused = keyless.cowork_chat_on_host(1, "Bo", "hello", Vec::new()).expect_err("nobody has a key");
    assert!(refused.contains("Nobody"), "{refused}");
    assert!(keyless.cowork.ai.on.is_empty(), "nothing was started");
    let mut plain = App::sample();
    assert!(plain.cowork_chat_on_host(0, "Ana", "hi", Vec::new()).is_err(), "a window in no session hosts no chat");
}

#[test]
fn a_guests_key_is_asked_for_once_and_a_never_or_another_provider_is_refused() {
    let mut app = with_key(App::sample(), bimcraft_assistant::testing::Fake::default());
    let provider = app.assistant.provider.key().to_string();
    app.cowork_lend_for(7, false, &provider, "claude-x".into(), json!([]));
    assert!(app.cowork.ai.waiting.is_some(), "the first time it would pay for someone else's, its owner is asked");
    app.cowork_lend_answer(false);
    assert!(app.cowork.ai.waiting.is_none() && app.cowork.ai.lent == Some(false), "and the answer holds for the session");
    app.cowork_lend_for(8, false, &provider, "claude-x".into(), json!([]));
    assert!(app.cowork.ai.waiting.is_none(), "a no is not asked again");

    let mut never = with_key(App::sample(), bimcraft_assistant::testing::Fake::default());
    never.cowork.prefs.lending = crate::cowork::Lending::Never;
    never.cowork_lend_for(9, false, &provider, "claude-x".into(), json!([]));
    assert!(never.cowork.ai.waiting.is_none(), "Never is never asked");

    let mut other = with_key(App::sample(), bimcraft_assistant::testing::Fake::default());
    other.cowork_lend_for(10, false, "no-such-provider", "m".into(), json!([]));
    assert!(other.cowork.ai.waiting.is_none(), "a key for another provider is no key for this request");
    assert!(!other.cowork_lending(), "nobody is asked while there is no session");
}

#[test]
fn handing_the_session_over_hands_the_chat_over_too() {
    let mut host = with_key(hosting_app(), bimcraft_assistant::testing::Fake::default());
    let (code, at) = address_of(&host);
    let mut guest = with_key(typed_guest("Bo", &code, &at), bimcraft_assistant::testing::Fake::default());
    guest.cowork.prefs.addr = "127.0.0.1".into();
    guest.cowork.prefs.port = 0;
    guest.cowork_join();
    until_both(&mut host, &mut guest, "the join", |_, g| g.cowork_guest());
    if let Some(chat) = host.assistant.chat.as_mut() {
        chat.log.push(bimcraft_assistant::Line::You("remember this".into()));
    }
    let peer = match &host.cowork.live {
        Some(Live::Host(h)) => h.people()[0].0,
        _ => panic!("the host"),
    };
    host.cowork_make_host(peer);
    until_both(&mut host, &mut guest, "the guest hosts", |h, g| h.cowork.live.is_none() && matches!(g.cowork.live, Some(Live::Host(_))));
    let kept = guest
        .assistant
        .chat
        .as_ref()
        .is_some_and(|c| c.log.iter().any(|l| matches!(l, bimcraft_assistant::Line::You(w) if w == "remember this")));
    assert!(kept, "the new host goes on with the chat the old one had");
    assert!(guest.cowork.ai.shown.is_none(), "what it was shown as a guest is gone");
}

/// The window's sources outside the tests, each file's path from `src` and its code: comments and whitespace gone, so a call split over
/// lines is one.
fn source_code() -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.strip_prefix(root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            if path.is_dir() {
                if !name.ends_with("tests") {
                    walk(&path, root, out);
                }
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") && !name.ends_with("_tests.rs") {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let code: String =
                    text.lines().map(|l| l.split("//").next().unwrap_or_default()).collect::<String>().split_whitespace().collect();
                out.push((name, code));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out
}

#[test]
fn the_ways_around_the_funnel_are_the_two_the_hosts_pump_relays_and_no_other() {
    // A script's requests (PyAddins), the Assistant's tools and a connected agent's requests (`app/control.rs`) run on the window's own session
    // through the bridge, and not through `App::exec`: on a host a guest's pump sends what they changed, and a guest's own are refused on its
    // read-only copy, as egui's are. A new way of that kind has to be named here and answered for.
    let mut found = Vec::new();
    for (name, code) in source_code() {
        for call in ["bridge::run(", ".poll(&mutself.session,"] {
            found.extend(std::iter::repeat_n(format!("{name}: {call}"), code.matches(call).count()));
        }
    }
    found.sort();
    assert_eq!(
        found,
        ["app/assistant.rs: .poll(&mutself.session,", "app/control.rs: bridge::run(", "app/discipline.rs: bridge::run("],
        "a command run on the session by hand is never sent to the host of a session: use App::exec, or add it here with its reason"
    );
}

#[test]
fn what_the_host_changes_on_its_session_by_those_ways_reaches_its_guests_and_a_guests_own_are_refused() {
    use bimcraft_core::bridge::{self, Access, Request};
    let mut host = hosting_app();
    let (code, at) = address_of(&host);
    let mut guest = typed_guest("Bo", &code, &at);
    guest.cowork_join();
    until_both(&mut host, &mut guest, "the join", |_, g| g.cowork_guest());
    let before = walls(&guest).len();
    let draw = Request::Execute { command: "wall".into(), params: json!({"points": [[20000, 0], [22000, 0]]}), read_only: false };
    bridge::run(&mut host.session, &draw, Access::Edit).expect("the host's session takes it, as a script or the assistant makes it");
    until_both(&mut host, &mut guest, "the delta", |_, g| walls(g).len() == before + 1);
    let refused = bridge::run(&mut guest.session, &draw, Access::Edit).expect_err("the guest's copy is the host's");
    assert!(refused.contains("host"), "{refused}");
    assert_eq!(walls(&guest).len(), before + 1, "and nothing was made of it");
}
