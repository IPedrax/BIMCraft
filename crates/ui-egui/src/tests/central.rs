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

/// A real Central version with a revision waiting for review, then three model changes.
/// Use fresh folder handles so history reads cannot rely on the writer's RAM.
fn review_fixture() -> (tempfile::TempDir, Harness<'static, BimApp>) {
    use bimcraft_core::central::{Batch, BorrowingReplica, folder::Folder};
    let mut source = Session::new();
    source
        .script(
            r#"wall {"points":[[0,0],[9000,0],[9000,6400],[0,6400]],"closed":true}
window {"at":[6600,0],"mark":"W7"}
door {"at":[2500,0]}
wall {"points":[[1500,1800],[4200,1800]]}
sheet {"number":"A1.1","name":"Ground floor"}
place {"sheet":"A1.1","view":"Level 1"}
revision {"description":"Permit set"}
revision {"description":"Owner changes"}
revision {"description":"Roof details"}"#,
        )
        .unwrap();
    let m = &source.model;
    let window = *m.elements.iter().find(|(_, e)| matches!(e, Element::Window(_))).unwrap().0;
    let inside = *m.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(i, _)| i).max().unwrap();
    let first = m.revisions[0].guid;
    let folder = tempfile::tempdir().unwrap();
    let mut f = Folder::create_at(folder.path(), (**m).clone()).unwrap();
    let v = f.submit("Ana", 0, Batch::Commands(vec![("revision".into(), json!({"id":first,"issued":true}))])).unwrap().unwrap().version;
    f.submit(
        "Bo",
        v,
        Batch::Commands(vec![
            ("move".into(), json!({"ids":[window],"by":[-1200,0]})),
            ("delete".into(), json!({"id":inside})),
            ("wall".into(), json!({"points":[[4100,3500],[7500,3500]]})),
        ]),
    )
    .unwrap()
    .unwrap();
    let mut h = app("");
    h.set_size(vec2(1520., 980.));
    h.ctx.set_theme(egui::ThemePreference::Light);
    let writer = BorrowingReplica::open_at(folder.path(), "Ana").unwrap();
    h.state_mut().install_central(folder.path().into(), "Ana".into(), writer);
    h.state_mut().fit();
    h.state_mut().open_revisions();
    h.run();
    (folder, h)
}

fn load_review(h: &mut Harness<BimApp>, action: &str) {
    // Background journal reads keep the spinner repainting while the worker runs.
    named_node(h, action).click();
    h.run_steps(3);
    frames_until(h, |h| h.query_all_by_label("Compare from").next().is_some());
    h.run();
}

fn review_shot(h: &mut Harness<BimApp>, name: &str) {
    if let Some(dir) = std::env::var_os("BIMCRAFT_ELEMENT_REVISION_SHOTS") {
        h.hover_at(egui::pos2(5., 5.));
        h.run();
        h.render().unwrap().save(std::path::Path::new(&dir).join(format!("central-review-{name}.png"))).unwrap();
    }
}

