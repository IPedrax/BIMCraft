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

/// A family `Sash` with a bar drawn upright at its left end and a parameter `Width`, open in its Front elevation.
fn sash() -> Harness<'static, BimApp> {
    use bimcraft_core::family::views::{Side, Which};
    let mut h = app(
        r#"family {"name": "Sash", "category": "generic", "parameters": [{"name": "Width", "value": 900}], "types": {"Narrow": {}, "Wide": {"Width": 1800}}, "forms": [{"profile": [[-10, -10], [10, -10], [10, 10], [-10, 10]], "from": 0, "to": 600}]}"#,
    );
    h.set_size(vec2(1600., 1000.));
    h.state_mut().edit_family("Sash");
    h.run();
    super::family_views::view(&mut h, Some(Which::Elevation(Side::Front)));
    h
}

/// Where the family's solids stand along x for type `t`, the middle of each.
fn along(h: &Harness<BimApp>, t: &str) -> Vec<i64> {
    let f = editor(h).draft_family().unwrap();
    let pieces = f.pieces(&f.values(t, &Default::default()).unwrap()).unwrap();
    let mut xs: Vec<i64> = pieces
        .iter()
        .map(|p| {
            let xs = p.tris.iter().flatten().map(|q| q[0]);
            let (lo, hi) = xs.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
            ((lo + hi) / 2.0).round() as i64
        })
        .collect();
    xs.sort();
    xs
}

fn choose(h: &mut Harness<BimApp>, list: &str, item: &str) {
    // The palette is short: scrolled to, as the wheel would.
    h.get_by_role_and_label(Role::ComboBox, list).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, list).click();
    h.run();
    h.get_all_by_label(item).last().unwrap().click();
    h.run();
}

fn enter(h: &mut Harness<BimApp>, label: &str, text: &str) {
    type_into(h, label, text);
    key(h, egui::Key::Enter);
    h.run();
}

/// The bar arrayed `n` times between x = 0 and x = 900.
fn between(h: &mut Harness<BimApp>, n: &str) {
    h.state_mut().active_family_mut().unwrap().selection.apply(&[Picked::Form(0)], How::Replace);
    h.run();
    shortcut(h, "AR");
    assert!(editor(h).array_asking, "{}", h.state().status.text);
    h.get_by_role_and_label(Role::RadioButton, "Between").click();
    h.run();
    type_into(h, "Number:", n);
    press(h, "OK");
    click_family(h, [0.0, 0.0, 0.0]);
    click_family(h, [900.0, 0.0, 0.0]);
    assert!(!editor(h).arraying(), "{}", h.state().status.text);
}

#[test]
fn a_form_is_arrayed_between_two_clicks_in_an_elevation_and_follows_a_parameter() {
    use bimcraft_core::array::Fit;
    let mut h = sash();
    between(&mut h, "2");
    let f = editor(&h).draft_family().unwrap();
    assert_eq!((f.groups[0].forms.len(), f.arrays[0].fit), (1, Fit::Between));
    assert_eq!(along(&h, "Narrow"), [300, 600], "three equal lights, none where the bar is drawn");
    // Its reach a parameter's: each type its own.
    enter(&mut h, "Reach Across", "Width");
    assert_eq!(along(&h, "Narrow"), [300, 600]);
    assert_eq!(along(&h, "Wide"), [600, 1200]);
    // Counted by a spacing: as many as keep it.
    choose(&mut h, "Count By", "Max Spacing");
    assert_eq!(along(&h, "Narrow"), [300, 600], "the spacing they stood at");
    assert_eq!(along(&h, "Wide"), [300, 600, 900, 1200, 1500]);
    enter(&mut h, "Spacing", "400");
    assert_eq!(along(&h, "Narrow"), [300, 600]);
    assert_eq!(along(&h, "Wide"), [360, 720, 1080, 1440], "360 apart, no more than 400");
    enter(&mut h, "Spacing", "0");
    assert_eq!(along(&h, "Wide"), [360, 720, 1080, 1440], "a spacing of 0 is refused where it is typed");
    choose(&mut h, "Count By", "Min Spacing");
    assert_eq!(along(&h, "Wide"), [450, 900, 1350], "450 apart, no less than 400");
    // Between or to the last item: the same reach, the spacing kept.
    choose(&mut h, "Method", "Distribute");
    assert_eq!(along(&h, "Narrow"), [0, 450, 900]);
    choose(&mut h, "Count By", "Number");
    enter(&mut h, "Items", "4");
    assert_eq!(along(&h, "Narrow"), [0, 300, 600, 900]);
}

