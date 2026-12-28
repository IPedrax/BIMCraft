//! Area plans in the window: the Area Plan box, area lines drawn and taken from walls, areas named in their loops, and their
//! types.

use super::*;

/// A house 10 by 8 m with studs outside, on walls drawn along their centre lines, and a wall across it.
const HOUSE: &str = r#"type {"category": "wall", "name": "Framed", "layers": [{"function": "finish", "thickness": 20}, {"function": "structure", "thickness": 140}, {"function": "finish", "thickness": 12}]}
    wall {"points": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]], "closed": true, "type": "Framed"}
    wall {"points": [[6000, 0], [6000, 8000]], "type": "Framed"}"#;

fn house() -> Harness<'static, BimApp> {
    let mut h = app(HOUSE);
    h.set_size(vec2(1800.0, 900.0));
    h.run();
    h
}

fn count(h: &Harness<BimApp>, category: &str) -> usize {
    h.state().session.model.rare(category).len()
}

fn on(h: &Harness<BimApp>, x: f64, y: f64) -> Pos2 {
    h.state().screen(P2(x, y))
}

/// The house with its area plan open and lines round it, through the box.
fn planned() -> Harness<'static, BimApp> {
    let mut h = house();
    press(&mut h, "Area Plan");
    press(&mut h, "OK");
    h
}

fn areas(h: &Harness<BimApp>) -> Vec<(String, String, serde_json::Value)> {
    let m = &h.state().session.model;
    let of = |id: Id| {
        let j = h.state().elements_json(m, &[id])[0].clone();
        (j["name"].as_str().unwrap_or_default().to_string(), j["type"].as_str().unwrap_or_default().to_string(), j["area_m2"].clone())
    };
    m.rare("area").into_iter().map(of).collect()
}

#[test]
fn the_area_plan_box_makes_a_plan_with_lines_round_the_house_and_opens_it_the_next_time() {
    let mut h = planned();
    assert_eq!(h.state().area_set().as_deref(), Some("Gross Building"), "{}", h.state().status.text);
    assert_eq!(count(&h, "arealine"), 4);
    let (plan, steps) = (h.state().sheet, h.state().session.history().len());
    assert!(h.state().view_title(plan).starts_with("Area Plan: "), "{}", h.state().view_title(plan));
    // The second time, the same one is opened and nothing is made.
    let level = h.state().plan_level().unwrap();
    h.state_mut().open_sheet(Sheet::Plan(level));
    h.run();
    press(&mut h, "Area Plan");
    assert!(h.query_by_label("This level has one already: OK opens it.").is_some());
    press(&mut h, "OK");
    assert_eq!((h.state().sheet, h.state().session.history().len()), (plan, steps));
    // One undo takes back the plan and its lines.
    h.state_mut().run("undo", json!({}));
    assert_eq!((count(&h, "planview"), count(&h, "arealine")), (0, 0));
}

#[test]
fn an_area_plan_of_a_level_with_no_walls_is_made_and_says_why_it_has_no_lines() {
    let mut h = wide("");
    press(&mut h, "Area Plan");
    press(&mut h, "OK");
    assert!(h.state().area_set().is_some());
    assert!(!h.state().status.error && h.state().status.text.contains("no lines were drawn"), "{}", h.state().status.text);
}

#[test]
fn area_line_in_a_floor_plan_asks_for_the_area_plan_then_draws_in_it() {
    let mut h = house();
    press(&mut h, "Area Line");
    assert!(h.query_by_label("Areas and their lines are drawn on an area plan. Which one?").is_some());
    press(&mut h, "Draw lines round the exterior walls");
    press(&mut h, "OK");
    assert!(h.state().drawing.area && matches!(h.state().tool, Tool::DetailLine(_)));
    assert_eq!(count(&h, "arealine"), 0);
    for (x, y) in [(1000.0, 2000.0), (4000.0, 2000.0), (4000.0, 5000.0)] {
        let at = on(&h, x, y);
        click_at(&mut h, at);
    }
    assert_eq!((count(&h, "arealine"), count(&h, "detailline"), count(&h, "line")), (2, 0, 0), "{}", h.state().status.text);
    // Backspace takes the last one back, as a detail line's chain does.
    key(&mut h, Key::Backspace);
    assert_eq!(count(&h, "arealine"), 1);
    // The Detail Line tool after it draws detail lines again.
    h.state_mut().set_tool(Tool::DetailLine(Vec::new()));
    assert!(!h.state().drawing.area);
}

