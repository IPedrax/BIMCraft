//! A double click on an element edits it (`double_click.rs`), as its contextual tab's button does.

use super::*;
use crate::double_click::Edits;
use crate::sketch::Of;

const FLOOR: &str = r#"floor {"boundary": [[0,0],[8000,0],[8000,6000],[0,6000]]}"#;
/// A solid block, for a component wide enough to click.
const BLOCK: &str = r#"family {"name": "Block", "category": "furniture", "forms": [{"profile": [[-400,-400],[400,-400],[400,400],[-400,400]], "to": 700}], "types": {"One": {}}}"#;

/// What the sketch open is of.
fn sketched(h: &Harness<BimApp>) -> Option<Of> {
    h.state().sketch.as_ref().map(|sk| sk.of)
}

fn double(h: &mut Harness<BimApp>, p: P2) {
    let at = h.state().screen(p);
    double_click_at(h, at);
}

#[test]
fn a_double_click_on_a_floor_sketches_its_boundary_in_a_plan_and_in_3d() {
    let mut h = app(FLOOR);
    let floor = ids(&h, "floor")[0];
    // Its edge is what a plan picks it by.
    double(&mut h, P2(4000.0, 0.0));
    assert!(sketched(&h) == Some(Of::Edit(floor)), "in the plan");
    press(&mut h, "Cancel Edit Mode");
    assert!(sketched(&h).is_none());
    key(&mut h, Key::Escape);
    shortcut(&mut h, "3D");
    let at = h.state().screen3([4000.0, 3000.0, 0.0]);
    // One click selects it, as ever.
    click_at(&mut h, at);
    assert!(h.state().selection == [floor] && sketched(&h).is_none());
    double_click_at(&mut h, at);
    assert!(sketched(&h) == Some(Of::Edit(floor)), "in the 3D view");
}

#[test]
fn a_double_click_on_a_wall_sketches_its_profile_where_the_view_looks_at_it() {
    let mut h = app(BOX);
    let south = ids(&h, "wall")[0];
    // A plan doesn't: it asks for a view that does, as Edit Profile there.
    double(&mut h, P2(4000.0, 0.0));
    assert!(h.state().go_to_view.as_ref().is_some_and(|g| g.wall == south) && sketched(&h).is_none());
    h.state_mut().go_to_view = None;
    h.run();
    shortcut(&mut h, "3D");
    let at = h.state().screen3([4000.0, -100.0, 1500.0]);
    double_click_at(&mut h, at);
    assert!(sketched(&h) == Some(Of::Profile(south)));
}

#[test]
fn a_double_click_on_a_railing_a_component_and_a_group_opens_each_ones_own_editing() {
    let mut h = app(&format!(
        "railing {{\"path\": [[0,0],[4000,0]]}}\n{BLOCK}\ncomponent {{\"family\": \"Block\", \"at\": [2000, 3000]}}\n\
         detail_line {{\"start\": [6000, 1000], \"end\": [8000, 1000]}}\ndetail_line {{\"start\": [6000, 2000], \"end\": [8000, 2000]}}"
    ));
    let railing = ids(&h, "railing")[0];
    double(&mut h, P2(1000.0, 0.0));
    assert!(sketched(&h) == Some(Of::RailingPath(railing)));
    press(&mut h, "Cancel Edit Mode");
    key(&mut h, Key::Escape);
    h.state_mut().selection = ids(&h, "line");
    h.run();
    shortcut(&mut h, "GP");
    key(&mut h, Key::Escape);
    let group = ids(&h, "detailgroup")[0];
    double(&mut h, P2(7000.0, 1000.0));
    assert_eq!(h.state().editing_group(), Some(group));
    // Its members are edited on their own terms from here: another double click opens no group in it.
    double(&mut h, P2(7000.0, 2000.0));
    assert_eq!(h.state().editing_group(), Some(group));
    h.state_mut().run("cancel_group", json!({}));
    h.run();
    // A component opens its family, beside the project.
    let block = ids(&h, "component")[0];
    double(&mut h, P2(2000.0, 2600.0));
    assert!(h.state().active_family().is_some(), "{:?} of {block}, {:?}", h.state().selection, h.state().status);
    assert!(h.state().doc_of_family("Block").is_some());
}

