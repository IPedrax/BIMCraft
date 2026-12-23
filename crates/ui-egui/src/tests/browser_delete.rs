//! The Project Browser as a list: a click, Ctrl and Shift pick rows; Delete, the Del key and the right-click Delete take
//! them away through `delete` and `delete_type`, as one undo step.

use super::*;
use crate::browser::BrowserSel;
use egui_kittest::kittest::NodeT;

const FIND: &str = "Search the Project Browser";
const SHEETS: &str = "sheet {\"name\": \"Plans\"}\nsheet {\"name\": \"Sections\"}";
const SPARE: &str = r#"type {"category": "wall", "name": "Spare 100", "thickness": 100}"#;
const USED: &str = r#"type {"category": "wall", "name": "Used 100", "thickness": 100}
wall {"points": [[0, 1000], [4000, 1000]], "type": "Used 100"}"#;
const CHAIR: &str = r#"family {"name": "Chair", "category": "furniture", "types": {"Small": {}}, "forms": [{"plane": "xy", "profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "to": 450}]}
component {"family": "Chair", "type": "Small", "at": [1000, 1000]}"#;

/// The first entry named `label` in the Project Browser: a button left of the views' tabs.
fn in_browser<'a>(h: &'a Harness<BimApp>, label: &'a str) -> egui_kittest::Node<'a> {
    let entries = h
        .get_all_by_label(label)
        .filter(|n| n.rect().center().x < 290.0 && matches!(n.accesskit_node().role(), Role::Button | Role::DisclosureTriangle));
    entries.min_by(|a, b| a.rect().center().y.total_cmp(&b.rect().center().y)).unwrap()
}

/// Clicks the browser's entry `label` with `mods`, scrolled to first: the browser shows only part of its tree.
fn click_in(h: &mut Harness<BimApp>, label: &str, mods: Modifiers) {
    in_browser(h, label).scroll_to_me();
    h.run();
    in_browser(h, label).click_modifiers(mods);
    h.run();
}

fn sheets(h: &Harness<BimApp>) -> usize {
    h.state().session.model.sheets().len()
}

#[test]
fn del_deletes_the_picked_sheet_and_one_undo_brings_it_back() {
    let mut h = app(SHEETS);
    assert_eq!(sheets(&h), 2);
    click_in(&mut h, "A101 - Plans", Modifiers::NONE);
    assert!(h.state().browser_focus, "the click left the browser focused");
    assert_eq!(h.state().browser_sel.len(), 1);
    key(&mut h, Key::Delete);
    assert_eq!(sheets(&h), 1, "the sheet went");
    assert!(!h.state().status.error && h.state().status.text.contains('1'), "{}", h.state().status.text);
    // One step: Undo brings back the sheet, and nothing else.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(sheets(&h), 2);
}

#[test]
fn ctrl_picks_two_sheets_and_del_takes_both_as_one_step() {
    let mut h = app(SHEETS);
    click_in(&mut h, "A101 - Plans", Modifiers::NONE);
    click_in(&mut h, "A102 - Sections", Modifiers::COMMAND);
    assert_eq!(h.state().browser_sel.len(), 2);
    key(&mut h, Key::Delete);
    assert_eq!(sheets(&h), 0);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(sheets(&h), 2, "one Undo returns both");
}

#[test]
fn shift_picks_the_run_between_two_rows_and_del_takes_it() {
    let mut h = app(SHEETS);
    click_in(&mut h, "A101 - Plans", Modifiers::NONE);
    click_in(&mut h, "A102 - Sections", Modifiers::SHIFT);
    assert_eq!(h.state().browser_sel.len(), 2);
    key(&mut h, Key::Delete);
    assert_eq!(sheets(&h), 0);
}

