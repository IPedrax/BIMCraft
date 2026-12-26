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
fn a_line_of_a_tag_type_is_given_its_own_text_type() {
    let mut h = app(r#"
wall {"points": [[0,0],[6000,0],[6000,4000],[0,4000]], "closed": true}
room {"point": [3000, 2000], "name": "Kitchen", "number": "101"}
tag {"category": "room", "type": null}
"#);
    h.state_mut().selection = vec![ids(&h, "tag")[0]];
    h.run();
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Line's Text Type 1").is_none(), "one line is in the type's own");
    h.get_by_label("New line after 1").click();
    h.run();
    press(&mut h, "Add Parameter");
    h.run();
    assert!(h.query_by_label("Line's Text Type 2").is_some());
    h.get_by_label("Line's Text Type 1").click();
    h.run();
    h.get_by_label("5mm").click();
    h.run();
    press(&mut h, "Apply");
    let lines = |h: &Harness<BimApp>| -> Vec<Option<String>> {
        h.state().session.model.tag_types["Room Tag 2"].parts.iter().map(|p| p.text_type.clone()).collect()
    };
    assert_eq!(lines(&h), [Some("5mm".to_string()), None]);
    h.get_by_label("Line's Text Type 2").click();
    h.run();
    h.get_by_label("3.5mm").click();
    h.run();
    // The second no longer starting a line, the line it joins keeps its own.
    h.get_by_label("New line after 1").click();
    h.run();
    press(&mut h, "OK");
    assert_eq!(lines(&h), [Some("5mm".to_string()), None]);
}

#[test]
fn a_tagged_room_is_selected_by_a_click_on_its_tag_and_tab_or_the_menu() {
    let mut h = app(r#"
wall {"points": [[0,0],[6000,0],[6000,4000],[0,4000]], "closed": true}
room {"point": [3000, 2000], "name": "Kitchen", "number": "101"}
tag {"category": "room", "type": "Room Name and Area"}
"#);
    let (tag, room) = (ids(&h, "tag")[0], ids(&h, "room")[0]);
    let at = P2(3000.0, 2000.0);
    click(&mut h, at);
    assert_eq!(h.state().selection, [tag]);
    h.state_mut().act(crate::context::Action::SelectRoom);
    h.run();
    assert_eq!(h.state().selection, [room]);
    h.state_mut().selection.clear();
    h.hover_at(h.state().screen(at));
    h.run();
    h.run();
    assert!(h.query_by_label("Click to select the tag, Tab for the room it names.").is_some());
    key(&mut h, Key::Tab);
    click(&mut h, at);
    assert_eq!(h.state().selection, [room]);
}

#[test]
fn a_click_on_a_rooms_empty_floor_tags_the_room() {
    let mut h = app(r#"
wall {"points": [[0,0],[6000,0],[6000,4000],[0,4000]], "closed": true}
room {"point": [3000, 2000], "name": "Kitchen", "number": "101"}
"#);
    let room = ids(&h, "room")[0];
    h.state_mut().set_tool(Tool::Tag);
    h.run();
    click(&mut h, P2(7500.0, 700.0));
    assert!(ids(&h, "tag").is_empty(), "outside is no room");
    click(&mut h, P2(5000.0, 700.0));
    let tags = ids(&h, "tag");
    assert_eq!(tags.len(), 1);
    let m = &h.state().session.model;
    let Some(Element::Tag(t)) = m.elements.get(tags[0]) else { panic!("a tag") };
    assert_eq!(m.elements.id(t.host), Some(room));
    // Clicked again where the pointer still is: it has its tag.
    click(&mut h, P2(5000.0, 700.0));
    assert_eq!(ids(&h, "tag").len(), 1);
    assert_eq!(h.state().status.text, "This room has its tag in this view.");
}

/// The Tag Type window with a text type for each line, in the three looks, to look at: run with `BIMCRAFT_TAG_TYPE_UI_DUMP` a folder.
#[test]
fn the_tag_type_window_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_TAG_TYPE_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(r#"
units {"length": "ft-in"}
wall {"points": [[0,0],[6000,0],[6000,4000],[0,4000]], "closed": true}
room {"point": [3000, 2000], "name": "KITCHEN", "number": "101"}
text_type {"name": "Room names, large and bold for presentation plans", "size": 5, "bold": true}
tag {"category": "room", "type": "Room Name, Number and Area"}
"#);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1280., 800.));
        h.state_mut().selection = vec![ids(&h, "tag")[0]];
        h.run();
        press(&mut h, "Edit Type");
        let save = |h: &mut Harness<BimApp>, what: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("tag-type-{what}-{name}.png"))).unwrap();
        };
        save(&mut h, "lines");
        h.get_by_label("Line's Text Type 2").click();
        h.run();
        save(&mut h, "list");
        h.get_by_label("Room names, large and bold for presentation plans (5 mm)").click();
        h.run();
        save(&mut h, "long-name");
    }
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
    // The lines' drop-downs are as wide as each other, whatever they say.
    h.state_mut().run("text_type", json!({"name": "Room names, large and bold for presentation plans", "size": 5}));
    h.get_by_label("New line after 1").click();
    h.run();
    h.get_by_label("Line's Text Type 1").click();
    h.run();
    h.get_by_label("Room names, large and bold for presentation plans (5 mm)").click();
    h.run();
    let wide = |label: &str| h.get_by_label(label).rect().width();
    assert_eq!(wide("Line's Text Type 1"), wide("Line's Text Type 2"));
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

