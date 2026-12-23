//! Tag types in the window: Edit Type on a tag starts one, Type Properties says what it says, the Type Selector changes it.

use super::*;

const WALL: &str = r#"
wall {"points": [[0,0],[8000,0]]}
door {"at": [2000, 0], "mark": "D1"}
door {"at": [6000, 0], "mark": "D2"}
tag {"type": null}
"#;

fn type_of(h: &Harness<BimApp>, id: Id) -> Option<String> {
    match h.state().session.model.elements.get(id) {
        Some(Element::Tag(t)) => t.type_name.clone(),
        other => panic!("{id} is no tag: {other:?}"),
    }
}

fn says(h: &Harness<BimApp>, id: Id) -> String {
    let m = &h.state().session.model;
    match m.elements.get(id) {
        Some(Element::Tag(t)) => m.tag_text(t),
        other => panic!("{id} is no tag: {other:?}"),
    }
}

#[test]
fn edit_type_on_a_tag_starts_a_type_and_the_type_selector_changes_it() {
    let mut h = app(WALL);
    let tags = ids(&h, "tag");
    let (first, second) = (tags[0], tags[1]);
    h.state_mut().selection = vec![first];
    h.run();
    press(&mut h, "Edit Type");
    // A new type for doors that says the mark: its width added under it, with words of its own.
    h.get_by_label("Break 1").click();
    h.run();
    press(&mut h, "Add Parameter");
    h.get_by_label("Parameter 2").click();
    h.run();
    h.get_by_label("Width").click();
    h.run();
    h.get_by_label("Prefix 2").click();
    h.run();
    h.get_by_label("Prefix 2").type_text("W ");
    h.run();
    press(&mut h, "OK");
    assert_eq!(type_of(&h, first).as_deref(), Some("Door Tag 2"));
    assert_eq!(says(&h, first), "D1\nW 900");
    assert_eq!(type_of(&h, second), None);
    // The other tag takes it from the Type Selector, and lets it go there.
    h.state_mut().selection = vec![second];
    h.run();
    press(&mut h, "Type Selector");
    h.get_by_label("Door Tag 2").click();
    h.run();
    assert_eq!(says(&h, second), "D2\nW 900");
    press(&mut h, "Type Selector");
    h.get_by_label("No Type").click();
    h.run();
    assert_eq!((type_of(&h, second), says(&h, second)), (None, "D2".to_string()));
}

#[test]
fn a_type_whose_tags_lie_along_what_they_name_goes_back_to_level() {
    let mut h = app(WALL);
    h.state_mut().run("tag_type", json!({"name": "Along", "of": "door", "orientation": "model"}));
    let first = ids(&h, "tag")[0];
    h.state_mut().run("modify", json!({"id": first, "type": "Along"}));
    h.state_mut().selection = vec![first];
    h.run();
    press(&mut h, "Edit Type");
    h.get_by_label("Orientation of New Tags").click();
    h.run();
    h.get_by_label("Horizontal").click();
    h.run();
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.tag_types["Along"].orientation, bimcraft_core::model::TagOrientation::Horizontal);
}

#[test]
fn the_tag_tool_gives_each_kind_its_default_and_a_type_picked_where_it_fits() {
    let mut h = app(WALL);
    let tags = ids(&h, "tag");
    h.state_mut().run("delete", json!({"ids": tags}));
    h.state_mut().run("tag_type", json!({"name": "Big", "of": "door", "shape": "circle"}));
    h.state_mut().set_tool(Tool::Tag);
    h.run();
    click(&mut h, P2(2000.0, 0.0));
    press(&mut h, "Type Selector");
    let picked = |label: &str| h.get_by_label(label).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    assert!(picked("By Category") && !picked("Beam Tag"), "each kind's default until one is picked");
    h.get_by_label("Big").click();
    h.run();
    click(&mut h, P2(6000.0, 0.0));
    click(&mut h, P2(4000.0, 0.0));
    let types: Vec<_> = ids(&h, "tag").into_iter().map(|t| type_of(&h, t).unwrap()).collect();
    assert_eq!(types, ["Door Tag", "Big", "Wall Tag"]);
}