#[test]
fn del_deletes_a_spare_type_and_the_right_click_names_it_delete_type() {
    let mut h = app(SPARE);
    press(&mut h, "List Families");
    type_into(&mut h, FIND, "Spare 100");
    click_in(&mut h, "Spare 100", Modifiers::NONE);
    key(&mut h, Key::Delete);
    assert!(!h.state().session.model.types.wall.contains_key("Spare 100"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(h.state().session.model.types.wall.contains_key("Spare 100"));
    // The menu names it Delete Type, not Delete.
    in_browser(&h, "Spare 100").click_secondary();
    h.run();
    assert!(h.query_by_label("Delete Type").is_some(), "a type's menu names it Delete Type");
    press(&mut h, "Delete Type");
    assert!(!h.state().session.model.types.wall.contains_key("Spare 100"));
}

#[test]
fn deleting_a_used_family_in_the_browser_shows_which_element_uses_it() {
    let mut h = app(CHAIR);
    let id = find(&h, |e| matches!(e, Element::Component(_)));
    press(&mut h, "List Families");
    type_into(&mut h, FIND, "Chair");
    in_browser(&h, "Chair").scroll_to_me();
    h.run();
    in_browser(&h, "Chair").click_secondary();
    h.run();
    press(&mut h, "Delete Family");
    let status = &h.state().status;
    assert!(status.error, "{}", status.text);
    assert!(status.text.contains("family `Chair` is used 1 time"), "{}", status.text);
    assert!(status.text.contains(&format!("component {id}")), "{}", status.text);
    assert!(status.text.contains("Chair: Small"), "{}", status.text);
    assert!(h.state().session.model.families.contains_key("Chair"), "the family stayed");
}

#[test]
fn a_used_type_is_refused_and_the_model_stays() {
    let mut h = app(&format!("{BOX}\n{USED}"));
    press(&mut h, "List Families");
    type_into(&mut h, FIND, "Used 100");
    click_in(&mut h, "Used 100", Modifiers::NONE);
    key(&mut h, Key::Delete);
    assert!(h.state().status.error && h.state().status.text.contains("is used"), "{}", h.state().status.text);
    assert!(h.state().session.model.types.wall.contains_key("Used 100"));
}

#[test]
fn built_in_rows_have_no_delete_and_del_leaves_them_alone() {
    let mut h = app(BOX);
    type_into(&mut h, FIND, "Room Schedule");
    in_browser(&h, "Room Schedule").click_secondary();
    h.run();
    assert!(h.query_by_label("Delete").is_none(), "a standard schedule has no Delete");
    key(&mut h, Key::Escape);
    // `{3D}` is built in too: picked and opened, never deleted.
    type_into(&mut h, FIND, "{3D}");
    click_in(&mut h, "{3D}", Modifiers::NONE);
    let before = h.state().session.model.elements.len();
    key(&mut h, Key::Delete);
    assert_eq!(h.state().session.model.elements.len(), before);
}

#[test]
fn del_deletes_a_section_and_opens_a_safe_view() {
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    click_in(&mut h, "Section 1", Modifiers::NONE);
    key(&mut h, Key::Delete);
    assert!(h.state().session.model.elements.values().all(|e| e.category() != "section"));
    assert!(matches!(h.state().sheet, Sheet::Plan(_) | Sheet::View3D), "{:?}", h.state().sheet);
}

#[test]
fn del_deletes_a_custom_schedule_and_closes_its_tab() {
    let mut h = app(&format!("{SHEETS}\nschedule {{\"name\": \"Areas\", \"category\": \"walls\"}}"));
    let schedule = find(&h, |e| matches!(e, Element::Schedule(s) if s.name == "Areas"));
    click_in(&mut h, "Areas", Modifiers::NONE);
    assert_ne!(h.state().sheet, Sheet::Table(schedule), "a click picks the schedule, it does not open it");
    browse(&mut h, "Areas");
    assert_eq!(h.state().sheet, Sheet::Table(schedule));
    key(&mut h, Key::Delete);
    assert!(h.state().session.model.elements.get(schedule).is_none());
    assert_ne!(h.state().sheet, Sheet::Table(schedule));
}

#[test]
fn a_right_click_on_one_of_several_picked_deletes_all_of_them() {
    let mut h = app(SHEETS);
    click_in(&mut h, "A101 - Plans", Modifiers::NONE);
    click_in(&mut h, "A102 - Sections", Modifiers::COMMAND);
    in_browser(&h, "A102 - Sections").click_secondary();
    h.run();
    press(&mut h, "Delete");
    assert_eq!(sheets(&h), 0, "both picked rows went");
}

#[test]
fn a_right_click_outside_the_picking_takes_only_the_row_clicked() {
    let mut h = app(SHEETS);
    click_in(&mut h, "A101 - Plans", Modifiers::NONE);
    in_browser(&h, "A102 - Sections").click_secondary();
    h.run();
    assert_eq!(h.state().browser_sel.len(), 1, "the right click picks only this row");
    assert!(matches!(h.state().browser_sel[0], BrowserSel::View(_)));
    press(&mut h, "Delete");
    assert_eq!(sheets(&h), 1);
    let left = h.state().session.model.sheets()[0];
    assert_eq!(h.state().session.model.sheet(left).map(|s| s.name.as_str()), Some("Plans"));
}

#[test]
fn a_click_on_empty_browser_space_lets_the_picking_go() {
    let mut h = app(SHEETS);
    type_into(&mut h, FIND, "A101");
    click_in(&mut h, "A101 - Plans", Modifiers::NONE);
    assert_eq!(h.state().browser_sel.len(), 1);
    let at = pos2(h.state().browser_rect.left() + 20.0, h.state().browser_rect.bottom() - 10.0);
    click_at(&mut h, at);
    assert!(h.state().browser_sel.is_empty());
    key(&mut h, Key::Delete);
    assert_eq!(sheets(&h), 2, "nothing was picked to delete");
}

#[test]
fn a_field_keeps_backspace_and_del_does_not_delete_the_browser_row() {
    let mut h = app(SHEETS);
    type_into(&mut h, FIND, "Plan");
    h.key_press(Key::Backspace);
    h.run();
    assert_eq!(h.state().browser_find, "Pla", "the field took the key");
    assert_eq!(sheets(&h), 2);
}

#[test]
fn a_click_on_the_canvas_leaves_the_browser_and_del_takes_the_model_selection() {
    let mut h = app(BOX);
    click_in(&mut h, "Level 1", Modifiers::NONE);
    assert!(h.state().browser_focus);
    click(&mut h, P2(4000.0, 0.0));
    assert!(!h.state().browser_focus, "the canvas took the focus");
    let walls = ids(&h, "wall").len();
    key(&mut h, Key::Delete);
    assert_eq!(ids(&h, "wall").len(), walls - 1, "the wall, not the level");
    assert!(h.state().session.model.levels().iter().any(|(_, l)| l.name == "Level 1"));
}

#[test]
fn del_deletes_a_level_with_nothing_on_it_and_opens_a_safe_view() {
    let mut h = app("");
    let level = h.state().session.model.levels().iter().find(|(_, l)| l.name == "Level 2").map(|(id, _)| *id).unwrap();
    click_in(&mut h, "Level 2", Modifiers::NONE);
    key(&mut h, Key::Delete);
    assert!(h.state().session.model.levels().iter().all(|(id, _)| *id != level));
    assert!(matches!(h.state().sheet, Sheet::Plan(_) | Sheet::View3D), "{:?}", h.state().sheet);
}

#[test]
fn a_sheet_and_an_unused_type_go_together_as_one_step() {
    let mut h = app(&format!("{SHEETS}\n{SPARE}"));
    click_in(&mut h, "A101 - Plans", Modifiers::NONE);
    press(&mut h, "List Families");
    type_into(&mut h, FIND, "Spare 100");
    click_in(&mut h, "Spare 100", Modifiers::COMMAND);
    assert_eq!(h.state().browser_sel.len(), 2);
    key(&mut h, Key::Delete);
    assert_eq!(sheets(&h), 1);
    assert!(!h.state().session.model.types.wall.contains_key("Spare 100"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(sheets(&h), 2, "one Undo returns the sheet");
    assert!(h.state().session.model.types.wall.contains_key("Spare 100"), "and the type");
}

#[test]
fn a_mixed_picking_with_a_used_type_rolls_the_whole_batch_back() {
    let mut h = app(&format!("{BOX}\n{SHEETS}\n{USED}"));
    click_in(&mut h, "A101 - Plans", Modifiers::NONE);
    press(&mut h, "List Families");
    type_into(&mut h, FIND, "Used 100");
    click_in(&mut h, "Used 100", Modifiers::COMMAND);
    let steps = h.state().session.history().len();
    key(&mut h, Key::Delete);
    assert!(h.state().status.error && h.state().status.text.contains("is used"), "{}", h.state().status.text);
    assert_eq!(sheets(&h), 2, "the sheet stayed: the batch went back");
    assert!(h.state().session.model.types.wall.contains_key("Used 100"));
    assert_eq!(h.state().session.history().len(), steps, "there was no step to undo");
}

#[test]
fn del_on_a_renamed_level_plan_still_takes_the_level() {
    let mut h = app(r#"rename {"level": "Level 2", "plan": "floor", "rename": "Roof Plan"}"#);
    click_in(&mut h, "Roof Plan", Modifiers::NONE);
    key(&mut h, Key::Delete);
    let m = &h.state().session.model;
    assert!(m.levels().iter().all(|(_, l)| l.name != "Level 2"), "{}", h.state().status.text);
}
