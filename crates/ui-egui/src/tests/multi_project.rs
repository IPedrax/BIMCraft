//! Several projects open at once beside the family documents, in any order, with their own sessions, tabs, undo and autosave;
//! Load into Project asks which open project takes the family; the View tab's Colorized Tabs tints the tabs in open order.

use super::*;
use crate::projects::TabOwner;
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

fn click_project_tab(h: &mut Harness<BimApp>, project_seq: u64) {
    let idx = h.state().tabs.iter().position(|t| t.owner == TabOwner::Project(project_seq)).expect("its tab");
    let pos = h.state().tab_rects[idx].1.center();
    click_at(h, pos);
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
    assert!(h.state().active_is_blank_project(), "the window starts on one untouched empty project");
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    assert_eq!(h.state().project_count(), 1, "the first opened project takes the blank one's place");
    assert_eq!(h.state().tabs.len(), 1, "and only its own tab is shown, not a second empty Level 1");
    assert_eq!(h.state().session.path.as_deref(), Some(alpha.as_path()));
    assert_eq!(wall_count(&h), 1);
    assert!(h.state_mut().open_path(&beta));
    h.run();
    assert_eq!(h.state().project_count(), 2, "the window keeps the projects opened before it");
    assert_eq!(h.state().session.path.as_deref(), Some(beta.as_path()));
    // Beta's own edit and undo never touch Alpha or the initial project.
    h.state_mut().run("wall", json!({"points": [[0, 1000], [2000, 1000]]}));
    assert_eq!(wall_count(&h), 2);
    h.state_mut().run("undo", json!({}));
    assert_eq!(wall_count(&h), 1);
    // Switching to Alpha by its tab brings back its session, tabs and file.
    let alpha_uid = h.state().open_project_list().into_iter().find(|(_, _, n, _)| n == "Alpha").unwrap().0;
    click_project_tab(&mut h, alpha_uid);
    h.run();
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
    assert_eq!(h.state().project_count(), 2, "Alpha and Beta, no phantom empty project");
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
    press(&mut h, "Settings");
    h.get_by_label("Enable colored tabs").scroll_to_me();
    h.run();
    assert!(h.query_by_label("Enable colored tabs").is_some(), "the Tabs section is in Settings > User Interface");
    assert!(h.query_by_label("Group Tabs").is_some(), "grouping is a setting too");
    assert!(!h.state().tab_colors.enabled, "off until the user turns it on");
    pick(&mut h, Role::CheckBox, "Enable colored tabs");
    assert!(h.state().tab_colors.enabled);
    press(&mut h, "Tab Colors…");
    assert!(h.query_by_label("Tab 1 Color").is_some() && h.query_by_label("Tab 10 Color").is_some(), "up to ten colours");
    assert!(h.query_by_label("Enable colored tabs").is_some(), "the settings page stays behind the color window");
    assert_eq!(h.query_all_by_label("Colorized tabs").count(), 0, "the window has only the colour selection, no checkbox");
    // Turning the second colour off shifts the later ones up.
    pick(&mut h, Role::CheckBox, "Tab 2 Color");
    assert!(!h.state().tab_colors.slots[1].on);
    press_near(&mut h, "Close", "Tab 10 Color");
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

#[test]
fn hidden_tabs_sit_behind_the_three_dot_tab_and_its_menu_lists_their_names() {
    use crate::SCHEDULES;
    let mut h = app("");
    h.set_size(vec2(900.0, 700.0));
    h.run();
    for (cat, _) in SCHEDULES {
        h.state_mut().open_sheet(Sheet::Schedule(cat));
        h.run();
    }
    assert!(h.state().tabs.len() >= 8, "many tabs open");
    assert!(h.state().tab_rects.len() < h.state().tabs.len(), "some do not fit the narrow bar");
    let fake = h.get_by_label("•••").rect().center();
    assert!(fake.x > 0.0, "the fake three-dot tab is at the end");
    let hidden = *h.state().tabs.last().unwrap();
    let name = h.state().tab_caption(&hidden);
    press(&mut h, "•••");
    assert!(h.query_all_by_label(&name).count() >= 1, "the hidden tab's name is listed: {name}");
    // Pick the listed row just under the fake tab (the popup's), not a browser row of the same name.
    let at = h
        .get_all_by_label(&name)
        .map(|n| n.rect().center())
        .filter(|p| p.y > fake.y && p.y < fake.y + 260.0)
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap_or_else(|| panic!("the popup's row for {name}; fake at {fake:?}"));
    click_at(&mut h, at);
    h.run();
    assert_eq!(h.state().sheet, hidden.sheet, "the hidden tab picked comes forward");
}

#[test]
fn grouping_tabs_keeps_a_projects_tabs_next_to_each_other_and_ungrouped_new_tabs_open_last() {
    let dir = tempfile::tempdir().unwrap();
    let beta = saved_project(dir.path(), "Beta.bimc", r#"wall {"points": [[0,0],[5000,0]]}"#);
    let mut h = app(BOX);
    h.set_size(vec2(1600.0, 950.0));
    h.run();
    let p0 = h.state().project_seq;
    h.state_mut().open_sheet(Sheet::View3D);
    h.state_mut().edit_family("Box");
    h.run();
    assert!(h.state_mut().open_path(&beta));
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    let p1 = h.state().project_seq;
    assert_eq!(h.state().tabs.iter().filter(|t| t.owner == TabOwner::Project(p0)).count(), 2);
    // Shuffle: move P0's plan tab to the end so the projects' tabs are no longer together.
    let len = h.state().tabs.len();
    h.state_mut().reorder_tab(TabOwner::Project(p0), Sheet::Plan(100000), len);
    let contiguous = |h: &Harness<BimApp>, owner: TabOwner| {
        let pos: Vec<usize> = h.state().tabs.iter().enumerate().filter(|(_, t)| t.owner == owner).map(|(i, _)| i).collect();
        pos.windows(2).all(|w| w[1] == w[0] + 1)
    };
    assert!(!contiguous(&h, TabOwner::Project(p0)), "shuffled apart");
    // Right-click a tab and tick Group Tabs.
    let tab_at = h.state().tab_rects[0].1.center();
    right_click_at(&mut h, tab_at);
    pick(&mut h, Role::CheckBox, "Group Tabs");
    assert!(h.state().tab_groups, "the checkbox turned grouping on");
    for owner in [TabOwner::Project(p0), TabOwner::Project(p1)] {
        assert!(contiguous(&h, owner), "grouped: {owner:?} sits together");
    }
    // While grouped, a new tab opens inside its project's group, not at the very end.
    assert!(h.state_mut().switch_project_uid(p0));
    h.state_mut().open_sheet(Sheet::View3D);
    h.state_mut().open_sheet(Sheet::Schedule("room"));
    h.run();
    assert!(contiguous(&h, TabOwner::Project(p0)), "new tab added to the project's group");
    // Untick Group Tabs: new tabs open at the last position again.
    let tab_at = h.state().tab_rects[0].1.center();
    right_click_at(&mut h, tab_at);
    pick(&mut h, Role::CheckBox, "Group Tabs");
    assert!(!h.state().tab_groups);
    let new_sheet = Sheet::Schedule(crate::SCHEDULES[1].0);
    h.state_mut().open_sheet(new_sheet);
    h.run();
    assert_eq!(h.state().tabs.last().map(|t| t.sheet), Some(new_sheet), "ungrouped new tabs open last");
}

/// Visual check of the one-row tabs, colors, grouping in floating and compact layouts, overflow menu and the Colorized
/// Tabs dialog: run with `BIMCRAFT_TABS_UI_DUMP` a folder.
#[test]
fn multi_project_tabs_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_TABS_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let beta = saved_project(dir.path(), "Beta.bimc", r#"wall {"points": [[0,0],[5000,0]]}"#);
    let mut h = app(&format!("{BOX}\n{FAMILIES}"));
    h.set_size(vec2(1500.0, 950.0));
    h.run();
    h.state_mut().open_sheet(Sheet::View3D);
    h.state_mut().edit_family("Box");
    h.run();
    assert!(h.state_mut().open_path(&beta));
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.state_mut().tab_colors.enabled = true;
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("tabs-colored.png")).unwrap();
    // The dialog.
    h.state_mut().tab_colors_open = true;
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("tabs-color-dialog.png")).unwrap();
    h.state_mut().tab_colors_open = false;
    // Shuffle, then group: floating cards.
    let len = h.state().tabs.len();
    let p0 = h.state().open_project_list().iter().find(|(_, _, n, _)| n != "Beta").unwrap().0;
    h.state_mut().reorder_tab(TabOwner::Project(p0), Sheet::Plan(100000), len);
    h.state_mut().tab_groups = true;
    h.state_mut().regroup_tabs();
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("tabs-grouped-floating.png")).unwrap();
    // Compact layout: wider gaps between groups.
    h.state_mut().compact = true;
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("tabs-grouped-compact.png")).unwrap();
    // Overflow with the hidden-tabs menu open.
    h.state_mut().compact = false;
    h.set_size(vec2(720.0, 760.0));
    h.run();
    for (cat, _) in crate::SCHEDULES {
        h.state_mut().open_sheet(Sheet::Schedule(cat));
        h.run();
    }
    press(&mut h, "•••");
    h.render().unwrap().save(std::path::Path::new(&folder).join("tabs-overflow.png")).unwrap();
    // Settings > User Interface: the Tabs section, and the colour window it opens.
    let mut h = app(&format!("{BOX}\n{FAMILIES}"));
    h.set_size(vec2(1600.0, 950.0));
    h.run();
    press(&mut h, "Settings");
    h.get_by_label("Tab Colors…").scroll_to_me();
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("settings-tabs.png")).unwrap();
    press(&mut h, "Tab Colors…");
    h.render().unwrap().save(std::path::Path::new(&folder).join("tab-colors-from-settings.png")).unwrap();
}

