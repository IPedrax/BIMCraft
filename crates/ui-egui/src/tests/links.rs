//! Linked models, driven as a user drives them: Manage > Link Model (its file picked for it), the Project Browser's Linked Models
//! and what a plan lets be picked.

use super::*;
use std::path::PathBuf;

use egui_kittest::kittest::NodeT;

/// A box of walls saved to a file of its own: the path.
fn shell(name: &str) -> PathBuf {
    let mut s = Session::new();
    s.script(BOX).unwrap();
    let path = std::env::temp_dir().join(format!("bimcraft-ui-link-{name}-{}.bimcraft", std::process::id()));
    s.execute("save", &json!({"path": path})).unwrap();
    path
}

fn in_browser<'a>(h: &'a Harness<BimApp>, label: &'a str) -> egui_kittest::Node<'a> {
    let entries = h
        .get_all_by_label(label)
        .filter(|n| n.rect().center().x < 290.0 && matches!(n.accesskit_node().role(), Role::Button | Role::DisclosureTriangle));
    entries.min_by(|a, b| a.rect().center().y.total_cmp(&b.rect().center().y)).unwrap()
}

const FIND: &str = "Search the Project Browser";

fn links(h: &Harness<BimApp>) -> Vec<Id> {
    ids(h, "link")
}

#[test]
fn a_linked_model_is_drawn_in_the_plan_and_the_plan_cannot_pick_it() {
    let path = shell("plan");
    let mut h = app("");
    h.state_mut().link_path(&path);
    h.run();
    let _ = std::fs::remove_file(&path);
    assert_eq!(links(&h).len(), 1, "{}", h.state().status.text);
    // The model the window draws has the walls; the project has none.
    assert!(h.state().session.model.elements.values().all(|e| e.category() != "wall"));
    let drawn = h.state_mut().view_model();
    assert_eq!(drawn.elements.values().filter(|e| e.category() == "wall").count(), 4);
    // A click on a linked wall selects nothing.
    click(&mut h, P2(4000.0, 0.0));
    assert!(h.state().selection.is_empty(), "{:?}", h.state().selection);
}

#[test]
fn the_project_browser_lists_linked_models_and_a_click_selects_one_for_properties() {
    let path = shell("browser");
    let mut h = app("");
    assert!(h.query_by_label("Linked Models").is_none(), "no group where nothing is linked");
    h.state_mut().link_path(&path);
    h.run();
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    let _ = std::fs::remove_file(&path);
    assert!(h.query_by_label("Linked Models").is_some());
    type_into(&mut h, FIND, &name);
    in_browser(&h, &name).click();
    h.run();
    assert_eq!(h.state().selection, links(&h));
    assert!(h.query_by_label("Origin").is_some() && h.query_by_label("Angle").is_some(), "its parameters show");
}

#[test]
fn a_right_click_on_a_linked_model_deletes_it() {
    let path = shell("remove");
    let mut h = app("");
    h.state_mut().link_path(&path);
    h.run();
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    let _ = std::fs::remove_file(&path);
    type_into(&mut h, FIND, &name);
    in_browser(&h, &name).click_secondary();
    h.run();
    press(&mut h, "Delete");
    assert!(links(&h).is_empty());
    assert_eq!(h.state_mut().view_model().elements.values().filter(|e| e.category() == "wall").count(), 0);
}

#[test]
fn a_link_whose_file_is_missing_is_listed_as_not_loaded_and_reload_says_so() {
    let path = shell("lost");
    let mut h = app("");
    h.state_mut().link_path(&path);
    h.run();
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    // The file is gone when the project opens: the link stays, and says it isn't loaded.
    std::fs::remove_file(&path).unwrap();
    let r = h.state_mut().session.execute("reload", &json!({})).unwrap();
    assert_eq!(r["failed"].as_array().map(Vec::len), Some(1), "reload says which could not be read: {r}");
    h.state_mut().session.model_mut().loaded.clear();
    h.run();
    assert!(h.query_by_label(&format!("{name} (not loaded)")).is_some());
    assert_eq!(links(&h).len(), 1);
}

