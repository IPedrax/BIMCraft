//! The close guard driven as a person drives it, headless: Rune's `Runtime` on the app's real state and view, the hooks the window gives
//! Rune called as it calls them, a press on the dialog's buttons, the system's file dialog answered, and what the handlers asked of the
//! shell (`rt.shell_request`) read back.

use std::path::PathBuf;

use bimcraft_core::autosave::Backup;
use bimcraft_core::engine::Session;
use bimcraft_update::testing::Scratch;
use rune::{CloseResponse, Env, FileDialogKind, Key, KeyEvent, Mods, QuitResponse, Runtime, Shell};
use serde_json::json;

use super::guard::{close_request, open_files, quit_request};
use super::{on_key, view};
use crate::app::App;
use crate::app::guard::Pending;

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(on_key);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

/// A press on the element keyed `key`, once its dialog has come to rest (it opens on a spring).
fn tap(rt: &mut Runtime<App>, key: &str) {
    settle(rt);
    let at = rt.find(key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.0);
    }
}

fn wall(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let made = s.session.execute("wall", &json!({"points": [[0, 9000], [4000, 9000]]}));
        assert!(made.is_ok(), "{made:?}");
    });
    rt.frame(0.0);
}

/// The window's close request, as Rune asks it, and what the app answered.
fn ask_close(rt: &mut Runtime<App>) -> CloseResponse {
    let mut said = None;
    rt.update(|s, tx| said = Some(close_request(s, tx)));
    for _ in 0..3 {
        rt.frame(0.0);
    }
    said.expect("the hook ran")
}

fn project_file(dir: &Scratch, name: &str) -> PathBuf {
    let path = dir.0.join(name);
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).expect("a wall");
    s.execute("save", &json!({"path": path})).expect("saved");
    path
}

#[test]
fn closing_a_project_with_no_changes_closes_at_once_and_shows_no_question() {
    let mut rt = window();
    assert_eq!(ask_close(&mut rt), CloseResponse::Close);
    assert!(rt.find("unsaved-dialog").is_none() && rt.shell_request.is_none());
}

#[test]
fn closing_with_changes_asks_and_each_button_answers() {
    let mut rt = window();
    wall(&mut rt);
    assert_eq!(ask_close(&mut rt), CloseResponse::Defer, "the window stays");
    settle(&mut rt);
    assert!(rt.find("unsaved-dialog").is_some(), "the question is up");
    let title = rt.elements().into_iter().filter_map(|e| e.text).find(|t| t.starts_with("Save changes to"));
    assert!(title.is_some_and(|t| t.ends_with('?')), "it names the project");
    for key in ["unsaved-save", "unsaved-discard", "unsaved-cancel"] {
        assert!(rt.find(key).is_some(), "{key}");
    }

    tap(&mut rt, "unsaved-cancel");
    assert!(rt.state.guard.asking.is_none() && rt.find("unsaved-dialog").is_none(), "Cancel puts it away");
    assert!(rt.shell_request.is_none() && rt.state.dirty(), "and closes nothing");

    ask_close(&mut rt);
    tap(&mut rt, "unsaved-discard");
    assert_eq!(rt.shell_request.take(), Some(Shell::Close), "Don't Save closes the window");
    assert!(rt.state.dirty(), "and saves nothing");
}

#[test]
fn escape_cancels_the_question_and_the_plans_keys_are_not_read_while_it_is_up() {
    let mut rt = window();
    wall(&mut rt);
    let wall_id = rt.state.session.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).expect("a wall");
    rt.update(|s, _| s.select(vec![wall_id]));
    ask_close(&mut rt);
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Delete, mods: Mods::default() });
    for _ in 0..2 {
        rt.frame(0.0);
    }
    assert!(rt.state.session.model.elements.get(wall_id).is_some(), "Delete is not the plan's while the question is up");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    for _ in 0..2 {
        rt.frame(0.0);
    }
    assert!(rt.state.guard.asking.is_none() && rt.shell_request.is_none(), "Escape is Cancel");
}

