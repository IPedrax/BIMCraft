//! The close guard with no window: what asks, what each answer does, what waits for a family document, and what an update going in holds.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bimcraft_core::engine::Session;
use bimcraft_core::family::Category;
use bimcraft_update::testing::{Fake, Scratch, release_json};
use bimcraft_update::{Handover, LATEST_URL, Target, Updater, Version};
use serde_json::json;

use super::{Choice, Next, Pending};
use crate::app::App;
use crate::app::updater::{Banner, Press};
use crate::family::DocId;
use crate::family::exists::Choice as DocChoice;

fn wall(app: &mut App) {
    let made = app.session.execute("wall", &json!({"points": [[0, 9000], [4000, 9000]]}));
    assert!(made.is_ok(), "{made:?}");
}

fn walls(session: &Session) -> usize {
    session.model.elements.values().filter(|e| e.category() == "wall").count()
}

/// A project file in `dir`: the empty project with one wall.
fn project_file(dir: &Scratch, name: &str) -> PathBuf {
    let path = dir.0.join(name);
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).expect("a wall");
    s.execute("save", &json!({"path": path})).expect("saved");
    path
}

#[test]
fn closing_a_project_with_no_changes_closes_at_once() {
    let mut app = App::sample();
    assert!(app.close_asked());
    assert!(app.guard.asking.is_none() && !app.guard_asking());
}

#[test]
fn closing_with_changes_asks_and_the_window_stays_until_it_is_answered() {
    let mut app = App::sample();
    wall(&mut app);
    assert!(app.dirty());
    assert!(!app.close_asked(), "the window stays");
    assert_eq!(app.guard.asking, Some(Pending::Close));
    assert!(app.guard_asking());
    assert!(!app.close_asked(), "a second request while the question is up changes nothing");
    assert_eq!(app.guard.asking, Some(Pending::Close));

    assert_eq!(app.answer_unsaved(Choice::Cancel), Next::Nothing);
    assert!(app.guard.asking.is_none() && app.dirty(), "Cancel closes nothing and keeps the changes");

    assert!(!app.close_asked());
    assert_eq!(app.answer_unsaved(Choice::Discard), Next::Close, "Don't Save closes");
    assert!(app.dirty(), "and saves nothing");
    assert_eq!(app.answer_unsaved(Choice::Save), Next::Nothing, "an answer with no question is nothing");
}

#[test]
fn save_writes_the_projects_file_and_then_closes() {
    let dir = Scratch::new("guard-save");
    let file = dir.0.join("house.bimc");
    let mut app = App::sample();
    assert!(app.save_as(file.clone()), "{:?}", app.message);
    wall(&mut app);
    assert!(!app.close_asked());
    assert_eq!(app.answer_unsaved(Choice::Save), Next::Close);
    assert!(!app.dirty(), "saved");
    let mut saved = Session::new();
    saved.execute("open", &json!({"path": file})).expect("the file opens");
    assert_eq!(walls(&saved), walls(&app.session), "with the wall in it");
}

#[test]
fn a_project_with_no_file_asks_where_and_closes_only_once_it_is_saved() {
    let dir = Scratch::new("guard-save-as");
    let file = dir.0.join("house.bimc");
    let mut app = App::sample();
    wall(&mut app);
    assert!(!app.close_asked());
    assert_eq!(app.answer_unsaved(Choice::Save), Next::SaveAs(Pending::Close));
    // The window asks the system's dialog; a cancelled one never comes back here, so nothing closed and nothing was saved.
    assert!(app.dirty() && !file.exists() && app.guard.asking.is_none());
    assert_eq!(app.saved_as_then(Pending::Close, file.clone()), Next::Close);
    assert!(file.exists() && !app.dirty());
}

#[test]
fn a_save_that_fails_does_not_close() {
    let dir = Scratch::new("guard-save-fails");
    let mut app = App::sample();
    wall(&mut app);
    app.session.path = Some(dir.0.join("no-such-folder").join("house.bimc"));
    assert!(!app.close_asked());
    assert_eq!(app.answer_unsaved(Choice::Save), Next::Nothing, "the window stays");
    assert!(app.dirty() && app.message.is_some(), "the changes are still unsaved, and the status bar says why: {:?}", app.message);
    // Nor does a Save As to a place that cannot be written.
    let bad = dir.0.join("no-such-folder").join("again.bimc");
    assert_eq!(app.saved_as_then(Pending::Close, bad), Next::Nothing);
    assert!(app.dirty());
}