#[test]
fn a_leader_s_end_dropped_on_another_door_has_the_tag_name_that_one() {
    let mut h = app(WALL);
    let tags = ids(&h, "tag");
    h.state_mut().run("delete", json!({"ids": tags}));
    let (door, other) = (ids(&h, "door")[0], ids(&h, "door")[1]);
    h.state_mut().run("tag", json!({"ids": [door], "offset": [1500, 1800], "leader": true}));
    let id = ids(&h, "tag")[0];
    h.state_mut().selection = vec![id];
    h.run();
    let named = |h: &Harness<BimApp>| match h.state().session.model.elements.get(id) {
        Some(Element::Tag(t)) => (h.state().session.model.elements.id(t.host).unwrap(), t.offset.unwrap()),
        other => panic!("{other:?}"),
    };
    let head = P2(2000.0, 0.0) + named(&h).1;
    drag(&mut h, P2(2000.0, 0.0), P2(6100.0, 0.0));
    assert_eq!(named(&h).0, other);
    assert!((P2(6000.0, 0.0) + named(&h).1).dist(head) < 1.0, "the words stay: {:?}", named(&h).1);
    assert_eq!(h.state().status.text, format!("The tag now names Door {other}."));
}

#[test]
fn a_door_put_where_one_was_deleted_has_its_tag_and_the_status_line_says_so() {
    let mut h = app(WALL);
    let door = ids(&h, "door")[0];
    let before = ids(&h, "tag").len();
    h.state_mut().run("delete", json!({"ids": [door]}));
    assert_eq!(ids(&h, "tag").len(), before - 1);
    h.state_mut().run("door", json!({"at": [2050, 0], "mark": "D3"}));
    assert_eq!(ids(&h, "tag").len(), before);
    let new = *ids(&h, "door").last().unwrap();
    assert_eq!(h.state().status.text, format!("The tag now names Door {new}."));
}

#[test]
fn a_tag_that_would_land_on_a_note_is_shown_and_placed_clear_of_it_and_arrange_tags_puts_it_back() {
    let mut h = app(WALL);
    let tags = ids(&h, "tag");
    h.state_mut().run("delete", json!({"ids": tags}));
    h.state_mut().run("tag_type", json!({"name": "Over", "of": "door", "position": "above", "default": true}));
    let door = ids(&h, "door")[0];
    h.state_mut().run("tag", json!({"ids": [door]}));
    let of = |h: &Harness<BimApp>| match h.state().session.model.elements.get(*ids(h, "tag").last().unwrap()) {
        Some(Element::Tag(t)) => t.clone(),
        other => panic!("{other:?}"),
    };
    let usual = h.state().session.model.tag_usual_place(&of(&h));
    h.state_mut().run("text", json!({"at": [2000.0 + usual.0, usual.1], "text": "SEE DETAIL"}));
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Arrange Tags");
    assert!(of(&h).found);
    assert_eq!(h.state().status.text, "Tags moved to a clear spot: 1");
    // The tool shows it where the click puts it.
    let was = of(&h);
    let one = was.offset;
    let id = *ids(&h, "tag").last().unwrap();
    h.state_mut().run("delete", json!({"ids": [id]}));
    let shown = h.state().tag_placed(bimcraft_core::model::Tag { offset: None, found: false, ..was });
    assert_eq!(shown.offset, one);
    h.state_mut().run("tag", json!({"ids": [door]}));
    assert_eq!(of(&h).offset, one);
    let note = ids(&h, "text")[0];
    h.state_mut().run("delete", json!({"ids": [note]}));
    press_in_panel(&mut h, "Tag", "Arrange Tags");
    assert_eq!((of(&h).offset, of(&h).found), (None, false));
    press_in_panel(&mut h, "Tag", "Arrange Tags");
    assert_eq!(h.state().status.text, "Every tag is clear already");
}