#[test]
fn a_rectangle_of_area_lines_is_one_step() {
    let mut h = planned();
    press(&mut h, "Area Line");
    h.state_mut().set_shape(crate::draw::Target::Detail, crate::draw::Shape::Rectangle);
    h.run();
    let steps = h.state().session.history().len();
    for (x, y) in [(1000.0, 2000.0), (3000.0, 4000.0)] {
        let at = on(&h, x, y);
        click_at(&mut h, at);
    }
    assert_eq!((count(&h, "arealine"), h.state().session.history().len()), (8, steps + 1), "{}", h.state().status.text);
}

#[test]
fn pick_walls_lays_the_line_its_strip_shows_and_space_turns_it_over() {
    let mut h = planned();
    press(&mut h, "Area Line");
    press(&mut h, "Pick Walls");
    assert_eq!(h.state().tool, Tool::AreaWalls);
    let picked = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        let id = m.rare("arealine").into_iter().max().unwrap();
        match m.elements.get(id) {
            Some(Element::AreaLine(l)) => (l.curve.start().0, l.picked.map(|p| p.face)),
            _ => panic!("no line"),
        }
    };
    let at = on(&h, 6000.0, 4000.0);
    click_at(&mut h, at);
    let (x, _) = picked(&h);
    assert!((x - 6000.0).abs() > 50.0, "on the studs' face, not the centre: {x}");
    h.state_mut().run("undo", json!({}));
    key(&mut h, Key::Space);
    let at = on(&h, 6000.0, 4000.0);
    click_at(&mut h, at);
    let (y, _) = picked(&h);
    assert!((x - 6000.0) * (y - 6000.0) < 0.0, "the other side: {x} {y}");
    assert!((x - y).abs() - 140.0 < 1.0, "the studs' two faces: {x} {y}");
    // A shape of the Draw panel goes back to drawing area lines.
    h.state_mut().set_shape(crate::draw::Target::Detail, crate::draw::Shape::Line);
    assert!(h.state().drawing.area && matches!(h.state().tool, Tool::DetailLine(_)));
}

#[test]
fn tab_takes_the_walls_joined_to_the_one_under_the_pointer() {
    let mut h = house();
    press(&mut h, "Area Line");
    press(&mut h, "Draw lines round the exterior walls");
    press(&mut h, "OK");
    press(&mut h, "Pick Walls");
    let at = on(&h, 3000.0, 0.0);
    h.hover_at(at);
    key(&mut h, Key::Tab);
    assert!(h.state().areas.chain);
    let at = on(&h, 3000.0, 0.0);
    click_at(&mut h, at);
    assert_eq!(count(&h, "arealine"), 4, "the four outside walls: {}", h.state().status.text);
}

#[test]
fn all_exterior_walls_brings_lines_off_their_walls_back() {
    let mut h = planned();
    let wall = h.state().session.model.rare("arealine").len();
    shove_from_under(&mut h, 10_000.0, 500.0);
    press(&mut h, "Area Line");
    press(&mut h, "All Exterior Walls");
    assert_eq!(count(&h, "arealine"), wall, "{}", h.state().status.text);
    assert!(h.state().status.text.contains("brought back to their walls"), "{}", h.state().status.text);
}

#[test]
fn an_area_is_named_then_placed_and_a_used_name_brings_its_type() {
    let mut h = planned();
    press(&mut h, "Area");
    let at = on(&h, 3000.0, 4000.0);
    click_at(&mut h, at);
    assert!(areas(&h).is_empty() && h.state().status.error, "an area needs its name first");
    type_into(&mut h, "Name:", "MAIN LEVEL");
    let at = on(&h, 3000.0, 4000.0);
    click_at(&mut h, at);
    let placed = areas(&h);
    assert_eq!((placed.len(), placed[0].0.as_str(), placed[0].1.as_str()), (1, "MAIN LEVEL", "Livable"), "{}", h.state().status.text);
    assert!(placed[0].2.as_f64().is_some_and(|a| a > 80.0));
    assert!(h.state().status.text.is_empty(), "its label says it: {}", h.state().status.text);
    // In the same loop a second says whose it is.
    type_into(&mut h, "Name:", "PORCH");
    let at = on(&h, 8000.0, 4000.0);
    click_at(&mut h, at);
    assert!(h.state().status.text.contains("MAIN LEVEL is already in this loop"), "{}", h.state().status.text);
    // The name typed again, in any case, takes the type it had.
    h.state_mut().types.insert("area", "Garage".into());
    type_into(&mut h, "Name:", "main level");
    assert_eq!(h.state().types.get("area").map(String::as_str), Some("Livable"));
}

