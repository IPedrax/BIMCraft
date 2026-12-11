//! The agents' rows of Settings and the status bar's word on the port, driven as a person drives them, headless; and a request on a real
//! connection to this machine's own address answered by the window's own `poll`. Nothing here leaves the machine.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use bimcraft_core::model::Element;
use rune::{Env, Runtime};
use serde_json::{Value, json};

use crate::app::App;
use crate::ui::{poll, view};

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

/// Lets what mounted finish fading in: a press before it may land on nothing.
fn settle(rt: &mut Runtime<App>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    settle(rt);
    let at = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    settle(rt);
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

fn walls(rt: &Runtime<App>) -> usize {
    rt.state.session.model.elements.values().filter(|e| matches!(e, Element::Wall(_))).count()
}

#[test]
fn settings_lets_agents_in_and_out_and_the_status_bar_says_how_the_port_is() {
    let mut rt = window();
    assert!(rt.find("agents-indicator").is_none(), "a shut port has no word on the bar");
    rt.update(|s, _| s.toggle_settings());
    settle(&mut rt);
    for key in ["agents-heading", "agents-listen", "agents-port", "agents-state", "agents-edit"] {
        assert!(rt.find(key).is_some(), "Settings has {key}");
    }
    assert_eq!(text_of(&rt, "agents-state").as_deref(), Some("Off: no agent can reach this window"));
    assert!(rt.find("agents-connected").is_none() && rt.find("agents-read-only").is_none());

    // Ticked, the port opens on any free one, and Settings says where agents come in.
    tap(&mut rt, "agents-listen");
    let port = rt.state.agents.control.as_ref().map(|c| c.entry.port).expect("the port is open");
    assert!(rt.state.agents.kept.listen && port != 0);
    let said = format!("Listening on 127.0.0.1, port {port}: agents connect with bimcraft-cli mcp --connect {port}");
    assert_eq!(text_of(&rt, "agents-state"), Some(said));
    assert_eq!(text_of(&rt, "agents-connected").as_deref(), Some("Agents connected: 0"));

    // Agents may only read: said under the box, and on the bar.
    tap(&mut rt, "agents-edit");
    assert!(!rt.state.agents.kept.edit && rt.find("agents-read-only").is_some());
    rt.update(|s, _| s.close_dialogs());
    settle(&mut rt);
    assert_eq!(text_of(&rt, "agents-word"), Some(format!("Agents: port {port}, read-only")), "the bar says the port");

    // A press on the bar's word opens Settings, where the rows are; unticked, the port is let go and the bar says nothing of it.
    tap(&mut rt, "agents-indicator");
    assert!(rt.state.dialogs.settings.is_some(), "Settings is open");
    tap(&mut rt, "agents-listen");
    assert!(rt.state.agents.control.is_none() && !rt.state.agents.kept.listen);
    assert_eq!(text_of(&rt, "agents-state").as_deref(), Some("Off: no agent can reach this window"));
    rt.update(|s, _| s.close_dialogs());
    settle(&mut rt);
    assert!(rt.find("agents-indicator").is_none(), "nothing of a port that is shut");
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(10), "port {port} still listens");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_request_on_the_port_is_answered_in_the_windows_own_frame_and_what_it_made_is_drawn() {
    let mut rt = window();
    rt.update(|s, _| s.set_agents(true));
    let (port, token) = {
        let entry = &rt.state.agents.control.as_ref().expect("the port is open").entry;
        (entry.port, entry.token.clone())
    };
    let (before, drawn) = (walls(&rt), rt.state.revision);
    let agent = std::thread::spawn(move || {
        let stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
        stream.set_read_timeout(Some(Duration::from_secs(20))).expect("a timeout");
        let (mut writer, mut reader) = (stream.try_clone().expect("a clone"), BufReader::new(stream));
        [
            json!({"op": "hello"}),
            json!({"op": "execute", "command": "wall", "params": {"points": [[0, 7000], [5000, 7000]]}}),
            json!({"op": "context"}),
        ]
        .into_iter()
        .map(|mut body| {
            body["token"] = json!(token);
            writeln!(writer, "{body}").expect("written");
            let mut reply = String::new();
            reader.read_line(&mut reply).expect("a reply");
            serde_json::from_str::<Value>(&reply).expect("a reply is JSON")
        })
        .collect::<Vec<_>>()
    });
    // The window's frames: the poll answers, with no help from the test.
    while !agent.is_finished() {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    let replies = agent.join().expect("the agent's thread");
    assert_eq!(replies[0]["ok"]["app"], "bimcraft", "{replies:?}");
    assert!(replies[1]["ok"].is_object(), "{replies:?}");
    assert_eq!(replies[2]["ok"]["active_view"]["kind"], "plan", "{replies:?}");
    assert_eq!(walls(&rt), before + 1, "the wall is in the window's own project");
    assert!(rt.state.revision > drawn, "and the plan was drawn again for it");
    assert!(rt.state.dirty(), "unsaved, as what the user makes is");
}
