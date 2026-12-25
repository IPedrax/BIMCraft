//! Column families in the desktop: the Column tool places them, the palette holds them to their levels, and New Family starts
//! one.

use super::*;
use bimcraft_core::family::views::{Side, Which};
use std::collections::BTreeMap;

/// A porch column: a square shaft of `Width` on a wider base and under a wider cap.
const PORCH: &str = r#"family {"name": "Porch Column", "category": "column", "parameters": [{"name": "Width", "kind": "length", "value": 254}, {"name": "Height", "kind": "length", "value": 2400, "instance": true}], "types": {"10in": {"Width": 254}, "12in": {"Width": 304.8}}, "forms": [{"profile": [["-(Width / 2 + 40)", "-(Width / 2 + 40)"], ["Width / 2 + 40", "-(Width / 2 + 40)"], ["Width / 2 + 40", "Width / 2 + 40"], ["-(Width / 2 + 40)", "Width / 2 + 40"]], "from": "0", "to": "200"}, {"profile": [["-Width / 2", "-Width / 2"], ["Width / 2", "-Width / 2"], ["Width / 2", "Width / 2"], ["-Width / 2", "Width / 2"]], "from": "200", "to": "Height - 150"}, {"profile": [["-(Width / 2 + 60)", "-(Width / 2 + 60)"], ["Width / 2 + 60", "-(Width / 2 + 60)"], ["Width / 2 + 60", "Width / 2 + 60"], ["-(Width / 2 + 60)", "Width / 2 + 60"]], "from": "Height - 150", "to": "Height"}]}"#;

fn with_porch() -> Harness<'static, BimApp> {
    app(&format!("{BOX}\n{PORCH}"))
}

/// The Column tool on the porch column, one put down at `at`.
fn porch_at(h: &mut Harness<BimApp>, at: P2) -> Id {
    h.state_mut().set_tool(Tool::Column);
    h.run();
    press(h, "Type Selector");
    press(h, "Porch Column: 12in");
    click(h, at);
    let id = ids(h, "component").pop().unwrap_or_else(|| panic!("no column: {}", h.state().status.text));
    key(h, Key::Escape);
    key(h, Key::Escape);
    id
}

#[test]
fn the_column_tool_places_a_column_family_up_to_the_next_level_and_the_palette_moves_its_top() {
    let mut h = with_porch();
    let id = porch_at(&mut h, P2(2000.0, 2000.0));
    let up = h.state().session.model.levels()[1].0;
    assert_eq!((field(&h, id, "family"), field(&h, id, "type")), (json!("Porch Column"), json!("12in")));
    assert_eq!(field(&h, id, "top_level"), json!(up), "as the Options Bar says, up to the next level");
    // Selected at its base, a column by its palette: from level to level, and no Height row to argue with them.
    click(&mut h, P2(2000.0 + 152.4, 2000.0));
    assert_eq!(h.state().selection, [id]);
    for row in ["Base Level", "Base Offset", "Top Level", "Top Offset", "Unconnected Height"] {
        assert!(h.query_by_label(row).is_some(), "{row}");
    }
    assert!(h.query_by_label("Columns (1)").is_some());
    assert!(h.query_by_label("Height").is_none() && h.query_by_label("Elevation from Level").is_none());
    let tall = field(&h, id, "height").as_f64().unwrap();
    type_into(&mut h, "Top Offset", "-300");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, id, "height").as_f64(), Some(tall - 300.0));
    type_into(&mut h, "Base Offset", "100");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, id, "height").as_f64(), Some(tall - 400.0));
    // Unconnected, it keeps its height, which is then typed.
    h.get_by_role_and_label(Role::ComboBox, "Top Level").click();
    h.run();
    press(&mut h, "Unconnected");
    assert_eq!(field(&h, id, "height").as_f64(), Some(tall - 400.0));
    type_into(&mut h, "Unconnected Height", "2500");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, id, "height").as_f64(), Some(2500.0));
}

#[test]
fn the_type_selector_puts_a_plain_column_on_a_family_and_back() {
    let mut h = with_porch();
    h.state_mut().set_tool(Tool::Column);
    click(&mut h, P2(2000.0, 2000.0));
    let id = ids(&h, "column")[0];
    let own = field(&h, id, "type");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Type Selector");
    press(&mut h, "Porch Column: 10in");
    assert_eq!((ids(&h, "component"), field(&h, id, "type")), (vec![id], json!("10in")), "{}", h.state().status.text);
    press(&mut h, "Type Selector");
    press(&mut h, own.as_str().unwrap());
    assert_eq!((ids(&h, "column"), field(&h, id, "type")), (vec![id], own));
}

#[test]
fn a_column_family_is_the_column_tools_not_the_component_tools() {
    let mut h = with_porch();
    let id = porch_at(&mut h, P2(2000.0, 2000.0));
    // Create Similar takes the Column tool with the same type.
    h.state_mut().selection = vec![id];
    h.run();
    shortcut(&mut h, "CS");
    assert_eq!(h.state().tool, Tool::Column);
    assert_eq!(h.state().opening_pick("column"), (Some("Porch Column".into()), Some("12in".into())));
    // Edit Type is its family's.
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Family:").is_some());
    h.state_mut().family_dialog = None;
    h.state_mut().set_tool(Tool::Component);
    h.run();
    assert_ne!(h.state().placing().map(|(f, _)| f).as_deref(), Some("Porch Column"));
    press(&mut h, "Type Selector");
    assert!(h.query_by_label("Porch Column: 12in").is_none());
}