#[test]
fn the_loop_under_the_area_tool_shows_the_types_colour_alone() {
    let mut h = planned();
    press(&mut h, "Area");
    type_into(&mut h, "Name:", "MAIN LEVEL");
    let at = on(&h, 3000.0, 4000.0);
    h.hover_at(at);
    h.run();
    let [r, g, b] = h.state().session.model.area_types["Livable"].color;
    // The type's colour over the white drawing, as the preview lays it: no warning red of an empty loop under it.
    let over = |c: u8| 255 - (u32::from(255 - c) * 150 / 255) as i32;
    let picture = h.render().unwrap();
    let ppp = h.ctx.pixels_per_point();
    let q = on(&h, 1500.0, 6500.0);
    let [pr, pg, pb, _] = picture.get_pixel((q.x * ppp) as u32, (q.y * ppp) as u32).0;
    let off = [(pr, r), (pg, g), (pb, b)].map(|(seen, c)| (i32::from(seen) - over(c)).abs());
    assert!(off.iter().all(|d| *d <= 3), "{:?} for {:?}", [pr, pg, pb], [r, g, b]);
}

#[test]
fn an_areas_type_and_name_change_in_properties() {
    let mut h = planned();
    let plan = h.state().plan_key();
    h.state_mut().run("area", json!({"level": plan, "point": [3000, 4000], "name": "MAIN LEVEL", "type": "Livable"}));
    let id = h.state().session.model.rare("area")[0];
    h.state_mut().selection = vec![id];
    h.run();
    type_into(&mut h, "Name", "LOWER LEVEL");
    key(&mut h, Key::Enter);
    assert_eq!(areas(&h)[0].0, "LOWER LEVEL", "{}", h.state().status.text);
    pick(&mut h, Role::ComboBox, "Type Selector");
    press(&mut h, "Garage");
    assert_eq!(areas(&h)[0].1, "Garage", "{}", h.state().status.text);
}

