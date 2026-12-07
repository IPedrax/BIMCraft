//! The agents' door through the app, with no window: an agent on a real connection to this machine's own address, on a thread of its own,
//! while the test runs the window's pump as its frames do; and requests put into a port that has no socket, for what a socket cannot make
//! happen on time. Nothing here leaves the machine, and nothing writes the user's own bridge file or settings.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use bimcraft_core::bridge::{Entry, Request};
use bimcraft_core::family::Category;
use bimcraft_core::model::Element;
use bimcraft_core::schedule;
use bimcraft_update::testing::{Fake, Scratch, release_json};
use bimcraft_update::{Handover, LATEST_URL, Target, Updater, Version};
use serde_json::{Value, json};

use super::*;
use crate::app::updater::Press;

/// A folder of a test's own: tests run side by side.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-rune-agents-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}

/// The sample house with the control port open on any free one, and its bridge file in a folder of the test's own.
fn controlled(name: &str) -> (App, PathBuf) {
    let file = folder(name).join("bridge.json");
    let mut app = App::sample();
    app.agents.file = Some(file.clone());
    app.set_agents(true);
    assert!(app.agents.control.is_some(), "{:?}", app.agents.failed);
    (app, file)
}

fn entry(app: &App) -> Entry {
    app.agents.control.as_ref().expect("an open port").entry.clone()
}

fn walls(app: &App) -> usize {
    app.session.model.elements.values().filter(|e| matches!(e, Element::Wall(_))).count()
}

/// A request line with the window's token.
fn request(app: &App, mut body: Value) -> String {
    body["token"] = json!(entry(app).token);
    body.to_string()
}

/// The window's frames, until the thread of the agent has finished.
fn serve<T>(app: &mut App, agent: std::thread::JoinHandle<T>) -> T {
    while !agent.is_finished() {
        app.control_pump();
        std::thread::sleep(Duration::from_millis(2));
    }
    agent.join().expect("the agent's thread")
}

/// An agent on a thread of its own sends each of `lines` and reads the reply to each, while the window goes on.
fn ask(app: &mut App, lines: Vec<String>) -> Vec<Value> {
    let port = entry(app).port;
    let agent = std::thread::spawn(move || {
        let stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
        stream.set_read_timeout(Some(Duration::from_secs(20))).expect("a timeout");
        let (mut writer, mut reader) = (stream.try_clone().expect("a clone"), BufReader::new(stream));
        let mut replies = Vec::new();
        for line in lines {
            writeln!(writer, "{line}").expect("written");
            let mut reply = String::new();
            if reader.read_line(&mut reply).expect("a reply") == 0 {
                break;
            }
            replies.push(serde_json::from_str::<Value>(&reply).expect("a reply is JSON"));
        }
        replies
    });
    serve(app, agent)
}

/// What the window says of its selection and view, to an agent that asks.
fn context(app: &mut App) -> Value {
    let line = request(app, json!({"op": "context"}));
    ask(app, vec![line]).remove(0)
}