#[test]
fn check_tags_lists_what_overlaps_and_a_click_goes_to_it() {
    let mut h = app(WALL);
    let door = ids(&h, "door")[0];
    let first = ids(&h, "tag")[0];
    h.state_mut().run("tag", json!({"ids": [door], "type": null}));
    let second = *ids(&h, "tag").last().unwrap();
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Check Tags");
    h.run();
    h.get_by_label("Overlapping: tag “D1” (Door) and tag “D1” (Door)").click();
    h.run();
    assert_eq!(h.state().selection, vec![second, first]);
    // Moved off, it is still one too many; without it there is nothing more to say.
    h.state_mut().run("modify", json!({"id": second, "offset": [0, 3000]}));
    h.run();
    h.get_by_label("Tagged twice: Door “D1”");
    h.get_by_label("1 finding in 1 plan");
    h.state_mut().run("delete", json!({"ids": [second]}));
    h.run();
    h.get_by_label("Every tag reads and none overlap.");
}

/// The Tag panel and Check Tags' window over a plan with something to say, to look at: run with `BIMCRAFT_TAG_TYPE_UI_DUMP` a folder.
#[test]
fn check_tags_in_two_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_TAG_TYPE_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark) in [("light", false), ("dark", true)] {
        let mut h = app(WALL);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.set_size(vec2(1920., 1000.));
        let (door, other) = (ids(&h, "door")[0], ids(&h, "door")[1]);
        h.state_mut().run("tag", json!({"ids": [door], "type": null}));
        h.state_mut().run("tag_type", json!({"name": "Fire", "of": "door", "parts": [{"parameter": "Type Mark"}]}));
        h.state_mut().run("tag", json!({"ids": [other], "type": "Fire"}));
        press(&mut h, "Annotate");
        press_in_panel(&mut h, "Tag", "Check Tags");
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("check-tags-{name}.png"))).unwrap();
    }
}

/// A wall of three layers along x, one of the ground's two storeys, with a section across it; its own view and the wall.
const LAYERS: &str = r#"
type {"category": "wall", "name": "T", "layers": [{"function": "finish", "material": "Brick", "thickness": 100}, {"function": "structure", "material": "Timber", "thickness": 140}, {"function": "finish", "material": "Plaster", "thickness": 15}]}
wall {"points": [[0,0],[6000,0]], "type": "T"}
section {"name": "Across", "start": [3000, 1500], "end": [3000, -1500]}
"#;

fn layer_at(h: &Harness<'_, BimApp>, k: usize) -> f64 {
    let m = &h.state().session.model;
    let b = bimcraft_core::walls::boundaries(m, m.wall(ids(h, "wall")[0]).unwrap());
    (b[k] + b[k + 1]) / 2.0
}

fn said(h: &Harness<'_, BimApp>) -> Vec<String> {
    let m = &h.state().session.model;
    ids(h, "tag").iter().filter_map(|id| if let Some(Element::Tag(t)) = m.elements.get(*id) { Some(m.tag_text(t)) } else { None }).collect()
}