#[test]
fn the_area_types_box_adds_renames_and_deletes_as_one_step() {
    let mut h = planned();
    press(&mut h, "Area");
    press(&mut h, "Area Types…");
    let of = |h: &Harness<BimApp>| crate::areas::types_of(&h.state().session.model, "Gross Building");
    assert_eq!(of(&h), ["Garage", "Livable", "Patio", "Porch"]);
    let steps = h.state().session.history().len();
    type_into(&mut h, "Name 2", "Living Space");
    h.get_all_by_label("Delete").last().unwrap().click_accesskit();
    h.run();
    press(&mut h, "New Type");
    type_into(&mut h, "Name 4", "Unfinished");
    press(&mut h, "OK");
    assert_eq!(of(&h), ["Garage", "Living Space", "Patio", "Unfinished"], "{}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), steps + 1);
    // The type in hand goes by its new name.
    assert_eq!(h.state().types.get("area").map(String::as_str), Some("Living Space"));
}

/// The house's plan with a line down the middle wall and an area each side of it: MAIN LEVEL, then GARAGE.
fn divided() -> (Harness<'static, BimApp>, Id, Id, Id) {
    let mut h = planned();
    let key = h.state().plan_key().unwrap();
    let a = h.state_mut();
    let wall = a
        .session
        .model
        .elements
        .iter()
        .find_map(|(id, e)| matches!(e, Element::Wall(w) if w.start.0 == 6000.0 && w.end.0 == 6000.0).then_some(*id));
    let line = a.run("area_line", json!({"level": key, "walls": [wall]})).unwrap()["ids"][0].as_u64().unwrap();
    let mut area = |x: i64, name: &str| {
        a.run("area", json!({"level": key, "point": [x, 3000], "name": name, "type": "Livable"})).unwrap()["id"].as_u64().unwrap()
    };
    let (main, garage) = (area(3000, "MAIN LEVEL"), area(8000, "GARAGE"));
    h.run();
    (h, line, main, garage)
}

fn middle_x(h: &Harness<BimApp>, line: Id) -> f64 {
    match h.state().session.model.elements.get(line) {
        Some(Element::AreaLine(l)) => l.curve.middle().0,
        _ => panic!("no line"),
    }
}

#[test]
fn space_flips_a_selected_area_line_to_its_walls_other_side() {
    let (mut h, line, ..) = divided();
    let was = middle_x(&h, line);
    h.state_mut().selection = vec![line];
    h.run();
    key(&mut h, Key::Space);
    let now = middle_x(&h, line);
    assert!((was - 6000.0) * (now - 6000.0) < 0.0, "from {was} to {now}: {}", h.state().status.text);
}

#[test]
fn an_area_lines_end_is_dragged_by_its_grip() {
    let mut h = planned();
    let key = h.state().plan_key().unwrap();
    let made = h.state_mut().run("area_line", json!({"level": key, "points": [[2000, 2000], [2000, 5000]]})).unwrap();
    let line = made["ids"][0].as_u64().unwrap();
    h.state_mut().selection = vec![line];
    h.run();
    drag(&mut h, P2(2000.0, 5000.0), P2(3500.0, 6200.0));
    let m = &h.state().session.model;
    let Some(Element::AreaLine(l)) = m.elements.get(line) else { panic!("no line") };
    assert_eq!(l.curve.start(), P2(2000.0, 2000.0));
    assert!(l.curve.end().dist(P2(3500.0, 6200.0)) < 300.0, "{:?} {}", l.curve.end(), h.state().status.text);
}

#[test]
fn an_areas_label_is_dragged_and_the_area_stays_in_its_loop() {
    let (mut h, _, main, _) = divided();
    h.state_mut().selection = vec![main];
    h.run();
    let steps = h.state().session.history().len();
    drag(&mut h, P2(3000.0, 3000.0), P2(8000.0, 6000.0));
    let m = &h.state().session.model;
    let Some(Element::Area(a)) = m.elements.get(main) else { panic!("no area") };
    let label = a.label.unwrap();
    assert_eq!(a.point, P2(3000.0, 3000.0));
    assert!((label.0 - 8000.0).abs() < 200.0 && (label.1 - 6000.0).abs() < 200.0, "{label:?}");
    assert_eq!(h.state().session.history().len(), steps + 1);
}

#[test]
fn deleting_the_line_between_two_areas_asks_which_one_stays() {
    let (mut h, line, main, garage) = divided();
    let steps = h.state().session.history().len();
    h.state_mut().selection = vec![line];
    h.run();
    key(&mut h, Key::Delete);
    assert!(h.query_by_label("Without this line these areas are one. Which one stays?").is_some());
    press(&mut h, "Cancel");
    assert_eq!(count(&h, "arealine"), 5);
    key(&mut h, Key::Delete);
    h.get_by_role_and_label(Role::RadioButton, "GARAGE").click();
    h.run();
    press(&mut h, "OK");
    let m = &h.state().session.model;
    assert!(m.elements.get(line).is_none() && m.elements.get(main).is_none() && m.elements.get(garage).is_some());
    assert!(areas(&h)[0].2.as_f64().unwrap() > 70.0, "{:?}", areas(&h));
    assert_eq!(h.state().session.history().len(), steps + 1);
}

#[test]
fn trim_and_split_and_fillet_pick_area_lines() {
    let mut h = house();
    let level = h.state().plan_level().unwrap();
    let plan = h.state_mut().run("area_plan", json!({"level": level})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().open_sheet(Sheet::Plan(plan));
    h.state_mut().run("area_line", json!({"level": plan, "points": [[1000, 1000], [4000, 1000]]}));
    h.state_mut().run("area_line", json!({"level": plan, "points": [[5000, 2000], [5000, 5000]]}));
    h.state_mut().set_tool(Tool::Trim(None));
    h.run();
    for (x, y) in [(2000.0, 1000.0), (5000.0, 4000.0)] {
        let at = on(&h, x, y);
        click_at(&mut h, at);
    }
    let ends = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        let of = |id: Id| match m.elements.get(id) {
            Some(Element::AreaLine(l)) => (l.curve.start(), l.curve.end()),
            _ => panic!("no line"),
        };
        m.rare("arealine").into_iter().map(of).collect::<Vec<_>>()
    };
    assert_eq!(ends(&h), [(P2(1000.0, 1000.0), P2(5000.0, 1000.0)), (P2(5000.0, 1000.0), P2(5000.0, 5000.0))]);
    h.state_mut().set_tool(Tool::Split);
    h.run();
    let at = on(&h, 5000.0, 3000.0);
    click_at(&mut h, at);
    assert_eq!(count(&h, "arealine"), 3, "{}", h.state().status.text);
    press(&mut h, "Area Line");
    h.state_mut().set_shape(crate::draw::Target::Detail, crate::draw::Shape::Fillet);
    h.run();
    for (x, y) in [(2000.0, 1000.0), (5000.0, 2500.0), (4700.0, 1300.0)] {
        let at = on(&h, x, y);
        click_at(&mut h, at);
    }
    assert_eq!((count(&h, "arealine"), count(&h, "detailline")), (4, 0), "{}", h.state().status.text);
}

#[test]
fn the_strip_says_when_a_wall_has_its_line_already() {
    let mut h = planned();
    press(&mut h, "Area Line");
    press(&mut h, "Pick Walls");
    let wall = h.state().session.model.rare("wall").first().copied().or_else(|| {
        let m = &h.state().session.model;
        m.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id)
    });
    let p = h.ctx.debug_painter();
    let text = |h: &Harness<BimApp>| h.state().area_preview(&p, |q| h.state().screen(q), P2(5000.0, 0.0), wall);
    assert_eq!(text(&h).as_deref(), Some("Its line is there already"));
    h.state_mut().areas.flip = true;
    assert_eq!(text(&h).as_deref(), Some("Inside of studs"));
}

