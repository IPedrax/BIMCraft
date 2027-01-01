//! Central mode's entry points through the real egui window. The folder is local to each test; no system folder picker is opened.

use std::path::Path;
use std::time::{Duration, Instant};

use super::*;

fn central_window() -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    shortcut(&mut h, "CW");
    h
}

fn frames_until(h: &mut Harness<BimApp>, done: impl Fn(&Harness<BimApp>) -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !done(h) {
        assert!(Instant::now() < until, "Central worker did not finish: {:?}", h.state().status);
        h.step();
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn select_central(h: &mut Harness<BimApp>) {
    h.get_by_label("Central model").click();
    h.run();
    assert!(h.state().cowork_dialog.as_ref().is_some_and(|d| d.central));
}

fn enter(h: &mut Harness<BimApp>, folder: &Path, button: &str, author: &str) {
    select_central(h);
    h.state_mut().cowork_dialog.as_mut().unwrap().folder = folder.to_string_lossy().into_owned();
    h.state_mut().cowork_prefs.name = author.into();
    h.run();
    h.get_by_label(button).click();
    // A spinner requests a repaint every frame while the share is being checked.
    frames_until(h, |h| {
        if let Some(error) = h.state().cowork_dialog.as_ref().and_then(|d| d.error.as_ref()) {
            panic!("Opening the central model failed: {error}");
        }
        h.state().central.is_some() && h.state().cowork_dialog.is_none()
    });
    h.run();
}

fn create_central(h: &mut Harness<BimApp>, folder: &Path) {
    enter(h, folder, "Create Central", "Ana");
}

fn open_central(h: &mut Harness<BimApp>, folder: &Path) {
    shortcut(h, "CW");
    enter(h, folder, "Open Central", "Bo");
}

fn wall_count(h: &Harness<BimApp>) -> usize {
    h.state().session.model.elements.values().filter(|e| e.category() == "wall").count()
}

#[test]
fn central_mode_picker_defaults_to_live_and_exposes_create_and_open() {
    let mut h = central_window();
    assert!(!h.state().cowork_dialog.as_ref().unwrap().central);
    h.get_by_label("Live session");
    h.get_by_label("Central model");
    select_central(&mut h);
    h.get_by_label("Create Central");
    h.get_by_label("Open Central");
}

#[test]
fn create_central_from_the_current_project_and_publish_with_save() {
    let folder = tempfile::tempdir().unwrap();
    let original_walls = 4;
    let mut h = central_window();
    assert_eq!(wall_count(&h), original_walls);
    create_central(&mut h, folder.path());
    assert_eq!(wall_count(&h), original_walls, "creating Central publishes this project");
    assert!(h.state().session.path.is_none(), "Central lives in a folder, not a project file");
    assert!(!h.state().dirty());
    assert_eq!(h.state().cowork_prefs.name, "Ana", "the joining name is retained");

    h.state_mut().exec("wall", &json!({"points": [[12000, 0], [12000, 6000]]})).unwrap();
    assert!(h.state().dirty());
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    h.run();
    assert!(!h.state().dirty(), "Save publishes the pending edit to Central");

    let mut reopened = app("");
    let before = wall_count(&reopened);
    open_central(&mut reopened, folder.path());
    assert_eq!(wall_count(&reopened), original_walls + 1, "a fresh window reads the saved central head");
    assert_ne!(wall_count(&reopened), before);
    assert!(reopened.state().session.path.is_none());
}

#[test]
fn open_existing_central_uses_the_folder_and_can_be_left_from_the_reopened_dialog() {
    let folder = tempfile::tempdir().unwrap();
    let mut creator = central_window();
    create_central(&mut creator, folder.path());

    let mut h = app("");
    open_central(&mut h, folder.path());
    assert_eq!(wall_count(&h), 4);
    assert!(h.state().session.path.is_none());
    shortcut(&mut h, "CW");
    h.get_by_label("Leave Central");
    assert!(h.state().central.is_some());
    press(&mut h, "Leave Central");
    assert!(h.state().central.is_none());
    assert!(!h.state().dirty());
    assert!(h.state().session.path.is_none());
}

#[test]
fn a_failed_open_or_nonempty_create_folder_preserves_the_open_project() {
    let empty = tempfile::tempdir().unwrap();
    let mut h = central_window();
    let original = wall_count(&h);
    select_central(&mut h);
    h.state_mut().cowork_dialog.as_mut().unwrap().folder = empty.path().join("not-a-central").to_string_lossy().into_owned();
    h.run();
    h.get_by_label("Open Central").click();
    frames_until(&mut h, |h| h.state().cowork_dialog.as_ref().is_some_and(|d| d.error.is_some()));
    assert_eq!(wall_count(&h), original);
    assert!(h.state().central.is_none());

    let occupied = tempfile::tempdir().unwrap();
    std::fs::write(occupied.path().join("keep.txt"), "keep").unwrap();
    h.state_mut().cowork_dialog.as_mut().unwrap().folder = occupied.path().to_string_lossy().into_owned();
    h.state_mut().cowork_dialog.as_mut().unwrap().error = None;
    h.run();
    h.get_by_label("Create Central").click();
    frames_until(&mut h, |h| h.state().cowork_dialog.as_ref().is_some_and(|d| d.error.is_some()));
    assert_eq!(wall_count(&h), original);
    assert!(h.state().central.is_none());
    assert_eq!(std::fs::read_to_string(occupied.path().join("keep.txt")).unwrap(), "keep");
    assert!(!occupied.path().join("HEAD").exists());
}

#[test]
fn opening_a_central_model_never_discards_unpublished_local_work() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = central_window();
    h.state_mut().exec("wall", &json!({"points":[[12_000, 0], [12_000, 6_000]]})).unwrap();
    let original = Arc::clone(&h.state().session.model);
    select_central(&mut h);
    h.state_mut().cowork_dialog.as_mut().unwrap().folder = dir.path().to_string_lossy().into_owned();
    h.run();
    press(&mut h, "Open Central");
    let dialog = h.state().cowork_dialog.as_ref().unwrap();
    assert!(dialog.error.as_deref().is_some_and(|e| e.contains("Save this project")));
    assert!(dialog.opening.is_none());
    assert!(Arc::ptr_eq(&original, &h.state().session.model));
    assert!(h.state().dirty());
}

#[test]
fn a_delayed_central_open_cannot_replace_a_document_changed_in_the_meantime() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = central_window();
    bimcraft_core::central::BorrowingReplica::create_at(dir.path(), "Owner", (*h.state().session.model).clone()).unwrap();
    select_central(&mut h);
    h.state_mut().cowork_dialog.as_mut().unwrap().folder = dir.path().to_string_lossy().into_owned();
    h.state_mut().cowork_prefs.name = "Bo".into();
    h.run();
    h.get_by_label("Open Central").click();
    frames_until(&mut h, |h| h.state().cowork_dialog.as_ref().is_some_and(|d| d.opening.is_some()));
    h.state_mut().exec("wall", &json!({"points": [[12000, 0], [12000, 6000]]})).unwrap();
    let edited = Arc::clone(&h.state().session.model);
    frames_until(&mut h, |h| h.state().cowork_dialog.as_ref().is_some_and(|d| d.error.is_some()));
    assert!(Arc::ptr_eq(&edited, &h.state().session.model));
    assert!(h.state().dirty());
    assert!(h.state().central.is_none());
}