#[test]
fn the_material_tag_tool_names_the_layer_clicked_in_a_plan_and_in_a_section() {
    let mut h = app(LAYERS);
    h.state_mut().run("tag_type", json!({"starters": true}));
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Material Tag");
    let (brick, plaster) = (layer_at(&h, 0), layer_at(&h, 2));
    click(&mut h, P2(1500.0, brick));
    assert_eq!(said(&h), ["Brick"], "{}", h.state().status.text);
    let section = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(section));
    h.run();
    h.state_mut().set_tool(Tool::MaterialTag);
    h.run();
    assert!(h.state().prompt().starts_with("Click a layer"), "{}", h.state().prompt());
    click(&mut h, P2(1500.0 - plaster, 1200.0));
    assert_eq!(said(&h), ["Brick", "Plaster"], "{}", h.state().status.text);
    // Off the wall there is nothing to name.
    click(&mut h, P2(400.0, 1200.0));
    assert_eq!(said(&h).len(), 2);
    // One picked has the types for materials to change to, not its wall's.
    h.state_mut().run("tag_type", json!({"name": "Material Mark", "of": "material"}));
    h.state_mut().set_tool(Tool::Modify);
    let tag = ids(&h, "tag")[0];
    h.state_mut().selection = [tag].into();
    h.run();
    press(&mut h, "Type Selector");
    assert!(h.query_all_by_label("Wall Tag").next().is_none());
    press(&mut h, "Material Mark");
    assert!(matches!(h.state().session.model.elements.get(tag), Some(Element::Tag(t)) if t.type_name.as_deref() == Some("Material Mark")));
}

/// The Material Tag tool over a layer of a wall in a section, and its tags placed, to look at: run with `BIMCRAFT_TAG_TYPE_UI_DUMP` a folder.
#[test]
fn material_tags_in_two_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_TAG_TYPE_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark) in [("light", false), ("dark", true)] {
        let mut h = app(LAYERS);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.set_size(vec2(1920., 1000.));
        h.state_mut().run("tag_type", json!({"starters": true}));
        let section = ids(&h, "section")[0];
        h.state_mut().open_sheet(Sheet::Section(section));
        h.run();
        h.state_mut().set_tool(Tool::MaterialTag);
        press(&mut h, "Annotate");
        let (brick, plaster) = (1500.0 - layer_at(&h, 0), 1500.0 - layer_at(&h, 2));
        click(&mut h, P2(brick, 2200.0));
        click(&mut h, P2(plaster, 1800.0));
        let at = h.state().screen(P2(1500.0 - layer_at(&h, 1), 1200.0));
        h.hover_at(at);
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("material-tag-{name}.png"))).unwrap();
    }
}

