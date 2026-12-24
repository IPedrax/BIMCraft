use bimcraft_core::central::BorrowingReplica;
use bimcraft_core::engine::Session;
use bimcraft_core::model::{Id, Model};
use egui::Context;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::{BimApp, Pending};

fn central_project() -> (TempDir, BimApp, [Id; 2]) {
    let dir = tempfile::tempdir().unwrap();
    let mut seed = Session::new();
    let walls = [1000, 7000].map(|y| {
        let id = seed.model.next_id;
        seed.execute("wall", &json!({"points": [[0, y], [6000, y]]})).unwrap();
        id
    });
    let author = "Desktop editor";
    let copy = BorrowingReplica::create_at(dir.path(), author, (*seed.model).clone()).unwrap();
    let mut app = BimApp::new(Session::new());
    app.install_central(dir.path().to_path_buf(), author.to_string(), copy);
    (dir, app, walls)
}

fn move_wall(id: Id, y: i32) -> Value {
    json!({"ids": [id], "by": [0, y]})
}

fn wall_y(model: &Model, walls: [Id; 2]) -> [f64; 2] {
    walls.map(|id| model.wall(id).unwrap().start.1)
}

#[test]
fn central_edits_borrow_and_save_with_one_undo_for_the_batch() {
    let (dir, mut app, walls @ [first, second]) = central_project();
    let ctx = Context::default();
    let mut peer = BorrowingReplica::open_at(dir.path(), "Second editor").unwrap();
    assert!(!app.dirty());

    peer.run("move", &move_wall(second, 40)).unwrap();
    let denied = app.exec_batch("Move both walls", &[("move", move_wall(first, 5)), ("move", move_wall(second, 10))]);
    assert!(denied.unwrap_err().contains("Second editor"));
    assert_eq!(wall_y(&app.session.model, walls), [1000.0, 7000.0]);
    assert!(!app.dirty());
    peer.discard().unwrap();

    app.exec("move", &move_wall(first, 20)).unwrap();
    app.exec_batch("Move both walls", &[("move", move_wall(first, 5)), ("move", move_wall(second, 10))]).unwrap();
    assert_eq!(wall_y(&app.session.model, walls), [1025.0, 7010.0]);
    assert!(peer.run("move", &move_wall(first, 1)).unwrap_err().contains("Desktop editor"));

    app.exec("undo", &json!({})).unwrap();
    assert_eq!(wall_y(&app.session.model, walls), [1020.0, 7000.0]);
    assert!(app.dirty());
    assert_eq!(wall_y(peer.replica().model(), walls), [1000.0, 7000.0]);

    app.save(&ctx, None);
    assert!(!app.status.error, "{}", app.status.text);
    assert!(!app.dirty());
    assert!(app.central.is_some());
    let peer = BorrowingReplica::open_at(dir.path(), "Second editor").unwrap();
    assert_eq!(wall_y(peer.replica().model(), walls), [1020.0, 7000.0]);
    assert!(peer.folder().leases().is_empty());

    app.guard(Pending::LeaveCentral, &ctx);
    assert!(app.central.is_none());
    assert_eq!(app.session.path, None);
    assert_eq!(wall_y(&app.session.model, walls), [1020.0, 7000.0]);
}

#[test]
fn a_rejected_save_keeps_the_central_copy_and_its_edits() {
    let (dir, mut app, _) = central_project();
    let ctx = Context::default();
    let mut peer = BorrowingReplica::open_at(dir.path(), "Second editor").unwrap();
    let name = "Survey stone";
    app.exec("material", &json!({"name": name, "density": 2200})).unwrap();
    peer.run("material", &json!({"name": name, "density": 2500})).unwrap();
    peer.sync().unwrap().unwrap().release.unwrap();

    let local = app.session.model.clone();
    app.save(&ctx, Some(Pending::LeaveCentral));
    assert!(app.status.error);
    assert!(app.central.is_some());
    assert!(app.dirty());
    assert_eq!(app.session.model, local);
    let peer = BorrowingReplica::open_at(dir.path(), "Observer").unwrap();
    assert_ne!(peer.replica().model().materials[name], local.materials[name]);
}

#[test]
fn leaving_a_dirty_central_project_asks_before_discarding_its_edits() {
    let (dir, mut app, walls @ [first, _]) = central_project();
    let ctx = Context::default();
    app.exec("move", &move_wall(first, 25)).unwrap();
    app.guard(Pending::LeaveCentral, &ctx);
    assert_eq!(app.pending, Some(Pending::LeaveCentral));
    assert!(app.central.is_some());
    let discard = app.pending.take().unwrap();
    app.proceed(discard, &ctx);
    assert!(!app.status.error, "{}", app.status.text);
    assert!(app.central.is_none());
    assert_eq!(app.session.path, None);
    assert_eq!(wall_y(&app.session.model, walls), [1000.0, 7000.0]);

    let mut peer = BorrowingReplica::open_at(dir.path(), "Second editor").unwrap();
    assert!(peer.folder().leases().is_empty());
    peer.run("move", &move_wall(first, 1)).unwrap();
    peer.discard().unwrap();
}

