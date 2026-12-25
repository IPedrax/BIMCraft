//! Groups and arrays in the Family Editor (`editor/groups.rs`): Create Group (GP) makes the symbols selected one group, a
//! click on one selects it whole; Array (AR) asks how in the project's dialog and takes its clicks on the plan, the items
//! kept as an array of the group whose Number in Properties may be a parameter's; Edit Group's Finish keeps what was drawn
//! meanwhile; Ungroup leaves an array's items as plain copies.
use super::family_views::{click_family, editor};
use super::*;
use crate::editor::select_box::{How, Picked};
use bimcraft_core::family::Expr;
use egui_kittest::kittest::NodeT;

/// An annotation family `Tag` of two lines and an integer parameter `Count`, open in its document.
fn two_lines() -> Harness<'static, BimApp> {
    let mut h = app(
        r#"family {"name": "Tag", "category": "annotation", "parameters": [{"name": "Count", "kind": "integer", "value": 3}], "types": {"A": {}}, "symbols": [{"line": [[0, 0], [30, 0]]}, {"line": [[0, 20], [30, 20]]}]}"#,
    );
    h.set_size(vec2(1600., 1000.));
    h.state_mut().edit_family("Tag");
    h.run();
    assert_eq!(editor(&h).draft_family().unwrap().symbols.len(), 2);
    h
}

fn select(h: &mut Harness<BimApp>, symbols: &[usize]) {
    let taken: Vec<Picked> = symbols.iter().map(|i| Picked::Symbol(*i)).collect();
    h.state_mut().active_family_mut().unwrap().selection.apply(&taken, How::Replace);
    h.run();
}

fn picked(h: &Harness<BimApp>) -> Vec<Picked> {
    editor(h).selection.items().to_vec()
}

fn grouped(h: &mut Harness<BimApp>) {
    select(h, &[0, 1]);
    shortcut(h, "GP");
    assert_eq!(editor(h).groups.len(), 1, "{}", h.state().status.text);
}

#[test]
fn create_group_makes_the_symbols_one_group_and_a_click_selects_it_whole() {
    let mut h = two_lines();
    grouped(&mut h);
    let f = editor(&h).draft_family().unwrap();
    assert_eq!(f.groups[0].name, "Group 1");
    assert_eq!(f.groups[0].symbols.len(), 2, "both lines, by their GUIDs");
    // A click on one line selects both.
    select(&mut h, &[]);
    click_family(&mut h, [15.0, 0.0, 0.0]);
    let mut p = picked(&h);
    p.sort_by_key(|p| format!("{p:?}"));
    assert_eq!(p, [Picked::Symbol(0), Picked::Symbol(1)]);
    assert!(h.query_all_by_label("Modify | Groups").count() > 0, "its contextual tab");
    // Ungroup lets them go.
    shortcut(&mut h, "UG");
    assert!(editor(&h).groups.is_empty());
    click_family(&mut h, [15.0, 0.0, 0.0]);
    assert_eq!(picked(&h), [Picked::Symbol(0)]);
}

#[test]
fn an_array_of_the_group_is_kept_and_its_number_follows_a_parameter() {
    let mut h = two_lines();
    grouped(&mut h);
    shortcut(&mut h, "AR");
    assert!(editor(&h).array_asking, "the dialog asks how: {}", h.state().status.text);
    type_into(&mut h, "Number:", "4");
    press(&mut h, "OK");
    assert!(editor(&h).arraying(), "{:?}", editor(&h).arraying.error);
    assert!(h.query_all_by_label("Modify | Array").count() > 0);
    // Move to 2nd: a start, then where the second item goes.
    click_family(&mut h, [0.0, 0.0, 0.0]);
    click_family(&mut h, [40.0, 0.0, 0.0]);
    assert!(!editor(&h).arraying(), "made: the tool put down");
    let f = editor(&h).draft_family().unwrap();
    assert_eq!(f.arrays.len(), 1);
    assert_eq!(f.arrays[0].count, Expr::Number(4.0));
    let values = editor(&h).values();
    let marks = bimcraft_core::family::annotation::marks(&f, &values).unwrap();
    assert_eq!(marks.len(), 8, "two lines, four times");
    // Its Number, a parameter's: each type its own count.
    assert!(painted_text(&h).contains(&"Array Group: Group 1".to_string()), "Properties name the group");
    type_into(&mut h, "Number", "Count");
    let f = editor(&h).draft_family().unwrap();
    assert_eq!(f.arrays[0].count, Expr::Formula("Count".into()));
    let marks = bimcraft_core::family::annotation::marks(&f, &editor(&h).values()).unwrap();
    assert_eq!(marks.len(), 6, "three times");
    // Ungrouped, its items stay as plain copies.
    h.get_all_by_label("Modify | Groups").find(|n| n.accesskit_node().role() == Role::Button).expect("its tab").click();
    h.run();
    press(&mut h, "Ungroup");
    let f = editor(&h).draft_family().unwrap();
    assert!(f.arrays.is_empty() && f.groups.is_empty());
    assert_eq!(f.symbols.len(), 6);
}