#[test]
fn save_asks_where_for_a_project_with_no_file_and_closes_only_when_it_is_saved() {
    let dir = Scratch::new("guard-ui-save");
    let file = dir.0.join("house.bimc");
    let mut rt = window();
    wall(&mut rt);
    ask_close(&mut rt);
    tap(&mut rt, "unsaved-save");
    assert_eq!(rt.file_dialog().map(|(kind, _)| kind), Some(FileDialogKind::Save), "it asks where");
    rt.resolve_file_dialog(None).expect("a cancelled dialog");
    for _ in 0..3 {
        rt.frame(0.0);
    }
    assert!(rt.shell_request.is_none() && rt.state.dirty() && !file.exists(), "a cancelled Save As closes nothing");

    ask_close(&mut rt);
    tap(&mut rt, "unsaved-save");
    rt.resolve_file_dialog(Some(file.clone())).expect("the dialog answers");
    for _ in 0..3 {
        rt.frame(0.0);
    }
    assert!(file.exists() && !rt.state.dirty(), "saved: {:?}", rt.state.message);
    assert_eq!(rt.shell_request.take(), Some(Shell::Close), "and then the window closes");
}

#[test]
fn save_goes_to_the_projects_file_and_a_save_that_fails_leaves_the_window() {
    let dir = Scratch::new("guard-ui-save-file");
    let file = dir.0.join("house.bimc");
    let mut rt = window();
    rt.update(|s, _| {
        assert!(s.save_as(file.clone()), "{:?}", s.message);
    });
    wall(&mut rt);
    ask_close(&mut rt);
    tap(&mut rt, "unsaved-save");
    assert!(rt.file_dialog().is_none(), "a project with a file saves without asking");
    assert_eq!(rt.shell_request.take(), Some(Shell::Close));
    assert!(!rt.state.dirty());

    let mut rt = window();
    wall(&mut rt);
    rt.update(|s, _| s.session.path = Some(dir.0.join("no-such-folder").join("house.bimc")));
    ask_close(&mut rt);
    tap(&mut rt, "unsaved-save");
    assert!(rt.shell_request.is_none() && rt.state.dirty(), "the window stays, with its changes");
    assert!(rt.state.message.is_some(), "and the status bar says why");
}

#[test]
fn a_macos_quit_asks_as_a_close_does() {
    let mut rt = window();
    let mut said = None;
    rt.update(|s, tx| said = Some(quit_request(s, tx)));
    assert_eq!(said, Some(QuitResponse::Quit));
    wall(&mut rt);
    rt.update(|s, tx| said = Some(quit_request(s, tx)));
    rt.frame(0.0);
    assert_eq!(said, Some(QuitResponse::Defer), "the Dock's Quit waits for the answer");
    assert!(rt.state.guard.asking.is_some());
}

#[test]
fn a_project_dropped_on_the_window_opens_and_asks_first_when_the_project_has_changes() {
    let dir = Scratch::new("guard-ui-drop");
    let (a, b) = (project_file(&dir, "a.bimc"), project_file(&dir, "b.bimc"));
    let mut rt = window();
    let plan = rt.find("plan").expect("the plan");
    rt.drop_files(vec![a.clone()], Some(plan));
    rt.frame(0.0);
    assert_eq!(rt.state.session.path.as_deref(), Some(a.as_path()), "a drop anywhere opens it");

    wall(&mut rt);
    let plan = rt.find("plan").expect("the plan");
    rt.drop_files(vec![b.clone()], Some(plan));
    rt.frame(0.0);
    assert_eq!(rt.state.guard.asking, Some(Pending::OpenPath(b.clone())), "with changes it asks");
    assert_eq!(rt.state.session.path.as_deref(), Some(a.as_path()));
    settle(&mut rt);
    tap(&mut rt, "unsaved-discard");
    assert_eq!(rt.state.session.path.as_deref(), Some(b.as_path()), "Don't Save opens it");
    assert!(rt.shell_request.is_none(), "and the window stays");
}

#[test]
fn a_file_the_system_opens_with_the_app_is_a_drop_without_the_pointer() {
    let dir = Scratch::new("guard-ui-with");
    let file = project_file(&dir, "a.bimc");
    let mut rt = window();
    rt.update(|s, tx| open_files(s, std::slice::from_ref(&file), tx));
    rt.frame(0.0);
    assert_eq!(rt.state.session.path.as_deref(), Some(file.as_path()));
}