#[test]
fn a_new_column_family_starts_with_a_height_of_each_columns_own_and_loads_into_the_column_tool() {
    let mut h = app(BOX);
    h.state_mut().new_family(bimcraft_core::family::Category::Column);
    h.run();
    let f = h.state().active_family().unwrap().draft_family().unwrap();
    assert!(f.parameters.iter().any(|p| p.name == "Height" && p.instance), "{:?}", f.parameters);
    press(&mut h, "Load into Project");
    let m = &h.state().session.model;
    assert!(m.families.values().any(|f| f.category == bimcraft_core::family::Category::Column), "{}", h.state().status.text);
}

/// The Front elevation of the family open: its Base Level and its Top Level, `Height` between them; the top one dragged up
/// from `from` to `to`.
fn drag_top_level(h: &mut Harness<BimApp>, from: f64, to: f64) {
    use super::family_views::{click_family, editor, view};
    view(h, Some(Which::Elevation(Side::Front)));
    click_family(h, [-1300.0, 0.0, from]);
    let top = editor(h).draft_family().unwrap().top_level().unwrap().guid;
    assert_eq!(editor(h).selected_plane(), Some(top));
    let at = |h: &Harness<BimApp>, z: f64| editor(h).views.screen_of([-1300.0, 0.0, z]).unwrap();
    let (a, b) = (at(h, from), at(h, to));
    drag_screen(h, a, b, PointerButton::Primary);
}

/// How tall the first type of the family open is, and its form `n`'s end.
fn tall(h: &Harness<BimApp>, n: usize) -> (f64, f64) {
    let f = super::family_views::editor(h).draft_family().unwrap();
    let values = f.values(f.types.keys().next().unwrap(), &BTreeMap::new()).unwrap();
    let bimcraft_core::family::Val::Number(height) = values["Height"] else { panic!("no height") };
    let solid = f.pieces(&values).unwrap();
    (height, solid[n].top)
}

#[test]
fn a_new_column_familys_shaft_is_locked_to_a_base_and_a_top_level_which_is_dragged() {
    use super::family_views::editor;
    let mut h = app(BOX);
    h.state_mut().new_family(bimcraft_core::family::Category::Column);
    h.run();
    assert!(h.query_all_by_label("Base Level").next().is_some(), "its plan's name");
    assert_eq!(tall(&h, 0), (3000.0, 3000.0));
    drag_top_level(&mut h, 3000.0, 3600.0);
    let (height, end) = tall(&h, 0);
    assert!((height - 3600.0).abs() < 20.0 && (end - height).abs() < 1e-6, "{height}, {end}: {}", h.state().status.text);
    // It is a level by its Properties, and stays.
    assert!(h.query_by_label("Reference Plane").is_none());
    key(&mut h, Key::Delete);
    assert!(editor(&h).draft_family().unwrap().top_level().is_some());
    assert!(h.state().status.error, "{}", h.state().status.text);
    press(&mut h, "Load into Project");
    let m = &h.state().session.model;
    let (name, f) = m.families.iter().find(|(_, f)| f.category == bimcraft_core::family::Category::Column).unwrap();
    assert!(f.top_level().is_some(), "{name}");
}

#[test]
fn a_column_family_drawn_without_a_top_level_opens_with_one_and_its_formulas_follow_it() {
    let (mut h, _) = super::family_views::open(PORCH, "Porch Column");
    assert_eq!(tall(&h, 2), (2400.0, 2400.0));
    drag_top_level(&mut h, 2400.0, 2700.0);
    let (height, end) = tall(&h, 2);
    assert!((height - 2700.0).abs() < 20.0 && (end - height).abs() < 1e-6, "{height}, {end}: {}", h.state().status.text);
}

/// Screenshots for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui column_family_shots -- --ignored`.
#[test]
#[ignore]
fn column_family_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = format!(
        "{BOX}\n{PORCH}\ncolumn {{\"at\": [1500, -1500], \"family\": \"Porch Column\", \"type\": \"12in\"}}\ncolumn {{\"at\": [4500, -1500], \"family\": \"Porch Column\", \"type\": \"12in\"}}\ncolumn {{\"at\": [3000, 0], \"family\": \"Porch Column\", \"type\": \"10in\"}}\ncolumn {{\"at\": [3000, 2000]}}"
    );
    for (look, dark) in [("light", false), ("dark", true)] {
        let mut h = software::drawn(&script, crate::style::Profile::Rev, dark, false);
        let save = |h: &mut Harness<BimApp>, name: &str| {
            for _ in 0..4 {
                h.run();
            }
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{look}.png")));
        };
        let id = ids(&h, "component")[0];
        h.state_mut().selection = vec![id];
        save(&mut h, "plan-selected");
        press(&mut h, "Default 3D View");
        save(&mut h, "3d");
        h.state_mut().selection.clear();
        h.state_mut().set_tool(Tool::Column);
        h.run();
        press(&mut h, "Type Selector");
        save(&mut h, "type-selector");
        key(&mut h, Key::Escape);
        h.state_mut().new_family(bimcraft_core::family::Category::Column);
        save(&mut h, "new-family");
        super::family_views::view(&mut h, Some(Which::Elevation(Side::Front)));
        save(&mut h, "family-elevation");
        super::family_views::click_family(&mut h, [-1300.0, 0.0, 3000.0]);
        save(&mut h, "family-top-level");
    }
}