/// A project with a family `Family1` whose document, open on a type nobody saved or loaded, is behind the project's window.
fn with_changed_family() -> (App, DocId) {
    let mut app = App::sample();
    assert!(app.new_family(Category::Furniture));
    let made = app.families.active.expect("the document shown");
    assert!(app.load_family(made, true), "{:?}", app.message);
    assert!(app.edit_family("Family1"));
    let id = app.families.active.expect("a document");
    app.families.get_mut(id).expect("open").edit(json!({"types": {"1200 x 600": {"Width": 1200.0}}})).expect("a type added");
    app.show_project();
    assert!(app.dirty() && app.families.get(id).expect("open").unsaved());
    (app, id)
}

#[test]
fn a_family_document_with_changes_is_asked_about_first_and_the_close_goes_on_when_it_is_answered() {
    let (mut app, id) = with_changed_family();
    assert!(!app.close_asked(), "the document's question comes first");
    assert_eq!(app.families.closing, Some(id));
    assert_eq!(app.families.active, Some(id), "its window is shown, to ask in");
    assert!(app.guard.asking.is_none());
    assert_eq!(app.guard_poll(), (false, false), "nothing goes on before the answer");

    assert!(app.answer_close(DocChoice::Discard));
    assert_eq!(app.guard_poll(), (true, false), "the project's question is next, and the window is not closed yet");
    assert_eq!(app.guard.asking, Some(Pending::Close));
    assert!(app.families.active.is_none(), "the project's window is shown for it");
    assert_eq!(app.answer_unsaved(Choice::Discard), Next::Close);
}

#[test]
fn cancelling_a_family_documents_question_calls_the_close_off() {
    let (mut app, id) = with_changed_family();
    assert!(!app.close_asked());
    assert!(app.answer_close(DocChoice::Cancel));
    assert_eq!(app.guard_poll(), (true, false));
    assert!(app.guard.asking.is_none() && app.families.get(id).is_some(), "the document stays, and no question about the project follows");
    assert_eq!(app.guard_poll(), (false, false), "and the close is not waiting any more");
}

#[test]
fn a_clean_project_with_a_clean_document_closes_at_once() {
    let mut app = App::sample();
    assert!(app.new_family(Category::Furniture));
    assert!(app.close_asked(), "a blank document has nothing unsaved");
}

const INSTALLER: &[u8] = b"pretend this is an installer";

/// A window whose update is going in: the install is a stand-in, so the updater stays in its `Installing` state.
fn installing(scratch: &Scratch) -> App {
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
    let mut app = App::sample();
    app.attach_updater(u, None);
    app.updater_press(Press::Restart);
    assert!(matches!(app.updater_banner(), Some(Banner::Installing { .. })));
    app
}

#[test]
fn an_update_going_in_holds_the_window_without_a_question_and_a_file_handed_over_meanwhile_is_dropped() {
    let scratch = Scratch::new("guard-installing");
    let mut app = installing(&scratch);
    assert!(!app.close_asked(), "the window closes by itself when the update is in");
    assert!(app.guard.asking.is_none());
    wall(&mut app);
    assert!(!app.close_asked() && app.guard.asking.is_none(), "with changes too: no question while it goes in");
    app.open_requested(&[scratch.0.join("a.bimc")]);
    assert!(app.guard.asking.is_none() && app.message.is_none(), "a file handed over meanwhile is dropped, not kept for later");
}

#[test]
fn a_file_from_the_system_opens_the_last_one_and_asks_first_when_the_project_has_changes() {
    let dir = Scratch::new("guard-open");
    let (a, b) = (project_file(&dir, "a.bimc"), project_file(&dir, "b.bimc"));
    let mut app = App::sample();
    app.open_requested(&[a.clone(), b.clone()]);
    assert_eq!(app.session.path.as_deref(), Some(b.as_path()), "the last one wins, and at once when nothing is lost");
    assert!(!app.dirty());

    wall(&mut app);
    app.open_requested(std::slice::from_ref(&a));
    assert_eq!(app.guard.asking, Some(Pending::OpenPath(a.clone())));
    assert_eq!(app.session.path.as_deref(), Some(b.as_path()), "nothing opens before the answer");
    app.open_requested(std::slice::from_ref(&b));
    assert_eq!(app.guard.asking, Some(Pending::OpenPath(a.clone())), "a second file is dropped: the question on screen comes first");

    assert_eq!(app.answer_unsaved(Choice::Cancel), Next::Nothing);
    assert!(app.dirty() && app.session.path.as_deref() == Some(b.as_path()), "Cancel opens nothing");
    app.open_requested(std::slice::from_ref(&a));
    assert_eq!(app.answer_unsaved(Choice::Discard), Next::Nothing, "opening is not the window's to do");
    assert_eq!(app.session.path.as_deref(), Some(a.as_path()));
    assert!(!app.dirty(), "the project that came in is as saved");
}