#[test]
fn tag_all_asks_which_kinds_and_tags_those() {
    let mut h = app(WALL);
    let tags = ids(&h, "tag");
    h.state_mut().run("delete", json!({"ids": tags}));
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Tag All");
    h.get_by_label("Doors (2)");
    h.get_by_label("Walls (1)").click();
    h.run();
    press(&mut h, "OK");
    assert_eq!(ids(&h, "tag").len(), 3);
}

#[test]
fn a_tag_dragged_away_and_back_to_its_place_is_its_type_s_again() {
    let mut h = app(WALL);
    let tags = ids(&h, "tag");
    h.state_mut().run("delete", json!({"ids": tags}));
    h.state_mut().run("tag_type", json!({"name": "Over", "of": "door", "position": "above"}));
    let door = ids(&h, "door")[0];
    h.state_mut().run("tag", json!({"ids": [door], "type": "Over"}));
    h.run();
    let id = ids(&h, "tag")[0];
    let of = |h: &Harness<BimApp>| match h.state().session.model.elements.get(id) {
        Some(Element::Tag(t)) => (t.offset, h.state().session.model.tag_head(t).unwrap().1),
        other => panic!("{other:?}"),
    };
    let home = of(&h).1;
    drag(&mut h, home, home + P2(1200.0, 900.0));
    let (offset, away) = of(&h);
    assert!(offset.is_some() && away.dist(home) > 1000.0);
    drag(&mut h, away, home + P2(20.0, -20.0));
    assert_eq!(of(&h), (None, home));
    // The menu puts back one left elsewhere.
    drag(&mut h, home, home + P2(1200.0, 900.0));
    h.state_mut().selection = vec![id];
    h.state_mut().act(crate::context::Action::PutTagBack);
    assert_eq!(of(&h), (None, home));
}

#[test]
fn tag_all_gives_an_older_project_the_starter_types() {
    let mut h = app(WALL);
    let tags = ids(&h, "tag");
    h.state_mut().run("delete", json!({"ids": tags}));
    let names: Vec<String> = h.state().session.model.tag_types.keys().cloned().collect();
    for n in names {
        h.state_mut().run("tag_type", json!({"name": n, "delete": true}));
    }
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Tag All");
    press(&mut h, "Load Starter Types");
    assert_eq!(h.state().session.model.tag_defaults["door"], "Door Tag");
    press(&mut h, "OK");
    let types: Vec<_> = ids(&h, "tag").into_iter().map(|t| type_of(&h, t)).collect();
    assert_eq!(types, [Some("Door Tag".to_string()), Some("Door Tag".to_string())]);
}

#[test]
fn a_tag_s_leader_is_its_type_s_unless_it_says_yes_or_no() {
    let mut h = app(WALL);
    let first = ids(&h, "tag")[0];
    let leader = |h: &Harness<BimApp>| match h.state().session.model.elements.get(first) {
        Some(Element::Tag(t)) => t.leader,
        other => panic!("{first} is no tag: {other:?}"),
    };
    h.state_mut().selection = vec![first];
    h.run();
    // Of no type, it has a leader or not.
    assert!(h.query_by_role_and_label(Role::CheckBox, "Leader Line").is_some());
    h.state_mut().run("tag_type", json!({"name": "Mark Over", "of": "door", "position": "above"})).unwrap();
    h.state_mut().run("modify", json!({"id": first, "type": "Mark Over"})).unwrap();
    h.run();
    assert_eq!(combo_value(&h, "Leader Line"), "By Type");
    for (option, told) in [("Yes", Some(true)), ("No", Some(false)), ("By Type", None)] {
        choose(&mut h, "Leader Line", option);
        assert_eq!(leader(&h), told, "{option}");
        assert_eq!(combo_value(&h, "Leader Line"), option);
    }
}

#[test]
fn a_part_moved_up_leaves_the_lines_where_they_break() {
    let mut h = app(WALL);
    let tag = ids(&h, "tag")[0];
    let parts = json!([{"parameter": "Mark", "break": true}, {"parameter": "Width", "break": true}, {"parameter": "Height"}]);
    h.state_mut().run("tag_type", json!({"name": "Three", "of": "door", "parts": parts}));
    h.state_mut().run("modify", json!({"ids": [tag], "type": "Three"}));
    h.state_mut().selection = vec![tag];
    h.run();
    press(&mut h, "Edit Type");
    h.get_by_label("Move Up 3").click();
    h.run();
    press(&mut h, "OK");
    assert_eq!(says(&h, tag), "D1\n2100\n900");
}