#[test]
fn a_new_empty_project_from_the_startup_blank_shows_one_level_1_tab() {
    let mut h = app("");
    h.set_size(vec2(1200.0, 800.0));
    h.run();
    assert!(h.state().active_is_blank_project());
    new_project(&mut h);
    assert_eq!(h.state().project_count(), 1, "the untouched startup project was replaced");
    assert_eq!(h.state().tabs.len(), 1, "one Level 1 tab, not two empty projects");
    assert_eq!(h.state().tabs[0].sheet, Sheet::Plan(100000));
}

#[test]
fn closing_a_projects_last_tab_closes_the_project_and_the_last_one_goes_home() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let beta = saved_project(dir.path(), "Beta.bimc", r#"wall {"points": [[0,0],[5000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    assert!(h.state_mut().open_path(&beta));
    h.run();
    assert_eq!(h.state().project_count(), 2);
    // The × on Beta's only tab closes Beta (not ignored): Alpha comes forward.
    let idx = h.state().tabs.iter().position(|t| t.owner == TabOwner::Project(h.state().project_seq)).unwrap();
    let r = h.state().tab_rects[idx].1;
    click_at(&mut h, pos2(r.right() - 16.0, r.center().y));
    h.run();
    assert_eq!(h.state().project_count(), 1);
    assert_eq!(h.state().session.path.as_deref(), Some(alpha.as_path()));
    // The × on Alpha's only tab (the last project) closes it and goes back to the start page.
    let r = h.state().tab_rects[0].1;
    click_at(&mut h, pos2(r.right() - 16.0, r.center().y));
    h.run();
    assert!(h.state().home.shown, "back to the start page");
    assert_eq!(h.state().tabs.len(), 1, "one fresh blank project behind the start page");
    assert!(h.state().active_is_blank_project());
}