#[test]
fn both_script_entry_points_edit_the_central_copy() {
    let (dir, mut app, walls @ [first, second]) = central_project();
    let ctx = Context::default();
    app.exec_script(&format!("move {}", move_wall(first, 10))).unwrap();
    let script = format!("move {}\nmove {}", move_wall(first, 20), move_wall(second, 30));
    let (_, replaced) = app.run_script_text(&script).unwrap();
    assert!(!replaced);
    assert_eq!(wall_y(&app.session.model, walls), [1030.0, 7030.0]);
    assert!(app.dirty());

    let replacing = format!("move {}\nnew {{}}", move_wall(first, 50));
    assert!(app.run_script_text(&replacing).is_err());
    assert_eq!(wall_y(&app.session.model, walls), [1030.0, 7030.0]);

    app.exec("undo", &json!({})).unwrap();
    assert_eq!(wall_y(&app.session.model, walls), [1010.0, 7000.0]);
    app.save(&ctx, None);
    assert!(!app.status.error, "{}", app.status.text);
    let peer = BorrowingReplica::open_at(dir.path(), "Observer").unwrap();
    assert_eq!(wall_y(peer.replica().model(), walls), [1010.0, 7000.0]);
}

#[test]
fn save_on_a_clean_central_copy_sees_peer_changes_without_an_extra_commit() {
    let (dir, mut app, walls @ [first, _]) = central_project();
    let mut peer = BorrowingReplica::open_at(dir.path(), "Teammate").unwrap();
    peer.run("move", &move_wall(first, 10)).unwrap();
    let head = peer.sync().unwrap().unwrap().release.unwrap();
    assert!(app.exec("move", &move_wall(first, 20)).is_err());
    assert!(!app.dirty());
    app.save(&Context::default(), None);
    assert!(!app.status.error, "{}", app.status.text);
    assert_eq!(wall_y(&app.session.model, walls), [1010.0, 7000.0]);
    assert!(!app.dirty());
    let observer = BorrowingReplica::open_at(dir.path(), "Observer").unwrap();
    assert_eq!(observer.replica().version(), head);
}

#[test]
fn a_central_view_blocks_project_saves_and_exports_inside_the_folder() {
    use bimcraft_core::bridge::Request;
    let (dir, mut app, _) = central_project();
    let project = dir.path().join("local.bimc");
    assert!(!app.save_to(&project));
    assert!(!project.exists());
    let path = dir.path().join("export.glb");
    let request = Request::Execute { command: "save".into(), params: json!({"path": path}), read_only: false };
    assert!(crate::central::inspect(&mut app.session, &request).is_err());
    assert!(!app.save_to(&path));
    assert!(!path.exists());
    let export = tempfile::tempdir().unwrap();
    let path = export.path().join("export.glb");
    assert!(app.save_to(&path), "{}", app.status.text);
    assert!(path.exists());
    assert!(app.session.path.is_none());
    assert!(!app.dirty());
}

#[test]
fn closing_after_undo_returns_the_grant_even_when_there_is_no_unsaved_work() {
    let (dir, mut app, [first, _]) = central_project();
    app.exec("move", &move_wall(first, 15)).unwrap();
    app.exec("undo", &json!({})).unwrap();
    assert!(!app.dirty());
    let mut peer = BorrowingReplica::open_at(dir.path(), "Peer").unwrap();
    assert!(peer.run("move", &move_wall(first, 15)).is_err());
    app.guard(Pending::Close, &Context::default());
    assert!(app.closing);
    assert!(app.central.is_none());
    peer.run("move", &move_wall(first, 15)).unwrap();
    peer.discard().unwrap();
}

