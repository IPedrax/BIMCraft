//! Manage > Keynotes, driven as a user does: a linked file's keynotes picked, given to a wall, changed and synced back, and
//! one two people changed decided.

use super::*;

/// An office's project with three keynotes, saved.
fn office() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Office.bimc");
    let mut s = Session::new();
    let set = json!([{"key": "04", "text": "Masonry"}, {"key": "04 20", "text": "Brick, 100 mm", "under": "04"}, {"key": "08", "text": "Openings"}]);
    s.execute("keynote_edit", &json!({"set": set})).unwrap();
    s.execute("save", &json!({"path": path.to_string_lossy()})).unwrap();
    (dir, path)
}

fn there(path: &std::path::Path) -> Vec<String> {
    let mut s = Session::new();
    s.execute("open", &json!({"path": path.to_string_lossy()})).unwrap();
    s.model.classification.tables["Keynote"].items.iter().map(|i| format!("{} {}", i.code, i.title)).collect()
}

/// The window open on the office's keynotes, picked as the user picks them.
fn using(path: &std::path::Path) -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    h.state_mut().run("link", json!({"path": path.to_string_lossy()})).unwrap();
    press(&mut h, "Manage");
    press(&mut h, "Annotation Settings");
    press(&mut h, "Keynotes");
    assert!(h.state().keynotes_dialog.is_some());
    h.get_by_role_and_label(Role::ComboBox, "Keynotes from").click();
    h.run();
    press(&mut h, "Office (link)");
    assert!(h.query_by_label("3 keynotes").is_some());
    h
}

#[test]
fn a_links_keynotes_are_picked_given_edited_and_synced_back() {
    let (_dir, path) = office();
    let mut h = using(&path);
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![wall];
    h.run();
    press(&mut h, "04 20  Brick, 100 mm");
    press(&mut h, "Give to Selection");
    let shown = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        let g = bimcraft_core::parameters::type_guid(m, m.elements.get(wall).unwrap()).unwrap();
        m.parameters["Keynote Title"].type_values[&g].clone()
    };
    assert_eq!(shown(&h), "Brick, 100 mm");
    assert!(h.query_by_label("Nothing changed here waits to be synced.").is_some());

    type_into(&mut h, "Text", "Brick, 90 mm");
    press(&mut h, "Save Keynote");
    assert_eq!(shown(&h), "Brick, 90 mm");
    press(&mut h, "New");
    type_into(&mut h, "Key", "08 10");
    type_into(&mut h, "Under", "08");
    type_into(&mut h, "Text", "Timber door");
    press(&mut h, "Add Keynote");
    assert_eq!(there(&path), ["04 Masonry", "04 20 Brick, 100 mm", "08 Openings"], "not before Sync");
    press(&mut h, "Sync with File");
    assert!(
        h.query_by_label("2 keynotes written to the file, 0 taken from it.").is_some(),
        "{:?}",
        h.state().keynotes_dialog.as_ref().unwrap().message
    );
    assert_eq!(there(&path), ["04 Masonry", "04 20 Brick, 90 mm", "08 Openings", "08 10 Timber door"]);
}

#[test]
fn a_keynote_two_people_changed_is_decided_in_the_window() {
    let (_dir, path) = office();
    let (mut a, mut b) = (using(&path), using(&path));
    for (h, text) in [(&mut a, "By A"), (&mut b, "By B")] {
        press(h, "04 20  Brick, 100 mm");
        type_into(h, "Text", text);
        press(h, "Save Keynote");
        press(h, "Sync with File");
    }
    assert_eq!(there(&path)[1], "04 20 By A");
    assert!(b.query_by_label("Mine: 04 20  By B").is_some() && b.query_by_label("Theirs: 04 20  By A").is_some());
    press(&mut b, "Keep Mine");
    assert_eq!(there(&path)[1], "04 20 By B");
    assert!(b.query_by_label("Keep Mine").is_none());
}

#[test]
fn a_change_not_synced_is_reverted_and_the_first_keynote_of_a_project_is_its_own() {
    let (_dir, path) = office();
    let mut h = using(&path);
    press(&mut h, "08  Openings");
    press(&mut h, "Delete");
    // Listed still, struck out, until it is synced.
    press(&mut h, "08  Openings");
    press(&mut h, "Revert");
    assert!(h.query_by_label("Nothing changed here waits to be synced.").is_some());

    let mut h = app(BOX);
    h.state_mut().open_keynotes();
    h.run();
    type_into(&mut h, "Key", "A1");
    type_into(&mut h, "Text", "Ours");
    press(&mut h, "Add Keynote");
    let m = &h.state().session.model;
    assert_eq!(bimcraft_core::classification::keynote_links::using(m), Some("Keynote"));
    assert!(h.query_by_label("Sync with File").is_none(), "its own have no file to sync with");
}

/// The window with a link's keynotes edited, added to and one to decide, in the light and the dark look, saved where
/// `BIMCRAFT_KEYNOTES_DUMP` says (only then).
#[test]
fn keynotes_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_KEYNOTES_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (look, dark) in [("light", false), ("dark", true)] {
        let (_dir, path) = office();
        let (mut other, mut h) = (using(&path), using(&path));
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        for (h, text) in [(&mut other, "Brick, 90 mm"), (&mut h, "Brick, 120 mm")] {
            h.state_mut().run("keynote_edit", json!({"set": [{"id": "04 20", "text": text}]})).unwrap();
            h.run();
            press(h, "Sync with File");
        }
        let set = json!([{"id": "04", "text": "Masonry works"}, {"key": "08 10", "text": "Timber door", "under": "08"}]);
        h.state_mut().run("keynote_edit", json!({"set": set, "remove": []})).unwrap();
        h.state_mut().selection = vec![ids(&h, "wall")[0]];
        h.run();
        press(&mut h, "08 10  Timber door");
        h.get_by_label("3 changed here, not in Office.bimc yet");
        for _ in 0..3 {
            h.run();
        }
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("keynotes-{look}.png"))).unwrap();
    }
}