/// Frames until `done` holds of the window, or ten seconds.
fn until(app: &mut App, done: impl Fn(&App) -> bool) -> bool {
    let start = Instant::now();
    while !done(app) && start.elapsed() < Duration::from_secs(10) {
        app.control_pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    done(app)
}

/// An open port with no socket, and a way to put requests into it.
fn detached() -> (App, Sender<Asked>) {
    let mut app = App::sample();
    let (control, tx) = Control::detached();
    app.agents.control = Some(control);
    (app, tx)
}

/// A request in the port, the receiver of its reply, and the flag an agent that gives up raises.
fn put(tx: &Sender<Asked>, request: Request) -> (Receiver<String>, Arc<AtomicBool>) {
    let (reply, answer) = channel();
    let abandoned = Arc::new(AtomicBool::new(false));
    tx.send(Asked { request, reply, abandoned: Arc::clone(&abandoned) }).expect("the window listens");
    (answer, abandoned)
}

fn wall(y: i32) -> Request {
    Request::Execute { command: "wall".into(), params: json!({"points": [[0, y], [5000, y]]}), read_only: false }
}

#[test]
fn an_agent_works_on_the_project_the_window_has_open_and_the_user_sees_it_and_can_undo_it() {
    let (mut app, file) = controlled("works");
    let (before, drawn) = (walls(&app), app.revision);
    let lines = vec![
        request(&app, json!({"op": "hello"})),
        request(&app, json!({"op": "execute", "command": "wall", "params": {"points": [[0, 7000], [5000, 7000]]}})),
        request(
            &app,
            json!({"op": "script", "text": "wall {\"points\": [[0, 8000], [5000, 8000]]}\nwall {\"points\": [[0, 9000], [5000, 9000]]}", "atomic": true}),
        ),
        request(&app, json!({"op": "execute", "command": "inspect"})),
    ];
    let replies = ask(&mut app, lines);
    assert_eq!(replies.len(), 4, "{replies:?}");
    assert_eq!(replies[0]["ok"]["app"], "bimcraft");
    assert_eq!(replies[0]["ok"]["project"], json!(app.session.model.name));
    assert!(replies[1]["ok"].is_object() && replies[2]["ok"].as_array().is_some_and(|a| a.len() == 2), "{replies:?}");
    assert_eq!(replies[3]["ok"]["counts"]["wall"], json!(before + 3), "the agent sees the window's own project, with what it made");
    // In the window: three walls more, unsaved, each a step the user can undo (the script's one), and the plan drawn again.
    assert_eq!(walls(&app), before + 3);
    assert!(app.dirty());
    assert_eq!(app.session.history().iter().rev().take(2).copied().collect::<Vec<_>>(), ["Script", "Wall"]);
    assert!(app.revision > drawn, "what an agent changed is drawn");
    assert!(app.undo(), "{:?}", app.message);
    assert_eq!(walls(&app), before + 1, "the user's undo takes back the agent's script");
    // The file is there for as long as the window has the port, and goes with it.
    assert!(file.exists());
    let port = entry(&app).port;
    app.control_close();
    assert!(!file.exists() && app.agents.control.is_none(), "the window going closes the port and takes the file");
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(10), "port {port} still listens");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn what_an_agent_only_reads_is_not_drawn_again() {
    let (mut app, _file) = controlled("reads");
    let (model, drawn) = (Arc::clone(&app.session.model), app.revision);
    let lines = vec![request(&app, json!({"op": "hello"})), request(&app, json!({"op": "execute", "command": "inspect"}))];
    assert_eq!(ask(&mut app, lines).len(), 2);
    assert!(Arc::ptr_eq(&model, &app.session.model) && app.revision == drawn, "nothing changed, so nothing was made again");
}

#[test]
fn what_would_replace_the_project_an_error_and_a_line_that_is_no_request_are_each_turned_away() {
    let (mut app, _file) = controlled("refused");
    let model = Arc::clone(&app.session.model);
    let lines = vec![
        request(&app, json!({"op": "execute", "command": "new", "params": {}})),
        request(&app, json!({"op": "execute", "command": "OPEN", "params": {"path": "/nowhere.bimcraft"}})),
        request(&app, json!({"op": "script", "text": "wall {\"points\": [[0, 7000], [5000, 7000]]}\nnew", "atomic": false})),
        request(&app, json!({"op": "execute", "command": "door", "params": {"at": [99000, 99000]}})),
        "{not json".to_string(),
        request(&app, json!({"op": "teleport"})),
    ];
    let replies = ask(&mut app, lines);
    let errors: Vec<&str> = replies.iter().map(|r| r["error"].as_str().unwrap_or("")).collect();
    assert!(errors[0].contains("would replace the project") && errors[1].contains("would replace the project"), "{errors:?}");
    assert!(errors[2].starts_with("line 2: ") && errors[2].contains("`new`"), "{errors:?}");
    assert!(errors[3].contains("no wall") && errors[4].starts_with("not JSON") && errors[5].contains("unknown op"), "{errors:?}");
    assert!(Arc::ptr_eq(&model, &app.session.model), "nothing changed in the project");
}

#[test]
fn a_window_that_lets_agents_only_read_refuses_their_edits_says_why_and_still_answers_what_reads() {
    let (mut app, _file) = controlled("read-only");
    let (before, model) = (walls(&app), Arc::clone(&app.session.model));
    app.set_agents_edit(false);
    let lines = vec![
        request(&app, json!({"op": "hello"})),
        request(&app, json!({"op": "execute", "command": "wall", "params": {"points": [[0, 7000], [5000, 7000]]}})),
        request(&app, json!({"op": "script", "text": "inspect\nwall {\"points\": [[0, 8000], [5000, 8000]]}", "atomic": true})),
        request(&app, json!({"op": "execute", "command": "undo"})),
        request(&app, json!({"op": "execute", "command": "open", "params": {"path": "/nowhere.bimcraft"}})),
        request(&app, json!({"op": "execute", "command": "inspect"})),
        request(&app, json!({"op": "context"})),
    ];
    let replies = ask(&mut app, lines);
    assert_eq!(replies[0]["ok"]["read_only"], true, "the hello says so: {replies:?}");
    for reply in &replies[1..4] {
        let e = reply["error"].as_str().unwrap_or_default();
        assert!(e.contains("read-only for agents") && e.contains("File > Settings > Agents"), "{reply}");
    }
    let e = replies[4]["error"].as_str().unwrap_or_default();
    assert!(e.contains("would replace the project") && e.contains("File > Open"), "{e}");
    assert_eq!(replies[5]["ok"]["counts"]["wall"], json!(before), "what reads answers: {replies:?}");
    assert!(replies[6]["ok"].is_object(), "and so does the context: {replies:?}");
    assert!(Arc::ptr_eq(&model, &app.session.model) && !app.dirty(), "nothing changed in the project");
    // The connection's thread drops the agent from the count when it sees the agent hang up, a little after the agent's reply.
    let idle = format!("Agents: port {}, read-only", entry(&app).port);
    assert!(until(&mut app, |a| a.agents_state() == idle), "{}", app.agents_state());
    // The user's own edits are theirs to make: the window's session is not read-only.
    assert!(app.session.read_only.is_none());
    let made = app.session.execute("wall", &json!({"points": [[0, 9000], [5000, 9000]]}));
    assert!(made.is_ok(), "{made:?}");
    assert_eq!(walls(&app), before + 1);
    // Let edit again, and the same agent's wall goes in.
    app.set_agents_edit(true);
    let line = request(&app, json!({"op": "execute", "command": "wall", "params": {"points": [[0, 7000], [5000, 7000]]}}));
    assert!(ask(&mut app, vec![line])[0]["ok"].is_object());
    assert_eq!(walls(&app), before + 2);
}

#[test]
fn a_request_whose_agent_has_given_up_is_not_done_and_the_next_one_is() {
    let (mut app, tx) = detached();
    let before = walls(&app);
    let (never, gave_up) = put(&tx, wall(7000));
    gave_up.store(true, Ordering::SeqCst);
    let (answer, _) = put(&tx, wall(8000));
    let (changed, due) = app.control_pump();
    assert!(changed && due.is_none());
    assert_eq!(walls(&app), before + 1, "only the wall somebody was waiting for");
    assert!(answer.try_recv().is_ok_and(|r| r.contains("\"ok\"")));
    assert!(never.try_recv().is_err(), "nobody is told what nobody asked for");
}

#[test]
fn a_frame_answers_so_many_requests_and_asks_to_come_back_for_the_rest() {
    let (mut app, tx) = detached();
    let answers: Vec<_> = (0..PER_FRAME + 4).map(|_| put(&tx, Request::Hello).0).collect();
    let answered = |answers: &[Receiver<String>]| answers.iter().filter(|a| a.try_recv().is_ok()).count();
    assert_eq!(app.control_pump(), (true, Some(0.0)), "full: the window comes back at once");
    assert_eq!(answered(&answers), PER_FRAME);
    assert_eq!(app.control_pump(), (true, None), "the rest, and nothing waits");
    assert_eq!(answered(&answers), 4);
    assert_eq!(app.control_pump(), (false, None), "an idle frame changes nothing");
}

/// An updater that has downloaded 0.5.0 and been told to install it: the hand-over is a stand-in.
fn installing(scratch: &Scratch) -> Updater {
    const INSTALLER: &[u8] = b"pretend this is an installer";
    let url = format!("https://github.com/IPedrax/BIMCraft/releases/download/v0.5.0/{}", Target::Windows.asset_name("0.5.0"));
    let net = Arc::new(Fake::default().answer(LATEST_URL, release_json("v0.5.0", Some(INSTALLER))).answer(&url, INSTALLER));
    let mut u = Updater::new(net, Version::new(0, 4, 0), Some(scratch.0.join("update.json")), || {})
        .inline()
        .target(Some(Target::Windows))
        .in_folder(scratch.0.clone())
        .handing_over(|_: &Handover| Ok(()));
    u.check_at_startup();
    u.poll();
    u.update_now();
    u.poll();
    u
}

#[test]
fn nothing_is_answered_while_an_update_is_being_put_in_place() {
    let scratch = Scratch::new("rune-agents-installing");
    let (mut app, tx) = detached();
    app.attach_updater(installing(&scratch), None);
    app.updater_press(Press::Restart);
    assert!(matches!(app.updater_banner(), Some(Banner::Installing { .. })), "{:?}", app.updater_banner());
    let (waiting, _) = put(&tx, wall(7000));
    let before = walls(&app);
    assert_eq!(app.control_pump(), (false, Some(HELD)), "held, and looked at again soon");
    assert!(waiting.try_recv().is_err() && walls(&app) == before, "the project is about to be replaced: the request waits");
    // The same window with nothing being installed answers it.
    app.updater = None;
    assert_eq!(app.control_pump(), (true, None));
    assert!(waiting.try_recv().is_ok_and(|r| r.contains("\"ok\"")) && walls(&app) == before + 1);
}

#[test]
fn the_window_says_how_many_agents_are_connected_and_draws_again_when_one_comes_or_goes() {
    let (mut app, _file) = controlled("count");
    let (port, token) = (entry(&app).port, entry(&app).token);
    assert_eq!(app.agents_state(), format!("Agents: port {port}"));
    let agent = std::thread::spawn(move || {
        let stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
        stream.set_read_timeout(Some(Duration::from_secs(20))).expect("a timeout");
        let (mut writer, mut reader) = (stream.try_clone().expect("a clone"), BufReader::new(stream));
        writeln!(writer, "{}", json!({"token": token, "op": "hello"})).expect("written");
        let mut reply = String::new();
        reader.read_line(&mut reply).expect("a reply");
        (writer, reader, reply)
    });
    let (writer, reader, reply) = serve(&mut app, agent);
    assert!(reply.contains("bimcraft"), "{reply}");
    assert!(until(&mut app, |a| a.agents_state() == "Agents: 1 connected"), "{}", app.agents_state());
    // The window has seen it, so that the next change it is told of is the agent's going.
    app.control_pump();
    drop((writer, reader));
    let start = Instant::now();
    let mut told = false;
    while !told && start.elapsed() < Duration::from_secs(10) {
        told = app.control_pump().0;
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(told, "the window draws again for an agent that has gone");
    assert_eq!(app.agents_state(), format!("Agents: port {port}"));
}

#[test]
fn the_context_is_what_the_user_has_selected_and_is_looking_at() {
    let (mut app, _file) = controlled("context");
    let id = app.session.execute("wall", &json!({"points": [[0, 7000], [5000, 7000]]})).expect("a wall")["ids"][0].as_u64().expect("an id");
    app.select(vec![id]);
    let reply = context(&mut app);
    let ok = &reply["ok"];
    assert_eq!(ok["project"], json!(app.session.model.name), "{reply}");
    assert_eq!(ok["selection"], json!([{"id": id, "guid": app.session.model.guid(id), "category": "wall"}]));
    assert_eq!(ok["active_view"]["kind"], "plan");
    assert_eq!(ok["active_view"]["name"], json!(app.level_name));
    assert_eq!(ok["active_view"]["id"], json!(app.level));
    assert_eq!(ok["active_view"]["guid"], json!(app.level.map(|l| app.session.model.guid(l))));
    // The selection is the model's, not a view's: it is told while another view is shown, and when the user clears it.
    app.select(Vec::new());
    assert_eq!(context(&mut app)["ok"]["selection"], json!([]));
    // An element that has gone from the model is not told even before the window has tidied its selection.
    app.select(vec![id]);
    app.session.execute("delete", &json!({"ids": [id]})).expect("deleted");
    assert_eq!(app.selection, vec![id], "not tidied yet");
    assert_eq!(context(&mut app)["ok"]["selection"], json!([]));
    // A view the model no longer has is no view at all.
    app.view = ViewKind::Sheet(999_999);
    assert_eq!(context(&mut app)["ok"]["active_view"], Value::Null);
}

#[test]
fn the_context_does_not_change_the_project_asks_no_edit_right_and_needs_the_token() {
    let (mut app, _file) = controlled("context-read");
    app.set_agents_edit(false);
    let (model, history) = (Arc::clone(&app.session.model), app.session.history().len());
    assert!(context(&mut app)["ok"].is_object(), "available to an agent that may only read");
    assert!(Arc::ptr_eq(&model, &app.session.model) && app.session.history().len() == history, "no change, no undo step");
    for line in [json!({"op": "context"}), json!({"op": "context", "token": "incorrect"})] {
        let replies = ask(&mut app, vec![line.to_string()]);
        assert_eq!(replies.len(), 1);
        assert!(replies[0]["error"].as_str().is_some_and(|e| e.contains("token")), "{replies:?}");
        assert!(replies[0].get("ok").is_none(), "the selection and the view are not told to one without the token");
    }
}

#[test]
fn the_view_on_screen_is_told_by_its_kind_name_and_element() {
    let (mut app, _file) = controlled("views");
    let level = app.level.expect("a level");
    let id_of = |made: Result<Value, String>| made.expect("made")["id"].as_u64().expect("an id");
    let section = id_of(app.session.execute("section", &json!({"start": [0, 3000], "end": [8000, 3000], "name": "Synthetic Cut"})));
    let elevation = id_of(app.session.execute("elevation", &json!({"facing": "north", "name": "Synthetic North"})));
    let sheet = id_of(app.session.execute("sheet", &json!({"number": "Z999", "name": "Synthetic"})));
    let level_name = app.level_name.clone();
    let dependent =
        id_of(app.session.execute("duplicate_view", &json!({"view": level_name, "mode": "dependent", "name": "Synthetic Dependent"})));
    let rooms = schedule::standard(&app.session.model, "room").0;
    let default_3d = app.session.model.default_3d();
    let cases = [
        (ViewKind::Plan(level), "plan", level_name.clone(), Some(level)),
        (ViewKind::Ceiling(level), "ceiling", level_name, Some(level)),
        (ViewKind::Plan(dependent), "plan", "Synthetic Dependent".to_string(), Some(dependent)),
        (ViewKind::Section(section), "section", "Synthetic Cut".to_string(), Some(section)),
        (ViewKind::Section(elevation), "elevation", "Synthetic North".to_string(), Some(elevation)),
        (ViewKind::Sheet(sheet), "sheet", "Z999 - Synthetic".to_string(), Some(sheet)),
        (ViewKind::View3D(None), "3d", "{3D}".to_string(), default_3d),
        (ViewKind::Schedule("room"), "schedule", "Room Schedule".to_string(), rooms),
    ];
    for (view, kind, name, id) in cases {
        assert!(app.open_view(view) || app.view == view, "{view:?} is shown");
        let reply = context(&mut app);
        let active = &reply["ok"]["active_view"];
        assert_eq!((&active["kind"], &active["name"]), (&json!(kind), &json!(name)), "{reply}");
        assert_eq!(active["id"], json!(id), "{reply}");
        assert_eq!(active["guid"], json!(id.map(|id| app.session.model.guid(id))), "{reply}");
    }
}

#[test]
fn a_family_document_is_the_view_while_it_has_the_window() {
    let (mut app, _file) = controlled("family");
    assert!(app.new_family(Category::Door));
    let reply = context(&mut app);
    assert_eq!(reply["ok"]["active_view"], json!({"kind": "family", "name": "Family1", "id": null, "guid": null}), "{reply}");
}

#[test]
fn the_flag_opens_the_port_and_says_so_and_settings_open_the_one_they_keep() {
    let dir = folder("setup");
    let (settings, bridge_file) = (dir.join("settings.json"), dir.join("bridge.json"));
    let wake: Waker = Arc::new(|| {});
    // `--control 0`: any free port, told in the status bar and the bridge file, and kept nowhere: it is for this run.
    let mut app = App::sample();
    app.prefs.path = Some(settings.clone());
    app.control_setup(Arc::clone(&wake), &[OsString::from("--control"), OsString::from("0")], Some(bridge_file.clone()));
    let port = entry(&app).port;
    assert_eq!(bridge::read_entry(&bridge_file).map(|e| e.port), Some(port));
    let said = app.message.clone().unwrap_or_default();
    assert!(said.contains(&format!("mcp --connect {port}")), "{said}");
    assert!(!app.agents.kept.listen && !settings.exists(), "the flag is for this run only");
    drop(app);
    assert!(!bridge_file.exists(), "the window going takes its file");
    // Settings that keep the port open: the next start opens it, quietly, as they say (here, agents may only read).
    std::fs::write(&settings, r#"{"theme": "light", "agents": {"listen": true, "port": 0, "edit": false}}"#).expect("a settings file");
    let mut again = App::sample();
    again.prefs.path = Some(settings.clone());
    again.control_setup(Arc::clone(&wake), &[], Some(bridge_file.clone()));
    assert!(again.agents.control.is_some() && again.message.is_none(), "{:?} {:?}", again.agents.failed, again.message);
    assert_eq!(again.agents_state(), format!("Agents: port {}, read-only", entry(&again).port));
    assert_eq!(again.agents.port_edit.text, "0", "the Port box shows the port that is kept");
    // The flag has its say first: one port, not two.
    let mut both = App::sample();
    both.prefs.path = Some(settings.clone());
    both.control_setup(Arc::clone(&wake), &[OsString::from("--control"), OsString::from("0")], None);
    assert!(both.agents.control.is_some() && both.message.as_deref().is_some_and(|m| m.contains("mcp --connect")));
    // A port that is taken is said, and the window goes on without one.
    let taken = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
    let busy = taken.local_addr().expect("an address").port();
    std::fs::write(&settings, format!(r#"{{"agents": {{"listen": true, "port": {busy}}}}}"#)).expect("a settings file");
    let mut third = App::sample();
    third.prefs.path = Some(settings.clone());
    third.control_setup(Arc::clone(&wake), &[], None);
    assert!(third.agents.control.is_none());
    assert!(third.message.as_deref().is_some_and(|m| m.contains("Couldn't listen on port")), "{:?}", third.message);
    assert_eq!(third.agents.failed, third.message);
    // A flag with no port, or a wrong one, is said too.
    for flags in [vec!["--control"], vec!["--control", "http"]] {
        let mut wrong = App::sample();
        let args: Vec<OsString> = flags.into_iter().map(OsString::from).collect();
        wrong.control_setup(Arc::clone(&wake), &args, None);
        assert!(wrong.agents.control.is_none() && wrong.message.is_some(), "{:?}", wrong.message);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_keep_what_the_agents_may_do_in_the_file_and_leave_the_rest_of_it() {
    let dir = folder("kept");
    let settings = dir.join("settings.json");
    std::fs::write(&settings, r#"{"theme": "light", "accent": [1, 2, 3]}"#).expect("a settings file");
    let mut app = App::sample();
    app.prefs.path = Some(settings.clone());
    app.set_agents(true);
    app.set_agents_edit(false);
    let file: Value = serde_json::from_str(&std::fs::read_to_string(&settings).expect("the file")).expect("JSON");
    assert_eq!(file["agents"], json!({"listen": true, "port": 0, "edit": false}));
    assert_eq!((&file["theme"], &file["accent"]), (&json!("light"), &json!([1, 2, 3])), "the others' keys are as they were");
    assert!(app.agents.control.is_some(), "ticked, the port is open now");
    app.set_agents(false);
    assert!(app.agents.control.is_none() && app.agents.failed.is_none(), "unticked, it is closed");
    assert!(!kept::load(&settings).listen && !kept::load(&settings).edit, "and kept closed, and read-only");
    // A file that cannot be written is said in the status bar, and the box still does what it was asked.
    app.prefs.path = Some(dir.join("a-file").join("settings.json"));
    std::fs::write(dir.join("a-file"), "in the way").expect("a file where a folder is wanted");
    app.set_agents(true);
    assert!(app.agents.control.is_some(), "the port is open for this run");
    assert!(app.message.as_deref().is_some_and(|m| m.starts_with("Couldn't save the setting")), "{:?}", app.message);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_port_typed_in_settings_is_kept_an_open_port_moves_to_it_and_what_is_no_port_is_put_back() {
    let dir = folder("port");
    let settings = dir.join("settings.json");
    let mut app = App::sample();
    app.prefs.path = Some(settings.clone());
    app.agents.file = Some(dir.join("bridge.json"));
    app.set_agents(true);
    // A port that is free now: bound and let go.
    let free = TcpListener::bind(("127.0.0.1", 0)).expect("a port").local_addr().expect("an address").port();
    app.agents.port_edit = TextEdit::new(format!(" {free} "));
    app.agents_port_typed();
    assert_eq!(app.agents.kept.port, free);
    assert_eq!(entry(&app).port, free, "the open port moved to it: {:?}", app.agents.failed);
    assert_eq!(bridge::read_entry(&dir.join("bridge.json")).map(|e| e.port), Some(free), "and its file says so");
    assert_eq!(kept::load(&settings).port, free, "and it is kept");
    // Not a port: the box goes back to the one kept, and nothing moves.
    for bad in ["abc", "70000", "-1", ""] {
        app.agents.port_edit = TextEdit::new(bad);
        app.agents_port_typed();
        assert_eq!(app.agents.port_edit.text, free.to_string(), "{bad:?} is put back");
        assert_eq!((app.agents.kept.port, entry(&app).port), (free, free));
    }
    // 0 is any port: the open one stays where it is.
    app.agents.port_edit = TextEdit::new("0");
    app.agents_port_typed();
    assert_eq!((app.agents.kept.port, entry(&app).port), (0, free), "a port that is open is any port");
    // A port that is taken is said, and the open one stays.
    let taken = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
    let busy = taken.local_addr().expect("an address").port();
    app.agents.port_edit = TextEdit::new(busy.to_string());
    app.agents_port_typed();
    assert_eq!(entry(&app).port, free, "the port that was open stays open");
    assert!(app.agents.failed.as_deref().is_some_and(|m| m.contains("Couldn't listen on port")), "{:?}", app.agents.failed);
    let _ = std::fs::remove_dir_all(&dir);
}