// ---------- opening and closing in every order ----------

/// Every tab of the row drawn, and the project `seq`'s among them.
fn drawn(h: &Harness<BimApp>) -> Vec<TabOwner> {
    assert_eq!(h.state().tab_rects.len(), h.state().tabs.len(), "every tab is on screen");
    h.state().tabs.iter().map(|t| t.owner).collect()
}

fn close_family_doc(h: &mut Harness<BimApp>, name: &str) {
    let id = h.state().families.iter().find(|d| d.ed.as_ref().is_some_and(|ed| ed.title() == name)).unwrap().id;
    h.state_mut().close_family_document(id);
    h.run();
}

/// The × at the right end of the tab at row position `i`.
fn close_tab_at(h: &mut Harness<BimApp>, i: usize) {
    let r = h.state().tab_rects[i].1;
    click_at(h, pos2(r.right() - 16.0, r.center().y));
    h.run();
}

#[test]
fn a_family_opened_from_the_start_page_keeps_its_place_beside_a_project_opened_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.state_mut().show_start_page();
    h.run();
    h.state_mut().new_family(bimcraft_core::family::Category::Generic);
    h.state_mut().family_from_start_page();
    h.run();
    assert!(!h.state().home.shown, "the family is over the start page");
    // A project opened now takes the blank one's place and is on screen beside the family, not hidden under it.
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    assert_eq!(h.state().project_count(), 1);
    assert_eq!(
        drawn(&h),
        vec![TabOwner::Family(h.state().families[0].id), TabOwner::Project(h.state().project_seq)],
        "opened last, its tab last"
    );
    // Closing the family leaves the project on screen: no start page behind it any more.
    close_family_doc(&mut h, "Family1");
    assert!(!h.state().home.shown, "the project is behind, not the start page");
    assert_eq!(drawn(&h), vec![TabOwner::Project(h.state().project_seq)]);
    assert_eq!(h.state().session.path.as_deref(), Some(alpha.as_path()));
}