#[test]
fn a_double_click_edits_nothing_while_a_tool_or_a_sketch_has_the_clicks_nor_with_ctrl_or_nothing_to_edit() {
    let mut h = app(&format!("{FLOOR}\ngrid {{\"start\": [2000, -2000], \"end\": [2000, 8000]}}"));
    // Neither a tool's clicks, nor the empty plan, nor a grid.
    h.state_mut().set_tool(Tool::Measure(None));
    double(&mut h, P2(4000.0, 0.0));
    assert!(sketched(&h).is_none());
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    double(&mut h, P2(5000.0, -1000.0));
    assert!(sketched(&h).is_none() && h.state().selection.is_empty());
    double(&mut h, P2(2000.0, -1500.0));
    assert!(sketched(&h).is_none() && h.state().selection == ids(&h, "grid"));
    // Two floors selected: there is no one to edit.
    let floor = ids(&h, "floor")[0];
    h.state_mut().selection = vec![floor, ids(&h, "grid")[0]];
    h.state_mut().open_double_clicked();
    assert!(sketched(&h).is_none());
}

#[test]
fn a_floor_that_follows_a_room_says_why_a_double_click_does_not_sketch_it() {
    // A room of a type with a floor of its own, made at the walls' faces.
    let mut h = app(&format!(
        "{BOX}\nroom {{\"point\": [4000, 3000]}}\ntype {{\"category\": \"room\", \"name\": \"Standard\", \"floor\": \"Generic - 200mm\"}}"
    ));
    let floor = ids(&h, "floor")[0];
    h.state_mut().selection = vec![floor];
    h.state_mut().open_double_clicked();
    assert!(sketched(&h).is_none() && h.state().status.text.contains("room"), "{:?}", h.state().status);
}

#[test]
fn a_section_opens_what_it_can_edit_and_says_where_the_rest_is_edited() {
    let mut h = app(&format!("{BOX}\n{FLOOR}\nsection {{\"start\": [-1000, -3000], \"end\": [9000, -3000]}}"));
    let (wall, floor, view) = (ids(&h, "wall")[0], ids(&h, "floor")[0], ids(&h, "section")[0]);
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    // Its outline is level: a section shows no line of it to redraw.
    h.state_mut().selection = vec![floor];
    h.state_mut().open_double_clicked();
    assert!(sketched(&h).is_none() && h.state().tool == Tool::Modify, "no sketch that can't be seen");
    assert!(h.state().status.text.contains("3D view"), "{:?}", h.state().status);
    assert!(h.state().selection == [floor]);
    // The wall's face is looked at: a double click on it, halfway up, sketches its profile there.
    h.state_mut().selection.clear();
    h.run();
    let at = {
        let m = &h.state().session.model;
        let (cam, _) = bimcraft_core::render::section_camera(m, view, h.state().canvas.view(view).unwrap()).unwrap();
        let (x, y, _) = cam.project([4000.0, 0.0, 1500.0]);
        h.state().canvas.rect.min + egui::vec2(x as f32, y as f32)
    };
    double_click_at(&mut h, at);
    assert!(sketched(&h) == Some(Of::Profile(wall)), "{:?} selected", h.state().selection);
}