#[test]
fn a_narrow_window_hands_the_area_tools_over_and_keeps_every_other_tool_in_its_place() {
    // 1280 wide, as `app` is: the tab was full before the area tools came.
    let mut h = app(HOUSE);
    let shown = |h: &Harness<BimApp>, label: &str| h.query_all_by_label(label).any(|n| !n.accesskit_node().is_hidden());
    for kept in ["Room", "Room Separator", "Shaft", "Dormer", "Level", "Grid", "Set"] {
        assert!(shown(&h, kept), "{kept} stays on the ribbon");
    }
    assert!(!shown(&h, "Area Plan") && !shown(&h, "Area Line"), "the area tools are in their panel's list");
    press(&mut h, "Room & Area ▾");
    press(&mut h, "Area Plan");
    assert!(h.query_by_label("Draw lines round the exterior walls").is_some(), "the list's row opens the Area Plan box");
    press(&mut h, "Cancel");
    // With room for them, they are buttons.
    h.set_size(vec2(1600.0, 800.0));
    h.run();
    h.run();
    for tool in ["Area Plan", "Area Line", "Area", "Grid", "Ref Plane"] {
        assert!(shown(&h, tool), "{tool} is on the ribbon of a wide window");
    }
}

#[test]
fn the_area_plan_box_has_the_keys_while_it_is_up() {
    let mut h = house();
    press(&mut h, "Area Plan");
    // Letters start no tool behind the box, and Esc closes the box and makes nothing.
    shortcut(&mut h, "WA");
    assert_eq!((&h.state().tool, h.state().areas.plan.is_some()), (&Tool::Modify, true));
    key(&mut h, Key::Escape);
    assert!(h.state().areas.plan.is_none() && h.state().area_set().is_none());
    // Enter is its OK.
    press(&mut h, "Area Plan");
    key(&mut h, Key::Enter);
    assert!(h.state().areas.plan.is_none() && h.state().area_set().is_some(), "{}", h.state().status.text);
}

#[test]
fn the_box_that_asks_which_area_stays_has_the_keys_too() {
    let (mut h, line, main, garage) = divided();
    h.state_mut().selection = vec![line];
    h.state_mut().delete_elements(vec![line]);
    h.run();
    shortcut(&mut h, "WA");
    assert_eq!((&h.state().tool, h.state().areas.joining.is_some()), (&Tool::Modify, true));
    key(&mut h, Key::Escape);
    assert!(h.state().areas.joining.is_none());
    let m = &h.state().session.model;
    assert!([line, main, garage].iter().all(|id| m.elements.get(*id).is_some()), "Esc deletes nothing");
}

#[test]
fn the_area_tools_name_box_takes_what_is_typed_from_the_start_and_after_each_area() {
    let mut h = planned();
    press(&mut h, "Area");
    // Typed with no click in the box: letters are the name, not two-letter shortcuts (MA is Match Properties).
    let typing = |h: &mut Harness<BimApp>, word: &str| {
        shortcut(h, word);
        h.event(egui::Event::Text(word.into()));
        h.run();
    };
    typing(&mut h, "MAIN");
    assert_eq!((h.state().areas.name.as_str(), &h.state().tool), ("MAIN", &Tool::Area), "{}", h.state().status.text);
    let at = on(&h, 3000.0, 4000.0);
    click_at(&mut h, at);
    assert_eq!(areas(&h).len(), 1, "{}", h.state().status.text);
    // The next name goes over the last, which is selected.
    typing(&mut h, "WA");
    assert_eq!((h.state().areas.name.as_str(), &h.state().tool), ("WA", &Tool::Area));
}

#[test]
fn on_an_area_plan_a_narrow_window_keeps_area_line_and_area_and_hands_the_rooms_tools_over() {
    let mut h = app(HOUSE);
    press(&mut h, "Room & Area ▾");
    press(&mut h, "Area Plan");
    press(&mut h, "OK");
    assert!(h.state().area_set().is_some(), "{}", h.state().status.text);
    let shown = |h: &Harness<BimApp>, label: &str| h.query_all_by_label(label).any(|n| !n.accesskit_node().is_hidden());
    for kept in ["Area Line", "Area", "Shaft", "Dormer", "Level", "Grid", "Set"] {
        assert!(shown(&h, kept), "{kept} is on the ribbon of an area plan");
    }
    assert!(!shown(&h, "Room Separator") && !shown(&h, "Area Plan"), "the rest is in the panel's list");
    // Back on the floor plan the rooms' tools have their places again.
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().open_sheet(Sheet::Plan(level));
    h.run();
    h.run();
    assert!(shown(&h, "Room Separator") && !shown(&h, "Area Line"));
}