#[test]
fn opening_and_switching_project_tabs_preserves_only_the_central_tabs_edits() {
    let (dir, mut app, walls @ [first, _]) = central_project();
    let ctx = Context::default();
    let central_tab = app.project_seq;
    app.exec("move", &move_wall(first, 25)).unwrap();

    let local_dir = tempfile::tempdir().unwrap();
    let file = local_dir.path().join("Ordinary.bimc");
    let mut local = Session::new();
    let local_wall = local.model.next_id;
    local.execute("wall", &json!({"points": [[0, 2000], [6000, 2000]]})).unwrap();
    local.execute("save", &json!({"path": file})).unwrap();

    app.guard(Pending::OpenPath(file.clone()), &ctx);
    let local_tab = app.project_seq;
    assert_ne!(local_tab, central_tab);
    assert_eq!(app.project_count(), 2);
    assert!(app.pending.is_none());
    assert!(app.central.is_none());
    assert!(app.session.read_only.is_none());
    assert!(!app.dirty());
    assert!(app.any_project_dirty());
    assert_eq!(app.session.path.as_deref(), Some(file.as_path()));
    app.exec("move", &move_wall(local_wall, 50)).unwrap();
    assert_eq!(app.session.model.wall(local_wall).unwrap().start.1, 2050.0);

    let mut peer = BorrowingReplica::open_at(dir.path(), "Observer").unwrap();
    assert_eq!(wall_y(peer.replica().model(), walls), [1000.0, 7000.0]);
    assert!(peer.run("move", &move_wall(first, 1)).unwrap_err().contains("Desktop editor"));

    assert!(app.switch_project_uid(central_tab));
    assert!(app.central.is_some());
    assert!(app.session.read_only.is_some());
    assert!(app.dirty());
    assert_eq!(wall_y(&app.session.model, walls), [1025.0, 7000.0]);
    app.exec("undo", &json!({})).unwrap();
    assert_eq!(wall_y(&app.session.model, walls), [1000.0, 7000.0]);

    assert!(app.switch_project_uid(local_tab));
    assert!(app.central.is_none());
    assert!(app.session.read_only.is_none());
    assert_eq!(app.session.path.as_deref(), Some(file.as_path()));
    assert_eq!(app.session.model.wall(local_wall).unwrap().start.1, 2050.0);

    app.request_close_project(central_tab, &ctx);
    assert_eq!(app.project_count(), 1);
    assert_eq!(app.project_seq, local_tab);
    assert!(app.pending.is_none());
    peer.run("move", &move_wall(first, 1)).unwrap();
    peer.discard().unwrap();
}

#[test]
fn saving_a_dirty_background_central_tab_for_close_publishes_to_its_folder() {
    let (dir, mut app, walls @ [first, _]) = central_project();
    let ctx = Context::default();
    let central_tab = app.project_seq;
    app.exec("move", &move_wall(first, 16)).unwrap();

    app.guard(Pending::New, &ctx);
    let local_tab = app.project_seq;
    assert_ne!(local_tab, central_tab);
    assert!(app.central.is_none());
    let local_model = app.session.model.clone();

    app.request_close_project(central_tab, &ctx);
    assert_eq!(app.project_seq, central_tab);
    assert!(app.central.is_some());
    assert!(app.dirty());
    assert_eq!(app.pending, Some(Pending::CloseProject(central_tab)));
    let close = app.pending.take().unwrap();
    app.save(&ctx, Some(close));

    assert!(!app.status.error, "{}", app.status.text);
    assert_eq!(app.project_count(), 1);
    assert_eq!(app.project_seq, local_tab);
    assert!(app.central.is_none());
    assert!(app.session.read_only.is_none());
    assert_eq!(app.session.model, local_model);
    assert!(!app.switch_project_uid(central_tab));
    let observer = BorrowingReplica::open_at(dir.path(), "Observer").unwrap();
    assert_eq!(wall_y(observer.replica().model(), walls), [1016.0, 7000.0]);
    assert!(observer.folder().leases().is_empty());
}

#[test]
fn discarding_a_dirty_central_tab_on_close_releases_without_publishing() {
    let (dir, mut app, walls @ [first, _]) = central_project();
    let ctx = Context::default();
    let central_tab = app.project_seq;
    app.exec("move", &move_wall(first, 12)).unwrap();
    let local_tab = app.install_new_project(Session::new());

    app.request_close_project(central_tab, &ctx);
    assert_eq!(app.pending, Some(Pending::CloseProject(central_tab)));
    let close = app.pending.take().unwrap();
    app.proceed(close, &ctx);

    assert_eq!(app.project_count(), 1);
    assert_eq!(app.project_seq, local_tab);
    assert!(app.central.is_none());
    let observer = BorrowingReplica::open_at(dir.path(), "Observer").unwrap();
    assert_eq!(wall_y(observer.replica().model(), walls), [1000.0, 7000.0]);
    assert!(observer.folder().leases().is_empty());
}

