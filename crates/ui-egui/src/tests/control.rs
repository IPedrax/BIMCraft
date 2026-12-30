//! The control port (issue 41): an agent on a TCP connection works on the project the window has open. The window answers in
//! its frames, so a test runs them while a thread of its own plays the agent.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use super::*;
use crate::control::Control;

/// A window with a control port on any free one, and the file it wrote, in a folder of its own: tests run side by side.
fn controlled(name: &str) -> (Harness<'static, BimApp>, std::path::PathBuf) {
    let file = std::env::temp_dir().join(format!("bimcraft-ui-control-{}-{name}", std::process::id())).join("bridge.json");
    let mut h = app(BOX);
    h.state_mut().use_control(Control::start(0, Some(file.clone())).unwrap());
    (h, file)
}

fn entry(h: &Harness<BimApp>) -> bimcraft_core::bridge::Entry {
    h.state().control.as_ref().unwrap().entry.clone()
}

/// An agent that sends each of `lines` and reads the reply to each, while the window goes on.
fn ask(h: &mut Harness<BimApp>, lines: Vec<String>) -> Vec<Value> {
    let port = entry(h).port;
    let agent = std::thread::spawn(move || {
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let (mut writer, mut reader) = (stream.try_clone().unwrap(), BufReader::new(stream));
        let mut replies = Vec::new();
        for line in lines {
            writeln!(writer, "{line}").unwrap();
            let mut reply = String::new();
            if reader.read_line(&mut reply).unwrap() == 0 {
                break;
            }
            replies.push(serde_json::from_str::<Value>(&reply).unwrap());
        }
        replies
    });
    while !agent.is_finished() {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    agent.join().unwrap()
}

fn request(h: &Harness<BimApp>, mut body: Value) -> String {
    body["token"] = json!(entry(h).token);
    body.to_string()
}

#[test]
fn an_agent_works_on_the_project_the_window_has_open_and_the_user_sees_it_and_can_undo_it() {
    let (mut h, file) = controlled("works");
    assert!(h.state().status.text.contains(&entry(&h).port.to_string()), "the window says where agents come in: {:?}", h.state().status);
    let walls_before = walls(&h).len();
    let lines = vec![
        request(&h, json!({"op": "hello"})),
        request(&h, json!({"op": "execute", "command": "wall", "params": {"points": [[0, 7000], [5000, 7000]]}})),
        request(
            &h,
            json!({"op": "script", "text": "wall {\"points\": [[0, 8000], [5000, 8000]]}\nwall {\"points\": [[0, 9000], [5000, 9000]]}", "atomic": true}),
        ),
        request(&h, json!({"op": "execute", "command": "inspect"})),
    ];
    let replies = ask(&mut h, lines);
    assert_eq!(replies.len(), 4, "{replies:?}");
    assert_eq!(replies[0]["ok"]["app"], "bimcraft");
    assert_eq!(replies[0]["ok"]["project"], json!(h.state().session.model.name));
    assert!(replies[1]["ok"].is_object() && replies[2]["ok"].as_array().is_some_and(|a| a.len() == 2), "{replies:?}");
    assert_eq!(replies[3]["ok"]["counts"]["wall"], json!(walls_before + 3), "the agent sees the window's own project, with what it made");
    // In the window: three walls more, unsaved, and each step an undo step (the script's one).
    assert_eq!(walls(&h).len(), walls_before + 3);
    assert!(h.state().dirty());
    assert_eq!(h.state().session.history().iter().rev().take(2).copied().collect::<Vec<_>>(), ["Script", "Wall"]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(walls(&h).len(), walls_before + 1, "the user's undo takes back the agent's script");
    // The file is there for as long as the window has the port, and goes with it.
    assert!(file.exists());
    h.state_mut().control = None;
    assert!(!file.exists());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_lifecycle_request_saves_creates_and_opens_files_and_saves_the_window_project_first() {
    let (mut h, file) = controlled("lifecycle");
    let dir = file.parent().unwrap().to_path_buf();
    let a = dir.join("a.bimc");
    let b = dir.join("b.bimc");
    let lines = vec![
        request(&h, json!({"op": "lifecycle", "action": "save", "file": a})),
        request(&h, json!({"op": "lifecycle", "action": "new", "file": b, "discard_current": true})),
        request(&h, json!({"op": "execute", "command": "wall", "params": {"points": [[0, 7000], [5000, 7000]]}})),
        request(&h, json!({"op": "lifecycle", "action": "open", "file": a})),
        // The generic door still cannot replace the project.
        request(&h, json!({"op": "execute", "command": "open", "params": {"path": a}})),
    ];
    let replies = ask(&mut h, lines);
    assert_eq!(replies[0]["ok"]["saved"], json!(true), "{replies:?}");
    assert_eq!(replies[1]["ok"]["path"], json!(b), "{replies:?}");
    assert_eq!(replies[3]["ok"]["saved_current"], json!(b), "the changed project was saved before a was opened: {replies:?}");
    assert!(replies[4]["error"].as_str().unwrap().contains("would replace the project"), "{replies:?}");
    assert_eq!(h.state().session.path.as_deref(), Some(a.as_path()));
    assert!(!h.state().dirty());
    // A window that lets agents only read replaces nothing.
    h.state_mut().agents.edit = false;
    let lines = vec![request(&h, json!({"op": "lifecycle", "action": "new", "file": dir.join("c.bimc"), "discard_current": true}))];
    let replies = ask(&mut h, lines);
    assert!(replies[0]["error"].as_str().unwrap().contains("File > Settings > Agents"), "{replies:?}");
    assert_eq!(h.state().session.path.as_deref(), Some(a.as_path()));
    h.state_mut().control = None;
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_would_replace_the_project_an_error_and_a_wrong_token_are_each_turned_away() {
    let (mut h, file) = controlled("refused");
    let model = std::sync::Arc::clone(&h.state().session.model);
    let lines = vec![
        request(&h, json!({"op": "execute", "command": "new", "params": {}})),
        request(&h, json!({"op": "execute", "command": "OPEN", "params": {"path": "/nowhere.bimcraft"}})),
        request(&h, json!({"op": "script", "text": "wall {\"points\": [[0, 7000], [5000, 7000]]}\nnew", "atomic": false})),
        request(&h, json!({"op": "execute", "command": "door", "params": {"at": [99000, 99000]}})),
        "{not json".to_string(),
        request(&h, json!({"op": "teleport"})),
    ];
    let replies = ask(&mut h, lines);
    let errors: Vec<&str> = replies.iter().map(|r| r["error"].as_str().unwrap_or("")).collect();
    assert!(errors[0].contains("would replace the project") && errors[1].contains("would replace the project"), "{errors:?}");
    assert!(errors[2].starts_with("line 2: ") && errors[2].contains("`new`"), "{errors:?}");
    assert!(errors[3].contains("no wall") && errors[4].starts_with("not JSON") && errors[5].contains("unknown op"), "{errors:?}");
    assert!(std::sync::Arc::ptr_eq(&model, &h.state().session.model), "nothing changed in the project");
    // A wrong token, or none: the reply says so and the connection is closed, so the next line is never answered.
    let port = entry(&h).port;
    for first in [json!({"op": "hello"}).to_string(), json!({"token": "guess", "op": "hello"}).to_string()] {
        let agent = std::thread::spawn(move || {
            let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let (mut writer, mut reader) = (stream.try_clone().unwrap(), BufReader::new(stream));
            writeln!(writer, "{first}").unwrap();
            let mut reply = String::new();
            reader.read_line(&mut reply).unwrap();
            let _ = writeln!(writer, "{first}");
            let mut closed = String::new();
            (reply, reader.read_line(&mut closed).map_or(true, |n| n == 0))
        });
        while !agent.is_finished() {
            h.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        let (reply, closed) = agent.join().unwrap();
        assert!(reply.contains("token") && closed, "{reply}");
    }
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn only_a_few_agents_are_held_at_once_and_a_connection_that_says_nothing_holds_a_place_only_for_a_while() {
    let (mut h, file) = controlled("held");
    let port = entry(&h).port;
    // Eight connections that say nothing hold the eight places; the ninth is closed at once.
    let held: Vec<TcpStream> = (0..8).map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(200));
    let mut ninth = TcpStream::connect(("127.0.0.1", port)).unwrap();
    ninth.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut byte = [0u8; 1];
    assert!(ninth.read(&mut byte).map_or(true, |n| n == 0), "closed on the ninth");
    // Let go of one: a place is free, and an agent is answered again.
    drop(held);
    std::thread::sleep(Duration::from_millis(200));
    let lines = vec![request(&h, json!({"op": "hello"}))];
    assert_eq!(ask(&mut h, lines)[0]["ok"]["app"], "bimcraft");
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_request_line_over_the_limit_is_an_error_and_a_line_at_it_is_read() {
    use std::io::Cursor;
    // The reader the connection uses: a line up to the limit comes through; one past it does not, however it ends.
    let mut ok = vec![b'a'; bimcraft_core::bridge::MAX_LINE - 1];
    ok.push(b'\n');
    assert_eq!(crate::control::read_line(&mut Cursor::new(ok)).unwrap().map(|l| l.len()), Some(bimcraft_core::bridge::MAX_LINE));
    let long = vec![b'a'; bimcraft_core::bridge::MAX_LINE + 10];
    assert!(crate::control::read_line(&mut Cursor::new(long)).is_err());
    assert_eq!(crate::control::read_line(&mut Cursor::new(Vec::new())).unwrap(), None, "the end of what an agent sends");
    assert!(crate::control::read_line(&mut Cursor::new(vec![0xff, 0xfe, b'\n'])).is_err(), "not text");
}

#[test]
fn a_port_in_use_is_an_error_and_the_bridge_file_is_left_alone() {
    let file = std::env::temp_dir().join(format!("bimcraft-ui-control-busy-{}", std::process::id())).join("bridge.json");
    let first = Control::start(0, Some(file.clone())).unwrap();
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(Control::start(first.entry.port, Some(file.clone())).is_err(), "bound already");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written, "the one that listens keeps its file");
    drop(first);
    assert!(!file.exists());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_connection_that_trickles_its_first_line_or_speaks_another_protocol_is_closed() {
    use std::time::Instant;
    // A short time for the first line, so that the test is short.
    let control = Control::start_within(0, None, Duration::from_millis(400)).unwrap();
    let port = control.entry.port;
    // A byte now and then never makes a line: it is closed 400 ms from its start, not at its next byte. The server's 400 ms begin
    // when it accepts, so the test's clock begins before it connects: a stall in between cannot make the close look early.
    let start = Instant::now();
    let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
    slow.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    slow.write_all(b"{").unwrap();
    let closed = loop {
        let mut byte = [0u8; 1];
        match slow.read(&mut byte) {
            Ok(0) => break start.elapsed(),
            Ok(_) => panic!("nothing is said to a connection that has said nothing"),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break start.elapsed(),
        }
        assert!(start.elapsed() < Duration::from_secs(20), "never closed");
        let _ = slow.write_all(b" ");
    };
    assert!(closed >= Duration::from_millis(300) && closed < Duration::from_secs(10), "closed after {closed:?}");
    // A web page's HTTP is not a request: it is told so, and closed, rather than held reading its headers.
    let mut http = TcpStream::connect(("127.0.0.1", port)).unwrap();
    http.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    http.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nOrigin: http://evil.example\r\n\r\n").unwrap();
    let mut said = String::new();
    match http.read_to_string(&mut said) {
        Ok(_) => assert!(said.lines().count() == 1 && said.contains("not JSON"), "{said}"),
        Err(e) => assert!(!matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut), "held open: {e}"),
    }
}

#[test]
fn a_request_whose_agent_has_given_up_is_not_done_and_the_next_one_is() {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc::channel;
    let mut h = app(BOX);
    let (control, tx) = Control::detached();
    h.state_mut().use_control(control);
    let wall = |y: i32| bimcraft_core::bridge::Request::Execute {
        command: "wall".into(),
        params: json!({"points": [[0, y], [5000, y]]}),
        read_only: false,
    };
    let before = walls(&h).len();
    let (gave_up, never) = channel();
    let (waiting, answer) = channel();
    tx.send(crate::control::Asked { request: wall(7000), reply: gave_up, abandoned: Arc::new(AtomicBool::new(true)) }).unwrap();
    tx.send(crate::control::Asked { request: wall(8000), reply: waiting, abandoned: Arc::new(AtomicBool::new(false)) }).unwrap();
    h.step();
    assert_eq!(walls(&h).len(), before + 1, "only the wall somebody was waiting for");
    assert!(answer.try_recv().unwrap().contains("\"ok\""));
    assert!(never.try_recv().is_err(), "nobody is told what nobody asked for");
}

/// File > Settings at its Agents page.
fn agents_page(h: &mut Harness<BimApp>) {
    press(h, "Settings");
    press(h, "Agents");
}

/// Frames until `done` holds of the window, or ten seconds.
fn until(h: &mut Harness<BimApp>, done: impl Fn(&Harness<BimApp>) -> bool) -> bool {
    let start = std::time::Instant::now();
    while !done(h) && start.elapsed() < Duration::from_secs(10) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    done(h)
}

#[test]
fn settings_open_the_port_and_close_it_and_the_view_control_bar_says_how_it_is_in_both_profiles() {
    for mut h in [app(BOX), bimcraft(BOX)] {
        assert!(h.query_by_label("Agents: off").is_some(), "the bar says no agent can come in");
        agents_page(&mut h);
        pick(&mut h, Role::CheckBox, "Let agents work on this project");
        let port = entry(&h).port;
        assert!(port != 0 && h.state().agents.listen, "listening, on a port that was free, and kept");
        assert!(h.query_by_label_contains(&format!("port {port}: agents connect with")).is_some(), "Settings says where");
        press(&mut h, "Close");
        let listening = format!("Agents: port {port}");
        assert!(h.query_by_label(&listening).is_some(), "the bar says the port");
        // An agent that has said hello is counted while it stays, and no longer once it has gone.
        let token = entry(&h).token;
        let agent = std::thread::spawn(move || {
            let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let (mut writer, mut reader) = (stream.try_clone().unwrap(), BufReader::new(stream));
            writeln!(writer, "{}", json!({"token": token, "op": "hello"})).unwrap();
            let mut reply = String::new();
            reader.read_line(&mut reply).unwrap();
            (writer, reply)
        });
        while !agent.is_finished() {
            h.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        let (held, reply) = agent.join().unwrap();
        assert!(reply.contains("bimcraft"), "{reply}");
        assert!(until(&mut h, |h| h.query_by_label("Agents: 1 connected").is_some()), "one agent connected");
        drop(held);
        assert!(until(&mut h, |h| h.query_by_label(&listening).is_some()), "the agent has gone");
        // Closed from Settings: the bar says so, and the port is let go, so nothing answers on it.
        agents_page(&mut h);
        pick(&mut h, Role::CheckBox, "Let agents work on this project");
        assert!(h.state().control.is_none() && !h.state().agents.listen);
        press(&mut h, "Close");
        assert!(h.query_by_label("Agents: off").is_some());
        let start = std::time::Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_ok() {
            assert!(start.elapsed() < Duration::from_secs(10), "port {port} still listens");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn settings_let_agents_only_read_and_an_agents_edit_comes_back_as_an_error_that_names_the_box() {
    let (mut h, file) = controlled("read-only");
    let model = std::sync::Arc::clone(&h.state().session.model);
    let port = entry(&h).port;
    agents_page(&mut h);
    pick(&mut h, Role::CheckBox, "Allow agents to edit this project");
    assert!(!h.state().agents.edit);
    press(&mut h, "Close");
    assert!(h.query_by_label(&format!("Agents: port {port}, read-only")).is_some(), "the bar says agents only read");
    let lines = vec![
        request(&h, json!({"op": "hello"})),
        request(&h, json!({"op": "execute", "command": "wall", "params": {"points": [[0, 7000], [5000, 7000]]}})),
        request(&h, json!({"op": "script", "text": "inspect\nwall {\"points\": [[0, 8000], [5000, 8000]]}", "atomic": true})),
        request(&h, json!({"op": "execute", "command": "undo"})),
        request(&h, json!({"op": "execute", "command": "open", "params": {"path": "/nowhere.bimcraft"}})),
        request(&h, json!({"op": "execute", "command": "inspect"})),
        request(&h, json!({"op": "execute", "command": "schedule", "params": {"category": "walls"}})),
    ];
    let replies = ask(&mut h, lines);
    assert_eq!(replies[0]["ok"]["read_only"], true, "the hello says so: {replies:?}");
    for reply in &replies[1..4] {
        let e = reply["error"].as_str().unwrap_or_default();
        assert!(e.contains("read-only for agents") && e.contains("File > Settings > Agents"), "{reply}");
    }
    let e = replies[4]["error"].as_str().unwrap_or_default();
    assert!(e.contains("would replace the project") && e.contains("File > Open"), "{e}");
    assert_eq!(replies[5]["ok"]["counts"]["wall"], 4, "what reads answers: {replies:?}");
    assert_eq!(replies[6]["ok"]["rows"].as_array().map(Vec::len), Some(4));
    assert!(std::sync::Arc::ptr_eq(&model, &h.state().session.model), "nothing changed in the project");
    assert!(!h.state().dirty());
    // The user's own edits are theirs to make: the window's session is not read-only.
    h.state_mut().run("wall", json!({"points": [[0, 9000], [5000, 9000]]}));
    assert_eq!(walls(&h).len(), 5);
    // Let edit again, the agent's wall goes in.
    agents_page(&mut h);
    pick(&mut h, Role::CheckBox, "Allow agents to edit this project");
    press(&mut h, "Close");
    let wall = request(&h, json!({"op": "execute", "command": "wall", "params": {"points": [[0, 7000], [5000, 7000]]}}));
    let replies = ask(&mut h, vec![wall]);
    assert!(replies[0]["ok"].is_object(), "{replies:?}");
    assert_eq!(walls(&h).len(), 6);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_settings_file_keeps_the_agents_port_and_a_window_opens_the_port_it_keeps() {
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-control-kept-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let settings = dir.join("settings.json");
    let mut h = app(BOX);
    h.state_mut().use_settings(settings.clone());
    h.run();
    agents_page(&mut h);
    pick(&mut h, Role::CheckBox, "Let agents work on this project");
    pick(&mut h, Role::CheckBox, "Allow agents to edit this project");
    assert!(!h.state().agents.show, "the view is the user's until they say otherwise");
    pick(&mut h, Role::CheckBox, "Let agents move my view");
    press(&mut h, "Close");
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(kept["agents"], json!({"listen": true, "port": 0, "edit": false, "show": true}));
    // The next window reads them, and its start opens the port they keep (here, any free one), writing its bridge file.
    let bridge = dir.join("bridge.json");
    let mut again = app(BOX);
    again.state_mut().use_settings(settings.clone());
    again.state_mut().use_bridge_file(Some(bridge.clone()));
    again.state_mut().listen_as_kept().unwrap();
    again.run();
    assert!(!again.state().agents.edit);
    assert!(again.state().agents.show);
    let port = entry(&again).port;
    assert_eq!(bimcraft_core::bridge::read_entry(&bridge).map(|e| e.port), Some(port));
    assert!(again.query_by_label(&format!("Agents: port {port}, read-only")).is_some());
    // A port that is taken is said, and the window goes on without one.
    let (mut third, taken) = (app(BOX), std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap());
    third.state_mut().use_settings(settings.clone());
    third.state_mut().agents.port = taken.local_addr().unwrap().port();
    let e = third.state_mut().listen_as_kept().unwrap_err();
    assert!(e.contains("Couldn't listen on port"), "{e}");
    assert!(third.state().control.is_none());
    // What is not a setting of the agents' reads as the defaults: closed, on any port, agents may edit.
    let base = h.state().settings_kept.clone().unwrap();
    let read =
        crate::settings::Settings::from_json(&json!({"agents": {"listen": "yes", "port": 70000, "edit": 1, "show": "on"}}), base.clone());
    assert_eq!((read.agents_listen, read.agents_port, read.agents_edit), (base.agents_listen, base.agents_port, base.agents_edit));
    assert_eq!(read.agents_show, base.agents_show);
    drop(again);
    assert!(bimcraft_core::bridge::read_entry(&bridge).is_none(), "the window's bridge file goes with it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_connected_agent_reads_the_users_current_selection_and_active_view() {
    let (mut h, _file) = controlled("context");
    click(&mut h, P2(4000.0, 0.0));
    assert_eq!(h.state().selection.len(), 1, "the user picked a wall on the canvas");
    let selected = h.state().selection[0];
    let line = request(&h, json!({"op": "context"}));
    let replies = ask(&mut h, vec![line]);
    assert!(replies[0]["ok"].is_object(), "context must be available to the connected agent: {:?}", replies[0]);
    assert_eq!(replies[0]["ok"]["selection"][0]["id"], json!(selected));
    assert_eq!(replies[0]["ok"]["active_view"]["kind"], "plan");
    assert_eq!(replies[0]["ok"]["selection"][0]["guid"], json!(h.state().session.model.guid(selected)));
    assert_eq!(replies[0]["ok"]["selection"][0]["category"], "wall");
    assert_eq!(replies[0]["ok"]["active_view"]["name"], "Level 1");
    // Navigation is the user's: the connected agent must see the newly active view.
    browse(&mut h, "Room Schedule");
    let line = request(&h, json!({"op": "context", "read_only": true}));
    let replies = ask(&mut h, vec![line]);
    assert_eq!(replies[0]["ok"]["active_view"]["kind"], "schedule");
    assert_eq!(replies[0]["ok"]["active_view"]["name"], "Room Schedule");
    assert_eq!(replies[0]["ok"]["selection"][0]["id"], json!(selected));
}

#[test]
fn desktop_context_follows_clearing_deletion_and_the_users_new_project() {
    let (mut h, _file) = controlled("context-lifecycle");
    click(&mut h, P2(4000.0, 0.0));
    let selected = h.state().selection[0];
    click(&mut h, P2(4000.0, 3000.0));
    let line = request(&h, json!({"op": "context"}));
    assert_eq!(ask(&mut h, vec![line])[0]["ok"]["selection"], json!([]));
    click(&mut h, P2(4000.0, 0.0));
    let lines = vec![
        request(&h, json!({"op": "execute", "command": "delete", "params": {"ids": [selected]}})),
        request(&h, json!({"op": "context"})),
    ];
    let replies = ask(&mut h, lines);
    assert!(replies[0]["ok"].is_object(), "{replies:?}");
    assert_eq!(replies[1]["ok"]["selection"], json!([]));
    click(&mut h, P2(8000.0, 3000.0));
    assert!(!h.state().selection.is_empty());
    // File > New > Project: New is a list of Project and Family; the new project opens as another tab.
    new_project(&mut h);
    let line = request(&h, json!({"op": "context"}));
    let replies = ask(&mut h, vec![line]);
    assert_eq!(replies[0]["ok"]["selection"], json!([]));
    assert_eq!(replies[0]["ok"]["active_view"]["name"], "Level 1");
    assert!(walls(&h).is_empty());
}

#[test]
fn desktop_context_is_read_only_and_home_has_no_active_view() {
    let (mut h, _file) = controlled("context-home");
    click(&mut h, P2(4000.0, 0.0));
    h.state_mut().agents.edit = false;
    let kept = Arc::clone(&h.state().session.model);
    let history: Vec<String> = h.state().session.history().iter().map(|s| s.to_string()).collect();
    let line = request(&h, json!({"op": "context", "read_only": true}));
    assert_eq!(ask(&mut h, vec![line])[0]["ok"]["selection"].as_array().unwrap().len(), 1);
    assert!(Arc::ptr_eq(&kept, &h.state().session.model));
    assert_eq!(h.state().session.history(), history);
    h.state_mut().show_start_page();
    h.run();
    let line = request(&h, json!({"op": "context"}));
    let reply = ask(&mut h, vec![line]);
    assert!(reply[0]["ok"].is_object(), "{reply:?}");
    assert!(reply[0]["ok"]["active_view"].is_null());
    assert_eq!(reply[0]["ok"]["selection"], json!([]));
}

#[test]
fn desktop_context_does_not_disclose_selection_or_view_without_the_token() {
    let (mut h, _file) = controlled("context-auth");
    click(&mut h, P2(4000.0, 0.0));
    assert_eq!(h.state().selection.len(), 1);
    for line in [json!({"op": "context"}), json!({"op": "context", "token": "incorrect"})] {
        let replies = ask(&mut h, vec![line.to_string()]);
        assert_eq!(replies.len(), 1);
        assert!(replies[0]["error"].as_str().unwrap().contains("token"));
        assert!(replies[0].get("ok").is_none());
        assert!(replies[0].get("selection").is_none());
        assert!(replies[0].get("active_view").is_none());
    }
}

#[test]
fn desktop_context_waits_for_model_replacement_and_omits_deleted_elements_before_tidy() {
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc::channel;
    let mut h = app(BOX);
    click(&mut h, P2(4000.0, 0.0));
    let selected = h.state().selection[0];
    let (control, tx) = Control::detached();
    h.state_mut().use_control(control);
    h.state_mut().session.execute("delete", &json!({"ids": [selected]})).unwrap();
    let (reply, answer) = channel();
    tx.send(crate::control::Asked { request: bimcraft_core::bridge::Request::Context, reply, abandoned: Arc::new(AtomicBool::new(false)) })
        .unwrap();
    h.step();
    let reply: Value = serde_json::from_str(&answer.recv().unwrap()).unwrap();
    assert_eq!(reply["ok"]["selection"], json!([]));
    // An embedder may replace the session between frames. Its IDs may be reused in the new model.
    click(&mut h, P2(8000.0, 3000.0));
    assert!(!h.state().selection.is_empty());
    h.state_mut().session.execute("new", &json!({"name": "Fresh"})).unwrap();
    let (reply, answer) = channel();
    tx.send(crate::control::Asked { request: bimcraft_core::bridge::Request::Context, reply, abandoned: Arc::new(AtomicBool::new(false)) })
        .unwrap();
    h.step();
    let reply: Value = serde_json::from_str(&answer.recv().unwrap()).unwrap();
    assert!(reply["error"].as_str().unwrap().contains("switching projects"));
    let (reply, answer) = channel();
    tx.send(crate::control::Asked { request: bimcraft_core::bridge::Request::Context, reply, abandoned: Arc::new(AtomicBool::new(false)) })
        .unwrap();
    h.step();
    let reply: Value = serde_json::from_str(&answer.recv().unwrap()).unwrap();
    assert_eq!(reply["ok"]["project"], "Fresh");
    assert_eq!(reply["ok"]["selection"], json!([]));
    assert_eq!(reply["ok"]["active_view"]["name"], "Level 1");
}

#[test]
fn desktop_context_identifies_ceiling_3d_sections_sheets_and_dependent_plan_views() {
    let (mut h, _file) = controlled("context-views");
    let section =
        h.state_mut().session.execute("section", &json!({"start": [0,3000], "end": [8000,3000], "name": "Synthetic Cut"})).unwrap()["id"]
            .as_u64()
            .unwrap();
    let elevation =
        h.state_mut().session.execute("elevation", &json!({"facing": "north", "name": "Synthetic North"})).unwrap()["id"].as_u64().unwrap();
    let sheet = h.state_mut().session.execute("sheet", &json!({"number": "A101", "name": "Synthetic"})).unwrap()["id"].as_u64().unwrap();
    let dependent = h
        .state_mut()
        .session
        .execute("duplicate_view", &json!({"view": "Level 1", "mode": "dependent", "name": "Synthetic Dependent"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    h.run();
    // The same window controls and view tabs are rendered for each kind; context names the actual active view.
    for (view, kind, name) in [
        (Sheet::Ceiling(100000), "ceiling", "Level 1"),
        (Sheet::View3D, "3d", "{3D}"),
        (Sheet::Section(section), "section", "Synthetic Cut"),
        (Sheet::Section(elevation), "elevation", "Synthetic North"),
        (Sheet::Paper(sheet), "sheet", "A101 - Synthetic"),
        (Sheet::Plan(dependent), "plan", "Synthetic Dependent"),
    ] {
        h.state_mut().open_sheet(view);
        h.run();
        let line = request(&h, json!({"op": "context"}));
        let replies = ask(&mut h, vec![line]);
        let context = &replies[0]["ok"]["active_view"];
        assert_eq!(context["kind"], kind, "{replies:?}");
        assert_eq!(context["name"], name, "{replies:?}");
        let id = match view {
            Sheet::Ceiling(id) | Sheet::Section(id) | Sheet::Paper(id) | Sheet::Plan(id) => Some(id),
            _ => h.state().active_3d(),
        };
        assert_eq!(context["id"], json!(id));
        assert_eq!(context["guid"], json!(id.map(|id| h.state().session.model.guid(id))));
    }
}

#[test]
fn pick_new_host_uses_the_connected_command_and_cancels_a_stale_user_pick() {
    let (mut h, file) = controlled("rehost");
    let walls = ids(&h, "wall");
    let id = h.state_mut().exec("window", &json!({"wall": walls[0], "offset": 2000})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().selection = vec![id];
    h.state_mut().act(Action::PickNewHost);
    h.run();
    let source = field(&h, id, "host");
    let guid = h.state().session.model.guid(id);
    let target = h.state().session.model.guid(walls[2]);
    let params = json!({"id": guid, "wall": target, "offset": 3000});
    let request = request(&h, json!({"op": "execute", "command": "pick_new_host", "params": params}));
    let replies = ask(&mut h, vec![request]);
    assert!(replies[0]["ok"].is_object(), "{replies:?}");
    h.run();
    assert_eq!(h.state().tool, Tool::Modify);
    assert_eq!(field(&h, id, "host"), json!(walls[2]));
    h.state_mut().exec("undo", &json!({})).unwrap();
    assert_eq!(field(&h, id, "host"), source);
    h.state_mut().control = None;
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// The sample plugin with a list panel of scripts, in `path`, or none when the fixture wasn't built.
fn script_plugins(path: &std::path::Path) -> Option<bimcraft_plugin::Plugins> {
    let module = bimcraft_plugin::testing::sample_wasm_or_skip()?;
    let plugin = path.join("sample");
    std::fs::create_dir_all(&plugin).unwrap();
    let manifest = json!({
        "id": "sample",
        "version": "0.1.0",
        "name": "Sample",
        "abi": 3,
        "module": "sample_plugin.wasm",
        "panels": [{"id": "scripts", "title": "Scripts", "on_open": "panel_catalog", "refresh": "panel_catalog",
                    "widgets": [{"type": "list", "id": "scripts"}]}],
        "functions": [
            {"id": "summary", "label": "Summary"},
            {"id": "panel_catalog", "label": "Panel Catalog"},
            {"id": "run_script", "label": "Run Script"},
            {"id": "check_script", "label": "Check Script"}
        ]
    });
    std::fs::write(plugin.join("plugin.json"), serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    let plugins = bimcraft_plugin::Plugins::load_from_with_module(Some(path), module);
    assert!(plugins.plugins[0].status.is_loaded(), "{:?}", plugins.plugins[0].status);
    Some(plugins)
}

fn script_window(name: &str, plugins: bimcraft_plugin::Plugins) -> (Harness<'static, BimApp>, std::path::PathBuf) {
    let file = std::env::temp_dir().join(format!("bimcraft-ui-control-{}-{name}", std::process::id())).join("bridge.json");
    let mut h = app(bimcraft_core::sample::SAMPLE);
    h.state_mut().use_plugins(plugins);
    h.run();
    h.state_mut().use_control(Control::start(0, Some(file.clone())).unwrap());
    h.run();
    (h, file)
}

fn level_count(h: &Harness<BimApp>) -> usize {
    h.state().session.model.levels().len()
}

#[test]
fn an_agent_lists_and_runs_plugin_scripts_through_the_window_with_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let Some(plugins) = script_plugins(dir.path()) else { return };
    let (mut h, file) = script_window("mcp-scripts", plugins);
    // The catalog is read-only: no undo step, no changed model, the rows with their fields and actions.
    let model = std::sync::Arc::clone(&h.state().session.model);
    let history = h.state().session.history().len();
    let lines = vec![request(&h, json!({"op": "plugin_script_list", "plugin": "sample", "panel": "scripts"}))];
    let replies = ask(&mut h, lines);
    assert_eq!(replies.len(), 1, "{replies:?}");
    let listed = &replies[0]["ok"];
    assert_eq!(listed["errors"], json!([]), "{listed}");
    let scripts = listed["scripts"].as_array().unwrap();
    assert_eq!(scripts.len(), 4);
    let one = scripts.iter().find(|r| r["row"] == "one").unwrap();
    assert_eq!(one["title"], json!("One level"));
    assert_eq!(one["fields"].as_array().unwrap().len(), 3);
    assert_eq!(one["actions"][0]["function"], json!("run_script"));
    assert!(std::sync::Arc::ptr_eq(&model, &h.state().session.model), "listing changed no model");
    assert_eq!(h.state().session.history().len(), history, "listing made no undo step");
    // One batch: makes the level, reports Markdown and is one undo step.
    let before = level_count(&h);
    let lines = vec![request(
        &h,
        json!({"op": "plugin_script_run", "plugin": "sample", "panel": "scripts", "row": "one",
               "values": {"elevation": 4200, "name": "Added", "style": "bold"}}),
    )];
    let replies = ask(&mut h, lines);
    let ran = &replies[0]["ok"];
    assert_eq!(ran["batches"], json!(1), "{ran}");
    assert_eq!(ran["action"], json!("run_script"));
    assert_eq!(ran["report"]["format"], json!("markdown"));
    assert!(ran["report"]["text"].as_str().unwrap().contains("**made Added**"), "{ran}");
    assert_eq!(level_count(&h), before + 1);
    assert_eq!(h.state().session.history().last(), Some(&"Sample: Run Script (all batches)"));
    assert_eq!(h.state().session.history().len(), history + 1);
    // Several `next` batches: one joined report and one undo step; one undo takes them all back.
    let lines = vec![request(
        &h,
        json!({"op": "plugin_script_run", "plugin": "sample", "panel": "scripts", "row": "multi", "values": {"batches": 2}}),
    )];
    let replies = ask(&mut h, lines);
    let ran = &replies[0]["ok"];
    assert_eq!(ran["batches"], json!(2), "{ran}");
    assert_eq!(ran["report"], json!({"text": "part 1\n\nall 2 parts", "format": "markdown"}));
    assert_eq!(level_count(&h), before + 3);
    assert_eq!(h.state().session.history().last(), Some(&"Sample: Run Script (all batches)"));
    assert_eq!(h.state().session.history().len(), history + 2, "the two batches are one undo step");
    h.state_mut().exec("undo", &json!({})).unwrap();
    assert_eq!(level_count(&h), before + 1, "one undo took both batches back");
    // A failing second batch keeps the first, names the batch, and leaves its level.
    let lines = vec![request(&h, json!({"op": "plugin_script_run", "plugin": "sample", "panel": "scripts", "row": "broken"}))];
    let replies = ask(&mut h, lines);
    let error = replies[0]["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("plugin `sample`")
            && error.contains("panel `scripts`")
            && error.contains("row `broken`")
            && error.contains("action `run_script`"),
        "{error}"
    );
    assert!(error.contains("batch 2 failed") && error.contains("the second batch failed after a change"), "{error}");
    assert!(error.contains("1 earlier batch stays accepted"), "{error}");
    assert_eq!(level_count(&h), before + 2, "the accepted first batch stays, the failing second is rolled back");
    assert_eq!(h.state().session.history().last(), Some(&"Sample: Run Script"));
    h.state_mut().control = None;
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn plugin_script_runs_respect_read_only_window_and_request_settings() {
    let dir = tempfile::tempdir().unwrap();
    let Some(plugins) = script_plugins(dir.path()) else { return };
    let (mut h, file) = script_window("mcp-scripts-readonly", plugins);
    let before = level_count(&h);
    // A --read-only agent may list and run a reading script, but a changing script is refused.
    let lines = vec![
        request(&h, json!({"op": "plugin_script_list", "panel": "scripts", "read_only": true})),
        request(&h, json!({"op": "plugin_script_run", "plugin": "sample", "panel": "scripts", "row": "read", "read_only": true})),
        request(
            &h,
            json!({"op": "plugin_script_run", "plugin": "sample", "panel": "scripts", "row": "one",
                   "values": {"elevation": 1000}, "read_only": true}),
        ),
    ];
    let replies = ask(&mut h, lines);
    assert_eq!(replies[0]["ok"]["scripts"].as_array().unwrap().len(), 4, "{replies:?}");
    assert_eq!(replies[1]["ok"]["action"], json!("check_script"), "{replies:?}");
    assert_eq!(replies[1]["ok"]["report"], json!({"text": format!("{before} level(s)"), "format": "text"}));
    let error = replies[2]["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("batch 1 failed") && error.contains("--read-only") && error.contains("no earlier batch was accepted"),
        "{error}"
    );
    assert_eq!(level_count(&h), before, "the read-only agent changed nothing");
    // A window that lets agents only read says so, and reading scripts still answer.
    h.state_mut().agents.edit = false;
    let lines = vec![
        request(
            &h,
            json!({"op": "plugin_script_run", "plugin": "sample", "panel": "scripts", "row": "one", "values": {"elevation": 1000}}),
        ),
        request(&h, json!({"op": "plugin_script_run", "plugin": "sample", "panel": "scripts", "row": "read"})),
    ];
    let replies = ask(&mut h, lines);
    let error = replies[0]["error"].as_str().unwrap_or_default();
    assert!(error.contains("File > Settings > Agents") && error.contains("batch 1 failed"), "{error}");
    assert_eq!(replies[1]["ok"]["action"], json!("check_script"), "{replies:?}");
    assert_eq!(level_count(&h), before);
    h.state_mut().control = None;
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_running_plugin_script_refuses_another_and_lets_agents_only_read_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let Some(plugins) = script_plugins(dir.path()) else { return };
    let (mut h, file) = script_window("mcp-scripts-busy", plugins);
    // A panel job in progress: another script is refused as busy, and ordinary agent requests may only read.
    let progress = Arc::new(bimcraft_core::progress::Progress::new());
    let job = h.state_mut().start_job_for_test("plugin:sample:scripts", Arc::clone(&progress));
    h.step();
    assert!(h.state().plugin_job.is_some());
    let wall_count = walls(&h).len();
    let history = h.state().session.history().len();
    let lines = vec![
        request(&h, json!({"op": "plugin_script_run", "plugin": "sample", "panel": "scripts", "row": "read"})),
        request(&h, json!({"op": "execute", "command": "wall", "params": {"points": [[0, 7100], [5000, 7100]]}})),
        request(&h, json!({"op": "execute", "command": "inspect"})),
        request(&h, json!({"op": "lifecycle", "action": "save", "file": file.parent().unwrap().join("saved.bimc")})),
    ];
    let replies = ask(&mut h, lines);
    let busy = replies[0]["error"].as_str().unwrap_or_default();
    assert!(busy.contains("already running"), "{busy}");
    let edit = replies[1]["error"].as_str().unwrap_or_default();
    assert!(edit.contains("plugin script is running") && edit.contains("would change the project"), "{edit}");
    assert!(replies[2]["ok"]["counts"]["wall"].is_u64(), "reads still answer while a script runs: {:?}", replies[2]);
    let save = replies[3]["error"].as_str().unwrap_or_default();
    assert!(save.contains("plugin script is running"), "{save}");
    assert_eq!((walls(&h).len(), h.state().session.history().len()), (wall_count, history), "nothing changed meanwhile");
    // The job ends: the agent edits again.
    job.send(json!({}));
    h.step();
    assert!(h.state().plugin_job.is_none());
    let lines = vec![request(&h, json!({"op": "execute", "command": "wall", "params": {"points": [[0, 7100], [5000, 7100]]}}))];
    let replies = ask(&mut h, lines);
    assert!(
        replies[0]["ok"]["ids"].as_array().is_some_and(|ids| ids.len() == 1 && ids[0].is_u64()),
        "the agent's wall was made: {replies:?}"
    );
    assert_eq!(walls(&h).len(), wall_count + 1);
    h.state_mut().control = None;
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// What the window answers to `body`, a `show` request; it draws a few frames after, as the 3D view goes there once it is drawn.
fn show(h: &mut Harness<BimApp>, mut body: Value) -> Value {
    body["op"] = json!("show");
    let line = request(h, body);
    let reply = ask(h, vec![line]).remove(0);
    h.run_steps(4);
    reply
}

/// A window whose user lets agents move the view, and the ids of its walls: four round the origin, one far from them.
fn shown_window(name: &str) -> (Harness<'static, BimApp>, Vec<Id>) {
    let (mut h, _file) = controlled(name);
    h.state_mut().exec("wall", &json!({"points": [[50000, 50000], [58000, 50000]]})).unwrap();
    h.state_mut().agents.show = true;
    h.run();
    let walls = ids(&h, "wall");
    (h, walls)
}

/// Whether plan point `p` is on screen, in the view open.
fn on_screen(h: &Harness<BimApp>, p: P2) -> bool {
    h.state().canvas.rect.contains(h.state().screen(p))
}

#[test]
fn an_agent_shows_the_elements_it_works_on_and_the_project_stays_as_it_was() {
    let (mut h, walls) = shown_window("show-elements");
    let far = P2(54000.0, 50000.0);
    h.state_mut().fit();
    assert!(show(&mut h, json!({"extent": [[0, 0], [8000, 6000]]}))["ok"].is_object());
    assert!(on_screen(&h, P2(4000.0, 3000.0)) && !on_screen(&h, far));
    let (kept, history) = (Arc::clone(&h.state().session.model), h.state().session.history().len());
    let guid = h.state().session.model.guid(walls[4]);
    let reply = show(&mut h, json!({"ids": [guid]}));
    assert_eq!(reply["ok"]["selection"][0]["id"], json!(walls[4]), "{reply}");
    assert_eq!(h.state().selection, [walls[4]]);
    assert!(on_screen(&h, far) && !on_screen(&h, P2(4000.0, 3000.0)), "the view went to the wall");
    // Going to others without taking the selection, and clearing it without going anywhere.
    assert!(show(&mut h, json!({"ids": [walls[0]], "select": false}))["ok"].is_object());
    assert_eq!(h.state().selection, [walls[4]]);
    assert!(on_screen(&h, P2(4000.0, 0.0)) && !on_screen(&h, far));
    assert_eq!(show(&mut h, json!({"ids": []}))["ok"]["selection"], json!([]));
    assert!(on_screen(&h, P2(4000.0, 0.0)));
    assert!(show(&mut h, json!({"fit": true}))["ok"].is_object());
    assert!(on_screen(&h, P2(4000.0, 0.0)) && on_screen(&h, far), "all of the plan");
    // A margin leaves room round it.
    let scale = |h: &Harness<BimApp>| h.state().canvas.view(100000).unwrap().scale;
    show(&mut h, json!({"ids": [walls[0]]}));
    let close = scale(&h);
    show(&mut h, json!({"ids": [walls[0]], "margin": 10000}));
    assert!(scale(&h) < close * 0.5, "{} {close}", scale(&h));
    assert!(Arc::ptr_eq(&kept, &h.state().session.model), "showing changes no model");
    assert_eq!(h.state().session.history().len(), history);
}

#[test]
fn an_agent_opens_every_kind_of_view_by_its_name() {
    let (mut h, walls) = shown_window("show-views");
    for (command, params) in [
        ("section", json!({"start": [0, 3000], "end": [8000, 3000], "name": "Synthetic Cut"})),
        ("elevation", json!({"facing": "north", "name": "Synthetic North"})),
        ("sheet", json!({"number": "A101", "name": "Synthetic"})),
        ("drafting_view", json!({"name": "Synthetic Detail"})),
    ] {
        h.state_mut().exec(command, &params).unwrap();
    }
    h.run();
    for (view, kind, name) in [
        (json!({"view": "Synthetic Cut"}), "section", "Synthetic Cut"),
        (json!({"view": "Level 1", "ceiling": true}), "ceiling", "Level 1"),
        (json!({"view": "Synthetic North"}), "elevation", "Synthetic North"),
        (json!({"view": "{3D}"}), "3d", "{3D}"),
        (json!({"view": "A101"}), "sheet", "A101 - Synthetic"),
        (json!({"view": "Synthetic Detail"}), "drafting", "Synthetic Detail"),
        (json!({"view": "Room Schedule"}), "schedule", "Room Schedule"),
        (json!({"view": 100000}), "plan", "Level 1"),
    ] {
        let reply = show(&mut h, view);
        assert_eq!((&reply["ok"]["active_view"]["kind"], &reply["ok"]["active_view"]["name"]), (&json!(kind), &json!(name)), "{reply}");
        assert_eq!(h.state().view_name(h.state().sheet), name);
    }
    // In a section a place is along its line and up; elements are found there by where they stand.
    let reply = show(&mut h, json!({"view": "Synthetic Cut", "ids": [walls[1]]}));
    assert!(reply["ok"].is_object(), "{reply}");
    let Sheet::Section(id) = h.state().sheet else { panic!("{:?}", h.state().sheet) };
    assert!((h.state().canvas.view(id).unwrap().cx - 8000.0).abs() < 200.0, "the east wall is at the line's end");
    // From a view that draws no walls, the plan that does.
    show(&mut h, json!({"view": "Room Schedule"}));
    assert_eq!(show(&mut h, json!({"ids": [walls[4]]}))["ok"]["active_view"]["name"], "Level 1");
    assert!(on_screen(&h, P2(54000.0, 50000.0)));
}

#[test]
fn an_agent_moves_a_3d_view_whose_camera_the_project_keeps_and_only_the_users_hand_writes_it_back() {
    let (mut h, walls) = shown_window("show-3d");
    let eye = json!({"view": "{3D}", "eye": [-9000, -9000, 9000], "target": [4000, 3000, 0], "lens": 35});
    h.state_mut().exec("camera", &eye).unwrap();
    h.run_steps(4);
    let (kept, history) = (Arc::clone(&h.state().session.model), h.state().session.history().len());
    assert_eq!(show(&mut h, json!({"view": "{3D}", "ids": [walls[4]]}))["ok"]["active_view"]["kind"], "3d");
    let at = h.state().orbit.camera.unwrap().target;
    assert!((at[0] - 54000.0).abs() < 500.0 && (at[1] - 50000.0).abs() < 500.0, "the camera looks at the wall: {at:?}");
    show(&mut h, json!({"fit": true}));
    let all = h.state().orbit.camera.unwrap();
    assert!((at[0] - all.target[0]).abs() > 5000.0, "and then at the whole model: {:?}", all.target);
    let reply = show(&mut h, json!({"extent": [[0, 0, 0], [8000, 6000, 3000]]}));
    assert!(reply["ok"].is_object(), "{reply}");
    assert_eq!(h.state().orbit.camera.unwrap().target, [4000.0, 3000.0, 1500.0]);
    h.run_steps(10);
    assert!(Arc::ptr_eq(&kept, &h.state().session.model), "the project's camera is as it was");
    assert_eq!(h.state().session.history().len(), history);
    // The user zooms on from there: that is theirs, and kept as ever.
    let middle = h.state().orbit.rect.center();
    h.hover_at(middle);
    h.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 100.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(20);
    assert!(!Arc::ptr_eq(&kept, &h.state().session.model), "the camera the user left is the project's");
}

#[test]
fn an_agent_moves_nothing_without_the_users_leave_or_while_their_hand_is_in_something() {
    let (mut h, walls) = shown_window("show-refused");
    let before = |h: &Harness<BimApp>| (h.state().sheet, h.state().selection.clone(), h.state().canvas.view(100000).map(|v| (v.cx, v.cy)));
    let was = before(&h);
    let refused = |h: &mut Harness<BimApp>, body: Value, word: &str| {
        let reply = show(h, body.clone());
        assert!(reply["error"].as_str().is_some_and(|e| e.contains(word)), "{body}: {reply}");
    };
    h.state_mut().agents.show = false;
    refused(&mut h, json!({"view": "{3D}"}), "Let agents move my view");
    h.state_mut().agents.show = true;
    // What names nothing, or no place of that view, is refused whole: the view named beside it does not open.
    refused(&mut h, json!({"view": "Level 9"}), "Level 9");
    refused(&mut h, json!({"view": walls[0]}), "is not a view");
    refused(&mut h, json!({"view": "{3D}", "ids": [walls[0], 999999]}), "999999");
    refused(&mut h, json!({"view": "{3D}", "extent": [[0, 0], [1, 1]]}), "[x, y, z]");
    refused(&mut h, json!({"view": "Room Schedule", "extent": [[0, 0], [1, 1]]}), "table");
    refused(&mut h, json!({"extent": [[0, 0, 0], [1, 1, 1]]}), "two numbers");
    refused(&mut h, json!({"view": "{3D}", "ceiling": true}), "ceiling plan");
    // The user draws a wall: the chain stays in their hand.
    h.state_mut().set_tool(Tool::Wall(vec![P2(1000.0, 1000.0)]));
    refused(&mut h, json!({"view": "{3D}"}), "tool in hand");
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(1000.0, 1000.0)]));
    h.state_mut().set_tool(Tool::Modify);
    assert_eq!(before(&h), was);
    h.state_mut().show_start_page();
    h.run();
    refused(&mut h, json!({"fit": true}), "at Home");
    let replies = ask(&mut h, vec![json!({"op": "show", "fit": true, "token": "incorrect"}).to_string()]);
    assert!(replies[0]["error"].as_str().unwrap().contains("token"));
}

#[test]
fn an_agent_that_may_only_read_still_shows() {
    let (mut h, walls) = shown_window("show-read-only");
    h.state_mut().agents.edit = false;
    let reply = show(&mut h, json!({"ids": [walls[4]], "read_only": true}));
    assert_eq!(reply["ok"]["selection"][0]["id"], json!(walls[4]), "{reply}");
}
