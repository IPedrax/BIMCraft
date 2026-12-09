//! Co-Work (COWORK-PLAN.md): the interface changes the project only through `BimApp::exec` and `exec_batch`, so that a guest's
//! commands go to the host instead of to a copy that would drift from it; and the window hosting a session and joining one, each
//! against the other side run with no window, as `bimcraft_cowork::live` runs it.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use bimcraft_core::model::Model;
use bimcraft_cowork::live::{Happened, Hosting, Joined, VERSION};
use bimcraft_cowork::{Code, HostConfig, Timing};
use serde_json::json;

use super::*;
use crate::cowork::{GUEST, Live, Prefs};

/// The interface's own sources, outside the tests: each file's path from `src` and its text.
fn sources() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if name == "tests" || name == "tests.rs" {
                continue;
            }
            if path.is_dir() {
                walk(&path, root, out);
            } else if name.ends_with(".rs") {
                out.push((name, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out
}

#[test]
fn the_interface_changes_the_project_only_through_exec() {
    let files = sources();
    assert!(files.len() > 50, "the sources were found: {}", files.len());
    let mut found = Vec::new();
    for (name, text) in &files {
        // A file's own tests, at its end, drive the session as a test does.
        let text = text.split("#[cfg(test)]\nmod tests {").next().unwrap_or(text);
        // Joined, so a call split over lines (`self.session` and then `.transaction(`) is still one.
        let joined: String = text.split_whitespace().collect();
        for call in ["self.session.execute(", "self.session.transaction(", "self.session.script(", "self.session.script_atomic("] {
            found.extend(std::iter::repeat_n(format!("{name}: {call}"), joined.matches(call).count()));
        }
    }
    // The funnel itself, and the sample house, which replaces the project (never a host's to run).
    let funnel = [
        "lib.rs: self.session.execute(",
        "lib.rs: self.session.transaction(",
        "lib.rs: self.session.script_atomic(",
        "lib.rs: self.session.script_atomic(",
    ];
    for f in funnel {
        let at = found.iter().position(|x| x == f).unwrap_or_else(|| panic!("the funnel is there: {f}"));
        found.remove(at);
    }
    assert_eq!(found, Vec::<String>::new(), "call BimApp::exec or exec_batch instead");
}

fn quick() -> Timing {
    Timing {
        ping: Duration::from_millis(100),
        silence: Duration::from_secs(3),
        handshake: Duration::from_secs(3),
        lockout: Duration::from_millis(500),
        frame: bimcraft_cowork::MAX_FRAME,
    }
}

/// A window that hosts as Ana, on this machine's address, out of sight of the network.
fn host_window() -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    h.state_mut().cowork_prefs =
        Prefs { name: "Ana".into(), addr: "127.0.0.1".into(), port: 0, visible: false, edit: true, ..Prefs::default() };
    shortcut(&mut h, "CW");
    press(&mut h, "Start Co-Work");
    h
}

fn hosted(h: &Harness<BimApp>) -> (SocketAddr, Code) {
    match &h.state().cowork {
        Some(Live::Host(hosting)) => (SocketAddr::from((Ipv4Addr::LOCALHOST, hosting.host().port())), hosting.host().code().clone()),
        _ => panic!("the window hosts"),
    }
}

/// Runs the window's frames until `done` holds, or fails.
fn frames_until(h: &mut Harness<BimApp>, done: impl Fn(&Harness<BimApp>) -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !done(h) {
        assert!(Instant::now() < until, "the window never got there: {:?}", h.state().status);
        h.step();
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn wall_count(m: &Model) -> usize {
    m.elements.values().filter(|e| e.category() == "wall").count()
}

#[test]
fn co_work_opens_from_its_shortcut_and_the_collaborate_tab_in_both_profiles() {
    for mut h in [app(BOX), bimcraft(BOX)] {
        shortcut(&mut h, "CW");
        assert!(h.state().cowork_dialog.is_some());
        h.get_by_label("Start Co-Work");
        h.get_by_label("Join");
        h.state_mut().cowork_dialog = None;
        h.run();
    }
    let mut h = app(BOX);
    press(&mut h, "Collaborate");
    press(&mut h, "Co-Work");
    assert!(h.state().cowork_dialog.is_some());
}

#[test]
fn a_window_hosts_and_a_guest_edits_its_project_even_with_no_frame_drawn() {
    let mut h = host_window();
    let (addr, code) = hosted(&h);
    assert_eq!(h.state().session.author.as_deref(), Some("Ana"), "the host's steps are Ana's");
    assert!(h.state().title.contains("Co-Work"), "{}", h.state().title);
    h.get_by_label(&code.to_string());
    // It says where it listens: here, this machine's own address.
    assert!(h.query_by_label_contains("Address: 127.0.0.1, port").is_some());
    let n = wall_count(&h.state().session.model);
    // Bo, with no window, joins and draws a wall while the host's window runs its frames.
    let (ready, go) = (channel(), channel::<()>());
    let bo = std::thread::spawn(move || {
        let (mut bo, model) = Joined::join(addr, &code, "Bo", Arc::new(|| {})).unwrap();
        let mut copy = bimcraft_core::engine::Session::new();
        copy.adopt(model);
        copy.read_only = Some("a guest's copy");
        bo.exec(&mut copy, "wall", &json!({"points": [[0, 9000], [5000, 9000]]})).unwrap();
        while !bo.settled() {
            bo.pump(&mut copy);
            std::thread::sleep(Duration::from_millis(3));
        }
        ready.0.send(wall_count(&copy.model)).unwrap();
        // Then once more, while the window draws nothing: `pump` alone, as `logic` runs it for a minimised window.
        go.1.recv().unwrap();
        bo.exec(&mut copy, "wall", &json!({"points": [[0, 12000], [5000, 12000]]})).unwrap();
        while !bo.settled() {
            bo.pump(&mut copy);
            std::thread::sleep(Duration::from_millis(3));
        }
        wall_count(&copy.model)
    });
    let seen = loop {
        h.step();
        if let Ok(n) = ready.1.try_recv() {
            break n;
        }
        std::thread::sleep(Duration::from_millis(3));
    };
    assert_eq!((seen, wall_count(&h.state().session.model)), (n + 1, n + 1));
    assert_eq!(h.state().session.steps(false)[0].by.as_deref(), Some("Bo"));
    assert!(h.state().status.text.contains("Bo joined"), "{:?}", h.state().status);
    go.0.send(()).unwrap();
    let ctx = h.ctx.clone();
    while !bo.is_finished() {
        h.state_mut().pump(&ctx);
        std::thread::sleep(Duration::from_millis(3));
    }
    assert_eq!(bo.join().unwrap(), n + 2);
    assert_eq!(wall_count(&h.state().session.model), n + 2);
    // The host's own undo is its own: Bo's walls stay.
    h.state_mut().exec("wall", &json!({"points": [[0, 15000], [5000, 15000]]})).unwrap();
    h.state_mut().exec("undo", &json!({})).unwrap();
    assert_eq!(wall_count(&h.state().session.model), n + 2);
}

#[test]
fn a_window_that_opens_another_project_ends_the_session_it_hosts() {
    let mut h = host_window();
    let (addr, code) = hosted(&h);
    let bo = std::thread::spawn(move || {
        let (mut bo, model) = Joined::join(addr, &code, "Bo", Arc::new(|| {})).unwrap();
        let mut copy = bimcraft_core::engine::Session::new();
        copy.adopt(model);
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(Happened::Over(why)) = bo.pump(&mut copy).pop() {
                return why;
            }
            assert!(Instant::now() < until, "the session never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    frames_until(&mut h, |h| h.state().status.text.contains("Bo joined"));
    h.state_mut().session.reset(Model::new("Other"), None);
    frames_until(&mut h, |_| bo.is_finished());
    let why = bo.join().unwrap();
    assert!(why.contains("Ana opened another project"), "{why}");
    assert!(h.state().cowork.is_none());
    assert_eq!(h.state().session.author, None);
}

#[test]
fn a_window_joins_a_session_edits_through_the_host_and_keeps_a_read_only_copy_when_it_ends() {
    // Ana hosts with no window, on a thread of her own.
    let (info, stop) = (channel(), channel::<&'static str>());
    let ana = std::thread::spawn(move || {
        let mut s = bimcraft_core::engine::Session::new();
        s.script(BOX).unwrap();
        let config = HostConfig {
            addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            version: VERSION.into(),
            name: "Ana".into(),
            project: "Box".into(),
            discovery: None,
            timing: quick(),
            wake: Arc::new(|| {}),
        };
        let mut hosting = Hosting::start(config, &mut s).unwrap();
        info.0.send((hosting.host().port(), hosting.host().code().clone())).unwrap();
        loop {
            hosting.pump(&mut s);
            if let Ok(why) = stop.1.try_recv() {
                hosting.end(&mut s, why);
                return s;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    });
    let (port, code) = info.1.recv().unwrap();
    let mut h = app(r#"wall {"points": [[0,0],[3000,0]]}"#);
    h.state_mut().cowork_prefs.name = "Bo".into();
    // A project with unsaved changes isn't replaced by joining.
    shortcut(&mut h, "CW");
    {
        let d = h.state_mut().cowork_dialog.as_mut().unwrap();
        (d.code, d.address) = (code.to_string().to_lowercase(), format!("127.0.0.1:{port}"));
    }
    h.state_mut().exec("wall", &json!({"points": [[0, 3000], [3000, 3000]]})).unwrap();
    h.run();
    press(&mut h, "Join");
    let error = h.state().cowork_dialog.as_ref().and_then(|d| d.error.clone()).unwrap_or_default();
    assert!(error.contains("Save"), "{error}");
    assert!(!h.state().guest());
    // Saved, it joins.
    h.state_mut().session.mark_saved();
    press(&mut h, "Join");
    frames_until(&mut h, |h| h.state().guest());
    // The title follows on the next frame.
    h.run();
    assert!(h.state().title.contains("Ana's Co-Work"), "{}", h.state().title);
    assert_eq!(h.state().session.read_only, Some(GUEST));
    let n = wall_count(&h.state().session.model);
    assert_eq!(n, 4, "the host's project, not the window's own");
    // An edit goes to Ana; what only reads runs here; the copy alone can't change.
    h.state_mut().exec("wall", &json!({"points": [[0, 9000], [5000, 9000]]})).unwrap();
    assert_eq!(wall_count(&h.state().session.model), n + 1);
    assert!(h.state_mut().exec("inspect", &json!({})).is_ok());
    assert!(h.state_mut().session.execute("wall", &json!({"points": [[0, 12000], [5000, 12000]]})).is_err());
    assert!(h.state_mut().exec("new", &json!({})).unwrap_err().contains("leave"));
    // Ana ends it: the window says so and keeps the project, read-only.
    stop.0.send("Ana ended the session").unwrap();
    let hosted = ana.join().unwrap();
    assert_eq!(wall_count(&hosted.model), n + 1);
    frames_until(&mut h, |h| !h.state().guest());
    assert!(h.state().status.text.contains("Ana ended the session"), "{:?}", h.state().status);
    assert_eq!(h.state().session.read_only, Some(GUEST));
    // A project of the user's own is theirs to change.
    h.state_mut().session.reset(Model::new("Mine"), None);
    h.run();
    assert_eq!(h.state().session.read_only, None);
}

#[test]
fn a_join_address_is_read_at_once_and_a_name_is_looked_up_on_the_join_thread() {
    let code = Code::new().unwrap();
    let here = |typed: &str| super::super::cowork::tests_address(typed, &code);
    assert_eq!(here("192.168.1.20").unwrap(), Some(SocketAddr::from(([192, 168, 1, 20], bimcraft_cowork::PORT))));
    assert_eq!(here(" 10.0.0.5:5000 ").unwrap(), Some(SocketAddr::from(([10, 0, 0, 5], 5000))));
    assert_eq!(here("[::1]:41730").unwrap().map(|a| a.port()), Some(41730));
    assert_eq!(here("ana-laptop.local").unwrap(), None, "a name waits for the thread");
    assert!(here("").unwrap_err().contains("address"), "no host on this network has the code");
}

/// What Co-Work looks like, for a person to look at: `BIMCRAFT_COWORK_DUMP=<folder>` writes the Join dialog, the hosting one
/// and Settings > Co-Work, light and dark.
#[test]
fn co_work_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_COWORK_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (dark, look) in [(false, "light"), (true, "dark")] {
        let save = |h: &mut Harness<BimApp>, name: &str| {
            if dark {
                h.ctx.set_theme(egui::Theme::Dark);
            }
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("cowork-{name}-{look}.png"))).unwrap();
        };
        let mut h = app(BOX);
        shortcut(&mut h, "CW");
        h.state_mut().cowork_dialog.as_mut().unwrap().code = "7KQ2-M9XD-4TPA-R3HC".into();
        save(&mut h, "join");
        let mut h = host_window();
        save(&mut h, "host");
        let mut h = bimcraft(BOX);
        h.state_mut().settings_page = Some(crate::settings::Page::Cowork);
        save(&mut h, "settings");
        // Bo in the session: his pointer and his selection on the plan, his badge on the bar.
        let mut h = host_window();
        h.state_mut().cowork_dialog = None;
        let key = level(&h, "Level 1");
        let wall = ids(&h, "wall")[0];
        let (plan, guid) = (h.state().session.model.elements.guid(key), h.state().session.model.elements.guid(wall).unwrap());
        let (_, tx, thread) = bo_at(&mut h, move |_| bimcraft_core::cowork::Presence {
            view: Some(bimcraft_core::cowork::On { kind: "plan".into(), of: plan }),
            cursor: Some(P2(4000.0, 3000.0)),
            selection: vec![guid],
            ..Default::default()
        });
        save(&mut h, "presence");
        drop(tx);
        thread.join().unwrap();
    }
}

/// Bo, with no window, in `h`'s session: joins, says where he is (`p`, made from his copy of the project), and stays until the
/// sender is dropped. His number in the session comes back.
fn bo_at(
    h: &mut Harness<'static, BimApp>,
    p: impl FnOnce(&Model) -> bimcraft_core::cowork::Presence + Send + 'static,
) -> (u32, std::sync::mpsc::Sender<Option<Value>>, std::thread::JoinHandle<()>) {
    let (addr, code) = hosted(h);
    let (tx, rx) = channel::<Option<Value>>();
    let bo = std::thread::spawn(move || {
        let (mut bo, model) = Joined::join(addr, &code, "Bo", Arc::new(|| {})).unwrap();
        let mut copy = bimcraft_core::engine::Session::new();
        let p = p(&model);
        copy.adopt(model);
        bo.present(p);
        loop {
            match rx.recv_timeout(Duration::from_millis(5)) {
                // A wall to draw, as Bo.
                Ok(Some(params)) => drop(bo.exec(&mut copy, "wall", &params)),
                Ok(None) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                Err(_) => drop(bo.pump(&mut copy)),
            }
        }
    });
    frames_until(h, |h| crate::cowork::others_of(&h.state().cowork).is_some_and(|o| o.values().any(|o| o.presence != Default::default())));
    let id = *crate::cowork::others_of(&h.state().cowork).unwrap().keys().next().unwrap();
    (id, tx, bo)
}

fn level(h: &Harness<BimApp>, name: &str) -> Id {
    h.state().session.model.levels().into_iter().find(|(_, l)| l.name == name).map(|(id, _)| id).unwrap()
}

#[test]
fn the_others_show_on_the_plan_they_are_on_in_their_colours_and_in_properties() {
    let mut h = host_window();
    h.state_mut().cowork_dialog = None;
    let key = level(&h, "Level 1");
    let wall = ids(&h, "wall")[0];
    let (plan, wall_guid) = (h.state().session.model.elements.guid(key), h.state().session.model.elements.guid(wall).unwrap());
    let (bo, tx, thread) = bo_at(&mut h, move |_| bimcraft_core::cowork::Presence {
        view: Some(bimcraft_core::cowork::On { kind: "plan".into(), of: plan }),
        cursor: Some(P2(2000.0, 3000.0)),
        selection: vec![wall_guid],
        ..Default::default()
    });
    let marks = |h: &Harness<BimApp>, kind: &str| {
        let s = h.state();
        let here = bimcraft_core::cowork::On { kind: kind.into(), of: plan };
        crate::cowork::marks(crate::cowork::others_of(&s.cowork).unwrap(), &s.session.model, &here, &s.cowork_seen)
    };
    let on_plan = marks(&h, "plan");
    assert_eq!(on_plan.pointers, vec![("Bo".to_string(), 1, P2(2000.0, 3000.0))], "his pointer, in his colour");
    assert_eq!(on_plan.lit.get(&wall), Some(&1), "his selection, in his colour");
    assert!(marks(&h, "ceiling").pointers.is_empty(), "his pointer is on another view");
    // Selected here too: Properties says he has it.
    h.state_mut().selection = vec![wall];
    h.run();
    assert!(h.query_by_label("Bo has this selected").is_some());
    // What he draws lights in his colour for a moment, selected or not.
    let before = ids(&h, "wall");
    tx.send(Some(json!({"points": [[0, 9000], [5000, 9000]]}))).unwrap();
    frames_until(&mut h, |h| ids(h, "wall").len() > before.len());
    let made = *ids(&h, "wall").iter().find(|id| !before.contains(id)).unwrap();
    frames_until(&mut h, |h| marks(h, "plan").lit.get(&made) == Some(&1));
    // It is his for the moment: Properties says so over it, and the host's own edit of it is refused, naming him.
    h.state_mut().selection = vec![made];
    frames_until(&mut h, |h| h.query_by_label("Bo is editing this: it is theirs for the moment").is_some());
    let e = h.state_mut().exec("move", &json!({"ids": [made], "by": [0, 500]})).unwrap_err();
    assert!(e.contains("Bo is editing"), "{e}");
    // The window's own badge for him on the view control bar.
    assert!(h.query_by_label("Bo").is_some());
    let _ = bo;
    drop(tx);
    thread.join().unwrap();
}

#[test]
fn following_someone_shows_their_view_until_you_move_it_yourself() {
    let mut h = host_window();
    h.state_mut().cowork_dialog = None;
    let up = level(&h, "Level 2");
    let plan = h.state().session.model.elements.guid(up);
    let (bo, tx, thread) = bo_at(&mut h, move |_| bimcraft_core::cowork::Presence {
        view: Some(bimcraft_core::cowork::On { kind: "plan".into(), of: plan }),
        zoom: Some((1000.0, 500.0, 0.2)),
        ..Default::default()
    });
    // As the other tests click the view control bar, which floats over the view.
    h.get_by_label("Bo").click_accesskit();
    h.run();
    assert_eq!(h.state().cowork_seen.following, Some(bo));
    frames_until(&mut h, |h| h.state().sheet == Sheet::Plan(up));
    let v = h.state().canvas.view(up).unwrap();
    assert_eq!((v.cx, v.cy, v.scale), (1000.0, 500.0, 0.2), "his zoom");
    // Moving the view stops it.
    h.state_mut().canvas.set_view(up, 0.0, 0.0, 0.1);
    frames_until(&mut h, |h| h.state().cowork_seen.following.is_none());
    assert!(h.state().status.text.contains("stopped following Bo"), "{:?}", h.state().status);
    drop(tx);
    thread.join().unwrap();
}

#[test]
fn a_window_says_where_it_is_and_a_3d_view_boxes_what_the_others_selected() {
    let mut h = host_window();
    h.state_mut().cowork_dialog = None;
    let wall = ids(&h, "wall")[0];
    let guid = h.state().session.model.elements.guid(wall).unwrap();
    let camera = bimcraft_core::view3d::Camera {
        azimuth: 225.0,
        elevation: 30.0,
        scale: 0.05,
        target: [4000.0, 3000.0, 1500.0],
        width: 800,
        height: 600,
        lens: Some(35.0),
    };
    let (_, tx, thread) = bo_at(&mut h, move |_| bimcraft_core::cowork::Presence {
        view: Some(bimcraft_core::cowork::On { kind: "3d".into(), of: None }),
        camera: Some(bimcraft_core::cowork::Look::of(&camera)),
        selection: vec![guid],
        ..Default::default()
    });
    // The host's own presence: its plan and its selection.
    h.state_mut().selection = vec![wall];
    h.run();
    let mine = h.state().my_presence();
    assert_eq!(mine.view.as_ref().map(|v| v.kind.as_str()), Some("plan"));
    assert_eq!(mine.selection, vec![guid]);
    assert!(mine.zoom.is_some() && mine.camera.is_none());
    // In 3D, Bo's selection is boxed in his colour.
    shortcut(&mut h, "3D");
    frames_until(&mut h, |h| h.state().cowork_seen.boxes.is_some());
    let (_, _, boxes) = h.state().cowork_seen.boxes.clone().unwrap();
    assert_eq!(boxes.len(), 1, "his one wall");
    assert_eq!(boxes[0].0, 1, "in his colour");
    assert!(h.state().my_presence().camera.is_some(), "the camera goes with a 3D view");
    drop(tx);
    thread.join().unwrap();
}

const KEY: &str = "sk-test-0123456789abcdef";

/// A provider's answer as Anthropic writes it.
fn anthropic(content: serde_json::Value, stop: &str) -> String {
    json!({"type": "message", "role": "assistant", "content": content, "stop_reason": stop}).to_string()
}

/// The window's assistant on a fake network, with `key` (none: no key) and no environment's.
fn with_assistant(h: &mut Harness<BimApp>, net: bimcraft_assistant::testing::Fake, key: &str) -> Arc<bimcraft_assistant::testing::Fake> {
    let net = Arc::new(net);
    let a = &mut h.state_mut().assistant;
    a.attach(net.clone());
    a.env = |_| None;
    a.key = crate::assistant::Secret(key.into());
    net
}

#[test]
fn a_guests_message_runs_in_the_hosts_chat_as_the_guests_on_the_hosts_key() {
    let mut h = host_window();
    let wall = json!({"command": "wall", "params": {"points": [[0, 9000], [5000, 9000]]}});
    let net = bimcraft_assistant::testing::Fake::default()
        .reply(200, anthropic(json!([{"type": "tool_use", "id": "t1", "name": "execute", "input": wall}]), "tool_use"))
        .reply(200, anthropic(json!([{"type": "text", "text": "Drew the wall."}]), "end_turn"));
    let net = with_assistant(&mut h, net, KEY);
    let (addr, code) = hosted(&h);
    let n = wall_count(&h.state().session.model);
    // Bo has no key: he is lent the host's, and sees the chat as the host's window sends it.
    let bo = std::thread::spawn(move || {
        let (mut bo, model) = Joined::join(addr, &code, "Bo", Arc::new(|| {})).unwrap();
        let mut copy = bimcraft_core::engine::Session::new();
        copy.adopt(model);
        bo.say("draw a wall", json!([]));
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            for said in bo.pump(&mut copy) {
                if let Happened::Chat(state) = said
                    && state["log"].to_string().contains("Drew the wall.")
                {
                    return state;
                }
            }
            assert!(Instant::now() < until, "Bo never saw the answer");
            std::thread::sleep(Duration::from_millis(3));
        }
    });
    frames_until(&mut h, |_| bo.is_finished());
    let state = bo.join().unwrap();
    assert!(state["on"].as_str().unwrap().contains("on Ana's key"), "{state}");
    assert_eq!(state["log"][0], json!({"t": "you", "text": "draw a wall"}));
    assert_eq!(net.seen().len(), 2, "the host's key made both requests");
    assert_eq!(wall_count(&h.state().session.model), n + 1);
    let top = h.state().session.steps(false)[0];
    assert_eq!((top.label.as_str(), top.by.as_deref()), ("Assistant (Bo): draw a wall", Some("Bo")), "Bo's to undo");
}

#[test]
fn a_guests_window_lends_its_key_once_its_owner_says_yes_and_the_key_stays_there() {
    let ((info, info_rx), (got, got_rx)) = (channel(), channel());
    // Ana hosts with no window and no key: Bo's window lends his, for a message of someone else's.
    let ana = std::thread::spawn(move || {
        let mut s = bimcraft_core::engine::Session::new();
        s.script(BOX).unwrap();
        let config = HostConfig {
            addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            version: VERSION.into(),
            name: "Ana".into(),
            project: "Box".into(),
            discovery: None,
            timing: Timing::default(),
            wake: Arc::new(|| {}),
        };
        let mut hosting = Hosting::start(config, &mut s).unwrap();
        info.send((hosting.host().port(), hosting.host().code().clone())).unwrap();
        let mut asking = None;
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            hosting.pump(&mut s);
            if asking.is_none()
                && let Some((&id, k)) = hosting.keys().iter().next()
            {
                assert!(k.lends, "Bo said Ask: he lends until he says no");
                let (lend, provider, model) = (hosting.lend(id, false), k.provider.clone(), k.model.clone());
                asking =
                    Some(std::thread::spawn(move || lend.ask(&provider, &model, json!([{"t": "user", "text": "hello", "files": []}]))));
            }
            if asking.as_ref().is_some_and(std::thread::JoinHandle::is_finished) || Instant::now() > until {
                let _ = got.send(asking.take().map(|a| a.join().unwrap()));
                hosting.end(&mut s, "done");
                return;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    });
    let (port, code) = info_rx.recv().unwrap();
    let mut h = app("");
    h.state_mut().cowork_prefs.name = "Bo".into();
    let said = json!({"type": "message", "role": "assistant", "content": [{"type": "text", "text": "Hi from Bo's key."}],
        "stop_reason": "end_turn", "usage": {"input_tokens": 12, "output_tokens": 3}});
    let net = bimcraft_assistant::testing::Fake::default().reply(200, said.to_string());
    let net = with_assistant(&mut h, net, KEY);
    shortcut(&mut h, "CW");
    {
        let d = h.state_mut().cowork_dialog.as_mut().unwrap();
        (d.code, d.address) = (code.to_string(), format!("127.0.0.1:{port}"));
    }
    h.run();
    press(&mut h, "Join");
    frames_until(&mut h, |h| h.state().guest());
    h.state_mut().cowork_dialog = None;
    // Asked once, before his key pays for someone else's message.
    frames_until(&mut h, |h| h.state().cowork_ai.waiting.is_some());
    h.run();
    assert!(net.seen().is_empty(), "nothing is sent before he says yes");
    press(&mut h, "Lend it");
    let reply = loop {
        h.step();
        if let Ok(r) = got_rx.try_recv() {
            break r;
        }
        std::thread::sleep(Duration::from_millis(3));
    };
    ana.join().unwrap();
    assert_eq!(reply.unwrap().unwrap()["text"], "Hi from Bo's key.");
    let sent = net.seen();
    assert_eq!(sent.len(), 1, "his window made the request");
    assert!(sent[0].body.contains("hello") && sent[0].headers.iter().any(|(_, v)| v.contains(KEY)), "the conversation, on his key");
    assert!(!h.state().assistant.usage.is_empty(), "the tokens count where the key is");
}

#[test]
fn a_refused_undo_lights_what_the_other_changed_in_their_colour() {
    let mut h = host_window();
    let (addr, code) = hosted(&h);
    let w = h.state().session.model.next_id;
    // Ana's wall is hers only while she edits it: here, not past her edit.
    if let Some(Live::Host(hosting)) = &mut h.state_mut().cowork {
        hosting.let_go = Duration::ZERO;
    }
    h.state_mut().exec("wall", &json!({"points": [[0, 9000], [5000, 9000]]})).unwrap();
    h.step();
    // Bo moves Ana's wall, with no window, and stays in: once he has left, his colour goes with him.
    let ((moved_tx, moved), (stay, stop)) = (channel::<()>(), channel::<()>());
    let bo = std::thread::spawn(move || {
        let (mut bo, model) = Joined::join(addr, &code, "Bo", Arc::new(|| {})).unwrap();
        let mut copy = bimcraft_core::engine::Session::new();
        copy.adopt(model);
        bo.exec(&mut copy, "move", &json!({"ids": [w], "by": [0, 500]})).unwrap();
        while !bo.settled() {
            bo.pump(&mut copy);
            std::thread::sleep(Duration::from_millis(3));
        }
        let _ = moved_tx.send(());
        let _ = stop.recv();
    });
    frames_until(&mut h, |_| moved.try_recv().is_ok());
    // Ana's undo is refused, says who, and lights the wall in Bo's colour.
    let e = h.state_mut().exec("undo", &json!({})).unwrap_err();
    assert!(e.contains("Bo changed"), "{e}");
    // Bo is the first guest: colour 1, the host's being 0.
    assert!(h.state().cowork_seen.flashes.iter().any(|(_, colour, ids)| *colour == 1 && ids == &vec![w]), "{e}");
    drop(stay);
    bo.join().unwrap();
}

#[test]
fn a_host_with_guests_in_is_asked_before_the_window_closes() {
    let mut h = host_window();
    let (addr, code) = hosted(&h);
    let (go, stop) = channel::<()>();
    let bo = std::thread::spawn(move || {
        let (_bo, _) = Joined::join(addr, &code, "Bo", Arc::new(|| {})).unwrap();
        let _ = stop.recv();
    });
    frames_until(&mut h, |h| matches!(&h.state().cowork, Some(Live::Host(x)) if !x.people().is_empty()));
    let close = |h: &mut Harness<BimApp>| {
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        h.step();
        h.output().viewport_output.get(&egui::ViewportId::ROOT).is_some_and(|v| v.commands.contains(&egui::ViewportCommand::CancelClose))
    };
    assert!(close(&mut h), "held");
    h.run();
    h.get_by_label_contains("Bo are in your Co-Work session");
    h.get_by_label("Cancel").click_accesskit();
    h.run();
    let cancels: Vec<_> = h.get_all_by_label("Cancel").map(|n| (n.rect(), n.accesskit_node().is_hidden())).collect();
    eprintln!(
        "COWORK after Cancel: quit={:?} asked={} nodes={cancels:?}",
        h.state().cowork_quit,
        h.query_by_label_contains("End the Co-Work session?").is_some()
    );
    assert_eq!(h.state().cowork_quit, None);
    assert!(close(&mut h), "asked again");
    h.run();
    h.get_by_label("End and Close").click_accesskit();
    h.run();
    assert_eq!(h.state().cowork_quit, Some(true));
    // Then it closes as any window does (asking to save a changed project first), and is not held again.
    let held = close(&mut h);
    assert!(!held || h.state().pending.is_some(), "it closes, or asks only about saving");
    go.send(()).unwrap();
    bo.join().unwrap();
}

#[test]
fn a_pointer_on_a_section_or_a_sheet_goes_to_the_others_and_theirs_shows_there() {
    let mut h = host_window();
    h.state_mut().cowork_dialog = None;
    let section = h.state().session.model.next_id;
    h.state_mut().exec("section", &json!({"start": [-1000, 1500], "end": [6000, 1500]})).unwrap();
    let sheet = h.state().session.model.next_id;
    h.state_mut().exec("sheet", &json!({})).unwrap();
    for (view, kind) in [(Sheet::Section(section), "section"), (Sheet::Paper(sheet), "sheet")] {
        h.state_mut().open_sheet(view);
        h.run();
        h.hover_at(h.ctx.content_rect().center());
        h.run();
        let p = h.state().my_presence();
        assert_eq!(p.view.as_ref().map(|v| v.kind.as_str()), Some(kind));
        assert!(p.cursor.is_some(), "the pointer on the {kind}'s drawing");
    }
    // Bo's on the section shows there, and not on the sheet.
    let of = h.state().session.model.elements.guid(section);
    let (_, tx, thread) = bo_at(&mut h, move |_| bimcraft_core::cowork::Presence {
        view: Some(bimcraft_core::cowork::On { kind: "section".into(), of }),
        cursor: Some(P2(1000.0, 1500.0)),
        ..Default::default()
    });
    let marks = |h: &Harness<BimApp>, kind: &str, id: Id| {
        let s = h.state();
        let here = bimcraft_core::cowork::On { kind: kind.into(), of: s.session.model.elements.guid(id) };
        crate::cowork::marks(crate::cowork::others_of(&s.cowork).unwrap(), &s.session.model, &here, &s.cowork_seen).pointers.len()
    };
    assert_eq!((marks(&h, "section", section), marks(&h, "sheet", sheet)), (1, 0));
    drop(tx);
    thread.join().unwrap();
}

#[test]
fn a_knock_shows_its_digits_on_the_host_and_let_in_it_is_told_the_code() {
    let mut h = host_window();
    h.state_mut().cowork_dialog = None;
    let (addr, code) = hosted(&h);
    let (tx, rx) = channel();
    let bo = std::thread::spawn(move || bimcraft_cowork::knock(addr, "Bo", VERSION, quick(), move |d| drop(tx.send(d.to_string()))));
    frames_until(&mut h, |h| !h.state().cowork_seen.knocks.is_empty());
    h.run();
    let digits = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    h.get_by_label(&digits);
    h.get_by_label_contains("Bo asks to join");
    press(&mut h, "Let In");
    assert_eq!(bo.join().unwrap().unwrap(), code);
    assert!(h.state().cowork_seen.knocks.is_empty());
}

#[test]
fn make_host_hands_the_session_to_a_guests_window_which_hosts_it_from_its_copy() {
    let mut ana = host_window();
    ana.state_mut().cowork_dialog = None;
    let (addr, code) = hosted(&ana);
    // Ana's window has a chat going; Bo's has an assistant to go on with it.
    with_assistant(&mut ana, bimcraft_assistant::testing::Fake::default(), KEY);
    ana.state_mut().assistant.chat.as_mut().unwrap().log.push(bimcraft_assistant::Line::You("hello".into()));
    let mut bo = app("");
    with_assistant(&mut bo, bimcraft_assistant::testing::Fake::default(), "");
    bo.state_mut().cowork_prefs =
        Prefs { name: "Bo".into(), addr: "127.0.0.1".into(), port: 0, visible: false, edit: true, ..Prefs::default() };
    shortcut(&mut bo, "CW");
    {
        let d = bo.state_mut().cowork_dialog.as_mut().unwrap();
        (d.code, d.address) = (code.to_string(), addr.to_string());
    }
    bo.run();
    press(&mut bo, "Join");
    let both = |ana: &mut Harness<BimApp>, bo: &mut Harness<BimApp>, done: &dyn Fn(&BimApp, &BimApp) -> bool| {
        let until = Instant::now() + Duration::from_secs(20);
        while !done(ana.state(), bo.state()) {
            assert!(Instant::now() < until, "{:?} / {:?}", ana.state().status, bo.state().status);
            ana.step();
            bo.step();
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    both(&mut ana, &mut bo, &|a, b| b.guest() && matches!(&a.cowork, Some(Live::Host(h)) if !h.people().is_empty()));
    bo.state_mut().cowork_dialog = None;
    // The frame after a join starts the window over on the host's project; the handover comes after that.
    bo.run();
    let theirs = ana.state().session.model.to_json().unwrap();
    let id = match &ana.state().cowork {
        Some(Live::Host(h)) => h.people()[0].0,
        _ => panic!("Ana hosts"),
    };
    ana.state_mut().make_host(id);
    both(&mut ana, &mut bo, &|a, b| a.cowork.is_none() && matches!(b.cowork, Some(Live::Host(_))));
    assert!(ana.state().status.text.contains("Bo hosts the session now"), "{:?}", ana.state().status);
    assert_eq!(bo.state().session.read_only, None, "his copy is his to change");
    assert_eq!(bo.state().session.model.to_json().unwrap(), theirs);
    assert_eq!(bo.state().session.author.as_deref(), Some("Bo"));
    assert!(bo.state().assistant.log().contains(&bimcraft_assistant::Line::You("hello".into())), "the chat came with the session");
}

#[test]
fn a_dialog_that_changes_the_whole_project_takes_it_while_it_is_open() {
    let mut h = host_window();
    h.state_mut().cowork_dialog = None;
    let taken = |h: &Harness<BimApp>| match &h.state().cowork {
        Some(Live::Host(hosting)) => hosting.taken(),
        _ => None,
    };
    frames_until(&mut h, |h| taken(h).is_none());
    let model = h.state().session.model.clone();
    h.state_mut().object_styles_dialog = Some(crate::objectstyles::ObjectStylesDialog::new(&model));
    frames_until(&mut h, |h| taken(h) == Some((0, "Object Styles".into())));
    // The window's own edits go on meanwhile.
    h.state_mut().exec("wall", &json!({"points": [[0, 9000], [5000, 9000]]})).unwrap();
    h.state_mut().object_styles_dialog = None;
    frames_until(&mut h, |h| taken(h).is_none());
}
