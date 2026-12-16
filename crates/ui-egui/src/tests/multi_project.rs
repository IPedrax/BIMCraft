//! Several projects open at once beside the family documents, in any order, with their own sessions, tabs, undo and autosave;
//! Load into Project asks which open project takes the family; the View tab's Colorized Tabs tints document tabs in open order.

use super::*;
use std::path::{Path, PathBuf};

const FAMILIES: &str = r#"family {"name": "Box", "category": "generic", "types": {"T": {}}, "forms": [{"profile": [[0, 0], [500, 0], [500, 300], [0, 300]], "to": 400}]}
family {"name": "Crate", "category": "generic", "types": {"T": {}}, "forms": [{"profile": [[0, 0], [800, 0], [800, 600], [0, 600]], "to": 600}]}"#;

fn saved_project(dir: &Path, name: &str, script: &str) -> PathBuf {
    let path = dir.join(name);
    let mut s = Session::new();
    s.script(script).unwrap();
    s.execute("save", &json!({"path": path})).unwrap();
    path
}

fn wall_count(h: &Harness<BimApp>) -> usize {
    h.state().session.model.elements.values().filter(|e| matches!(e, Element::Wall(_))).count()
}

fn click_label_below(h: &mut Harness<BimApp>, label: &str, min_y: f32) {
    let p = h
        .get_all_by_label(label)
        .map(|n| n.rect())
        .filter(|r| r.center().y > min_y)
        .max_by(|a, b| a.center().y.total_cmp(&b.center().y))
        .unwrap_or_else(|| panic!("no {label} below {min_y}"))
        .center();
    click_at(h, p);
}

#[test]
fn projects_open_side_by_side_with_their_own_sessions_tabs_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let beta = saved_project(dir.path(), "Beta.bimc", r#"wall {"points": [[0,0],[5000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1600.0, 900.0));
    h.run();
    let home_uid = h.state().project_seq;
    let home_seq = h.state().project_seq;
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    assert_eq!(h.state().project_count(), 2);
    assert_eq!(h.state().session.path.as_deref(), Some(alpha.as_path()));
    assert_eq!(wall_count(&h), 1);
    assert!(h.state_mut().open_path(&beta));
    h.run();
    assert_eq!(h.state().project_count(), 3, "the window keeps the projects opened before it");
    assert_eq!(h.state().session.path.as_deref(), Some(beta.as_path()));
    // Beta's own edit and undo never touch Alpha or the initial project.
    h.state_mut().run("wall", json!({"points": [[0, 1000], [2000, 1000]]}));
    assert_eq!(wall_count(&h), 2);
    h.state_mut().run("undo", json!({}));
    assert_eq!(wall_count(&h), 1);
    // Switching to Alpha by its document tab brings back its session, tabs and file.
    click_label_below(&mut h, "Alpha", 0.0);
    assert_eq!(h.state().session.path.as_deref(), Some(alpha.as_path()));
    assert_eq!(wall_count(&h), 1);
    let w = h
        .state()
        .session
        .model
        .elements
        .values()
        .find_map(|e| match e {
            Element::Wall(w) => Some(w.clone()),
            _ => None,
        })
        .unwrap();
    assert!((w.start.0 - 0.0).abs() < 1e-6 && (w.end.0 - 3000.0).abs() < 1e-6, "Alpha's own wall, not Beta's");
    // Its undo history is its own too: nothing to undo after opening.
    h.state_mut().run("undo", json!({}));
    assert_eq!(wall_count(&h), 1);
    // Back to Beta by uid: its model and edit state are as it left them.
    let beta_uid = h.state().open_project_list().into_iter().find(|(_, _, n, _)| n == "Beta").unwrap().0;
    assert!(h.state_mut().switch_project_uid(beta_uid));
    assert_eq!(h.state().session.path.as_deref(), Some(beta.as_path()));
    assert_eq!(wall_count(&h), 1);
    // The initial project is still there too.
    assert!(h.state_mut().switch_project_uid(home_uid));
    assert_eq!(h.state().project_seq, home_seq);
    assert_eq!(h.state().project_count(), 3);
}