#[test]
fn a_selected_area_line_is_lit_wider_than_its_stroke() {
    let mut h = planned();
    let line = ids(&h, "arealine")[0];
    let Some(Element::AreaLine(l)) = h.state().session.model.elements.get(line).cloned() else { panic!("no line") };
    let (a, b) = (l.curve.middle(), l.curve.points()[0]);
    let at = on(&h, a.0, a.1);
    // Three pixels off the line, to the side it does not run along.
    let off = if (a.0 - b.0).abs() > (a.1 - b.1).abs() { vec2(0.0, 3.0) } else { vec2(3.0, 0.0) };
    let blue = |h: &mut Harness<BimApp>| {
        h.run();
        let ppp = h.ctx.pixels_per_point();
        let picture = h.render().unwrap();
        let q = at + off;
        let [r, _, b, _] = picture.get_pixel((q.x * ppp) as u32, (q.y * ppp) as u32).0;
        i32::from(b) - i32::from(r)
    };
    let before = blue(&mut h);
    h.state_mut().selection = vec![line];
    let after = blue(&mut h);
    assert!(after > before + 15, "the glow round a selected area line: blue over red {before} then {after}");
}

/// The house planned, and MAIN named in its left part.
fn named() -> Harness<'static, BimApp> {
    let mut h = planned();
    let key = h.state().plan_key().unwrap();
    let placed = h.state_mut().run("area", json!({"level": key, "point": [3000, 4000], "name": "MAIN", "type": "Livable"}));
    assert!(placed.is_some(), "{}", h.state().status.text);
    h
}

/// The wall standing at `x`, moved `by` along x.
fn shove(h: &mut Harness<BimApp>, x: f64, by: f64) {
    let wall = {
        let m = &h.state().session.model;
        m.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(w) if w.start.0 == x && w.end.0 == x).then_some(*id))
    };
    let gone = h.state_mut().run("move", json!({"ids": [wall.unwrap()], "by": [by, 0]}));
    assert!(gone.is_some(), "{}", h.state().status.text);
    h.run();
}

/// The same with the area lines left where they were, as a file from before lines followed their walls has them.
fn shove_from_under(h: &mut Harness<BimApp>, x: f64, by: f64) {
    let old = std::sync::Arc::clone(&h.state().session.model);
    shove(h, x, by);
    let mut m = (*h.state().session.model).clone();
    for id in old.rare("arealine") {
        *m.elements.get_mut(id).unwrap() = old.elements.get(id).unwrap().clone();
    }
    h.state_mut().session.model = std::sync::Arc::new(m);
    h.run();
}

/// MAIN named and then the left wall half a metre out of its area line.
fn moved() -> Harness<'static, BimApp> {
    let mut h = named();
    shove_from_under(&mut h, 0.0, -500.0);
    h
}

#[test]
fn a_moved_wall_takes_its_area_line_and_the_number_along_with_nothing_to_press() {
    let mut h = named();
    let before = areas(&h)[0].2.as_f64().unwrap();
    shove(&mut h, 0.0, -500.0);
    let after = areas(&h)[0].2.as_f64().unwrap();
    assert!(after > before + 3.0, "MAIN grew with its wall: {before} then {after} m2");
    assert!(!h.state().status.text.contains("no longer follow"), "{}", h.state().status.text);
    assert!(h.query_by_label("Update Area Lines").is_none());
    // The wall and its line go back together.
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(areas(&h)[0].2.as_f64(), Some(before));
    assert!(h.query_by_label("Update Area Lines").is_none());
}

#[test]
fn an_area_line_off_its_wall_is_said_on_the_plan_and_one_button_brings_the_line_along() {
    let mut h = moved();
    let before = areas(&h)[0].2.as_f64().unwrap();
    // No area tool in hand: the plan says it all the same.
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(h.query_by_label_contains("the square footage from before").is_some());
    press(&mut h, "Update Area Lines");
    assert!(h.query_by_label_contains("square footage from before").is_none(), "{}", h.state().status.text);
    let after = areas(&h)[0].2.as_f64().unwrap();
    assert!(after > before + 3.0, "MAIN grew with its wall: {before} then {after} m2");
    // One step to undo.
    h.state_mut().run("undo", json!({}));
    h.run();
    assert!(h.query_by_label_contains("square footage from before").is_some());
}

#[test]
fn update_area_lines_brings_an_inside_walls_line_along_too_and_makes_no_second_line() {
    let mut h = planned();
    let key = h.state().plan_key().unwrap();
    let across = {
        let m = &h.state().session.model;
        m.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(w) if w.start.0 == 6000.0 && w.end.0 == 6000.0).then_some(*id))
    };
    assert!(h.state_mut().run("area_line", json!({"level": key, "walls": [across.unwrap()]})).is_some(), "{}", h.state().status.text);
    let lines = count(&h, "arealine");
    shove_from_under(&mut h, 6000.0, 300.0);
    assert!(h.query_by_label_contains("Walls moved: 1 area line is off its wall.").is_some());
    press(&mut h, "Update Area Lines");
    assert!(h.query_by_label_contains("Walls moved").is_none(), "{}", h.state().status.text);
    assert_eq!(count(&h, "arealine"), lines);
}