#[test]
fn save_then_open_saves_the_old_project_first() {
    let dir = Scratch::new("guard-save-open");
    let (a, b) = (project_file(&dir, "a.bimc"), dir.0.join("b.bimc"));
    let mut app = App::sample();
    assert!(app.open_path(a.clone()));
    wall(&mut app);
    let walls_before = walls(&app.session);
    app.open_requested(std::slice::from_ref(&b));
    assert_eq!(app.answer_unsaved(Choice::Save), Next::Nothing);
    let mut saved = Session::new();
    saved.execute("open", &json!({"path": a})).expect("the old project's file");
    assert_eq!(walls(&saved), walls_before, "the old project went to its file before the other was asked for");
    assert!(app.message.is_some(), "and the file that does not exist is said");
}

#[test]
fn a_family_file_opens_at_once_whatever_the_project_has() {
    let dir = Scratch::new("guard-family");
    let mut app = App::sample();
    wall(&mut app);
    app.open_requested(&[dir.0.join("chair.bimf")]);
    assert!(app.guard.asking.is_none(), "a family replaces nothing, so nothing is asked");
    assert!(app.message.is_some(), "the file that is not there is said");
}

#[test]
fn a_file_the_window_does_not_open_is_left_alone_with_no_question() {
    let dir = Scratch::new("guard-ignored");
    let a = project_file(&dir, "a.bimc");
    let mut app = App::sample();
    wall(&mut app);
    for name in ["photo.png", "notes", "drawing.dxf", "archive.zip"] {
        app.open_requested(&[dir.0.join(name)]);
        assert!(app.guard.asking.is_none() && app.message.is_none(), "{name}: nothing is asked and nothing is said");
    }
    assert!(app.dirty(), "and nothing was given up");

    // A project among them counts even when it is not the last; so do an IFC and a `.json`, in any case.
    app.open_requested(&[a.clone(), dir.0.join("photo.png")]);
    assert_eq!(app.guard.asking, Some(Pending::OpenPath(a)));
    assert_eq!(app.answer_unsaved(Choice::Cancel), Next::Nothing);
    for name in ["HOUSE.IFC", "old.json", "A.BimC", "tpl.bimt"] {
        app.open_requested(&[dir.0.join(name)]);
        assert_eq!(app.guard.asking, Some(Pending::OpenPath(dir.0.join(name))), "{name}");
        assert_eq!(app.answer_unsaved(Choice::Cancel), Next::Nothing);
    }
}

#[test]
fn a_save_as_to_an_export_writes_the_file_but_neither_saves_the_project_nor_goes_on() {
    let dir = Scratch::new("guard-export");
    for name in ["house.ifc", "house.bimt"] {
        let file = dir.0.join(name);
        let mut app = App::sample();
        wall(&mut app);
        assert!(!app.close_asked());
        assert_eq!(app.answer_unsaved(Choice::Save), Next::SaveAs(Pending::Close));
        assert_eq!(app.saved_as_then(Pending::Close, file.clone()), Next::Nothing, "{name}: an export is not a save, so the window stays");
        assert!(file.exists(), "{name}: the export itself was written ({:?})", app.message);
        assert!(app.dirty() && !app.has_file(), "{name}: the project is still unsaved, with no file");
        // The top bar's Save As to the same kind of file is no save either.
        assert!(app.save_as(file) && app.dirty() && !app.has_file(), "{name}");
    }
}

/// What the Start dialog's New, sample house and Open each do, as a test names them.
fn start(app: &mut App, name: &str, file: &Path) -> bool {
    match name {
        "New" => app.start_new(),
        "the sample house" => app.start_sample(),
        _ => app.start_open(file),
    }
}

