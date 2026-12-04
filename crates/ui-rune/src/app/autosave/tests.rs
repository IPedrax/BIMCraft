//! Recovery copies with no window: the worker on a folder of the test's own, the clock moved by hand, and each notice waited for.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bimcraft_core::autosave::backup_path;
use bimcraft_core::engine::Session;
use bimcraft_update::testing::Scratch;
use serde_json::json;

use crate::app::App;
use crate::app::guard::{Choice, Next, Pending};
use crate::profile::Profile;
use crate::project::{Source, Start};

fn wall(app: &mut App, y: i32) {
    let made = app.session.execute("wall", &json!({"points": [[0, y], [4000, y]]}));
    assert!(made.is_ok(), "{made:?}");
}

fn walls(session: &Session) -> usize {
    session.model.elements.values().filter(|e| e.category() == "wall").count()
}

/// The sample house with recovery copies on, in a folder of the test's own.
fn app_in(dir: &Scratch) -> App {
    let mut app = App::sample();
    app.enable_autosave(dir.0.join("temp"), &Start::default());
    app
}

/// Polls the window until `done`, as its frames would.
fn until(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(app) {
        app.poll_autosave();
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Everything the worker was asked has been answered.
fn quiet(app: &mut App) {
    until(app, "the worker to be idle", |a| a.autosave.discovering == 0 && a.autosave.removing == 0 && !a.autosave.busy);
}

/// A window with a change in it and its first snapshot written: where that is.
fn snapshotted(app: &mut App) -> PathBuf {
    until(app, "discovery", |a| a.autosave.discovering == 0);
    let copy = app.autosave.active.clone().expect("a place for the copy");
    wall(app, 9000);
    app.autosave.next_due = 0.0;
    app.poll_autosave();
    until(app, "the snapshot", |a| !a.autosave.busy);
    assert!(copy.exists(), "the snapshot is written");
    copy
}

/// A healthy project file, and the recovery copy beside it that a window left with one more wall in it.
fn project_with_copy(dir: &Scratch) -> (PathBuf, Session) {
    let project = dir.0.join("house.bimc");
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).expect("a wall");
    s.execute("save", &json!({"path": project})).expect("saved");
    s.execute("wall", &json!({"points": [[0, 9000], [4000, 9000]]})).expect("another wall");
    s.execute("autosave", &json!({"path": backup_path(&project)})).expect("the copy");
    (project, s)
}

#[test]
fn a_project_with_changes_is_snapshotted_when_due_and_a_save_takes_the_copy_away() {
    let dir = Scratch::new("autosave-due");
    let mut app = app_in(&dir);
    until(&mut app, "discovery", |a| a.autosave.discovering == 0);
    let copy = app.autosave.active.clone().expect("a place for the copy");
    assert_eq!(copy.parent(), Some(dir.0.join("temp").as_path()), "an untitled project's copy is in the recovery folder");
    assert_eq!(app.poll_autosave(), (false, Some(120.0)), "two minutes to the first, and nothing else to come back for");

    // As saved, nothing is written.
    app.autosave.next_due = 0.0;
    app.poll_autosave();
    assert!(!app.autosave.busy && !copy.exists());

    // With a change, a snapshot goes, and the window comes back for the worker's note.
    wall(&mut app, 9000);
    app.autosave.next_due = 0.0;
    assert_eq!(app.poll_autosave().1, Some(0.05));
    assert!(app.autosave.busy);
    until(&mut app, "the snapshot", |a| !a.autosave.busy);
    let mut back = Session::new();
    back.execute("recover", &json!({"path": copy})).expect("the copy recovers");
    assert_eq!(walls(&back), walls(&app.session), "the copy is the project as it was");

    // The same project is not written twice.
    app.autosave.next_due = 0.0;
    app.poll_autosave();
    assert!(!app.autosave.busy, "nothing has changed since");

    // A save makes it needless: it goes, and the next goes beside the file.
    let file = dir.0.join("house.bimc");
    assert!(app.save_as(file.clone()), "{:?}", app.message);
    quiet(&mut app);
    assert!(!copy.exists(), "a save takes the recovery copy away");
    assert_eq!(app.autosave.active.as_deref(), Some(backup_path(&file).as_path()));
}

#[test]
fn the_interval_comes_from_settings_json_and_zero_is_off() {
    let dir = Scratch::new("autosave-interval");
    let settings = dir.0.join("settings.json");
    let minutes = |text: &str| {
        std::fs::write(&settings, text).expect("a settings file");
        let mut app = App::sample();
        app.use_settings(settings.clone(), false);
        app.enable_autosave(dir.0.join("temp"), &Start::default());
        app
    };
    assert_eq!(minutes(r#"{"autosave_minutes": 7}"#).autosave.interval_minutes, 7);
    assert_eq!(minutes(r#"{"theme": "dark"}"#).autosave.interval_minutes, 2, "two when it says nothing");
    assert_eq!(minutes(r#"{"autosave_minutes": 500}"#).autosave.interval_minutes, 2, "and when it says what is not believed");
    let mut off = minutes(r#"{"autosave_minutes": 0}"#);
    assert_eq!(off.autosave.interval_minutes, 0);
    until(&mut off, "discovery", |a| a.autosave.discovering == 0);
    wall(&mut off, 9000);
    off.autosave.next_due = 0.0;
    assert_eq!(off.poll_autosave(), (false, None), "off: no timer to come back for");
    assert!(!off.autosave.busy, "and no snapshot");
}

#[test]
fn closing_takes_the_copy_of_a_clean_project_and_of_changes_given_up_and_keeps_the_rest() {
    let dir = Scratch::new("autosave-exit");
    let mut app = app_in(&dir);
    let copy = snapshotted(&mut app);
    app.autosave_exit();
    assert!(copy.exists(), "changes nobody gave up keep their copy for the next start");

    // Asked, and given up: the exit asks the worker to take it, and gives it a moment. A loaded runner may need longer than a window
    // would wait, so the test waits for the worker with a generous deadline.
    assert!(!app.close_asked());
    assert_eq!(app.answer_unsaved(Choice::Discard), Next::Close);
    app.autosave_exit();
    until(&mut app, "the copy to go", |_| !copy.exists());

    // A project as saved has none to keep, a stale one included.
    let clean_dir = Scratch::new("autosave-exit-clean");
    let mut clean = app_in(&clean_dir);
    until(&mut clean, "discovery", |a| a.autosave.discovering == 0);
    let stale = clean.autosave.active.clone().expect("a place");
    std::fs::create_dir_all(stale.parent().expect("a folder")).expect("the folder");
    std::fs::write(&stale, b"stale").expect("a stale copy");
    clean.autosave_exit();
    until(&mut clean, "the stale copy to go", |_| !stale.exists());
}

#[test]
fn a_project_replaced_with_changes_nobody_answered_for_keeps_its_copy_and_a_discard_does_not() {
    let dir = Scratch::new("autosave-replaced");
    let mut app = app_in(&dir);
    let copy = snapshotted(&mut app);
    assert!(!app.start_new() && app.guard.asking.is_some(), "New asks first, and replaces nothing until it is answered");
    assert_eq!(app.answer_unsaved(Choice::Cancel), Next::Nothing);
    quiet(&mut app);
    assert!(copy.exists() && app.dirty(), "Cancel keeps the changes and their copy");
    // A path that does not ask first (what a Revit or DWG reader would be) keeps the copy of changes nobody answered for.
    assert!(app.exec("new", &json!({})).is_ok());
    app.forget_old_project();
    quiet(&mut app);
    assert!(copy.exists(), "the changes were never answered for: the next start offers them");
    assert_ne!(app.autosave.active.as_ref(), Some(&copy), "and the new project has a place of its own");

    let other = dir.0.join("other.bimc");
    Session::new().execute("save", &json!({"path": other})).expect("a project");
    let discard_dir = Scratch::new("autosave-discard");
    let mut app = app_in(&discard_dir);
    let copy = snapshotted(&mut app);
    app.open_requested(std::slice::from_ref(&other));
    assert_eq!(app.guard.asking, Some(Pending::OpenPath(other.clone())));
    assert_eq!(app.answer_unsaved(Choice::Discard), Next::Nothing);
    quiet(&mut app);
    assert!(!copy.exists(), "Don't Save, and the other project opened: the changes are given up, and so is their copy");
    assert_eq!(app.session.path.as_deref(), Some(other.as_path()));
}

#[test]
fn giving_the_changes_up_for_a_file_that_would_not_open_keeps_them_and_their_copy() {
    let dir = Scratch::new("autosave-refused");
    let mut app = app_in(&dir);
    let copy = snapshotted(&mut app);
    let missing = dir.0.join("not-there.bimc");
    app.open_requested(std::slice::from_ref(&missing));
    assert_eq!(app.answer_unsaved(Choice::Discard), Next::Nothing);
    assert!(app.message.is_some() && app.dirty(), "the file did not open, and the project is as it was");
    app.autosave_exit();
    assert!(copy.exists(), "so the changes are still unsaved, and the exit keeps their copy");
}

#[test]
fn a_copy_beside_a_project_is_offered_and_recover_opens_it_as_unsaved_work() {
    let dir = Scratch::new("autosave-recover");
    let (project, earlier) = project_with_copy(&dir);
    let copy = backup_path(&project);
    let mut app = app_in(&dir);
    assert!(app.open_path(project.clone()));
    until(&mut app, "the copy to be found", |a| a.autosave.show_recovery);
    assert_eq!(app.autosave.candidates.len(), 1);
    assert!(app.recovery_asking() && app.guard_asking());

    // Postpone leaves it be; Recover on a project as saved needs no question.
    app.recovery_postpone();
    assert!(!app.recovery_asking() && copy.exists());
    app.autosave.show_recovery = true;
    app.recovery_recover();
    assert!(app.guard.asking.is_none());
    assert_eq!(walls(&app.session), walls(&earlier), "the copy is the project now");
    assert!(app.dirty(), "work nobody has saved");
    assert_eq!(app.session.path.as_deref(), Some(project.as_path()));
    assert!(app.autosave.candidates.is_empty() && !app.autosave.show_recovery);
    assert_eq!(app.autosave.active.as_deref(), Some(copy.as_path()), "the snapshots go on to the same copy");
    quiet(&mut app);
    assert!(copy.exists(), "which is not taken away: it holds the work");

    // Saving it is what makes the copy needless.
    assert!(app.save());
    quiet(&mut app);
    assert!(!copy.exists());
}

#[test]
fn discard_deletes_the_copy_and_the_dialog_goes_when_the_worker_says_so() {
    let dir = Scratch::new("autosave-discard-copy");
    let (project, _) = project_with_copy(&dir);
    let copy = backup_path(&project);
    let mut app = app_in(&dir);
    assert!(app.open_path(project));
    until(&mut app, "the copy to be found", |a| a.autosave.show_recovery);
    app.recovery_discard();
    app.recovery_discard();
    until(&mut app, "the copy to go", |a| a.autosave.candidates.is_empty());
    assert!(!copy.exists() && !app.autosave.show_recovery && !app.recovery_asking());
}

#[test]
fn a_recovery_over_a_project_with_changes_asks_first() {
    let dir = Scratch::new("autosave-recover-asks");
    let (project, earlier) = project_with_copy(&dir);
    let mut app = app_in(&dir);
    assert!(app.open_path(project.clone()));
    until(&mut app, "the copy to be found", |a| a.autosave.show_recovery);
    wall(&mut app, 12_000);
    wall(&mut app, 15_000);
    app.recovery_recover();
    let backup = app.autosave.candidates.first().cloned().expect("the copy");
    assert_eq!(app.guard.asking, Some(Pending::Recover(backup)));
    assert!(!app.recovery_asking() && app.guard_asking(), "the question about the changes is the one on screen");
    assert_eq!(app.answer_unsaved(Choice::Cancel), Next::Nothing);
    assert_ne!(walls(&app.session), walls(&earlier), "Cancel recovers nothing");

    app.autosave.show_recovery = true;
    app.recovery_recover();
    assert_eq!(app.answer_unsaved(Choice::Discard), Next::Nothing);
    assert_eq!(walls(&app.session), walls(&earlier), "Don't Save, and the copy is the project");
}

#[test]
fn a_dont_save_for_a_recovery_does_not_give_up_the_recovered_work_nor_its_copy() {
    let dir = Scratch::new("autosave-recover-given-up");
    let (project, earlier) = project_with_copy(&dir);
    let copy = backup_path(&project);
    let mut app = app_in(&dir);
    assert!(app.open_path(project.clone()));
    until(&mut app, "the copy to be found", |a| a.autosave.show_recovery);
    wall(&mut app, 12_000);
    app.recovery_recover();
    assert_eq!(app.answer_unsaved(Choice::Discard), Next::Nothing);
    assert_eq!(walls(&app.session), walls(&earlier), "the copy is the project now");
    assert!(app.dirty(), "work nobody has saved");
    assert!(!app.autosave.given_up, "the changes given up were the old project's, not the recovered ones");
    quiet(&mut app);

    // Closing now has changes nobody answered for: the question comes back, and the copy is not taken.
    assert!(!app.close_asked() && app.guard.asking == Some(Pending::Close));
    assert_eq!(app.answer_unsaved(Choice::Cancel), Next::Nothing);
    app.autosave_exit();
    quiet(&mut app);
    assert!(copy.exists(), "the exit keeps the copy of work that is not saved");
}

#[test]
fn a_copy_that_will_not_open_says_why_and_leaves_the_project_as_it_was() {
    let dir = Scratch::new("autosave-recover-bad");
    let (project, _) = project_with_copy(&dir);
    std::fs::write(backup_path(&project), b"truncated").expect("a damaged copy");
    let mut app = app_in(&dir);
    assert!(app.open_path(project));
    until(&mut app, "the copy to be found", |a| a.autosave.show_recovery);
    let before = app.session.model.clone();
    app.recovery_recover();
    assert!(app.autosave.recovery_error.is_some() && app.autosave.show_recovery, "the dialog stays, with the reason");
    assert!(std::sync::Arc::ptr_eq(&before, &app.session.model) && !app.dirty());
}

#[test]
fn a_project_that_would_not_open_offers_the_copy_beside_it() {
    let dir = Scratch::new("autosave-broken");
    let (project, _) = project_with_copy(&dir);
    std::fs::write(&project, b"{ not a project").expect("a damaged project");
    let start = Start { source: Source::File(project.clone()), profile: Profile::Bimcraft };
    let mut app = App::start(&start);
    assert!(app.message.is_some(), "it did not open");
    app.enable_autosave(dir.0.join("temp"), &start);
    until(&mut app, "the copy to be found", |a| a.autosave.show_recovery);
    assert_eq!(app.autosave.candidates.first().and_then(|b| b.project.as_deref()), Some(project.as_path()));
    app.recovery_recover();
    assert_eq!(app.session.path.as_deref(), Some(project.as_path()), "its copy is the project, which Save writes over the damaged file");
}

#[test]
fn a_copy_an_earlier_window_left_without_a_project_is_offered_at_start() {
    let dir = Scratch::new("autosave-orphan");
    let temp = dir.0.join("temp");
    std::fs::create_dir_all(&temp).expect("the recovery folder");
    let mut earlier = Session::new();
    earlier.execute("wall", &json!({"points": [[0, 9000], [4000, 9000]]})).expect("a wall");
    earlier.execute("autosave", &json!({"path": backup_path(&temp.join("untitled-old"))})).expect("the copy");
    let mut app = App::sample();
    app.enable_autosave(temp, &Start::default());
    until(&mut app, "the copy to be found", |a| a.autosave.show_recovery);
    assert!(app.autosave.candidates.first().is_some_and(|b| b.project.is_none()));
    app.recovery_recover();
    assert_eq!(walls(&app.session), walls(&earlier));
    assert!(app.session.path.is_none() && app.dirty(), "an untitled project, which Save asks where to put");
    assert!(app.autosave.active.as_deref().is_some_and(|p| p.ends_with("untitled-old.bimb")), "{:?}", app.autosave.active);
}