#[test]
fn a_window_type_is_set_to_tag_joined_windows_once_and_back() {
    let mut h = app(r#"
wall {"points": [[0,0],[8000,0]]}
type {"category": "window", "name": "Each", "width": 900, "height": 1500}
window {"at": [2000, 0], "type": "Each"}
window {"at": [2900, 0], "type": "Each"}
tag_type {"name": "Mine", "of": "window", "parts": [{"parameter": "Unit Count"}]}
tag {"category": "window", "type": "Mine"}
"#);
    for whole in [true, false] {
        h.state_mut().selection = vec![ids(&h, "tag")[0]];
        h.run();
        press(&mut h, "Edit Type");
        h.get_by_label("One Tag for Joined Windows").scroll_to_me();
        h.run();
        pick(&mut h, Role::CheckBox, "One Tag for Joined Windows");
        press(&mut h, "OK");
        assert_eq!(h.state().session.model.tag_types["Mine"].whole_unit, whole);
    }
}

#[test]
fn a_window_schedule_has_a_row_for_each_unit_when_ticked() {
    let mut h = app(r#"
wall {"points": [[0,0],[8000,0]]}
type {"category": "window", "name": "Each", "width": 900, "height": 1500}
window {"at": [2000, 0], "type": "Each"}
window {"at": [2900, 0], "type": "Each"}
schedule {"name": "Windows", "category": "windows", "fields": ["Unit Size", "Count"]}
"#);
    let sc = ids(&h, "schedule")[0];
    h.state_mut().open_sheet(Sheet::Table(sc));
    h.run();
    h.get_by_label("Edit Sorting/Grouping").click_accesskit();
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "One Row for Joined Windows").click_accesskit();
    h.run();
    let m = &h.state().session.model;
    let Some(Element::Schedule(s)) = m.elements.get(sc) else { panic!("no schedule") };
    assert!(s.by_unit);
    assert_eq!(bimcraft_core::schedule::table(m, s).unwrap().rows, [vec![json!("(2) 900 x 1500"), json!(1.0)]]);
}

#[test]
fn tags_of_two_kinds_share_a_multi_category_type_by_the_type_selector() {
    let mut h = app(WALL);
    h.state_mut().run(
        "tag_type",
        json!({"name": "Any", "of": "multicategory", "parts": [{"parameter": "Category", "break": true}, {"parameter": "Mark"}]}),
    );
    let wall = ids(&h, "wall")[0];
    h.state_mut().run("tag", json!({"ids": [wall]}));
    let tags = ids(&h, "tag");
    let (door, wall_tag) = (tags[0], *tags.last().unwrap());
    h.state_mut().selection = vec![door, wall_tag];
    h.run();
    press(&mut h, "Type Selector");
    assert!(h.query_by_label("Door Tag").is_none(), "a type of one kind alone");
    h.get_by_label("Any").click();
    h.run();
    assert_eq!([door, wall_tag].map(|t| type_of(&h, t)), [Some("Any".to_string()), Some("Any".to_string())], "{}", h.state().status.text);
}

/// The keynotes the tool picks from: brick has one, timber and plaster none yet.
const KEYNOTES: &str = r#"
classification_table {"system": "keynote", "rows": [{"code": "W-01", "title": "BRICK VENEER"}, {"code": "W-02", "title": "WOOD STUDS"}, {"code": "P-01", "title": "PATCH TO MATCH"}]}
material {"name": "Brick", "parameters": {"Keynote Number": "W-01"}}
"#;

fn number_of(h: &Harness<'_, BimApp>, material: &str) -> Option<String> {
    bimcraft_core::materials::value(&h.state().session.model, material, "Keynote Number").and_then(|v| Some(v.as_str()?.to_string()))
}

fn pick_number(h: &mut Harness<'_, BimApp>, label: &str, number: &str) {
    let combo = h.query_all_by_role_and_label(Role::ComboBox, label).last().unwrap();
    combo.click();
    h.run();
    h.query_all_by_label(number).last().unwrap().click();
    h.run();
}

#[test]
fn the_keynote_tool_numbers_what_is_clicked_and_asks_for_a_number_where_there_is_none() {
    let mut h = app(&format!("{LAYERS}{KEYNOTES}"));
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Keynote");
    let (brick, timber) = (layer_at(&h, 0), layer_at(&h, 1));
    click(&mut h, P2(1500.0, brick));
    assert_eq!(said(&h), ["W-01"], "{}", h.state().status.text);
    // Timber has none: it is asked for, and every tag of it says it.
    click(&mut h, P2(2200.0, timber));
    assert_eq!(said(&h).len(), 1);
    h.get_by_label("Material “Timber” has no keynote number yet.");
    h.get_by_label("Give this number to “Timber” everywhere");
    pick_number(&mut h, "Number:", "W-02");
    h.get_by_label("Every keynote on this material shows W-02, in every view.");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(said(&h), ["W-01", "W-02"], "{}", h.state().status.text);
    assert_eq!(number_of(&h, "Timber").as_deref(), Some("W-02"));
    // For this place alone, the material is left as it is.
    let plaster = layer_at(&h, 2);
    click(&mut h, P2(2800.0, plaster));
    pick_number(&mut h, "Number:", "P-01");
    h.get_by_label("Only this keynote").click();
    h.run();
    press(&mut h, "OK");
    assert_eq!(said(&h), ["W-01", "W-02", "P-01"], "{}", h.state().status.text);
    assert_eq!(number_of(&h, "Plaster"), None);
    // Changed on one, for all of the material.
    let first = ids(&h, "tag")[0];
    h.state_mut().set_tool(Tool::Modify);
    h.state_mut().selection = vec![first];
    h.state_mut().act(crate::context::Action::ChangeKeynote);
    h.run();
    pick_number(&mut h, "Number:", "P-01");
    press(&mut h, "OK");
    assert_eq!(said(&h), ["P-01", "W-02", "P-01"], "{}", h.state().status.text);
    assert_eq!(number_of(&h, "Brick").as_deref(), Some("P-01"));
}

#[test]
fn the_keynote_tool_takes_the_whole_element_by_tab_and_a_place_by_the_options_bar_in_a_section() {
    let mut h = app(&format!("{LAYERS}{KEYNOTES}"));
    let section = ids(&h, "section")[0];
    h.state_mut().run("type_parameter", json!({"category": "wall", "type": "T", "values": {"Keynote Number": "P-01"}}));
    h.state_mut().open_sheet(Sheet::Section(section));
    h.run();
    h.state_mut().set_tool(Tool::Keynote);
    h.run();
    let brick = P2(1500.0 - layer_at(&h, 0), 1200.0);
    click(&mut h, brick);
    assert_eq!(said(&h), ["W-01"], "{}", h.state().status.text);
    let timber = P2(1500.0 - layer_at(&h, 1), 1800.0);
    let at = h.state().screen(timber);
    h.hover_at(at);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert!(h.state().keynote_whole);
    click(&mut h, timber);
    assert_eq!(said(&h), ["W-01", "P-01"], "{}", h.state().status.text);
    pick_number(&mut h, "Note:", "W-02");
    assert!(h.state().prompt().contains("place"), "{}", h.state().prompt());
    click(&mut h, P2(600.0, 900.0));
    assert_eq!(said(&h), ["W-01", "P-01", "W-02"], "{}", h.state().status.text);
}

#[test]
fn the_keynote_tool_opens_the_list_to_write_where_there_is_none() {
    let mut h = app(LAYERS);
    h.state_mut().set_tool(Tool::Keynote);
    h.run();
    press(&mut h, "Load or Write Keynotes…");
    let write = |h: &mut Harness<'_, BimApp>, text: &str, then: Key| {
        h.event(Event::Text(text.into()));
        h.run();
        h.key_press(then);
        h.run();
    };
    let cell = |h: &mut Harness<'_, BimApp>, code: &str, column: &str| {
        let at = h.get_by_role_and_label(Role::GridCell, &format!("{code}, {column}")).rect().center();
        click_at(h, at);
        h.run();
    };
    let add = h.get_by_role_and_label(Role::GridCell, "Click to add a note").rect().center();
    click_at(&mut h, add);
    h.run();
    write(&mut h, "04-1", Key::Tab);
    write(&mut h, "FACE BRICK", Key::Enter);
    // Enter goes to the next one to add; it is sorted in above.
    write(&mut h, "04", Key::Tab);
    write(&mut h, "MASONRY", Key::Enter);
    // A group that isn't there is refused where it stands, and put right.
    cell(&mut h, "04-1", "Group");
    write(&mut h, "05", Key::Enter);
    h.get_by_label("There is no keynote 05. Pick one from the list.");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("Choose from the list").click();
    h.run();
    h.get_by_label("04  MASONRY").click();
    h.run();
    let list = |h: &Harness<'_, BimApp>| {
        let (_, t) = bimcraft_core::classification::keynotes::tags::list(&h.state().session.model).unwrap();
        t.items.iter().map(|i| (i.code.clone(), i.title.clone(), i.parent.clone())).collect::<Vec<_>>()
    };
    let row_of = |a: &str, b: &str, c: Option<&str>| (a.to_string(), b.to_string(), c.map(String::from));
    assert_eq!(list(&h), [row_of("04-1", "FACE BRICK", Some("04")), row_of("04", "MASONRY", None)], "{}", h.state().status.text);
    let m = &h.state().session.model;
    assert!(m.parameters.contains_key("Keynote Number") && m.tag_defaults.contains_key("keynote"), "what holds them and types to say them");
    // Typed over, what has it follows; deleted, the list says what still has it.
    h.state_mut().run("material", json!({"name": "Brick", "parameters": {"Keynote Number": "04-1"}}));
    h.run();
    cell(&mut h, "04-1", "Number");
    write(&mut h, "04-2", Key::Enter);
    assert_eq!(number_of(&h, "Brick").as_deref(), Some("04-2"));
    let row = h.get_by_role_and_label(Role::RowHeader, "Row 2").rect().center();
    click_at(&mut h, row);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(list(&h).len(), 2, "asked first");
    h.get_by_label("04-2 is in use (1). What has it keeps its number and text.");
    press(&mut h, "Delete");
    assert_eq!(list(&h), [row_of("04", "MASONRY", None)]);
    assert_eq!(number_of(&h, "Brick").as_deref(), Some("04-2"));
}