#[test]
fn closing_the_last_project_over_a_family_and_then_the_family_goes_back_to_the_start_page() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.state_mut().show_start_page();
    h.run();
    h.state_mut().new_family(bimcraft_core::family::Category::Generic);
    h.state_mut().family_from_start_page();
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    // The project is closed with the family still open: the family stays, over the blank one.
    let row = h.state().tabs.iter().position(|t| t.owner == TabOwner::Project(h.state().project_seq)).unwrap();
    close_tab_at(&mut h, row);
    assert!(!h.state().home.shown, "the family is still open, so no start page yet");
    assert_eq!(h.state().families.len(), 1);
    assert!(h.state().active_is_blank_project());
    close_family_doc(&mut h, "Family1");
    assert!(h.state().home.shown, "with no project of the user's left, the start page comes back");
}

#[test]
fn a_new_empty_project_stays_open_when_another_project_is_opened_or_started() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let empty = saved_project(dir.path(), "Empty.bimt", "");
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    new_project(&mut h);
    let blank = h.state().project_seq;
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    assert_eq!(h.state().project_count(), 2, "the empty project the user started is not given up");
    assert_eq!(drawn(&h), vec![TabOwner::Project(blank), TabOwner::Project(h.state().project_seq)]);
    // New again: a second empty project, the first still open.
    new_project(&mut h);
    assert_eq!(h.state().project_count(), 3);
    assert_eq!(h.state().tabs.iter().filter(|t| t.owner == TabOwner::Project(blank)).count(), 1);
    // A project from a template is the user's too, empty as its content may be.
    let mut h2 = app("");
    h2.set_size(vec2(1500.0, 900.0));
    h2.run();
    assert!(h2.state_mut().open_project_file(&empty, true));
    let from_template = h2.state().project_seq;
    assert!(h2.state_mut().open_path(&alpha));
    h2.run();
    assert_eq!(h2.state().project_count(), 2, "a project started from a template stays");
    assert_eq!(drawn(&h2), vec![TabOwner::Project(from_template), TabOwner::Project(h2.state().project_seq)]);
}

#[test]
fn opening_a_project_already_open_brings_it_forward() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let beta = saved_project(dir.path(), "Beta.bimc", r#"wall {"points": [[0,0],[5000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    assert!(h.state_mut().open_path(&alpha));
    let alpha_uid = h.state().project_seq;
    assert!(h.state_mut().open_path(&beta));
    h.run();
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    assert_eq!(h.state().project_count(), 2, "no second copy of a file that is open");
    assert_eq!(h.state().project_seq, alpha_uid);
    assert_eq!(h.state().session.path.as_deref(), Some(alpha.as_path()));
}

#[test]
fn a_project_keeps_a_tab_while_a_family_tab_is_open_and_a_view_of_its_own_floats() {
    let mut h = app(&format!("{BOX}\n{FAMILIES}"));
    h.set_size(vec2(1600.0, 900.0));
    h.run();
    h.state_mut().edit_family("Box");
    h.run();
    let plan = h.state().views.iter().copied().find(|s| !matches!(s, Sheet::Family(..))).unwrap();
    // Its only view can't leave the row: the project would have no tab to come back by.
    h.state_mut().float_view(plan, pos2(200.0, 200.0));
    h.run();
    assert!(h.state().tabs.iter().any(|t| t.owner == TabOwner::Project(h.state().project_seq)), "the project's tab stays");
    assert!(!h.state().floats(plan), "the view wasn't floated");
    // With a second view, one floats and the other stays in the row.
    let seq = h.state().project_seq;
    h.state_mut().open_sheet(Sheet::View3D);
    h.state_mut().float_view(plan, pos2(200.0, 200.0));
    h.run();
    assert!(h.state().floats(plan));
    assert_eq!(h.state().tabs.iter().filter(|t| t.owner == TabOwner::Project(seq)).count(), 1);
    assert!(drawn(&h).contains(&TabOwner::Project(seq)));
}