#[test]
fn the_top_bars_open_asks_first_when_the_project_has_changes() {
    let dir = Scratch::new("guard-ui-open");
    let file = project_file(&dir, "a.bimc");
    let mut rt = window();
    wall(&mut rt);
    tap(&mut rt, "open");
    assert_eq!(rt.file_dialog().map(|(kind, _)| kind), Some(FileDialogKind::Open));
    rt.resolve_file_dialog(Some(file.clone())).expect("the dialog answers");
    for _ in 0..3 {
        rt.frame(0.0);
    }
    assert_eq!(rt.state.guard.asking, Some(Pending::OpenPath(file)), "it asks, and opens nothing yet");
    assert!(rt.state.session.path.is_none());
}

#[test]
fn a_recovery_copy_is_a_window_of_its_own_and_a_copy_that_will_not_open_is_said_inside_it() {
    let dir = Scratch::new("guard-ui-recover");
    let mut rt = window();
    assert!(rt.find("recover-dialog").is_none(), "nothing is offered when nothing was found");
    let missing = Backup { path: dir.0.join("gone.bimb"), project: None };
    rt.update(|s, _| {
        s.autosave.candidates.push(missing);
        s.autosave.show_recovery = true;
    });
    settle(&mut rt);
    assert!(rt.find("recover-dialog").is_some());
    let name = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("recover-name")).and_then(|e| e.text);
    assert_eq!(name.as_deref(), Some("Untitled project"));

    tap(&mut rt, "recover-recover");
    assert!(rt.find("recover-error").is_some(), "the copy would not open: the reason is in the dialog");
    assert!(rt.state.autosave.show_recovery && !rt.state.dirty(), "which stays, and the project is as it was");

    tap(&mut rt, "recover-postpone");
    assert!(rt.find("recover-dialog").is_none() && !rt.state.autosave.show_recovery, "Postpone puts it away");
    assert_eq!(rt.state.autosave.candidates.len(), 1, "and keeps the copy");
}

#[test]
fn a_recovery_over_changes_gives_way_to_the_question_about_them() {
    let mut rt = window();
    wall(&mut rt);
    rt.update(|s, _| {
        s.autosave.candidates.push(Backup { path: PathBuf::from("/no/such/copy.bimb"), project: None });
        s.autosave.show_recovery = true;
    });
    settle(&mut rt);
    assert!(rt.find("recover-dialog").is_some() && rt.find("unsaved-dialog").is_none());
    tap(&mut rt, "recover-recover");
    assert!(rt.state.guard.asking.is_some(), "Recover over changes asks first");
    settle(&mut rt);
    assert!(rt.find("unsaved-dialog").is_some() && rt.find("recover-dialog").is_none(), "one window at a time");
}

#[test]
fn find_and_settings_do_not_open_under_the_question() {
    let mut rt = window();
    wall(&mut rt);
    ask_close(&mut rt);
    settle(&mut rt);
    for key in [Key::Command('k'), Key::Command(',')] {
        rt.key(KeyEvent { key, mods: Mods { cmd: true, ..Mods::default() } });
        for _ in 0..2 {
            rt.frame(0.0);
        }
    }
    assert!(rt.state.dialogs.find.is_none() && rt.state.dialogs.settings.is_none(), "no other dialog opens under the question");
    assert!(rt.state.guard.asking.is_some() && rt.find("unsaved-dialog").is_some(), "which is still up");
}

#[test]
fn the_start_dialogs_new_asks_first_and_the_answer_does_it() {
    let walls = |rt: &Runtime<App>| rt.state.session.model.elements.values().filter(|e| e.category() == "wall").count();
    let mut rt = window();
    wall(&mut rt);
    assert!(walls(&rt) > 0);
    rt.update(|s, _| s.open_start());
    tap(&mut rt, "start-new");
    assert!(rt.state.guard.asking.is_some() && rt.state.dialogs.start.is_none(), "the question replaces the Start dialog");
    assert!(walls(&rt) > 0, "nothing is replaced before the answer");
    settle(&mut rt);
    assert!(rt.find("unsaved-dialog").is_some() && rt.find("start-new").is_none(), "one window at a time");

    tap(&mut rt, "unsaved-discard");
    assert!(!rt.state.dirty() && rt.state.guard.asking.is_none() && walls(&rt) == 0, "Don't Save, and New began");
    assert!(rt.shell_request.is_none(), "the window stays");
}