#[test]
fn a_schedule_of_areas_says_above_its_rows_when_walls_moved_and_has_the_button_too() {
    let mut h = moved();
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Area Summary");
    assert!(matches!(h.state().sheet, Sheet::Table(_)), "{}", h.state().status.text);
    assert!(h.query_by_label_contains("the square footage from before").is_some());
    press(&mut h, "Update Area Lines");
    assert!(h.query_by_label_contains("square footage from before").is_none(), "{}", h.state().status.text);
}

#[test]
fn a_groups_total_in_the_grid_is_no_area_to_pick_or_to_type_in() {
    let mut h = named();
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Area Summary");
    let total = h.get_by_label_contains("Total Livable").rect().center();
    click_at(&mut h, total);
    assert!(h.state().selection.is_empty(), "a total stands for no element");
    shortcut(&mut h, "X");
    assert_eq!(areas(&h)[0].0, "MAIN");
    let main = h.get_by_label("MAIN").rect().center();
    click_at(&mut h, main);
    assert_eq!(h.state().selection, ids(&h, "area"));
}

#[test]
fn a_click_before_the_area_is_named_keeps_the_caret_in_the_name_box() {
    let mut h = planned();
    press(&mut h, "Area");
    let at = on(&h, 3000.0, 4000.0);
    click_at(&mut h, at);
    assert!(areas(&h).is_empty() && h.state().status.error, "{}", h.state().status.text);
    // What is typed next is the name the note asked for, not a shortcut (MA is Match Properties).
    shortcut(&mut h, "MAIN");
    h.event(egui::Event::Text("MAIN".into()));
    h.run();
    assert_eq!((h.state().areas.name.as_str(), &h.state().tool), ("MAIN", &Tool::Area), "{}", h.state().status.text);
}

#[test]
fn area_summary_under_schedules_makes_the_plans_sets_schedule_once_and_opens_it_after_that() {
    let mut h = planned();
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Area Summary");
    let made = ids(&h, "schedule");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(h.state().sheet, Sheet::Table(made[0]));
    let Some(Element::Schedule(s)) = h.state().session.model.elements.get(made[0]).cloned() else { panic!("no schedule") };
    assert_eq!((s.of.as_str(), s.name.as_str()), ("area", "Area Summary"));
    // Asked for again from another view, the one there is opens: no second schedule.
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Area Summary");
    assert_eq!(ids(&h, "schedule"), made);
    assert_eq!(h.state().sheet, Sheet::Table(made[0]));
}

#[test]
fn on_an_area_plan_a_click_on_a_walls_line_picks_the_line_and_space_never_flips_a_wall() {
    let (mut h, line, _, _) = divided();
    let x = middle_x(&h, line);
    click(&mut h, P2(x, 3000.0));
    assert_eq!(h.state().selection, vec![line], "the line, before the area round it and the wall under it");
    // Tab still reaches the wall; Space leaves it as it stands.
    let wall = {
        let m = &h.state().session.model;
        m.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(w) if w.start.0 == 6000.0 && w.end.0 == 6000.0).then_some(*id))
    };
    let wall = wall.unwrap();
    let before = field(&h, wall, "flip");
    let steps = h.state().session.history().len();
    h.state_mut().selection = vec![wall];
    h.run();
    key(&mut h, Key::Space);
    assert_eq!((field(&h, wall, "flip"), h.state().session.history().len()), (before, steps));
}

#[test]
fn area_plans_have_their_own_group_in_the_project_browser() {
    let h = planned();
    assert!(h.query_by_label_contains("Area Plans (Gross Building)").is_some());
}