#[test]
fn a_projects_last_tab_in_the_row_is_not_closed_while_another_of_its_views_floats() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1600.0, 900.0));
    h.run();
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    let plan = h.state().views.iter().copied().find(|s| matches!(s, Sheet::Plan(_))).unwrap();
    h.state_mut().float_view(plan, pos2(200.0, 200.0));
    h.run();
    assert_eq!(h.state().tabs.len(), 1, "one tab in the row, one view in a window");
    close_tab_at(&mut h, 0);
    assert_eq!(h.state().session.path.as_deref(), Some(alpha.as_path()), "the project stays open: its view in a window needs it");
    assert_eq!(wall_count(&h), 1);
    assert_eq!(h.state().tabs.len(), 1);
    assert!(!h.state().home.shown);
}

#[test]
fn a_dirty_project_closed_from_behind_is_asked_about_and_cancel_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let beta = saved_project(dir.path(), "Beta.bimc", r#"wall {"points": [[0,0],[5000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    assert!(h.state_mut().open_path(&alpha));
    let alpha_uid = h.state().project_seq;
    assert!(h.state_mut().open_path(&beta));
    let beta_uid = h.state().project_seq;
    h.state_mut().run("wall", json!({"points": [[0, 1000], [2000, 1000]]}));
    h.run();
    assert!(h.state().dirty(), "Beta has changes of its own");
    click_project_tab(&mut h, alpha_uid);
    assert_eq!(h.state().project_seq, alpha_uid);
    let row = h.state().tabs.iter().position(|t| t.owner == TabOwner::Project(beta_uid)).unwrap();
    close_tab_at(&mut h, row);
    assert_eq!(h.state().project_seq, beta_uid, "it comes forward to be asked about");
    assert!(matches!(h.state().pending, Some(crate::Pending::CloseProject(id)) if id == beta_uid));
    press(&mut h, "Cancel");
    assert!(h.state().pending.is_none());
    assert_eq!(h.state().project_count(), 2);
    assert_eq!(h.state().tabs.len(), 2);
    let row = h.state().tabs.iter().position(|t| t.owner == TabOwner::Project(beta_uid)).unwrap();
    close_tab_at(&mut h, row);
    press(&mut h, "Don't Save");
    assert_eq!(h.state().project_count(), 1);
    assert_eq!(h.state().session.path.as_deref(), Some(alpha.as_path()));
    assert_eq!(drawn(&h), vec![TabOwner::Project(alpha_uid)]);
}

#[test]
fn the_only_project_with_changes_closed_from_its_tab_asks_and_goes_home() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    h.state_mut().run("wall", json!({"points": [[0, 1000], [2000, 1000]]}));
    h.run();
    close_tab_at(&mut h, 0);
    assert!(h.state().pending.is_some(), "asked about its changes");
    assert!(!h.state().home.shown);
    press(&mut h, "Don't Save");
    assert!(h.state().home.shown, "the last project closed: the start page");
    assert!(h.state().active_is_blank_project());
}

#[test]
fn the_sample_and_a_family_open_in_either_order() {
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut().guard(crate::Pending::Sample, &ctx);
    h.run();
    assert_eq!(h.state().project_count(), 1);
    let seq = h.state().project_seq;
    assert_eq!(drawn(&h), vec![TabOwner::Project(seq)]);
    let Sheet::Plan(level) = h.state().tabs[0].sheet else { panic!("the sample opens on a plan") };
    assert!(h.state().session.model.level(level).is_some(), "the tab is one of the sample's own levels");
    assert!(!h.state().active_is_blank_project(), "the sample is no blank project");
    assert!(wall_count(&h) > 0);
    h.state_mut().new_family(bimcraft_core::family::Category::Generic);
    h.run();
    assert_eq!(h.state().tabs.len(), 2, "the family's tab beside the sample's");
}