#[test]
fn a_click_on_any_item_selects_the_array_and_its_part_is_edited_in_place() {
    let mut h = sash();
    between(&mut h, "2");
    h.state_mut().active_family_mut().unwrap().selection.apply(&[], How::Replace);
    h.run();
    // The edge of the second bar.
    click_family(&mut h, [610.0, 0.0, 300.0]);
    assert_eq!(picked(&h), [Picked::Form(0)]);
    assert!(painted_text(&h).contains(&"Array Group: Group 1".to_string()));
    assert!(h.query_all_by_label("Modify | Groups").count() > 0);
    // Its Ungroup is named for what it does to 3D parts: the bar alone where it is drawn.
    assert!(h.query_all_by_label("Remove Array").count() > 0 && h.query_all_by_label("Ungroup").count() == 0);
    shortcut(&mut h, "UG");
    assert!(editor(&h).arrays.is_empty() && editor(&h).groups.is_empty());
    assert_eq!(along(&h, "Narrow"), [0]);
}

#[test]
fn a_part_drawn_while_the_group_is_edited_repeats_with_it_and_3d_shows_every_item() {
    let mut h = sash();
    between(&mut h, "2");
    h.state_mut().active_family_mut().unwrap().edit_group();
    let ed = h.state_mut().active_family_mut().unwrap();
    let form =
        serde_json::from_value(serde_json::json!({"profile": [[40, -10], [60, -10], [60, 10], [40, 10]], "from": 0, "to": 600})).unwrap();
    ed.add_form(&form);
    assert_eq!(ed.finish_group_edit(), None);
    h.run();
    assert_eq!(editor(&h).draft_family().unwrap().groups[0].forms.len(), 2);
    assert_eq!(along(&h, "Narrow"), [300, 350, 600, 650]);
    super::family_views::view(&mut h, None);
    assert_eq!(editor(&h).problem(), None);
    // Clicked in {3D}, one of its forms takes the group.
    h.state_mut().active_family_mut().unwrap().click_3d(Some(bimcraft_core::family::views::Part::Form(1)));
    assert_eq!(picked(&h), [Picked::Form(0), Picked::Form(1)]);
}

#[test]
fn symbols_and_3d_parts_are_not_arrayed_together_and_3d_asks_for_a_view() {
    let mut h = sash();
    super::family_views::view(&mut h, None);
    h.state_mut().active_family_mut().unwrap().selection.apply(&[Picked::Form(0)], How::Replace);
    h.run();
    shortcut(&mut h, "AR");
    assert!(!editor(&h).array_asking);
    assert!(h.state().status.text.contains("plan or an elevation"), "{}", h.state().status.text);
}

/// Pictures of the tool, light and dark: `BIMCRAFT_SHOTS=dir cargo test -p bimcraft-ui-egui repeat_shots -- --ignored`.
#[test]
#[ignore = "draws pictures"]
fn repeat_shots() {
    let Ok(dir) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for dark in [false, true] {
        let name = |what: &str| format!("{dir}/{what}-{}.png", if dark { "dark" } else { "light" });
        let mut h = sash();
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.run();
        h.state_mut().active_family_mut().unwrap().selection.apply(&[Picked::Form(0)], How::Replace);
        h.run();
        shortcut(&mut h, "AR");
        h.get_by_role_and_label(Role::RadioButton, "Between").click();
        h.run();
        h.render().unwrap().save(name("dialog")).unwrap();
        press(&mut h, "Cancel");
        between(&mut h, "3");
        enter(&mut h, "Reach Across", "Width");
        choose(&mut h, "Count By", "Max Spacing");
        h.render().unwrap().save(name("front")).unwrap();
        super::family_views::view(&mut h, None);
        for _ in 0..4 {
            h.run();
        }
        h.render().unwrap().save(name("3d")).unwrap();
    }
}