#[test]
fn a_double_click_on_a_part_picked_of_an_element_leaves_the_element_as_it_is() {
    use bimcraft_core::curtain::Address::Cell;
    let mut h = app(r#"type {"category":"wall","name":"Tall","curtain":{"columns":{"segments":[2000]},"rows":{"segments":[3000]}}}
wall {"points":[[0,0],[4000,0]],"type":"Tall","height":6000}"#);
    let wall = ids(&h, "wall")[0];
    shortcut(&mut h, "3D");
    h.state_mut().selection = vec![wall];
    h.state_mut().curtain_part = Some((wall, Cell { column: 0, row: 0 }));
    h.state_mut().open_double_clicked();
    assert!(sketched(&h).is_none(), "a panel is picked, not the wall");
    h.state_mut().curtain_part = None;
    h.state_mut().open_double_clicked();
    assert!(sketched(&h) == Some(Of::Profile(wall)));
}

#[test]
fn a_double_click_places_the_underlay_being_moved_and_edits_nothing() {
    let mut h = app(FLOOR);
    let (floor, level) = (ids(&h, "floor")[0], h.state().session.model.levels()[0].0);
    h.state_mut().selection = vec![floor];
    h.state_mut().underlay_edit = Some(crate::underlay::Edit::Move { view: level, from: None });
    h.run();
    double(&mut h, P2(4000.0, 0.0));
    assert!(sketched(&h).is_none());
}

#[test]
fn one_double_click_on_a_pitched_roof_sketches_its_boundary_in_a_plan_and_in_3d() {
    let mut h = app(r#"roof {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 20, "level": "Level 1"}"#);
    let roof = ids(&h, "roof")[0];
    double(&mut h, P2(3000.0, 0.0));
    assert!(sketched(&h) == Some(Of::Edit(roof)), "in the plan: {:?}", h.state().selection);
    press(&mut h, "Cancel Edit Mode");
    key(&mut h, Key::Escape);
    shortcut(&mut h, "3D");
    let at = h.state().screen3([4000.0, 1000.0, 364.0]);
    double_click_at(&mut h, at);
    assert!(sketched(&h) == Some(Of::Edit(roof)), "in the 3D view");
}

#[test]
fn a_double_click_edits_only_the_kinds_the_user_leaves_on() {
    let mut h = app(&format!("{FLOOR}\n{BLOCK}\ncomponent {{\"family\": \"Block\", \"at\": [4000, 3000]}}"));
    let (floor, block) = (ids(&h, "floor")[0], ids(&h, "component")[0]);
    // Families off: a component is only selected, and a floor is still sketched.
    h.state_mut().double_click.families = false;
    double(&mut h, P2(4000.0, 2600.0));
    assert!(h.state().active_family().is_none() && h.state().selection == [block]);
    double(&mut h, P2(4000.0, 0.0));
    assert!(sketched(&h) == Some(Of::Edit(floor)));
    press(&mut h, "Cancel Edit Mode");
    key(&mut h, Key::Escape);
    // Sketches off, and nothing is said of a floor in a section either.
    (h.state_mut().double_click.sketches, h.state_mut().double_click.families) = (false, true);
    double(&mut h, P2(4000.0, 0.0));
    assert!(sketched(&h).is_none() && h.state().selection == [floor]);
    // All of it off, whatever the kinds say.
    h.state_mut().double_click = Edits { on: false, ..Edits::default() };
    double(&mut h, P2(4000.0, 0.0));
    double(&mut h, P2(4000.0, 2600.0));
    assert!(sketched(&h).is_none() && h.state().active_family().is_none() && h.state().selection == [block]);
}

#[test]
fn a_group_is_left_closed_by_a_double_click_with_groups_off() {
    let mut h = app("detail_line {\"start\": [0, 0], \"end\": [2000, 0]}\ndetail_line {\"start\": [0, 1000], \"end\": [2000, 1000]}");
    h.state_mut().selection = ids(&h, "line");
    h.run();
    shortcut(&mut h, "GP");
    key(&mut h, Key::Escape);
    h.state_mut().double_click.groups = false;
    double(&mut h, P2(1000.0, 0.0));
    assert!(h.state().editing_group().is_none() && h.state().selection == ids(&h, "detailgroup"));
    h.state_mut().double_click.groups = true;
    double(&mut h, P2(1000.0, 0.0));
    assert!(h.state().editing_group().is_some());
}

#[test]
fn what_a_double_click_edits_is_set_and_kept_in_settings() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = app(BOX);
    h.state_mut().use_settings(file.clone());
    assert_eq!(h.state().double_click, Edits::default(), "on from the start");
    h.state_mut().settings_page = Some(crate::settings::Page::Hand);
    h.run();
    press(&mut h, "Families: doors, windows, components and others");
    assert_eq!(h.state().double_click, Edits { families: false, ..Edits::default() });
    press(&mut h, "A double click on an element edits it");
    assert!(!h.state().double_click.on);
    press(&mut h, "Close");
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(kept["double_click"], json!({"on": false, "groups": true, "sketches": true, "families": false}));
    let mut again = app("");
    again.state_mut().use_settings(file);
    assert_eq!(again.state().double_click, Edits { on: false, families: false, ..Edits::default() });
    // A file from before the setting says nothing of it: all on.
    assert_eq!(Edits::from_json(&Value::Null, Edits::default()), Edits::default());
}
