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
