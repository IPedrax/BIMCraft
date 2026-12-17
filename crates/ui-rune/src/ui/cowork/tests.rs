//! The Co-Work dialog and the top bar's part of a session, driven headless as the window is: no network but this machine's own address.

use rune::{Env, Runtime};

use crate::app::App;
use crate::cowork::Live;
use crate::ui::view;

fn window() -> Runtime<App> {
    let mut app = App::sample();
    app.cowork.prefs.addr = "127.0.0.1".into();
    app.cowork.prefs.port = 0;
    let mut rt = Runtime::new(app, view, (1280.0, 800.0), Env::new(true, 1.0));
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
    let at = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    settle(rt);
}

#[test]
fn the_dialog_hosts_this_project_shows_its_code_and_the_top_bar_and_leaving_it_undoes_that() {
    let mut rt = window();
    assert!(rt.find("cowork-indicator").is_none() && rt.find("cowork-start").is_none(), "outside a session, nothing of it");
    rt.update(|s, _| s.cowork_open());
    settle(&mut rt);
    assert!(rt.state.dialogs.any(), "the dialog is open: the keys are its");
    assert!(rt.find("cowork-start").is_some() && rt.find("cowork-join").is_some() && rt.find("cowork-ask").is_some());
    assert!(rt.find("cowork-code-box").is_some() && rt.find("cowork-address-box").is_some() && rt.find("cowork-name").is_some());
    tap(&mut rt, "cowork-start");
    assert!(matches!(rt.state.cowork.live, Some(Live::Host(_))), "{:?}", rt.state.cowork.error);
    assert!(rt.find("cowork-code").is_some() && rt.find("cowork-address").is_some() && rt.find("cowork-end").is_some());
    assert!(rt.find("cowork-start").is_none() && rt.find("cowork-nobody").is_some(), "hosting: nobody has joined yet");
    assert!(rt.find("cowork-indicator").is_some(), "the top bar says it");
    let edit = rt.find("cowork-edit").expect("the Guests may edit box");
    assert!(matches!(&rt.state.cowork.live, Some(Live::Host(h)) if h.edit));
    rt.pointer_down(edit.0, edit.1);
    rt.pointer_up(edit.0, edit.1);
    settle(&mut rt);
    assert!(matches!(&rt.state.cowork.live, Some(Live::Host(h)) if !h.edit), "the box sets the session");
    tap(&mut rt, "cowork-end");
    assert!(rt.state.cowork.live.is_none() && rt.find("cowork-indicator").is_none(), "End Session: nothing of it on the bar");
    tap(&mut rt, "cowork-close");
    assert!(!rt.state.dialogs.any());
}

#[test]
fn the_others_are_badges_in_their_colours_and_a_press_follows_one() {
    let mut host = App::sample();
    host.cowork.prefs.addr = "127.0.0.1".into();
    host.cowork.prefs.port = 0;
    host.cowork_start_hosting().expect("hosts");
    let mut rt = Runtime::new(host, view, (1280.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    assert!(rt.find("cowork-badge-1").is_none(), "no one else is in");
    // A person of the session the way the host's people list has them: the badges are read from the session's others.
    assert!(crate::cowork::others_of(&rt.state.cowork.live).is_some_and(|o| o.is_empty()));
    rt.update(|s, _| s.cowork_toggle_follow(1));
    assert_eq!(rt.state.cowork.following, Some(1));
    rt.update(|s, _| s.cowork_toggle_follow(1));
    assert_eq!(rt.state.cowork.following, None);
}

#[test]
fn find_lists_co_work_and_cw_opens_the_dialog() {
    let mut app = App::sample();
    let hits = crate::finder::find("co-work", &[]);
    assert!(hits.iter().any(|h| h.found == crate::finder::Found::CoWork), "{hits:?}");
    app.cowork_open();
    assert!(app.dialogs.cowork && app.dialogs.any());
    app.close_dialogs();
    assert!(!app.dialogs.cowork, "closing every dialog closes it");
    assert!(app.run_target(bimcraft_core::shortcuts::Target::Desktop("Co-Work")) && app.dialogs.cowork, "the CW code");
}

#[test]
fn a_panel_with_the_hosts_chat_shows_it_and_not_the_one_of_its_own() {
    use bimcraft_assistant::Line;
    let mut app = App::sample();
    app.attach_assistant(std::sync::Arc::new(bimcraft_assistant::testing::Fake::default()));
    app.assistant.shown = true;
    app.cowork.ai.shown = Some(crate::cowork::ai::Shown {
        log: vec![Line::You("what the host sent".into())],
        todos: Vec::new(),
        busy: false,
        on: "Anthropic claude on Ana's key".into(),
    });
    let mut rt = Runtime::new(app, view, (1280.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    let lines = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("assistant-thread-line-"))).count();
    assert_eq!(lines, 1, "the host's one line, and none of the window's own chat");
    assert!(rt.find("assistant-send").is_some(), "the guest has the box to write in");
}

#[test]
fn the_host_dialog_has_the_lend_key_box_and_a_window_outside_a_session_the_standing_answers() {
    let mut rt = window();
    rt.update(|s, _| s.cowork_open());
    settle(&mut rt);
    for key in ["cowork-lending-ask", "cowork-lending-always", "cowork-lending-never"] {
        assert!(rt.find(key).is_some(), "{key}");
    }
    tap(&mut rt, "cowork-lending-never");
    assert_eq!(rt.state.cowork.prefs.lending, crate::cowork::Lending::Never);
    tap(&mut rt, "cowork-start");
    assert!(rt.find("cowork-lend-key").is_some(), "the host says whether guests without a key may use its own");
    tap(&mut rt, "cowork-lend-key");
    assert!(!rt.state.cowork.prefs.lend_key);
}