#[test]
fn central_review_selects_changes_generates_clouds_and_issues_the_saved_version() {
    use bimcraft_core::central::folder::Folder;
    let (folder, mut h) = review_fixture();
    choose(&mut h, "Active revision", "2 - Owner changes");
    let g = h.state().session.model.revisions[1].guid;
    assert_eq!(h.state().central.as_ref().unwrap().active_revision, Some(g));
    review_shot(&mut h, "register");
    load_review(&mut h, "Review changes…");
    assert!(h.get_by_label("Approve and issue").accesskit_node().is_disabled());
    press(&mut h, "Select All");
    review_shot(&mut h, "changes");
    load_review(&mut h, "Create selected clouds");
    let m = &h.state().session.model;
    assert!(m.project_clouds().count() >= 3);
    assert!(m.project_clouds().all(|(_, c)| c.revision == g));
    assert!(m.project_clouds().any(|(_, c)| !c.hosts.is_empty()));
    assert!(m.project_clouds().any(|(_, c)| c.region.is_some()));
    assert!(!m.revision(g).unwrap().1.issued);
    assert!(h.get_by_label("Approve and issue").accesskit_node().is_disabled());
    press(&mut h, "Select All");
    assert!(h.get_by_label("Create selected clouds").accesskit_node().is_disabled());
    load_review(&mut h, "Save and review");
    let version = h.state().central.as_ref().unwrap().version();
    press(&mut h, &format!("I have reviewed Central v{version} for issue."));
    review_shot(&mut h, "approval");
    press(&mut h, "Approve and issue");
    let reopened = Folder::open_at(folder.path()).unwrap();
    let records = reopened.issue_history(reopened.version()).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[1].revision, g);
    assert_eq!(records[1].author, "Ana");
    let issued = reopened.model_at_version(records[1].version).unwrap();
    assert!(issued.revision(g).unwrap().1.issued);
    assert_eq!(issued.project_clouds().count(), h.state().session.model.project_clouds().count());
    assert_eq!(issued.sheets_of_revision(g).len(), 1);
    load_review(&mut h, "Review changes…");
    assert!(h.query_by_label("Approve and issue").is_none());
    review_shot(&mut h, "history");
}