#[test]
fn central_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_CENTRAL_SHOTS") else { return };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();

    let capture = |h: &mut Harness<BimApp>, name: &str| {
        h.event(egui::Event::PointerGone);
        for (look, dark, canvas) in [("", false, false), ("-dark", true, false), ("-dark-light-canvas", true, true)] {
            h.ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            h.state_mut().light_canvas = canvas;
            h.run();
            h.render().unwrap().save(folder.join(format!("central-{name}{look}.png"))).unwrap();
        }
    };
    let mut picker = central_window();
    picker.get_by_label("Live session");
    picker.get_by_label("Central model");
    picker.render().unwrap().save(folder.join("central-modes.png")).unwrap();
    select_central(&mut picker);
    picker.state_mut().cowork_dialog.as_mut().unwrap().folder = "/Projects/West Wing/Central".into();
    picker.state_mut().cowork_prefs.name = "Ana".into();
    capture(&mut picker, "picker");

    let central = tempfile::tempdir().unwrap();
    let mut joined = central_window();
    create_central(&mut joined, central.path());
    joined.state_mut().exec("wall", &json!({"points": [[4000, 0], [4000, 6000]]})).unwrap();
    joined.run();
    shortcut(&mut joined, "CW");
    joined.get_by_label("Leave Central");
    capture(&mut joined, "joined");
}