#[test]
fn the_keynote_tool_asks_for_a_note_on_the_place_over_drawn_detail() {
    let mut h = app(&format!("{LAYERS}{KEYNOTES}"));
    h.state_mut().run("filled_region", json!({"sketch": [[[1000, 1000], [2000, 1000]], [[2000, 1000], [2000, 1800]], [[2000, 1800], [1000, 1800]], [[1000, 1800], [1000, 1000]]]}));
    h.state_mut().set_tool(Tool::Keynote);
    h.run();
    click(&mut h, P2(1500.0, 1400.0));
    h.get_by_label("A note on this place");
    pick_number(&mut h, "Number:", "P-01");
    press(&mut h, "OK");
    assert_eq!(said(&h), ["P-01"], "{}", h.state().status.text);
}

#[test]
fn the_keynote_tool_says_what_is_in_its_way_and_brings_back_a_parameter_deleted() {
    let mut h = app(&format!(
        "{LAYERS}parameter {{\"name\": \"Keynote Number\", \"categories\": [\"wall\"]}}\n{}",
        KEYNOTES.split("material").next().unwrap()
    ));
    h.state_mut().set_tool(Tool::Keynote);
    h.run();
    let why = "“Keynote Number” is a parameter of another kind here. Rename it in Project Parameters to number elements.";
    h.get_by_label(why);
    h.state_mut().run("parameter", json!({"name": "Keynote Number", "delete": true}));
    h.run();
    assert!(h.query_by_label(why).is_none());
    let brick = layer_at(&h, 0);
    click(&mut h, P2(1500.0, brick));
    pick_number(&mut h, "Number:", "W-01");
    press(&mut h, "OK");
    assert_eq!(said(&h), ["W-01"], "{}", h.state().status.text);
}