#[test]
fn central_review_rejects_an_unseen_change_and_keeps_the_reviewers_copy_clean() {
    use bimcraft_core::central::{Batch, folder::Folder};
    let (folder, mut h) = review_fixture();
    load_review(&mut h, "Issued 2");
    let version = h.state().central.as_ref().unwrap().version();
    let mut other = Folder::open_at(folder.path()).unwrap();
    other.submit("Bo", version, Batch::Script(r#"wall {"points":[[200,2200],[3100,2200]]}"#.into())).unwrap().unwrap();
    press(&mut h, &format!("I have reviewed Central v{version} for issue."));
    press(&mut h, "Approve and issue");
    assert!(!h.state().central.as_ref().unwrap().pending());
    assert!(!h.state().session.model.revisions[1].issued);
    assert!(h.query_by_label("Issue cancelled. Refresh and review the latest Central version.").is_some());
    assert_eq!(Folder::open_at(folder.path()).unwrap().version(), other.version());
}

#[test]
fn central_review_active_revision_is_local_and_tracks_a_new_row_across_save() {
    use bimcraft_core::central::BorrowingReplica;
    let (folder, mut h) = review_fixture();
    let mut other = app("");
    let bo = BorrowingReplica::open_at(folder.path(), "Bo").unwrap();
    other.state_mut().install_central(folder.path().into(), "Bo".into(), bo);
    let g = h.state().session.model.revisions[1].guid;
    let roof = h.state().session.model.revisions[2].guid;
    choose(&mut h, "Active revision", "2 - Owner changes");
    press(&mut h, "Close");
    press(&mut h, "Annotate");
    press(&mut h, "3D Revision Cloud");
    h.state_mut().snaps.angle = 0.0;
    click(&mut h, P2(1200., 1200.));
    click(&mut h, P2(6600., 4800.));
    assert_eq!(h.state().session.model.project_clouds().next().unwrap().1.revision, g);
    assert!(h.state_mut().save_central());
    assert!(other.state_mut().save_central());
    assert_eq!(other.state().central.as_ref().unwrap().active_revision, Some(roof));
    assert_eq!(other.state().session.model.project_clouds().next().unwrap().1.revision, g);

    // The target of review and the drawing default can both be provisional rows.
    let mut row = h.state_mut().exec("revision", &json!({"description":"Courtyard"})).unwrap()["guid"]
        .as_str()
        .and_then(bimcraft_core::model::Guid::parse);
    h.state_mut().exec("revision", &json!({"description":"Canopy"})).unwrap();
    let p = h.state_mut();
    p.central.as_mut().unwrap().active_revision = p.session.model.open_revision();
    assert!(p.save_central_tracking(&mut row));
    let m = &p.session.model;
    assert_eq!(m.revision(row.unwrap()).unwrap().1.description, "Courtyard");
    assert_eq!(m.revision(p.central.as_ref().unwrap().active_revision.unwrap()).unwrap().1.description, "Canopy");
}

#[test]
fn central_review_combines_changes_in_one_undoable_region() {
    let (_folder, mut h) = review_fixture();
    load_review(&mut h, "Review changes…");
    press(&mut h, "Select All");
    press(&mut h, "Combine into one region");
    load_review(&mut h, "Create selected clouds");
    let m = &h.state().session.model;
    assert_eq!(m.project_clouds().count(), 1);
    let c = m.project_clouds().next().unwrap().1;
    assert!(c.region.is_some() && c.hosts.is_empty());
    assert_eq!(Some(c.revision), m.open_revision());
    press(&mut h, "Select All");
    press(&mut h, "Combine into one region");
    assert!(h.get_by_label("Create selected clouds").accesskit_node().is_disabled());
    press(&mut h, "Back to revisions");
    h.state_mut().exec("undo", &json!({})).unwrap();
    assert_eq!(h.state().session.model.project_clouds().count(), 0);
    assert!(!h.state().central.as_ref().unwrap().pending());
}

#[test]
fn central_sketch_requires_a_new_choice_after_another_writer_issues_or_deletes_the_active_row() {
    use bimcraft_core::central::{Batch, folder::Folder};
    for delete in [false, true] {
        let (folder, mut h) = review_fixture();
        press(&mut h, "Close");
        let project = h.state().central.as_ref().unwrap();
        let stale = project.active_revision.unwrap();
        let replacement = h.state().session.model.revisions[1].guid;
        let change =
            if delete { ("revision_delete".into(), json!({"id":stale})) } else { ("revision".into(), json!({"id":stale,"issued":true})) };
        let mut other = Folder::open_at(folder.path()).unwrap();
        other.submit("Bo", project.version(), Batch::Commands(vec![change])).unwrap().unwrap();
        assert!(h.state_mut().save_central());
        h.run();
        assert_eq!(h.state().session.model.open_revision(), Some(replacement));
        press(&mut h, "Annotate");
        press(&mut h, "Revision Cloud");
        press(&mut h, "Rectangle");
        click(&mut h, P2(1200., 1200.));
        click(&mut h, P2(3300., 2500.));
        press(&mut h, "Finish Edit Mode");
        assert_eq!(h.state().session.model.clouds_drawn().count(), 0);
        assert!(h.state().sketch.is_some());
        assert_eq!(h.state().status.text, "Choose an open revision");
        assert!(!h.state().central.as_ref().unwrap().pending());

        choose(&mut h, "Active revision", "2 - Owner changes");
        click(&mut h, P2(1200., 1200.));
        click(&mut h, P2(3300., 2500.));
        press(&mut h, "Finish Edit Mode");
        assert_eq!(h.state().central.as_ref().unwrap().active_revision, Some(replacement));
        assert!(h.state_mut().save_central());
        let published = Folder::open_at(folder.path()).unwrap().central().head();
        assert_eq!(published.clouds_drawn().count(), 1);
        assert_eq!(published.clouds_drawn().next().unwrap().1.revision.as_ref().unwrap().guid(), Some(replacement));
    }
}

#[test]
fn central_sketch_keeps_its_first_implicit_revision_across_save() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = central_window();
    create_central(&mut h, folder.path());
    assert!(h.state().central.as_ref().unwrap().active_revision.is_none());
    press(&mut h, "Annotate");
    press(&mut h, "Revision Cloud");
    press(&mut h, "Rectangle");
    click(&mut h, P2(1000., 1000.));
    click(&mut h, P2(3000., 2500.));
    press(&mut h, "Finish Edit Mode");
    assert_eq!(h.state().session.model.clouds_drawn().count(), 1);
    assert!(h.state_mut().save_central());
    let m = &h.state().session.model;
    let active = h.state().central.as_ref().unwrap().active_revision;
    assert_eq!(m.revisions.len(), 1);
    assert_eq!(active, m.open_revision());
    assert_eq!(m.clouds_drawn().next().unwrap().1.revision.as_ref().unwrap().guid(), active);
}