#[test]
fn quitting_releases_a_clean_background_central_tabs_grants_after_undo() {
    let (dir, mut app, [first, _]) = central_project();
    let ctx = Context::default();
    app.exec("move", &move_wall(first, 14)).unwrap();
    app.exec("undo", &json!({})).unwrap();
    assert!(!app.dirty());
    app.install_new_project(Session::new());
    assert!(app.central.is_none());
    assert!(!app.any_project_dirty());

    let mut peer = BorrowingReplica::open_at(dir.path(), "Peer").unwrap();
    assert!(peer.run("move", &move_wall(first, 14)).unwrap_err().contains("Desktop editor"));
    app.guard(Pending::Close, &ctx);

    assert!(app.closing);
    assert!(app.pending.is_none());
    peer.run("move", &move_wall(first, 14)).unwrap();
    peer.discard().unwrap();
}

#[test]
fn delayed_central_open_cannot_install_in_another_tab_with_the_same_model() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    BorrowingReplica::create_at(dir.path(), "Owner", (*Session::new().model).clone()).unwrap();
    let ctx = Context::default();
    let mut app = BimApp::new(Session::new());
    let source_tab = app.install_new_project(Session::new());
    let source_model = Arc::clone(&app.session.model);
    app.cowork_prefs.name = "Desktop editor".into();
    let mut dialog = crate::cowork::Dialog::default();
    dialog.folder = dir.path().to_str().unwrap().into();
    app.start_central(&mut dialog, &ctx, false).unwrap();

    let mut other = Session::new();
    other.reset_shared(Arc::clone(&source_model), app.session.path.clone());
    let other_tab = app.install_new_project(other);
    assert_ne!(other_tab, source_tab);
    assert!(Arc::ptr_eq(&app.session.model, &source_model));

    let deadline = Instant::now() + Duration::from_secs(5);
    while dialog.opening.is_some() {
        assert!(!app.poll_central(&mut dialog), "a delayed open installed on the wrong tab");
        assert!(Instant::now() < deadline, "the central folder open did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }

    assert!(dialog.error.is_some());
    assert_eq!(app.project_seq, other_tab);
    assert!(app.central.is_none());
    assert!(app.session.read_only.is_none());
    assert!(Arc::ptr_eq(&app.session.model, &source_model));
    assert!(app.switch_project_uid(source_tab));
    assert!(app.central.is_none());
}

#[test]
fn central_tabs_with_the_same_model_and_author_do_not_share_edits_or_borrows() {
    let (dir, mut app, walls @ [first, second]) = central_project();
    let a = app.project_seq;
    app.exec("move", &move_wall(first, 17)).unwrap();
    let b = app.install_new_project(Session::new());
    let other = BorrowingReplica::open_at(dir.path(), "Desktop editor").unwrap();
    app.install_central(dir.path().to_path_buf(), "Desktop editor".into(), other);
    assert_eq!(app.project_seq, b);
    assert!(app.exec("move", &move_wall(first, 2)).is_err());
    assert_eq!(wall_y(&app.session.model, walls), [1000.0, 7000.0]);
    app.exec("move", &move_wall(second, 30)).unwrap();
    assert!(app.save_central(), "{}", app.status.text);
    assert!(app.switch_project_uid(a));
    assert_eq!(wall_y(&app.session.model, walls), [1017.0, 7000.0]);
    assert!(app.save_central(), "{}", app.status.text);
    assert_eq!(wall_y(&app.session.model, walls), [1017.0, 7030.0]);
    assert!(app.switch_project_uid(b));
    assert!(app.save_central(), "{}", app.status.text);
    assert_eq!(wall_y(&app.session.model, walls), [1017.0, 7030.0]);
    app.guard(Pending::Close, &Context::default());
    assert!(app.closing && !app.any_central());
}

#[test]
fn losing_the_shared_folder_during_discard_keeps_the_central_tab_for_retry() {
    use std::fs;
    let (dir, mut app, [first, _]) = central_project();
    let ctx = Context::default();
    let tab = app.project_seq;
    app.exec("move", &move_wall(first, 14)).unwrap();
    let local = app.install_new_project(Session::new());
    let log = dir.path().join("log");
    let hidden = dir.path().join("offline");
    fs::rename(&log, &hidden).unwrap();
    fs::write(&log, []).unwrap();
    app.request_close_project(tab, &ctx);
    let close = app.pending.take().unwrap();
    app.proceed(close, &ctx);
    assert!(app.status.error && app.dirty() && app.central.is_some());
    assert_eq!(app.project_seq, tab);
    assert_eq!(app.project_count(), 2);
    fs::remove_file(&log).unwrap();
    fs::rename(hidden, log).unwrap();
    app.request_close_project(tab, &ctx);
    let close = app.pending.take().unwrap();
    app.proceed(close, &ctx);
    assert_eq!(app.project_seq, local);
    assert_eq!(app.project_count(), 1);
    let peer = BorrowingReplica::open_at(dir.path(), "Observer").unwrap();
    assert!(peer.folder().leases().is_empty());
}