#[test]
fn array_without_group_and_associate_makes_plain_copies() {
    let mut h = two_lines();
    select(&mut h, &[0]);
    shortcut(&mut h, "AR");
    type_into(&mut h, "Number:", "3");
    h.get_by_role_and_label(Role::CheckBox, "Group and Associate").click();
    h.run();
    press(&mut h, "OK");
    click_family(&mut h, [0.0, 0.0, 0.0]);
    click_family(&mut h, [0.0, 40.0, 0.0]);
    let f = editor(&h).draft_family().unwrap();
    assert!(f.groups.is_empty() && f.arrays.is_empty());
    assert_eq!(f.symbols.len(), 4, "two copies of the one selected");
}

#[test]
fn edit_group_finish_keeps_what_was_drawn_meanwhile_and_cancel_puts_it_back() {
    let mut h = two_lines();
    grouped(&mut h);
    press(&mut h, "Edit Group");
    assert!(editor(&h).group_edit.is_some());
    assert!(h.query_all_by_label("Edit Group").count() > 0);
    // A line drawn while it is edited joins it at Finish.
    draw_line(&mut h, 40.0);
    topmost(&mut h, "Modify");
    press(&mut h, "Finish Edit Group");
    assert!(editor(&h).group_edit.is_none(), "{}", h.state().status.text);
    assert_eq!(editor(&h).draft_family().unwrap().groups[0].symbols.len(), 3);
    // Cancel: as it was.
    press(&mut h, "Edit Group");
    draw_line(&mut h, 60.0);
    topmost(&mut h, "Modify");
    press(&mut h, "Cancel Edit Group");
    let f = editor(&h).draft_family().unwrap();
    assert_eq!((f.symbols.len(), f.groups[0].symbols.len()), (3, 3));
}

/// A line drawn across at `y` with Line, the tool put down after.
fn draw_line(h: &mut Harness<BimApp>, y: f64) {
    press(h, "Create");
    h.get_all_by_label("Line").find(|n| n.accesskit_node().role() == Role::Button).expect("Line").click();
    h.run();
    click_family(h, [0.0, y, 0.0]);
    click_family(h, [30.0, y, 0.0]);
    key(h, egui::Key::Enter);
    key(h, egui::Key::Escape);
}

#[test]
fn move_to_keeps_the_items_where_they_stand_and_dissolve_leaves_groups_of_its_name() {
    let mut h = two_lines();
    grouped(&mut h);
    shortcut(&mut h, "AR");
    type_into(&mut h, "Number:", "3");
    press(&mut h, "OK");
    click_family(&mut h, [0.0, 0.0, 0.0]);
    click_family(&mut h, [40.0, 0.0, 0.0]);
    let starts = |h: &Harness<BimApp>| -> Vec<i64> {
        let f = editor(h).draft_family().unwrap();
        let mut xs: Vec<i64> = bimcraft_core::family::annotation::marks(&f, &editor(h).values())
            .unwrap()
            .into_iter()
            .filter_map(|m| match m {
                bimcraft_core::family::annotation::PaperMark::Line { pts, .. } if pts[0].1.abs() < 1e-6 => Some(pts[0].0.round() as i64),
                _ => None,
            })
            .collect();
        xs.sort();
        xs
    };
    let was = starts(&h);
    assert_eq!(was.len(), 3);
    // Move To Last: the reach becomes the last item's, every item where it was.
    h.get_by_role_and_label(Role::ComboBox, "Move To").click();
    h.run();
    h.get_all_by_label("Last").last().unwrap().click();
    h.run();
    let f = editor(&h).draft_family().unwrap();
    assert_eq!(f.arrays[0].fit, bimcraft_core::array::Fit::Last);
    assert_eq!(starts(&h), was);
    // Dissolve Array: each item another group of its name, drawn where it stood.
    press(&mut h, "Dissolve Array");
    let f = editor(&h).draft_family().unwrap();
    assert!(f.arrays.is_empty());
    assert_eq!(f.groups.len(), 3);
    assert!(f.groups.iter().all(|g| g.name == "Group 1" && g.symbols.len() == 2));
    assert_eq!(starts(&h), was);
}

#[test]
fn the_browser_lists_symbols_by_line_style_with_how_many_folded() {
    let mut h = two_lines();
    assert!(h.query_by_label("Thin Lines (2)").is_some(), "one entry for the style, with its count");
    assert!(h.query_by_label("1. Symbolic Line").is_none(), "folded");
    h.get_by_label("Thin Lines (2)").click();
    h.run();
    assert!(h.query_by_label("1. Symbolic Line").is_some(), "unfolded, each is listed");
    // Its right-click menu selects them all.
    h.get_by_label("Thin Lines (2)").click_secondary();
    h.run();
    press(&mut h, "Select All Instances");
    assert_eq!(picked(&h).len(), 2);
}
