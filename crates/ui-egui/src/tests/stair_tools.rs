//! The commercial stair tools in the window: Number Stairs, Dimension Stair, a dimension's Show Steps and a stair type's
//! Contrast Strip.

use super::*;
use crate::context::Action;

const STAIRS: &str = r#"stair {"start": [1000, 1000], "angle": 0, "height": 2800, "width": 1200}
stair {"start": [1000, 4000], "angle": 0, "height": 2800, "width": 1200}"#;

/// How many dimensions the model has.
fn dimensions(h: &Harness<BimApp>) -> Vec<Id> {
    ids(h, "dimension")
}

/// Stair `id`'s Mark, which is its number.
fn mark(h: &Harness<BimApp>, id: Id) -> Value {
    match h.state().session.model.elements.get(id) {
        Some(Element::Stair(st)) => st.params.get("Mark").cloned().unwrap_or(Value::Null),
        _ => panic!("a stair"),
    }
}

/// Stair `id` selected as a click on it does, which brings its contextual tab up.
fn select(h: &mut Harness<BimApp>, id: Id) {
    h.state_mut().selection = vec![id];
    h.state_mut().tab = Tab::Context;
    h.run();
}

#[test]
fn number_stairs_gives_each_stair_its_mark_and_says_how_many() {
    let mut h = app(STAIRS);
    h.state_mut().number_stairs();
    h.run();
    let marks: Vec<Value> = ids(&h, "stair").into_iter().map(|id| mark(&h, id)).collect();
    assert!(marks.iter().all(|m| m.as_str().is_some_and(|m| m.starts_with("Stair "))), "{marks:?}");
    assert_ne!(marks[0], marks[1]);
    assert!(h.state().status.text.contains('2') && !h.state().status.error, "{}", h.state().status.text);
    // Again: every stair keeps its number, and the window says so.
    h.state_mut().number_stairs();
    assert!(!h.state().status.error && !h.state().status.text.contains('2'), "{}", h.state().status.text);
}

#[test]
fn the_tools_palette_lists_number_stairs() {
    let mut h = bimcraft(STAIRS);
    h.run();
    press(&mut h, "Number Stairs");
    let first = ids(&h, "stair")[0];
    assert!(mark(&h, first).as_str().is_some_and(|m| m.starts_with("Stair ")));
}

#[test]
fn dimension_stair_places_the_selected_stair_s_dimensions_in_the_plan_once() {
    let mut h = app(STAIRS);
    let stair = ids(&h, "stair")[0];
    assert!(h.query_by_label("Dimension Stair").is_none(), "nothing selected");
    select(&mut h, stair);
    let offered = h.state().context_items().concat().into_iter().any(|i| i.action == Action::DimensionStair && i.enabled);
    assert!(offered, "the right-click menu has it");
    press(&mut h, "Dimension Stair");
    let placed = dimensions(&h).len();
    assert!(placed > 0, "{}", h.state().status.text);
    assert!(!h.state().status.error, "{}", h.state().status.text);
    // The view has them already: none twice, said plainly.
    select(&mut h, stair);
    press(&mut h, "Dimension Stair");
    assert_eq!(dimensions(&h).len(), placed);
    assert!(!h.state().status.error, "{}", h.state().status.text);
}

#[test]
fn show_steps_is_a_row_of_a_dimension_along_a_stair_and_of_no_other() {
    let mut h = app(&format!("{BOX}\n{STAIRS}\ndimension {{\"refs\": [[0, 3000], [8000, 3000]], \"at\": [4000, -1000]}}"));
    let plain = dimensions(&h)[0];
    h.state_mut().selection = vec![plain];
    h.run();
    assert!(h.query_by_label("Show Steps").is_none(), "a dimension between walls has no steps to count");
    let stair = ids(&h, "stair")[0];
    let level = h.state().session.model.levels()[0].1.name.clone();
    h.state_mut().run("stair_dimensions", json!({"id": stair, "view": level}));
    let m = &h.state().session.model;
    let along = dimensions(&h)
        .into_iter()
        .find(|id| matches!(m.elements.get(id), Some(Element::Dimension(d)) if bimcraft_core::stairs::measure::countable(m, d)))
        .expect("a dimension along the flight");
    let was = matches!(m.elements.get(along), Some(Element::Dimension(d)) if d.steps);
    h.state_mut().selection = vec![along];
    h.run();
    pick(&mut h, Role::CheckBox, "Show Steps");
    let m = &h.state().session.model;
    assert!(matches!(m.elements.get(along), Some(Element::Dimension(d)) if d.steps != was), "{}", h.state().status.text);
}

#[test]
fn a_stair_s_own_dimensions_offer_no_value_to_type() {
    let mut h = app(STAIRS);
    let stair = ids(&h, "stair")[0];
    select(&mut h, stair);
    h.state_mut().dimension_stair(stair);
    h.run();
    let along = |h: &Harness<BimApp>| h.query_all_by_label_contains("treads at").count();
    assert_eq!(along(&h), 0, "the stair selected puts no field over its count");
    h.state_mut().selection = vec![dimensions(&h)[0]];
    h.run();
    h.get_by_label_contains("Dimension 15 treads at").click();
    h.run();
    assert!(h.state().dim_edit.is_none(), "its count is no field");
}

#[test]
fn find_has_the_two_stair_tools() {
    let mut h = app(STAIRS);
    let found = |h: &Harness<BimApp>, q: &str| h.state().find_matches(q).into_iter().map(|(l, ..)| l).collect::<Vec<_>>();
    assert!(found(&h, "Number Stairs").contains(&"Number Stairs".to_string()));
    assert!(found(&h, "dimension stair").contains(&"Dimension Stair".to_string()));
    h.state_mut().execute_shortcut_action("Dimension Stair");
    assert!(h.state().status.error && dimensions(&h).is_empty(), "with no stair selected it says what to select");
    let stair = ids(&h, "stair")[0];
    select(&mut h, stair);
    h.state_mut().execute_shortcut_action("Dimension Stair");
    assert!(!dimensions(&h).is_empty(), "{}", h.state().status.text);
}

/// Screenshots for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui stair_tool_shots -- --ignored`.
#[test]
#[ignore]
fn stair_tool_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, profile, dark) in [("ribbon-light", Profile::Rev, false), ("tools-dark", Profile::BimCraft, true)] {
        let mut h = super::software::drawn(&format!("units {{\"length\": \"ft-in\"}}\n{STAIRS}"), profile, dark, false);
        let stair = ids(&h, "stair")[0];
        select(&mut h, stair);
        h.state_mut().dimension_stair(stair);
        select(&mut h, stair);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("stair-selected-{name}.png"))).unwrap();
        let m = &h.state().session.model;
        let along = dimensions(&h)
            .into_iter()
            .find(|id| matches!(m.elements.get(id), Some(Element::Dimension(d)) if bimcraft_core::stairs::measure::countable(m, d)));
        if let Some(along) = along {
            h.state_mut().selection = vec![along];
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("show-steps-{name}.png"))).unwrap();
        }
    }
}
