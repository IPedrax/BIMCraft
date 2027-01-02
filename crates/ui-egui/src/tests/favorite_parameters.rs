//! Favorite parameters: ticked with the star on Properties, and listed first from then on.

use super::*;

/// A box with a tall palette, settings in `file`, and its first wall selected.
fn boxed(file: &std::path::Path) -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    h.set_size(vec2(1400.0, 1600.0));
    h.state_mut().use_settings(file.to_path_buf());
    h.state_mut().selection = vec![ids(&h, "wall")[0]];
    h.run();
    h
}

/// Where the row labels `name` stand in Properties.
fn rows(h: &Harness<BimApp>, name: &str) -> Vec<f32> {
    let all = h.query_all_by(|n| n.role() == Role::Label && (n.label().as_deref() == Some(name) || n.value().as_deref() == Some(name)));
    all.map(|n| n.rect()).filter(|r| r.center().x < 290.0).map(|r| r.top()).collect()
}

fn row(h: &Harness<BimApp>, name: &str) -> Option<f32> {
    rows(h, name).into_iter().min_by(f32::total_cmp)
}

fn heads(h: &Harness<BimApp>) -> usize {
    h.query_all_by(|n| n.role() == Role::DisclosureTriangle && n.label().as_deref() == Some("Favorites")).count()
}

fn tick(h: &mut Harness<BimApp>, name: &str) {
    let label = format!("Favorite: {name}");
    h.get_by_role_and_label(Role::CheckBox, &label).scroll_to_me();
    h.run();
    press(h, &label);
}

#[test]
fn the_star_ticks_parameters_that_properties_then_lists_first() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = boxed(&file);
    assert_eq!((heads(&h), h.query_by_label("Favorite: Base Offset").is_some()), (0, false));
    press(&mut h, "Favorite Parameters");
    tick(&mut h, "Base Offset");
    tick(&mut h, "Comments");
    tick(&mut h, "Phase Created");
    press(&mut h, "Favorite Parameters");
    assert!(h.query_by_label("Favorite: Base Offset").is_none(), "the boxes went with the star");
    assert_eq!(heads(&h), 1);
    let first = row(&h, "Location Line").unwrap();
    for name in ["Base Offset", "Comments", "Phase Created"] {
        assert!(row(&h, name).is_some_and(|y| y < first), "{name} stands over the rest");
    }
    assert_eq!(rows(&h, "Base Offset").len(), 1, "once");
    // It edits there as it did in its group.
    let wall = ids(&h, "wall")[0];
    let field = h.get_by_role_and_label(Role::TextInput, "Base Offset");
    field.focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::TextInput, "Base Offset").type_text("250");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.model.wall(wall).unwrap().base_offset, 250.0, "{}", h.state().status.text);
    // Another category has none; the next session has them still.
    h.state_mut().selection = vec![];
    h.run();
    assert_eq!(heads(&h), 0, "a plan's");
    let again = boxed(&file);
    assert_eq!(heads(&again), 1);
}

#[test]
fn a_favorite_the_project_has_no_parameter_of_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::write(&file, r#"{"favorite_parameters": {"wall": ["Nobodys"], "door": ["Mark", 7, ""], "roof": "x"}}"#).unwrap();
    let mut h = boxed(&file);
    assert_eq!(heads(&h), 0, "no heading over nothing");
    assert!(row(&h, "Base Offset").is_some());
    h.state_mut()
        .run("parameter", json!({"name": "Nobodys", "kind": "text", "categories": ["wall"]}))
        .unwrap_or_else(|| panic!("{}", h.state().status.text));
    h.run();
    assert_eq!(heads(&h), 1, "a project that has it lists it");
    let kept = &h.state().favorite_parameters;
    assert_eq!(kept.get("door").map(|n| n.iter().cloned().collect::<Vec<_>>()), Some(vec!["Mark".to_string()]));
    assert!(!kept.contains_key("roof"));
}