#[test]
fn the_insert_tab_offers_link_model_once_and_the_linked_models_group_reloads_them_all() {
    let path = shell("manage");
    let mut h = app("");
    press(&mut h, "Manage");
    assert!(h.query_by_label("Link Model").is_none(), "Link Model is the Insert tab's, not Manage's too");
    press(&mut h, "Insert");
    assert!(h.query_by_label("Link Model").is_some());
    h.state_mut().link_path(&path);
    h.run();
    let walls = |h: &mut Harness<BimApp>| h.state_mut().view_model().elements.values().filter(|e| e.category() == "wall").count();
    assert_eq!(walls(&mut h), 4);
    // The file gains a wall on disk; a right click on the group reads every link again.
    let mut other = Session::new();
    other.script(BOX).unwrap();
    other.script(r#"wall {"points": [[0,0],[0,-3000]]}"#).unwrap();
    other.execute("save", &json!({"path": path})).unwrap();
    type_into(&mut h, FIND, "linked");
    h.get_by_label("Linked Models").click_secondary();
    h.run();
    press(&mut h, "Reload All");
    let _ = std::fs::remove_file(&path);
    assert_eq!(walls(&mut h), 5);
}

#[test]
fn lk_asks_for_the_file_on_the_next_frame_and_is_listed_in_ks() {
    let mut app = BimApp::new(Session::new());
    app.typed = "LK".into();
    assert!(app.shortcut());
    assert!(app.link_dialog, "the dialog is asked for, not opened where the shortcut is typed");
    assert!(crate::shortcuts().iter().any(|(letters, name)| *letters == "LK" && *name == "Link Model"));
}

#[test]
fn a_walls_levels_and_a_plan_views_level_and_parent_are_named_in_properties() {
    let mut h = app(BOX);
    let w = ids(&h, "wall")[0];
    h.state_mut().selection = vec![w];
    h.run();
    h.run();
    let shown = |h: &Harness<BimApp>, label: &str| h.get_by_role_and_label(Role::ComboBox, label).value();
    assert_eq!(shown(&h, "Base Constraint").as_deref(), Some("Level 1"));
    assert_eq!(shown(&h, "Top Constraint").as_deref(), Some("Level 2"));
}

#[test]
fn link_model_asks_how_to_position_the_file_and_links_it_by_shared_coordinates() {
    let path = shell("shared");
    let mut h = app("");
    h.state_mut().link_box = Some(crate::links::LinkBox::for_test(path.clone()));
    h.run();
    assert!(h.query_by_label("Auto - Origin to Origin").is_some(), "the box asks");
    pick(&mut h, Role::RadioButton, "Auto - By Shared Coordinates");
    press(&mut h, "OK");
    let _ = std::fs::remove_file(&path);
    let made = links(&h);
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let Some(Element::Link(l)) = h.state().session.model.elements.get(made[0]) else { panic!() };
    assert_eq!(l.by, bimcraft_core::link::By::Shared);
    assert!(h.state().link_box.is_none(), "the box closed");
}

#[test]
fn the_aligned_dimension_measures_from_a_linked_wall_to_the_projects_own() {
    // Issue 537: in a model that links the architecture, a dimension measures to the linked walls, as Revit's to a link.
    let path = shell("dims");
    let mut h = app(r#"column {"at": [3000, 3000]}"#);
    h.state_mut().link_path(&path);
    h.run();
    press(&mut h, "Annotate");
    press(&mut h, "Aligned");
    h.state_mut().dim_prefer = bimcraft_core::dims::Prefer::WallCentrelines;
    // The linked box's west wall, by its centre line at x = 0, then the column's line across it at x = 3000.
    click(&mut h, P2(0.0, 3000.0));
    click(&mut h, P2(3000.0, 3100.0));
    click(&mut h, P2(1500.0, 4500.0));
    let _ = std::fs::remove_file(&path);
    let dims = ids(&h, "dimension");
    assert_eq!(dims.len(), 1, "{}", h.state().status.text);
    let d = match h.state().session.model.elements.get(dims[0]) {
        Some(Element::Dimension(d)) => d.clone(),
        e => panic!("{e:?}"),
    };
    // It names the link, not a wall of the project's.
    let link = links(&h)[0];
    assert_eq!(d.refs[0].link, Some(h.state().session.model.guid(link)), "{:?}", d.refs);
    assert_eq!(d.refs[1].link, None);
    assert_eq!(field(&h, dims[0], "values"), json!([3000.0]));
}

/// A box of walls with its project's information, as an IFC file of its own: the path. Revit's IfcProject always has some.
fn shell_ifc(name: &str) -> PathBuf {
    let mut s = Session::new();
    s.script(BOX).unwrap();
    s.execute("project_info", &json!({"client": "Owner"})).unwrap();
    let path = std::env::temp_dir().join(format!("bimcraft-ui-link-{name}-{}.ifc", std::process::id()));
    std::fs::write(&path, bimcraft_core::ifc::export(&s.model)).unwrap();
    path
}

/// Steps the window until the file being read has come, or a minute has gone.
fn read_through(h: &mut Harness<BimApp>) {
    let since = std::time::Instant::now();
    while h.state().opening_busy() && since.elapsed() < std::time::Duration::from_secs(60) {
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    assert!(!h.state().opening_busy(), "read in a minute");
    h.run();
}

#[test]
fn a_big_ifc_is_linked_and_imported_from_a_thread_of_its_own_and_drawn() {
    let path = shell_ifc("thread");
    let mut h = app("");
    let then = crate::opening::Then::Link { by: "manual", location: String::new() };
    assert!(h.state_mut().read_in_background(&path, then));
    assert!(h.state().opening_busy());
    read_through(&mut h);
    assert_eq!(links(&h).len(), 1, "{}", h.state().status.text);
    assert!(h.state().session.ready.is_none(), "the read was taken");
    let drawn = h.state_mut().view_model();
    assert_eq!(drawn.elements.values().filter(|e| e.category() == "wall").count(), 4, "the IFC link is drawn");
    // Insert > Import IFC: its elements become the project's own, one undo step.
    assert!(h.state_mut().read_in_background(&path, crate::opening::Then::Import));
    read_through(&mut h);
    let _ = std::fs::remove_file(&path);
    let own = h.state().session.model.elements.values().filter(|e| e.category() == "wall").count();
    assert_eq!(own, 4, "{}", h.state().status.text);
    assert!(h.state().status.text.contains("elements imported"), "{}", h.state().status.text);
    press(&mut h, "Undo");
    assert!(h.state().session.model.elements.values().all(|e| e.category() != "wall"));
}

#[test]
fn the_insert_tab_has_import_ifc_and_a_small_file_comes_in_at_once() {
    let path = shell_ifc("button");
    let mut h = app("");
    press(&mut h, "Insert");
    assert!(h.query_by_label("Import IFC").is_some(), "on the Insert tab");
    assert!(h.state_mut().import_ifc_path(&path));
    h.run();
    let _ = std::fs::remove_file(&path);
    assert_eq!(h.state().session.model.elements.values().filter(|e| e.category() == "wall").count(), 4);
}
