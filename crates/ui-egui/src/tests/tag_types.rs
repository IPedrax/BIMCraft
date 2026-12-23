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
    h.get_by_label("New line after 1").click();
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
    // The row lies below what the dialog shows at first: scrolled to, as a person does.
    h.get_by_label("Orientation of New Tags").scroll_to_me();
    h.run();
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
fn a_leader_s_grips_end_it_bend_it_and_turn_it_to_another_side() {
    let mut h = app(WALL);
    let tags = ids(&h, "tag");
    h.state_mut().run("delete", json!({"ids": tags}));
    h.state_mut().run("tag_type", json!({"name": "Over", "of": "door", "position": "above"}));
    let door = ids(&h, "door")[0];
    h.state_mut().run("tag", json!({"ids": [door], "type": "Over"}));
    let id = ids(&h, "tag")[0];
    h.state_mut().run("modify", json!({"id": id, "offset": [2500, 1800]}));
    h.state_mut().selection = vec![id];
    h.run();
    let of = |h: &Harness<BimApp>| match h.state().session.model.elements.get(id) {
        Some(Element::Tag(t)) => t.clone(),
        other => panic!("{other:?}"),
    };
    let anchor = P2(2000.0, 0.0);
    // The end, off the door and back on it.
    drag(&mut h, anchor, P2(2600.0, 300.0));
    let end = of(&h).leader_end.unwrap();
    assert!(end.dist(P2(600.0, 300.0)) < 60.0, "{end:?}");
    drag(&mut h, anchor + end, anchor);
    assert_eq!(of(&h).leader_end, None);
    // The middle bends it, and near the straight line lets go of the bend.
    h.state_mut().run("modify", json!({"id": id, "leader_bend": [1200, 1800]}));
    h.run();
    drag(&mut h, anchor + P2(1200.0, 1800.0), anchor + P2(900.0, 1500.0));
    assert!(of(&h).leader_bend.unwrap().dist(P2(900.0, 1500.0)) < 30.0);
    drag(&mut h, anchor + P2(900.0, 1500.0), anchor + P2(1000.0, 720.0));
    assert_eq!(of(&h).leader_bend, None);
    assert!(of(&h).offset.unwrap().dist(P2(2500.0, 1800.0)) < 0.01, "the tag itself stayed");
    // The menu's two.
    h.state_mut().run("modify", json!({"id": id, "leader_bend": [900, 1500], "leader_end": [300, 0]}));
    h.state_mut().act(crate::context::Action::StraightenLeader);
    h.state_mut().act(crate::context::Action::ReattachLeader);
    assert_eq!((of(&h).leader_bend, of(&h).leader_end), (None, None));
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
fn a_tag_s_drag_shows_its_leader_as_the_drop_leaves_it_and_esc_on_a_grip_keeps_the_tag() {
    let mut h = app(WALL);
    let tags = ids(&h, "tag");
    h.state_mut().run("delete", json!({"ids": tags}));
    h.state_mut().run("tag_type", json!({"name": "Over", "of": "door", "position": "above"}));
    let door = ids(&h, "door")[0];
    h.state_mut().run("tag", json!({"ids": [door], "type": "Over"}));
    let id = ids(&h, "tag")[0];
    h.state_mut().selection = vec![id];
    h.run();
    let (key, view) = (h.state().session.model.levels()[0].0, h.state().canvas.view(h.state().session.model.levels()[0].0).unwrap());
    // What a drag by `by` shows, and what dropping it there draws.
    let shows = |h: &Harness<BimApp>, by: P2| {
        let m = &h.state().session.model;
        let Some(Element::Tag(t)) = h.state().tags_moved(m, by).unwrap().pop() else { panic!("not a tag") };
        bimcraft_core::render::tag_leader(m, view, &t, key).unwrap_or_default()
    };
    let draws = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        let Some(Element::Tag(t)) = m.elements.get(id) else { panic!("not a tag") };
        bimcraft_core::render::tag_leader(m, view, t, key).unwrap_or_default()
    };
    let same = |a: Vec<P2>, b: Vec<P2>| a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a.dist(*b) < 0.01);
    // The first drag from home brings a leader; the next leaves its end and its bend where they are.
    let away = P2(1500.0, 1200.0);
    let shown = shows(&h, away);
    assert_eq!(shown.len(), 2);
    h.state_mut().run("move", json!({"ids": [id], "by": [away.0, away.1]}));
    assert!(same(shown, draws(&h)));
    h.state_mut().run("modify", json!({"id": id, "leader_bend": [900, 900], "leader_end": [300, 100]}));
    let (before, shown) = (draws(&h), shows(&h, P2(400.0, 300.0)));
    assert!(before[0].dist(shown[0]) < 0.01 && before[1].dist(shown[1]) < 0.01, "{before:?} {shown:?}");
    h.state_mut().run("move", json!({"ids": [id], "by": [400, 300]}));
    assert!(same(shown, draws(&h)));
    // Esc while the bend is held: nothing changed, and the tag is still selected.
    h.run();
    let bend = draws(&h)[1];
    let (from, to) = (h.state().screen(bend), h.state().screen(bend + P2(300.0, 300.0)));
    let line = draws(&h);
    h.hover_at(from);
    h.run();
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    h.hover_at(to);
    h.run();
    assert!(h.state().tag_grip.is_some());
    super::key(&mut h, Key::Escape);
    assert!(h.state().tag_grip.is_none());
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    assert_eq!(h.state().selection, vec![id]);
    assert!(same(line, draws(&h)));
    super::key(&mut h, Key::Escape);
    assert!(h.state().selection.is_empty(), "Esc again lets the tag go");
}

#[test]
fn a_part_s_buttons_keep_clear_of_its_new_line_after() {
    let mut h = app(WALL);
    h.set_size(vec2(1280., 800.));
    h.state_mut().selection = vec![ids(&h, "tag")[0]];
    h.run();
    press(&mut h, "Edit Type");
    press(&mut h, "Add Parameter");
    h.run();
    let words = h.get_by_label("New line after 2").rect();
    let button = h.get_by_label("Move Up 2").rect();
    assert!(words.right() <= button.left(), "{words:?} runs under {button:?}");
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