#[test]
fn a_family_opened_from_a_project_stays_over_the_blank_one_when_that_project_closes() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    h.state_mut().new_family(bimcraft_core::family::Category::Generic);
    h.run();
    assert_eq!(h.state().tabs.len(), 2);
    let row = h.state().tabs.iter().position(|t| t.owner == TabOwner::Project(h.state().project_seq)).unwrap();
    close_tab_at(&mut h, row);
    assert_eq!(h.state().families.len(), 1, "the family stays open");
    assert!(!h.state().home.shown);
    assert_eq!(h.state().tab_rects.len(), 1, "over the blank project, whose tab is hidden");
    assert_eq!(h.state().tabs.len(), 2, "which is still there, to come back to");
    close_family_doc(&mut h, "Family1");
    assert!(h.state().home.shown, "then the start page, as when the last project closes with no family open");
    assert_eq!(drawn(&h), vec![TabOwner::Project(h.state().project_seq)]);
}

#[test]
fn a_startup_project_the_user_drew_in_stays_when_another_is_opened() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    let first = h.state().project_seq;
    h.state_mut().run("wall", json!({"points": [[0, 0], [3000, 0]]}));
    h.run();
    assert!(!h.state().active_is_blank_project(), "it has a wall now");
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    assert_eq!(h.state().project_count(), 2, "a project with something in it is never given up");
    assert_eq!(drawn(&h), vec![TabOwner::Project(first), TabOwner::Project(h.state().project_seq)]);
}

#[test]
fn new_on_the_start_page_after_the_last_project_closed_takes_the_blank_ones_place() {
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    close_tab_at(&mut h, 0);
    assert!(h.state().home.shown);
    assert!(h.state().tab_rects.is_empty(), "the start page covers the row");
    assert_eq!(h.state().tabs.len(), 1);
    h.state_mut().new_project();
    h.run();
    press(&mut h, "Empty Project");
    assert!(!h.state().home.shown, "the new project is on screen");
    assert_eq!(h.state().project_count(), 1, "in the blank one's place: no second empty Level 1");
    assert_eq!(drawn(&h), vec![TabOwner::Project(h.state().project_seq)]);
    // The one the user started stays from then on.
    let started = h.state().project_seq;
    new_project(&mut h);
    assert_eq!(h.state().project_count(), 2);
    assert_eq!(h.state().tabs.iter().filter(|t| t.owner == TabOwner::Project(started)).count(), 1);
}

#[test]
fn quitting_asks_about_each_project_with_changes_behind_the_one_in_front() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let beta = saved_project(dir.path(), "Beta.bimc", r#"wall {"points": [[0,0],[5000,0]]}"#);
    let mut h = app("");
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    assert!(h.state_mut().open_path(&alpha));
    let alpha_uid = h.state().project_seq;
    h.state_mut().run("wall", json!({"points": [[0, 1000], [2000, 1000]]}));
    assert!(h.state_mut().open_path(&beta));
    h.run();
    assert_eq!(h.state().project_count(), 2);
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.step();
    // Beta is clean: Alpha, behind it, is brought forward and asked about.
    assert_eq!(h.state().project_seq, alpha_uid, "the project with changes comes forward to be asked");
    // (A dialog is measured in an invisible pass on its first frame, and egui 0.38 shows nothing of it until it settles.)
    h.run();
    assert!(h.query_by_label_contains("Save changes to").is_some());
    assert!(!h.state().closing);
    press(&mut h, "Don't Save");
    assert!(h.state().closing, "nothing else to ask: the window closes");
}

/// A project started, opened or built as the sample in a tab of its own reaches the network as the first one does: the
/// window's fetcher (OpenStreetMap, map tiles, a plant's picture) goes with it, or the Plant Database said "no network".
#[test]
fn a_project_opened_or_started_in_a_tab_of_its_own_keeps_the_network() {
    struct Offline;
    impl bimcraft_core::geo::GeoSource for Offline {
        fn overpass(&self, _: &bimcraft_core::geo::Bbox, _: &str) -> Result<bimcraft_core::geo::Reply, String> {
            Err("offline".into())
        }
        fn attribution(&self, _: &str) -> String {
            String::new()
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let alpha = saved_project(dir.path(), "Alpha.bimc", r#"wall {"points": [[0,0],[3000,0]]}"#);
    let mut h = app("");
    let fetcher: bimcraft_core::geo::Fetcher = std::sync::Arc::new(Offline);
    h.state_mut().session.geo = Some(fetcher.clone());
    h.run();
    let same = |h: &Harness<BimApp>| h.state().session.geo.as_ref().is_some_and(|g| std::sync::Arc::ptr_eq(g, &fetcher));
    new_project(&mut h);
    assert!(same(&h), "New");
    assert!(h.state_mut().open_path(&alpha));
    h.run();
    assert!(same(&h), "Open");
}