#[test]
fn families_stay_open_when_projects_open_and_switch_in_any_order() {
    let dir = tempfile::tempdir().unwrap();
    let beta = saved_project(dir.path(), "Beta.bimc", r#"wall {"points": [[0,0],[5000,0]]}"#);
    let mut h = app(&format!("{BOX}\n{FAMILIES}"));
    h.set_size(vec2(1600.0, 900.0));
    h.run();
    h.state_mut().edit_family("Box");
    h.run();
    assert_eq!(h.state().families.len(), 1);
    // Opening a project keeps the family document open, its tab beside the projects'.
    assert!(h.state_mut().open_path(&beta));
    h.run();
    assert_eq!(h.state().project_count(), 2, "the project opened beside the first");
    assert_eq!(h.state().families.len(), 1, "the family document stayed open");
    assert!(h.query_by_label("Box - {3D}").is_some(), "its tab is still in the window");
    // Switch back to the first project by its document tab; the family's tabs are still there, and it comes forward.
    let home_uid = h.state().open_project_list().into_iter().find(|(_, _, n, _)| n != "Beta").unwrap().0;
    assert!(h.state_mut().switch_project_uid(home_uid));
    h.run();
    assert_eq!(h.state().families.len(), 1);
    assert!(h.query_by_label("Box - {3D}").is_some());
    press(&mut h, "Box - {3D}");
    assert_eq!(h.state().active_family().map(|ed| ed.title().to_string()).as_deref(), Some("Box"));
    // A second family opens beside the first while the second project is in front.
    let beta_uid = h.state().open_project_list().into_iter().find(|(_, _, n, _)| n == "Beta").unwrap().0;
    assert!(h.state_mut().switch_project_uid(beta_uid));
    h.state_mut().new_family(bimcraft_core::family::Category::Generic);
    h.run();
    assert_eq!(h.state().families.len(), 2);
    assert!(h.query_by_label("Family1 - {3D}").is_some());
    assert!(h.query_by_label("Box - {3D}").is_some(), "the earlier family stayed open too");
}

#[test]
fn load_into_project_asks_which_open_project_and_loads_only_there() {
    let dir = tempfile::tempdir().unwrap();
    let beta = saved_project(dir.path(), "Beta.bimc", r#"wall {"points": [[0,0],[5000,0]]}"#);
    let mut h = app(&format!("{BOX}\n{FAMILIES}"));
    h.set_size(vec2(1600.0, 900.0));
    h.run();
    let home_uid = h.state().project_seq;
    h.state_mut().edit_family("Box");
    h.run();
    assert!(h.state_mut().open_path(&beta));
    h.run();
    assert_eq!(h.state().project_count(), 2);
    // The family document stayed open: its tab brings it forward over the new project, and loading it now asks which project.
    press(&mut h, "Box - {3D}");
    assert!(h.state().active_family().is_some());
    type_into(&mut h, "Family name", "Loaded Box");
    h.get_by_label("Load into Project").focus();
    h.run();
    press(&mut h, "Load into Project");
    let modal_y = h.get_by_label("Load Loaded Box into which project?").rect().center().y;
    click_label_below(&mut h, "Beta", modal_y - 20.0);
    // It went into Beta, the project picked, and Beta is in front.
    assert_eq!(h.state().session.path.as_deref(), Some(beta.as_path()), "the project picked is active");
    assert!(h.state().session.model.families.contains_key("Loaded Box"));
    assert!(h.state().families.iter().all(|d| d.ed.as_ref().is_some_and(|ed| ed.title() == "Loaded Box")));
    // The other project did not take it.
    assert!(h.state_mut().switch_project_uid(home_uid));
    assert!(!h.state().session.model.families.contains_key("Loaded Box"));
}

#[test]
fn colorized_tabs_button_opens_the_properties_window_and_colors_follow_open_order() {
    let dir = tempfile::tempdir().unwrap();
    let beta = saved_project(dir.path(), "Beta.bimc", r#"wall {"points": [[0,0],[5000,0]]}"#);
    let file = dir.path().join("settings.json");
    let mut h = app(&format!("{BOX}\n{FAMILIES}"));
    h.set_size(vec2(1600.0, 950.0));
    h.run();
    h.state_mut().use_settings(file.clone());
    press(&mut h, "View");
    press(&mut h, "Colorized Tabs");
    assert!(h.query_by_label("Colorized tabs").is_some(), "the properties window is open");
    assert!(h.query_by_label("Color 1").is_some() && h.query_by_label("Color 10").is_some(), "up to ten colours");
    assert!(!h.state().tab_colors.enabled, "off until the user turns it on");
    pick(&mut h, Role::CheckBox, "Colorized tabs");
    assert!(h.state().tab_colors.enabled);
    // Turning the second colour off shifts the later ones up.
    pick(&mut h, Role::CheckBox, "Color 2");
    assert!(!h.state().tab_colors.slots[1].on);
    press(&mut h, "Close");
    assert!(h.state().tab_colors.enabled);
    let palette = h.state().tab_colors.active();
    assert_eq!(palette.len(), 9);
    assert_eq!(h.state().active_project_tint(), Some(palette[0]), "the first project takes the first colour");
    // The next project opened takes the next colour, and a family the one after.
    assert!(h.state_mut().open_path(&beta));
    h.run();
    assert_eq!(h.state().active_project_tint(), Some(palette[1]));
    h.state_mut().new_family(bimcraft_core::family::Category::Generic);
    h.run();
    let id = h.state().families[0].id;
    assert_eq!(h.state().family_tint(id), Some(palette[2]), "assigned in order across projects and families");
    // The settings keep the switch and colours.
    h.run();
    let said: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(said["tab_colors"]["enabled"], json!(true));
    let mut again = app("");
    again.state_mut().use_settings(file);
    assert!(again.state().tab_colors.enabled);
    assert!(!again.state().tab_colors.slots[1].on);
    assert_eq!(again.state().tab_colors.active(), palette);
}