/// The area tools in both layouts and the three looks, to look at: run with `BIMCRAFT_AREAS_UI_DUMP` a folder.
#[test]
fn the_area_tools_in_every_look() {
    let Ok(folder) = std::env::var("BIMCRAFT_AREAS_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let looks = [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)];
    for (layout, start) in [("ribbon", app as fn(&str) -> Harness<'static, BimApp>), ("palette", bimcraft)] {
        for (name, dark, light_canvas) in looks {
            let mut h = start(HOUSE);
            // In feet when asked, as the pictures for a project in feet are taken.
            if std::env::var("BIMCRAFT_AREAS_UI_FEET").is_ok() {
                h.state_mut().run("units", json!({"length": "ft-in"})).unwrap();
            }
            h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
            h.state_mut().light_canvas = light_canvas;
            // The Architecture tab as a 1280 window has it, before the wide one the rest are taken in.
            h.set_size(vec2(1280.0, 800.0));
            h.run();
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{layout}-{name}-0-narrow.png"))).unwrap();
            h.set_size(vec2(1600.0, 900.0));
            h.run();
            let save = |h: &mut Harness<BimApp>, what: &str| {
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{layout}-{name}-{what}.png"))).unwrap();
            };
            h.state_mut().open_area_plan(crate::areas::After::Nothing);
            save(&mut h, "1-box");
            press(&mut h, "OK");
            h.state_mut().area_line_tool();
            h.state_mut().tool = Tool::AreaWalls;
            h.run();
            let at = on(&h, 6000.0, 4000.0);
            h.hover_at(at);
            save(&mut h, "2-pick-walls");
            click_at(&mut h, at);
            h.state_mut().areas.name = "GARAGE".into();
            h.state_mut().types.insert("area", "Garage".into());
            h.state_mut().area_tool();
            h.run();
            let at = on(&h, 8000.0, 4000.0);
            click_at(&mut h, at);
            h.state_mut().areas.name = "MAIN LEVEL".into();
            h.state_mut().types.insert("area", "Livable".into());
            let at = on(&h, 3000.0, 3000.0);
            h.hover_at(at);
            save(&mut h, "3-area-hover");
            click_at(&mut h, at);
            h.state_mut().set_tool(Tool::Modify);
            let first = h.state().session.model.rare("area").into_iter().take(1).collect();
            h.state_mut().selection = first;
            save(&mut h, "4-selected");
            h.state_mut().open_area_types("Gross Building");
            save(&mut h, "5-types");
            h.state_mut().areas.types = None;
            // A deck whose lines don't close, and a porch nobody has named.
            let key = h.state().plan_key().unwrap();
            h.state_mut().run("area_line", json!({"level": key, "points": [[0, 8500], [0, 10500], [5500, 10500], [5500, 9200]]}));
            h.state_mut().run("area_line", json!({"level": key, "points": [[0, 8500], [5500, 8500]]}));
            h.state_mut().run("area", json!({"level": key, "point": [2500, 9500], "name": "DECK", "type": "Patio"}));
            h.state_mut().run(
                "area_line",
                json!({"level": key, "points": [[1000, 1000], [3000, 1000], [3000, 2500], [1000, 2500]], "closed": true}),
            );
            h.state_mut().area_tool();
            save(&mut h, "6-marks");
            let line = {
                let m = &h.state().session.model;
                m.rare("arealine")
                    .into_iter()
                    .find(|id| matches!(m.elements.get(*id), Some(Element::AreaLine(l)) if (l.curve.middle().0 - 6000.0).abs() < 200.0))
            };
            h.state_mut().set_tool(Tool::Modify);
            h.state_mut().delete_elements(line.into_iter().collect());
            save(&mut h, "7-which");
            h.state_mut().areas.joining = None;
            // A wall moved from under its line, and the schedule that says so.
            let right = {
                let m = &h.state().session.model;
                m.elements
                    .iter()
                    .find_map(|(id, e)| matches!(e, Element::Wall(w) if w.start.0 == 10000.0 && w.end.0 == 10000.0).then_some(*id))
            };
            h.state_mut().run("move", json!({"ids": right.into_iter().collect::<Vec<_>>(), "by": [600, 0]}));
            let line = h.state().session.model.rare("arealine").into_iter().next();
            h.state_mut().selection = line.into_iter().collect();
            save(&mut h, "8-walls-moved");
            h.state_mut().selection.clear();
            if let Some((_, set)) = h.state().area_summary_to_make() {
                h.state_mut().make_area_summary(&set);
            }
            save(&mut h, "9-summary");
        }
    }
}

#[test]
fn an_area_a_wall_swallows_is_named_in_the_floor_plan_where_the_wall_was_moved() {
    let mut h = named();
    let key = h.state().plan_key().unwrap();
    let porch = json!({"level": key, "points": [[0, 2000], [-3000, 2000], [-3000, 6000], [0, 6000]]});
    assert!(h.state_mut().run("area_line", porch).is_some(), "{}", h.state().status.text);
    let placed = h.state_mut().run("area", json!({"level": key, "point": [-1500, 4000], "name": "PORCH", "type": "Porch"}));
    assert!(placed.is_some(), "{}", h.state().status.text);
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().open_sheet(Sheet::Plan(level));
    h.run();
    shove(&mut h, 0.0, -5000.0);
    let said = &h.state().status;
    assert!(!said.error && said.text.contains("PORCH no longer has a square footage"), "{}", said.text);
}