#[test]
fn the_start_dialogs_new_sample_and_open_ask_first_when_the_project_has_changes() {
    let dir = Scratch::new("guard-start");
    let file = project_file(&dir, "a.bimc");
    let sample = walls(&App::sample().session);
    for name in ["New", "the sample house", "a recent file"] {
        let mut app = App::sample();
        wall(&mut app);
        let before = walls(&app.session);
        app.open_start();
        assert!(!start(&mut app, name, &file), "{name}: asked, not done");
        assert!(app.guard.asking.is_some() && app.dialogs.start.is_none(), "{name}: the question is the one window");
        assert_eq!(walls(&app.session), before, "{name}: nothing is replaced before the answer");

        assert_eq!(app.answer_unsaved(Choice::Cancel), Next::Nothing);
        assert!(app.dirty() && walls(&app.session) == before, "{name}: Cancel replaces nothing and keeps the changes");

        assert!(!start(&mut app, name, &file), "{name}");
        assert_eq!(app.answer_unsaved(Choice::Discard), Next::Nothing, "{name}: replacing is not the window's to do");
        assert!(!app.dirty() && app.guard.asking.is_none(), "{name}: the project that came in is as saved");
        let now = match name {
            "New" => 0,
            "the sample house" => sample,
            _ => 1,
        };
        assert_eq!(walls(&app.session), now, "{name}");
    }
}

#[test]
fn a_clean_project_goes_straight_through_the_start_dialog() {
    let dir = Scratch::new("guard-start-clean");
    let file = project_file(&dir, "a.bimc");
    for name in ["New", "the sample house", "a recent file"] {
        let mut app = App::sample();
        app.open_start();
        assert!(start(&mut app, name, &file), "{name}: {:?}", app.message);
        assert!(app.guard.asking.is_none() && app.dialogs.start.is_none(), "{name}: no question, and the dialog goes");
    }
}

#[test]
fn save_then_new_saves_the_old_project_first() {
    let dir = Scratch::new("guard-save-new");
    let a = project_file(&dir, "a.bimc");
    let mut app = App::sample();
    assert!(app.open_path(a.clone()));
    wall(&mut app);
    let before = walls(&app.session);
    assert!(!app.start_new());
    assert_eq!(app.answer_unsaved(Choice::Save), Next::Nothing);
    let mut saved = Session::new();
    saved.execute("open", &json!({"path": a})).expect("the old project's file");
    assert_eq!(walls(&saved), before, "the old project went to its file before the new one began");
    assert_eq!(walls(&app.session), 0, "and then the new one began");
}

#[test]
fn a_form_that_replaces_the_project_asks_first_when_the_project_has_changes() {
    let mut app = App::sample();
    wall(&mut app);
    let before = walls(&app.session);
    assert!(app.open_command("new"));
    assert!(!app.run_form(), "asked, not run");
    assert!(matches!(&app.guard.asking, Some(Pending::Replace(id, _)) if id.as_str() == "new"), "{:?}", app.guard.asking);
    assert!(!app.dialogs.any(), "the form goes: the question is the one window");
    assert_eq!(walls(&app.session), before, "nothing is replaced before the answer");

    assert_eq!(app.answer_unsaved(Choice::Discard), Next::Nothing);
    assert_eq!(walls(&app.session), 0, "Don't Save, and the command ran");
    assert!(!app.dirty() && app.message.is_none());
}

#[test]
fn a_command_that_would_not_run_once_answered_says_why_and_keeps_the_changes() {
    let mut app = App::sample();
    wall(&mut app);
    let before = walls(&app.session);
    let missing = Pending::Replace("open".into(), json!({"path": "/no/such/project.bimc"}));
    assert!(app.asked_first(missing));
    assert_eq!(app.answer_unsaved(Choice::Discard), Next::Nothing);
    assert!(app.message.is_some(), "the form is gone, so the status bar says why");
    assert!(app.dirty() && walls(&app.session) == before, "the project is as it was");
    assert!(!app.autosave.given_up, "and its changes are not given up");
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_text_is_refused_and_does_not_crash() {
    use std::os::unix::ffi::OsStrExt;
    let bad = PathBuf::from(std::ffi::OsStr::from_bytes(b"/no/such/folder/\xff.bimc"));
    let mut app = App::sample();
    assert!(!app.open_path(bad.clone()) && app.message.is_some(), "an open that cannot be said in text is refused");
    app.message = None;
    assert!(!app.save_as(bad) && app.message.is_some(), "and so is a save");
}