/// The Keynote tool in a section: tags placed, the next one in hand and the question for a number, to look at: run with
/// `BIMCRAFT_TAG_TYPE_UI_DUMP` a folder.
#[test]
fn the_keynote_tool_in_two_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_TAG_TYPE_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark) in [("light", false), ("dark", true)] {
        let mut h = app(&format!("{LAYERS}{KEYNOTES}"));
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.set_size(vec2(1920., 1000.));
        h.state_mut().run("tag_type", json!({"name": "Keynote with Text", "default": true}));
        h.state_mut().run("material", json!({"name": "Plaster", "parameters": {"Keynote Number": "P-01"}}));
        let section = ids(&h, "section")[0];
        h.state_mut().open_sheet(Sheet::Section(section));
        h.run();
        h.state_mut().set_tool(Tool::Keynote);
        press(&mut h, "Annotate");
        let across = [0, 1, 2].map(|k| 1500.0 - layer_at(&h, k));
        click(&mut h, P2(across[0], 2200.0));
        let at = h.state().screen(P2(across[2], 1700.0));
        h.hover_at(at);
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("keynote-tool-{name}.png"))).unwrap();
        click(&mut h, P2(across[1], 1200.0));
        pick_number(&mut h, "Number:", "W-02");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("keynote-number-{name}.png"))).unwrap();
        h.state_mut().keynote_dialog = None;
        h.state_mut().run("classification_table", json!({"system": "keynote", "rows": [{"code": "W", "title": "WALLS"}, {"code": "W-01", "parent": "W"}, {"code": "W-02", "parent": "W"}]}));
        h.state_mut().open_keynotes();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("keynote-list-{name}.png"))).unwrap();
    }
}

#[test]
fn a_tag_s_own_words_are_typed_in_properties_and_leave_the_others_alone() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}\ndoor {{\"at\": [4000, 0]}}"));
    let doors = ids(&h, "door");
    h.state_mut().run("tag", json!({"ids": doors})).unwrap();
    let tags = ids(&h, "tag");
    let (one, other) = (says(&h, tags[0]), says(&h, tags[1]));
    h.state_mut().selection = vec![tags[0]];
    h.run();
    for (row, words) in [("After", "TYP."), ("Below", "VERIFY")] {
        type_into(&mut h, row, words);
        h.key_press(Key::Enter);
        h.run();
    }
    assert_eq!(says(&h, tags[0]), format!("{one} TYP.\nVERIFY"));
    assert_eq!(says(&h, tags[1]), other);
}
