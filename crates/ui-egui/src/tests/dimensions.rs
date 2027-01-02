//! Dimensions placed as a user places them: Linear between two endpoints, horizontal or vertical as the cursor lies, or as
//! the Options Bar or Space says; Aligned between endpoints; Diameter and Arc Length on what is round; and Edit Type on a
//! dimension, which opens Dimension Type Properties.

use super::*;

pub(super) fn dimension(h: &Harness<BimApp>, id: Id) -> bimcraft_core::model::Dimension {
    match h.state().session.model.elements.get(id) {
        Some(Element::Dimension(d)) => d.clone(),
        e => panic!("{id} is {e:?}"),
    }
}

#[test]
fn linear_dimensions_pick_two_endpoints_and_run_as_the_cursor_lies_or_the_options_bar_says() {
    let mut h = app(BOX);
    press(&mut h, "Annotate");
    press(&mut h, "Linear");
    assert_eq!(h.state().tool, Tool::Dimension(DimMode::Auto, Vec::new()));
    // The south-west corner's outer face end, and the north-east's: endpoints, not the walls' lines.
    click(&mut h, P2(-95.0, -95.0));
    click(&mut h, P2(8095.0, 6095.0));
    assert!(matches!(&h.state().tool, Tool::Dimension(_, refs) if refs.len() == 2 && refs.iter().all(|r| r.point.is_some())));
    // Below them: horizontal.
    click(&mut h, P2(4000.0, -1000.0));
    let dims = ids(&h, "dimension");
    assert_eq!(field(&h, dims[0], "values"), json!([8200.0]));
    assert_eq!(dimension(&h, dims[0]).orient, Some(bimcraft_core::model::Orient::Horizontal));
    // East of them: vertical.
    click(&mut h, P2(-95.0, -95.0));
    click(&mut h, P2(8095.0, 6095.0));
    click(&mut h, P2(8700.0, 3000.0));
    let dims = ids(&h, "dimension");
    assert_eq!(field(&h, dims[1], "values"), json!([6200.0]));
    // Space steps to Aligned, though the cursor is below.
    key(&mut h, Key::Space);
    let aligned = h.state().tool.clone();
    assert!(matches!(aligned, Tool::Dimension(DimMode::Aligned, _)), "{aligned:?}");
    click(&mut h, P2(-95.0, -95.0));
    click(&mut h, P2(8095.0, 6095.0));
    click(&mut h, P2(4000.0, -1000.0));
    let dims = ids(&h, "dimension");
    let v = field(&h, dims[2], "values")[0].as_f64().unwrap_or_default();
    assert!((v - 8200f64.hypot(6200.0)).abs() < 0.01, "{v}");
    // On to Horizontal, then Vertical.
    key(&mut h, Key::Space);
    assert_eq!(h.state().tool, Tool::Dimension(DimMode::Horizontal, Vec::new()));
    key(&mut h, Key::Space);
    assert_eq!(h.state().tool, Tool::Dimension(DimMode::Vertical, Vec::new()));
    click(&mut h, P2(-95.0, -95.0));
    click(&mut h, P2(8095.0, 6095.0));
    click(&mut h, P2(4000.0, -1000.0));
    let dims = ids(&h, "dimension");
    assert_eq!(field(&h, dims[3], "values"), json!([6200.0]));
}

#[test]
fn diameter_and_arc_length_dimensions_pick_what_is_round_then_where_they_go() {
    let script = format!(
        "{BOX}\ncolumn {{\"at\": [2000, 3000], \"type\": \"Round 300\"}}\nwall {{\"points\": [[8000, 6000], [14000, 6000]], \"arc\": -120}}"
    );
    let mut h = app(&script);
    press(&mut h, "Annotate");
    press(&mut h, "Diameter");
    click(&mut h, P2(2150.0, 3000.0));
    click(&mut h, P2(2600.0, 3600.0));
    let dims = ids(&h, "dimension");
    assert_eq!((dims.len(), field(&h, dims[0], "values")), (1, json!([300.0])));
    assert_eq!(field(&h, dims[0], "labels"), json!(["Ø 300"]));
    // What the panel has no room for, its list under its name has.
    press(&mut h, "Annotate");
    if h.query_by_label("Arc Length").is_none() {
        press(&mut h, "Dimension ▾");
    }
    press(&mut h, "Arc Length");
    // The top of the curved wall: it turns 120° clockwise, so bulges north.
    let wall = ids(&h, "wall").into_iter().max().unwrap_or_default();
    let mid = match h.state().session.model.elements.get(wall) {
        Some(Element::Wall(w)) => {
            let axis = bimcraft_core::walls::Axis::of(w);
            axis.at(axis.length() / 2.0, 0.0)
        }
        _ => P2(0.0, 0.0),
    };
    click(&mut h, mid);
    // Inside the arc: its line round the same centre, nearer it.
    click(&mut h, mid - P2(0.0, 800.0));
    let dims = ids(&h, "dimension");
    assert_eq!(dimension(&h, dims[1]).kind, DimKind::ArcLength);
    let v = field(&h, dims[1], "values")[0].as_f64().unwrap_or_default();
    let r = 3000.0 / 60f64.to_radians().sin();
    assert!((v - r * 120f64.to_radians()).abs() < 1.0, "{v}");
}

#[test]
fn edit_type_on_a_dimension_opens_dimension_type_properties_where_a_duplicate_is_made_and_the_dimension_put_on_it() {
    let script = format!("{BOX}\ndimension {{\"refs\": [[100, 3000], [7900, 3000]], \"at\": [4000, 3000]}}");
    let mut h = app(&script);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Edit Type");
    assert!(h.state().dimension_type_dialog.is_some());
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Dots");
    press(&mut h, "Create");
    assert!(h.state().dimension_type_dialog.as_ref().is_some_and(|d| d.error().is_none()));
    // A row far down the table: scrolled to, as a user would, before it is clicked.
    h.get_by_role_and_label(Role::CheckBox, "Center Marks").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Center Marks");
    press(&mut h, "OK");
    assert!(h.state().dimension_type_dialog.is_none(), "{}", h.state().status.text);
    let m = &h.state().session.model;
    assert!(!m.dimension_types["Dots"].centre_mark);
    assert_eq!(dimension(&h, id).type_name, "Dots", "OK puts the dimension on the type shown");
}

#[test]
fn a_dimension_type_s_places_are_fractions_of_an_inch_in_feet_and_inches() {
    let mut h = app(&format!(
        "{BOX}\n@a = detail_line {{\"view\": \"Level 1\", \"start\": [2000, 2000], \"end\": [2000, 4000]}}
         @b = detail_line {{\"view\": \"Level 1\", \"start\": [2071.5, 2000], \"end\": [2071.5, 4000]}}
         dimension {{\"refs\": [{{\"id\": \"@a\"}}, {{\"id\": \"@b\"}}], \"at\": [2000, 3000]}}"
    ));
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Edit Type");
    for (row, value) in [("Units Format", "Feet and inches"), ("Decimal Places", "1/8\"")] {
        h.get_by_role_and_label(Role::ComboBox, row).scroll_to_me();
        h.run();
        choose(&mut h, row, value);
    }
    press(&mut h, "OK");
    assert!(h.state().dimension_type_dialog.is_none(), "{}", h.state().status.text);
    let m = &h.state().session.model;
    let d = dimension(&h, id);
    assert_eq!(m.dimension_types[&d.type_name].decimals, Some(3));
    assert_eq!(m.dimension_labels(&d), ["0'-2 7/8\""], "71.5 mm, 2 13/16\" to a sixteenth");
}

#[test]
fn a_dimension_type_s_move_narrow_text_outside_holds_for_its_dimensions_but_one_that_differs() {
    let narrow = |x: i32| {
        format!(
            r#"
@a{x} = detail_line {{"start": [{x}, 1000], "end": [{x}, 2000]}}
@b{x} = detail_line {{"start": [{}, 1000], "end": [{}, 2000]}}
dimension {{"refs": [{{"id": "@a{x}.id"}}, {{"id": "@b{x}.id"}}], "at": [{x}, 2500]}}"#,
            x + 100,
            x + 100
        )
    };
    let mut h = app(&format!("{BOX}{}{}", narrow(1000), narrow(3000)));
    let all = ids(&h, "dimension");
    let outside = |h: &Harness<BimApp>| [all[0], all[1]].map(|id| h.state().session.model.text_outside(&dimension(h, id)));
    assert_eq!(outside(&h), [true, true]);
    h.state_mut().selection = vec![all[0]];
    h.run();
    press(&mut h, "Edit Type");
    // The type's own row, drawn after the dimension's in Properties behind it.
    let row = |h: &Harness<BimApp>, click: bool| {
        let rows: Vec<_> = h.get_all_by_role_and_label(Role::CheckBox, "Move Narrow Text Outside").collect();
        assert_eq!(rows.len(), 2);
        if click { rows[1].click() } else { rows[1].scroll_to_me() }
    };
    row(&h, false);
    h.run();
    row(&h, true);
    h.run();
    press(&mut h, "OK");
    assert_eq!(outside(&h), [false, false], "{}", h.state().status.text);
    pick(&mut h, Role::CheckBox, "Move Narrow Text Outside");
    assert_eq!(outside(&h), [true, false], "ticked in Properties, this one differs");
}

#[test]
fn arc_length_picks_an_arc_then_two_points_on_it_to_measure_between() {
    let on = |deg: f64| P2(3000.0 * deg.to_radians().cos(), 3000.0 * deg.to_radians().sin());
    let (a, b) = (on(30.0), on(60.0));
    let script = format!(
        "{BOX}\ndetail_line {{\"start\": [3000, 0], \"end\": [0, 3000], \"arc\": 90}}\ndetail_line {{\"start\": [0, 0], \"end\": [{}, {}]}}\ndetail_line {{\"start\": [0, 0], \"end\": [{}, {}]}}",
        a.0, a.1, b.0, b.1
    );
    let mut h = app(&script);
    press(&mut h, "Annotate");
    if h.query_by_label("Arc Length").is_none() {
        press(&mut h, "Dimension ▾");
    }
    press(&mut h, "Arc Length");
    click(&mut h, on(45.0));
    click(&mut h, a);
    click(&mut h, b);
    assert!(matches!(&h.state().tool, Tool::Round(DimKind::ArcLength, picked) if picked.len() == 3));
    click(&mut h, on(45.0) * 0.6);
    let dims = ids(&h, "dimension");
    let v = field(&h, dims[0], "values")[0].as_f64().unwrap_or_default();
    assert!((v - 3000.0 * std::f64::consts::PI / 6.0).abs() < 0.01, "{v}");
}

#[test]
fn a_double_click_on_a_dimension_s_number_opens_dimension_text_for_that_segment() {
    let script = format!(
        "{BOX}\ngrid {{\"start\": [2000, -2000], \"end\": [2000, 8000]}}\ndimension {{\"refs\": [[100, 3000], [2000, 3000], [7900, 3000]], \"at\": [4000, 3000]}}"
    );
    let mut h = app_at(&script, 0.05);
    let id = ids(&h, "dimension")[0];
    // On the line, over the second segment.
    double_click(&mut h, P2(5000.0, 3000.0));
    assert!(h.state().dimension_text_dialog.is_some());
    type_into(&mut h, "Below:", "CLEAR");
    press(&mut h, "OK");
    assert!(h.state().dimension_text_dialog.is_none(), "{}", h.state().status.text);
    match h.state().session.model.elements.get(id) {
        Some(Element::Dimension(d)) => assert_eq!((d.texts.len(), d.texts[0].segment, d.texts[0].below.as_str()), (1, 1, "CLEAR")),
        e => panic!("{e:?}"),
    }
}

#[test]
fn dragging_a_dimension_number_moves_it_and_a_far_one_draws_a_leader() {
    let script = format!("{BOX}\ndimension {{\"refs\": [[100, 3000], [7900, 3000]], \"at\": [4000, -1000]}}");
    let mut h = app_at(&script, 0.05);
    let id = ids(&h, "dimension")[0];
    let place = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        let d = dimension(h, id);
        bimcraft_core::render::dimension_text_places(m, &d).into_iter().next().expect("the number's place")
    };
    let start = place(&h).at;
    assert!(!place(&h).leader, "on its line it has no leader");
    // A drag from the number itself, before it is selected: it selects the dimension and moves its number.
    drag(&mut h, start, start + P2(0.0, 1500.0));
    let off = dimension(&h, id).text_offset(0).expect("the number moved");
    assert!(off[0].abs() < 1.0 && (off[1] - 1500.0).abs() < 20.0, "{off:?}");
    assert_eq!(h.state().selection, [id]);
    assert!(place(&h).leader, "a far number draws a leader");
    // Now selected, dragging its number widget moves it again.
    let at = place(&h).at;
    drag(&mut h, at, at + P2(500.0, 0.0));
    let off = dimension(&h, id).text_offset(0).expect("moved again");
    assert!((off[0] - 500.0).abs() < 20.0 && (off[1] - 1500.0).abs() < 20.0, "{off:?}");
}

/// The model point shown at `p` on the screen.
fn under(h: &Harness<BimApp>, p: egui::Pos2) -> P2 {
    let (o, unit) = (h.state().screen(P2(0.0, 0.0)), h.state().screen(P2(1000.0, 0.0)));
    let px = 1000.0 / f64::from(unit.x - o.x);
    P2(f64::from(p.x - o.x) * px, f64::from(o.y - p.y) * px)
}

#[test]
fn a_dragged_number_snaps_level_with_its_place_and_goes_back_to_it() {
    let script = format!("{BOX}\ndimension {{\"refs\": [[100, 3000], [7900, 3000]], \"at\": [4000, -1000]}}");
    let mut h = app_at(&script, 0.05);
    let id = ids(&h, "dimension")[0];
    let at = |h: &Harness<BimApp>| bimcraft_core::render::dimension_text_places(&h.state().session.model, &dimension(h, id))[0].at;
    let own = at(&h);
    // 100 mm is 5 px here: it stays in its row. The guide is there while it is held, not after.
    let (from, to) = (h.state().screen(own), h.state().screen(own + P2(1500.0, 100.0)));
    h.hover_at(from);
    h.run();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    h.hover_at(to);
    h.run();
    h.run();
    assert_eq!(h.state().canvas.dimension_text_drag.map(|d| d.guides()), Some(1));
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    let off = dimension(&h, id).text_offset(0).expect("moved");
    assert!((off[0] - 1500.0).abs() < 20.0 && off[1].abs() < 1e-6, "{off:?}");
    // By its grip, back to within reach of where it was: the dimension lays it again.
    let grip = h.get_by_label_contains("Move number").rect().center();
    let now = at(&h);
    let grip = under(&h, grip);
    drag(&mut h, grip, grip + (own - now) + P2(80.0, -60.0));
    assert_eq!(dimension(&h, id).text_offset(0), None);
    assert_eq!(at(&h), own);
    // Zoomed in, it still stands off the end of the number, which is drawn larger.
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().canvas.zoom(level, 4.0);
    h.state_mut().canvas.centre(level, own);
    h.run();
    h.run();
    let place = bimcraft_core::render::dimension_text_places(&h.state().session.model, &dimension(&h, id))[0];
    let off = under(&h, h.get_by_label_contains("Move number").rect().center()) - place.at;
    assert!(off.length() > place.size[0] / 2.0 && off.length() < place.size[0], "{off:?} off a number {} wide", place.size[0]);
    // A press on the grip alone moves nothing.
    let grip = h.get_by_label_contains("Move number").rect().center();
    let grip = under(&h, grip);
    click(&mut h, grip);
    assert_eq!((dimension(&h, id).text_offset(0), h.state().selection.clone()), (None, vec![id]));
}

#[test]
fn escape_lets_go_of_a_dragged_number_where_it_was() {
    let script = format!("{BOX}\ndimension {{\"refs\": [[100, 3000], [7900, 3000]], \"at\": [4000, -1000]}}");
    for by_grip in [false, true] {
        let mut h = app_at(&script, 0.05);
        let id = ids(&h, "dimension")[0];
        h.state_mut().selection = vec![id];
        h.run();
        let own = bimcraft_core::render::dimension_text_places(&h.state().session.model, &dimension(&h, id))[0].at;
        let from = if by_grip { h.get_by_label_contains("Move number").rect().center() } else { h.state().screen(own) };
        let to = from + vec2(60.0, -60.0);
        h.hover_at(from);
        h.run();
        h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run();
        h.hover_at(to);
        h.run();
        assert!(h.state().canvas.dimension_text_drag.is_some());
        key(&mut h, Key::Escape);
        assert!(h.state().canvas.dimension_text_drag.is_none());
        h.hover_at(to + vec2(20.0, 0.0));
        h.run();
        h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run();
        assert_eq!((dimension(&h, id).text_offset(0), h.state().selection.clone()), (None, vec![id]), "by its grip: {by_grip}");
    }
}

#[test]
fn a_number_s_grip_keeps_off_the_equality_control() {
    let script = format!(
        "{BOX}\ngrid {{\"start\": [2000, -2000], \"end\": [2000, 8000]}}\ndimension {{\"refs\": [[0, 3000], [2000, 3000], [8000, 3000]], \"at\": [4000, -1000]}}"
    );
    let mut h = app(&script);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    let eq = h.get_by_role_and_label(Role::CheckBox, "Equal").rect();
    // The long segment's number put so the end nearer its start comes over EQ.
    let place = bimcraft_core::render::dimension_text_places(&h.state().session.model, &dimension(&h, id))[1];
    let half = h.get_by_label_contains("Dimension 6000").rect().width() / 2.0;
    let want = under(&h, eq.center() + vec2(half + 8.0, 0.0)) - place.base;
    h.state_mut().run("dimension_text", json!({"id": id, "segment": 1, "offset": [want.0, want.1]}));
    h.run();
    h.run();
    let grip = h.get_by_label("Move number 6000").rect();
    assert!(!grip.intersects(eq), "{grip:?} over {eq:?}");
}

#[test]
fn a_number_has_its_grip_and_snaps_in_a_section_too() {
    let mut h = app(&format!("{BOX}\nsection {{\"name\": \"Across\", \"start\": [4000, -2000], \"end\": [4000, 8000]}}"));
    let view = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    // Up from Level 1 to Level 2, so the number reads up the page.
    h.state_mut().tool = Tool::Dimension(DimMode::Aligned, Vec::new());
    h.run();
    let top = h.state().session.model.levels()[1].1.elevation;
    for q in [P2(5000.0, 0.0), P2(5000.0, top), P2(9000.0, top / 2.0)] {
        click(&mut h, q);
    }
    key(&mut h, Key::Escape);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    h.run();
    let grip = h.get_by_label_contains("Move number").rect().center();
    let grip = under(&h, grip);
    let px = 1.0 / h.state().screen(P2(1.0, 0.0)).distance(h.state().screen(P2(0.0, 0.0)));
    drag(&mut h, grip, grip + P2(5.0 * f64::from(px), 60.0 * f64::from(px)));
    let off = dimension(&h, id).text_offset(0).expect("moved");
    assert!(off[1] > 40.0 * f64::from(px) && off[0].abs() < 1e-6, "{off:?}");
}

#[test]
fn a_selected_dimension_shows_padlocks_and_eq_which_lock_its_segments_and_make_them_equal() {
    let script = format!(
        "{BOX}\ngrid {{\"start\": [1000, -2000], \"end\": [1000, 8000]}}\ndimension {{\"refs\": [[0, 3000], [1000, 3000], [8000, 3000]], \"at\": [4000, -1000]}}"
    );
    let mut h = app(&script);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Lock segment 2");
    let dim = |h: &Harness<BimApp>| dimension(h, id);
    assert_eq!(dim(&h).locked.iter().map(|l| (l.segment, l.length)).collect::<Vec<_>>(), [(1, 7000.0)]);
    // Pressed again, it unlocks.
    press(&mut h, "Lock segment 2");
    assert!(dim(&h).locked.is_empty());
    // EQ: the grid goes to the middle of the walls.
    press(&mut h, "Equal");
    assert!(dim(&h).equal, "{}", h.state().status.text);
    assert_eq!(field(&h, id, "values"), json!([4000.0, 4000.0]));
}

/// Two walls running north, apart: the west one's centre at x = 0, the east one's at x = 2000; and a dimension between their
/// centre lines, south of them.
const TWO_WALLS: &str = r#"wall {"points": [[0, 0], [0, 4000]]}
wall {"points": [[2000, 0], [2000, 4000]]}
dimension {"refs": [[0, 2000], [2000, 2000]], "at": [1000, -1000]}"#;

#[test]
fn typing_3000_into_a_dimension_between_two_walls_moves_the_second_wall() {
    for own in [false, true] {
        let mut h = if own { bimcraft(TWO_WALLS) } else { app(TWO_WALLS) };
        let id = ids(&h, "dimension")[0];
        h.state_mut().selection = vec![id];
        h.run();
        h.get_by_label("Dimension 2000").click();
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(Event::Text("3000".into()));
        h.run();
        key(&mut h, Key::Enter);
        assert_eq!(field(&h, id, "values"), json!([3000.0]), "{}", h.state().status.text);
        let walls = ids(&h, "wall");
        assert_eq!((field(&h, walls[0], "start"), field(&h, walls[1], "start")), (json!([0.0, 0.0]), json!([3000.0, 0.0])));
        assert!(h.query_by_label("Dimension 3000").is_some(), "its number, typed again");
    }
}

#[test]
fn a_locked_segment_shows_its_lock_when_its_dimension_isnt_selected() {
    let mut h = app(TWO_WALLS);
    let id = ids(&h, "dimension")[0];
    assert!(h.query_by_label("Locked segment 1").is_none());
    h.state_mut().run("dimension_constraint", json!({"id": id, "locked": [0]}));
    h.run();
    assert!(h.state().selection.is_empty());
    assert!(h.query_by_label("Locked segment 1").is_some(), "shown, though nothing is selected");
    // A click on it unlocks the segment then, as Revit's padlock does.
    press(&mut h, "Locked segment 1");
    assert!(dimension(&h, id).locked.is_empty(), "{}", h.state().status.text);
}

#[test]
fn align_offers_a_padlock_that_keeps_the_lines_aligned_and_shows_until_a_click_unlocks_it() {
    let script = r#"wall {"points": [[0, 0], [0, 4000]]}
wall {"points": [[500, 6000], [500, 9000]]}"#;
    let mut h = app(script);
    let walls = ids(&h, "wall");
    shortcut(&mut h, "AL");
    // The first wall's centre line, then the second's: it moves onto it.
    click(&mut h, P2(0.0, 2000.0));
    click(&mut h, P2(500.0, 7500.0));
    assert_eq!(field(&h, walls[1], "start"), json!([0.0, 6000.0]), "{}", h.state().status.text);
    press(&mut h, "Lock alignment");
    let locks: Vec<Id> = ids(&h, "dimension");
    assert_eq!(locks.len(), 1, "{}", h.state().status.text);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(h.query_by_label("Unlock alignment").is_some(), "its lock, shown with the tool put down");
    // The first wall moved, by a command: the second follows.
    h.state_mut().run("move", json!({"ids": [walls[0]], "by": [300, 0]}));
    h.run();
    assert_eq!(field(&h, walls[1], "start"), json!([300.0, 6000.0]));
    // A click on the padlock unlocks it.
    press(&mut h, "Unlock alignment");
    assert!(ids(&h, "dimension").is_empty());
}

#[test]
fn aligned_dimensions_pick_structural_column_faces_and_centre_lines() {
    // Two columns 3000 x 3000, 5000 apart east and 2000 north: big enough to click a line away from its ends.
    let script = format!(
        "{BOX}\ntype {{\"category\": \"structuralcolumn\", \"name\": \"Big\", \"width\": 3000, \"depth\": 3000}}\n\
         structural_column {{\"at\": [3000, 3000], \"type\": \"Big\"}}\n\
         structural_column {{\"at\": [8000, 5000], \"type\": \"Big\"}}"
    );
    let mut h = app(&script);
    press(&mut h, "Annotate");
    press(&mut h, "Aligned");
    // Their east and west faces: 2000.
    click(&mut h, P2(4500.0, 3750.0));
    click(&mut h, P2(6500.0, 5750.0));
    click(&mut h, P2(5500.0, 4000.0));
    let dims = ids(&h, "dimension");
    assert_eq!((dims.len(), field(&h, dims[0], "values")), (1, json!([2000.0])));
    // Their across lines: 5000.
    click(&mut h, P2(3000.0, 3750.0));
    click(&mut h, P2(8000.0, 5750.0));
    click(&mut h, P2(5500.0, 4000.0));
    let dims = ids(&h, "dimension");
    assert_eq!((dims.len(), field(&h, dims[1], "values")), (2, json!([5000.0])));
    // Their centre lines along: 2000.
    click(&mut h, P2(3750.0, 3000.0));
    click(&mut h, P2(8750.0, 5000.0));
    click(&mut h, P2(5500.0, 4000.0));
    let dims = ids(&h, "dimension");
    assert_eq!((dims.len(), field(&h, dims[2], "values")), (3, json!([2000.0])));
}

#[test]
fn aligned_dimensions_pick_a_footings_faces() {
    // A pad 2000 deep and a strip 600 wide, seen under the plan's cut.
    let script = format!(
        "{BOX}\ntype {{\"category\": \"footing\", \"name\": \"Big\", \"width\": 3000, \"depth\": 2000}}\n\
         type {{\"category\": \"stripfooting\", \"name\": \"Strip\", \"width\": 600, \"depth\": 300}}\n\
         footing {{\"at\": [3000, 3000], \"type\": \"Big\"}}\n\
         strip_footing {{\"points\": [[6000, 1000], [6000, 5000]], \"type\": \"Strip\"}}"
    );
    let mut h = app(&script);
    press(&mut h, "Annotate");
    press(&mut h, "Aligned");
    click(&mut h, P2(2000.0, 4000.0));
    click(&mut h, P2(2000.0, 2000.0));
    click(&mut h, P2(800.0, 3000.0));
    let dims = ids(&h, "dimension");
    assert_eq!((dims.len(), field(&h, dims[0], "values")), (1, json!([2000.0])));
    click(&mut h, P2(5700.0, 2500.0));
    click(&mut h, P2(6300.0, 2500.0));
    click(&mut h, P2(7200.0, 2000.0));
    let dims = ids(&h, "dimension");
    assert_eq!((dims.len(), field(&h, dims[1], "values")), (2, json!([600.0])));
}

/// Three walls running north at `x`, and a dimension across their centre lines below them.
const THREE_WALLS: &str = r#"wall {"points": [[0, 0], [0, 4000]]}
wall {"points": [[2000, 0], [2000, 4000]]}
wall {"points": [[5000, 0], [5000, 4000]]}
dimension {"refs": [[0, 2000], [2000, 2000], [5000, 2000]], "at": [2500, -1000]}"#;

fn pick_dimension_tool(h: &mut Harness<BimApp>) {
    press(h, "Annotate");
    if h.query_by_label("Linear").is_none() {
        press(h, "Dimension ▾");
    }
    press(h, "Linear");
}

#[test]
fn clicking_a_picked_reference_takes_it_out() {
    let mut h = app(THREE_WALLS);
    pick_dimension_tool(&mut h);
    click(&mut h, P2(0.0, 2000.0));
    click(&mut h, P2(2000.0, 2000.0));
    click(&mut h, P2(5000.0, 2000.0));
    assert!(matches!(&h.state().tool, Tool::Dimension(_, refs) if refs.len() == 3));
    // The third again goes, and the two left make the dimension.
    click(&mut h, P2(5000.0, 2000.0));
    assert!(matches!(&h.state().tool, Tool::Dimension(_, refs) if refs.len() == 2), "{:?}", h.state().tool);
    click(&mut h, P2(1000.0, -1000.0));
    let dims = ids(&h, "dimension");
    assert_eq!(dims.len(), 2, "the script's and the one made");
    assert_eq!(dimension(&h, dims[1]).refs.len(), 2);
}

#[test]
fn backspace_takes_out_the_last_reference() {
    let mut h = app(THREE_WALLS);
    pick_dimension_tool(&mut h);
    click(&mut h, P2(0.0, 2000.0));
    click(&mut h, P2(2000.0, 2000.0));
    click(&mut h, P2(5000.0, 2000.0));
    key(&mut h, Key::Backspace);
    assert!(matches!(&h.state().tool, Tool::Dimension(_, refs) if refs.len() == 2), "{:?}", h.state().tool);
    click(&mut h, P2(1000.0, -1000.0));
    assert_eq!(ids(&h, "dimension").len(), 2);
}

#[test]
fn esc_clears_the_whole_chain() {
    let mut h = app(THREE_WALLS);
    pick_dimension_tool(&mut h);
    click(&mut h, P2(0.0, 2000.0));
    click(&mut h, P2(2000.0, 2000.0));
    key(&mut h, Key::Escape);
    assert!(matches!(&h.state().tool, Tool::Dimension(_, refs) if refs.is_empty()), "{:?}", h.state().tool);
}

/// The dimension of `TWO_WALLS`, selected.
fn two_walls_selected() -> (Harness<'static, BimApp>, Id) {
    let mut h = app(TWO_WALLS);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    (h, id)
}

#[test]
fn selecting_a_wall_highlights_its_dimension_and_enter_moves_it() {
    let mut h = app(TWO_WALLS);
    let walls = ids(&h, "wall");
    // The west wall, whose number of the dimension across is highlighted.
    click(&mut h, P2(0.0, 2000.0));
    assert_eq!(h.state().selection, vec![walls[0]]);
    h.get_by_label("Dimension 2000").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("3000".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, walls[0], "start"), json!([-1000.0, 0.0]), "{}", h.state().status.text);
    assert_eq!(field(&h, walls[1], "start"), json!([2000.0, 0.0]), "the second wall stayed");
    assert_eq!(h.state().selection, vec![walls[0]], "the selection stays on the element");
}

#[test]
fn selecting_a_dimension_does_not_highlight_its_numbers() {
    let (mut h, id) = two_walls_selected();
    // Numbers show as ever for a selected dimension, and typing one works.
    assert!(h.query_by_label("Dimension 2000").is_some());
    h.get_by_label("Dimension 2000").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("3000".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, id, "values"), json!([3000.0]), "{}", h.state().status.text);
    let walls = ids(&h, "wall");
    assert_eq!((field(&h, walls[0], "start"), field(&h, walls[1], "start")), (json!([0.0, 0.0]), json!([3000.0, 0.0])));
}

#[test]
fn pressing_eq_on_a_wall_chain_moves_inner_walls_and_keeps_ends() {
    let mut h = app(THREE_WALLS);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Equal");
    assert!(dimension(&h, id).equal, "{}", h.state().status.text);
    let walls = ids(&h, "wall");
    assert_eq!((field(&h, walls[0], "start")[0].as_f64(), field(&h, walls[2], "start")[0].as_f64()), (Some(0.0), Some(5000.0)));
    assert_eq!(field(&h, walls[1], "start")[0].as_f64(), Some(2500.0));
    assert_eq!(field(&h, id, "values"), json!([2500.0, 2500.0]));
}

#[test]
fn typing_a_value_on_an_equal_chain_updates_every_number() {
    let mut h = app(THREE_WALLS);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Equal");
    let first = h.get_all_by_label("Dimension EQ").next().map(|n| n.rect().center()).unwrap();
    click_at(&mut h, first);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("4000".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, id, "values"), json!([4000.0, 4000.0]), "{}", h.state().status.text);
    let walls = ids(&h, "wall");
    assert_eq!(field(&h, walls[0], "start")[0].as_f64(), Some(0.0));
    assert_eq!(field(&h, walls[2], "start")[0].as_f64(), Some(8000.0));
}

#[test]
fn text_icon_under_the_number_opens_the_text_dialog() {
    let (mut h, id) = two_walls_selected();
    let before = dimension(&h, id);
    press(&mut h, "Dimension text");
    assert!(h.state().dimension_text_dialog.is_some());
    press(&mut h, "Cancel");
    assert!(h.state().dimension_text_dialog.is_none());
    assert_eq!(dimension(&h, id), before, "cancelling changes nothing");
}

#[test]
fn clearing_replace_restores_the_true_number() {
    let (mut h, id) = two_walls_selected();
    press(&mut h, "Dimension text");
    type_into(&mut h, "Replace With Text:", "X");
    press(&mut h, "OK");
    assert_eq!(field(&h, id, "labels"), json!(["X"]), "{}", h.state().status.text);
    press(&mut h, "Dimension text");
    h.get_by_label("Replace With Text:").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run();
    press(&mut h, "OK");
    assert_eq!(field(&h, id, "labels"), json!(["2000"]), "{}", h.state().status.text);
}

#[test]
fn edit_dimension_references_from_the_context_menu() {
    let mut h = app(THREE_WALLS);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    h.state_mut().start_dimension_refs_edit();
    h.run();
    assert!(h.state().dimension_refs_edit.is_some());
    // The west wall's reference goes; Enter confirms.
    click(&mut h, P2(0.0, 2000.0));
    key(&mut h, Key::Enter);
    assert!(h.state().dimension_refs_edit.is_none(), "{}", h.state().status.text);
    let dim = dimension(&h, id);
    assert_eq!(dim.refs.len(), 2);
    assert_eq!(field(&h, id, "values"), json!([3000.0]), "{}", h.state().status.text);
}

#[test]
fn esc_leaves_an_edited_dimension_as_it_was() {
    let mut h = app(THREE_WALLS);
    let id = ids(&h, "dimension")[0];
    let before = dimension(&h, id);
    h.state_mut().selection = vec![id];
    h.run();
    h.state_mut().start_dimension_refs_edit();
    h.run();
    click(&mut h, P2(0.0, 2000.0));
    key(&mut h, Key::Escape);
    assert!(h.state().dimension_refs_edit.is_none());
    assert_eq!(dimension(&h, id), before);
}

#[test]
fn clicking_eq_with_the_pointer_keeps_the_dimension_selected_and_evens_the_chain() {
    let mut h = app(THREE_WALLS);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    let at = h.get_by_label("Equal").rect().center();
    click_at(&mut h, at);
    assert_eq!(h.state().selection, vec![id], "the dimension stays selected, so the click is the button's");
    assert!(dimension(&h, id).equal, "{}", h.state().status.text);
    let walls = ids(&h, "wall");
    assert_eq!(field(&h, walls[1], "start")[0].as_f64(), Some(2500.0));
    assert_eq!(field(&h, id, "values"), json!([2500.0, 2500.0]));
}

#[test]
fn esc_cancels_a_typed_value_and_keeps_the_selection() {
    let mut h = app(TWO_WALLS);
    let walls = ids(&h, "wall");
    let id = ids(&h, "dimension")[0];
    click(&mut h, P2(0.0, 2000.0));
    h.get_by_label("Dimension 2000").click();
    h.run();
    h.event(Event::Text("3000".into()));
    h.run();
    key(&mut h, Key::Escape);
    assert_eq!(h.state().selection, vec![walls[0]], "the element stays selected");
    assert_eq!(field(&h, id, "values"), json!([2000.0]), "nothing changed");
    assert_eq!(field(&h, walls[0], "start"), json!([0.0, 0.0]));
}

#[test]
fn the_temporary_wall_dimension_has_a_button_that_makes_it_permanent() {
    let mut h = app(r#"wall {"points": [[0, 0], [4000, 0]]}"#);
    click(&mut h, P2(2000.0, 0.0));
    assert!(h.query_by_label("Make Dimension Permanent").is_some(), "the button is under the temporary number");
    press(&mut h, "Make Dimension Permanent");
    let dims = ids(&h, "dimension");
    assert_eq!(dims.len(), 1, "{}", h.state().status.text);
    assert_eq!(dimension(&h, dims[0]).refs.len(), 2);
    assert_eq!(field(&h, dims[0], "values"), json!([4000.0]));
}

#[test]
fn typing_a_temporary_wall_dimension_moves_both_joined_ends_evenly() {
    let script = r#"wall {"points": [[0, 0], [4000, 0]]}
wall {"points": [[0, 0], [0, 3000]]}
wall {"points": [[4000, 0], [4000, 3000]]}"#;
    let mut h = app(script);
    let walls = ids(&h, "wall");
    click(&mut h, P2(2000.0, 0.0));
    h.get_by_label("Temporary dimension 3800").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("5800".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, walls[0], "start"), json!([-1000.0, 0.0]), "{}", h.state().status.text);
    assert_eq!(field(&h, walls[0], "end"), json!([5000.0, 0.0]));
}

#[test]
fn tab_picks_a_dimension_segment_and_delete_takes_it_out() {
    let mut h = app(THREE_WALLS);
    let id = ids(&h, "dimension")[0];
    // Over the first segment, Tab highlights it; a click selects it.
    h.hover_at(h.state().screen(P2(1000.0, -1000.0)));
    h.run();
    key(&mut h, Key::Tab);
    assert!(h.state().dimension_segment_hover.is_some(), "Tab picked the segment under the cursor");
    click(&mut h, P2(1000.0, -1000.0));
    assert_eq!(h.state().dimension_segment, Some((id, 0)));
    // Delete takes the segment out: the chain measures across where it was.
    key(&mut h, Key::Delete);
    assert_eq!(dimension(&h, id).refs.len(), 2, "{}", h.state().status.text);
    assert_eq!(field(&h, id, "values"), json!([3000.0]), "the neighbour keeps its own references");
}

/// Shift+Tab is a wall line's step only while a chain is drawn; in Modify it is Tab, as it was.
#[test]
fn shift_tab_picks_a_dimension_segment_as_tab_does() {
    let mut h = app(THREE_WALLS);
    h.hover_at(h.state().screen(P2(1000.0, -1000.0)));
    h.run();
    shift_key(&mut h, Key::Tab);
    assert!(h.state().dimension_segment_hover.is_some(), "Shift+Tab picked the segment under the cursor");
}

#[test]
fn an_equal_chain_prints_eq_and_shows_its_eq_control_over_it() {
    let mut h = app(THREE_WALLS);
    let id = ids(&h, "dimension")[0];
    h.state_mut().run("dimension_constraint", json!({"id": id, "equal": true}));
    h.run();
    // Its segments print its type's Equality Text, as every drawing of it does.
    assert_eq!(field(&h, id, "labels"), json!(["EQ", "EQ"]));
    // Over an equal chain, EQ shows above its middle; away from it, with nothing selected, it goes.
    h.hover_at(h.state().screen(P2(2500.0, -1000.0)));
    h.run();
    h.run();
    assert!(h.query_by_label("Equal").is_some(), "EQ shows while the equal chain is hovered");
    h.hover_at(h.state().screen(P2(2500.0, 2000.0)));
    h.run();
    h.run();
    assert!(h.query_by_label("Equal").is_none(), "EQ goes when the pointer leaves, nothing selected");
    // Selected, it stays over the chain: struck through when the chain isn't equal, and a click turns it on.
    h.state_mut().selection = vec![id];
    h.run();
    h.state_mut().run("dimension_constraint", json!({"id": id, "equal": false}));
    h.run();
    assert!(h.query_by_label("Equal").is_some(), "a selected dimension shows its EQ even when it isn't equal");
    h.get_by_label("Equal").click();
    h.run();
    assert!(dimension(&h, id).equal, "{}", h.state().status.text);
    assert_eq!(h.state().selection, vec![id], "clicking EQ keeps the dimension selected");
    // A click on the equal one turns it off.
    h.get_by_label("Equal").click();
    h.run();
    assert!(!dimension(&h, id).equal);
}

#[test]
fn a_permanent_dimension_at_a_joined_end_measures_to_the_perpendicular_wall() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    // The south wall, both of whose ends are joined to the west and east walls.
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Make Dimension Permanent");
    let d = ids(&h, "dimension")[0];
    let mut refs: Vec<Id> = dimension(&h, d).refs.iter().filter_map(|r| h.state().session.model.elements.id(r.id)).collect();
    refs.sort();
    let mut sides = vec![walls[1], walls[3]];
    sides.sort();
    assert_eq!(refs, sides, "the dimension measures to the perpendicular walls");
    assert_eq!(field(&h, d, "values"), json!([7800.0]), "between their faces, 200 thick");
    // Changing it moves the whole east wall, which stays square, and the west wall stays put.
    h.state_mut().run("dimension_value", json!({"id": d, "value": 8800}));
    h.run();
    assert_eq!(field(&h, walls[1], "start"), json!([9000.0, 0.0]), "{}", h.state().status.text);
    assert_eq!(field(&h, walls[1], "end"), json!([9000.0, 6000.0]), "the whole wall moved and stays square");
    assert_eq!(field(&h, walls[3], "start"), json!([0.0, 6000.0]), "the west wall stayed");
    assert_eq!(field(&h, d, "values"), json!([8800.0]));
}

#[test]
fn deleting_an_inner_segment_leaves_two_chains_on_their_own_references() {
    let script = r#"wall {"points": [[0, 0], [0, 4000]]}
wall {"points": [[2000, 0], [2000, 4000]]}
wall {"points": [[5000, 0], [5000, 4000]]}
wall {"points": [[9000, 0], [9000, 4000]]}
dimension {"refs": [[0, 2000], [2000, 2000], [5000, 2000], [9000, 2000]], "at": [4500, -1000]}"#;
    let mut h = app(script);
    let id = ids(&h, "dimension")[0];
    // The segment between the second and third walls goes; the chains either side keep their references.
    h.state_mut().run("dimension_segment", json!({"id": id, "segment": 1}));
    h.run();
    assert_eq!(field(&h, id, "values"), json!([2000.0]));
    let made: Vec<Id> = ids(&h, "dimension").into_iter().filter(|d| *d != id).collect();
    assert_eq!(made.len(), 1, "the right chain is a dimension of its own");
    assert_eq!(field(&h, made[0], "values"), json!([4000.0]));
}

#[test]
fn the_modify_tab_edits_a_selected_dimensions_references() {
    let mut h = app(THREE_WALLS);
    let id = ids(&h, "dimension")[0];
    // A click on its line selects the dimension and brings the Modify tab up.
    click(&mut h, P2(2500.0, -1000.0));
    assert_eq!(h.state().selection, vec![id]);
    assert!(h.query_by_label("Edit Dimension References").is_some(), "the Modify tab offers it");
    press(&mut h, "Edit Dimension References");
    assert!(h.state().dimension_refs_edit.is_some());
    // A click on a wall already measured to takes its reference out; Enter confirms.
    click(&mut h, P2(0.0, 2000.0));
    assert_eq!(h.state().dimension_refs_edit.as_ref().map(|e| e.refs.len()), Some(2));
    key(&mut h, Key::Enter);
    assert!(h.state().dimension_refs_edit.is_none(), "{}", h.state().status.text);
    assert_eq!(dimension(&h, id).refs.len(), 2);
}

#[test]
fn a_click_in_the_open_leaves_the_edit_and_does_not_move_the_line() {
    let mut h = app(THREE_WALLS);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    h.state_mut().start_dimension_refs_edit();
    h.run();
    let before = dimension(&h, id);
    click(&mut h, P2(2500.0, 2000.0));
    assert!(h.state().dimension_refs_edit.is_none(), "a click in the open leaves the mode: {}", h.state().status.text);
    assert_eq!(dimension(&h, id).at, before.at, "it leaves the line where it is");
}

#[test]
fn dragging_a_dimension_moves_it_only_square_to_its_line() {
    let mut h = app(THREE_WALLS);
    let id = ids(&h, "dimension")[0];
    click(&mut h, P2(2500.0, -1000.0));
    assert_eq!(h.state().selection, vec![id]);
    let before = dimension(&h, id).at;
    let a = h.state().screen(P2(2500.0, -1000.0));
    let b = h.state().screen(P2(3500.0, -2000.0));
    flick(&mut h, a, b, Modifiers::NONE);
    let after = dimension(&h, id).at;
    assert!((after.0 - before.0).abs() < 0.01, "no sideways movement: {before:?} to {after:?}");
    assert!((after.1 - before.1).abs() > 1.0, "it moved square to its line: {before:?} to {after:?}");
}

#[test]
fn a_second_face_of_a_bound_wall_is_added_not_taken_out() {
    let mut h = app(TWO_WALLS);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    h.state_mut().start_dimension_refs_edit();
    h.run();
    // The west wall's left face joins its centre line: three references, none of them dropped.
    click(&mut h, P2(-95.0, 2000.0));
    assert_eq!(h.state().dimension_refs_edit.as_ref().map(|e| e.refs.len()), Some(3));
}

#[test]
fn a_free_wall_makes_a_dimension_to_its_own_ends_not_to_a_wall_nearby() {
    // The vertical wall is near the horizontal one's free end, but not joined to it: its end is a metre away.
    let script = r#"wall {"points": [[0, 0], [4000, 0]]}
wall {"points": [[4000, 1000], [4000, 5000]]}"#;
    let mut h = app(script);
    let walls = ids(&h, "wall");
    click(&mut h, P2(2000.0, 0.0));
    press(&mut h, "Make Dimension Permanent");
    let d = ids(&h, "dimension")[0];
    let refs = dimension(&h, d).refs;
    assert!(
        refs.iter().filter_map(|r| h.state().session.model.elements.id(r.id)).all(|id| id == walls[0]),
        "the dimension measures to the wall's own ends"
    );
    assert_eq!(refs.len(), 2);
}

#[test]
fn the_aligned_dimension_takes_a_components_centre_lines_where_it_is_clicked() {
    // Issue 537: a component is dimensioned by its family's reference planes, as Revit dimensions a family instance.
    let family = r#"family {"name": "Box", "types": {"A": {}}, "forms": [{"profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "to": 100}]}"#;
    let script = format!(
        "{BOX}\n{family}\ncomponent {{\"family\": \"Box\", \"type\": \"A\", \"at\": [1000, 1000]}}\ncomponent {{\"family\": \"Box\", \"type\": \"A\", \"at\": [3000, 1500]}}"
    );
    let mut h = app(&script);
    let boxes = ids(&h, "component");
    press(&mut h, "Annotate");
    press(&mut h, "Aligned");
    // On each box, by its line across it: Center (Left/Right), through its middle.
    click(&mut h, P2(1000.0, 1050.0));
    click(&mut h, P2(3000.0, 1550.0));
    click(&mut h, P2(2000.0, 3000.0));
    let dims = ids(&h, "dimension");
    assert_eq!(dims.len(), 1);
    let d = dimension(&h, dims[0]);
    let model = &h.state().session.model;
    assert_eq!(d.refs.iter().filter_map(|r| model.elements.id(r.id)).collect::<Vec<_>>(), boxes);
    assert!(d.refs.iter().all(|r| r.face == bimcraft_core::model::Face::Across), "{:?}", d.refs);
    assert_eq!(field(&h, dims[0], "values"), json!([2000.0]));
}
#[test]
fn dragging_a_dimension_witness_rebinds_it_to_a_wall_midpoint() {
    let mut h = app(r#"@w = wall {"points": [[0, 0], [4000, 0]]}
dimension {"refs": [{"id": "@w.ids.0", "point": "start"}, {"id": "@w.ids.0", "point": "end"}], "kind": "linear", "orient": "horizontal", "at": [2000, -800]}"#);
    let id = ids(&h, "dimension")[0];
    let before = dimension(&h, id);
    h.state_mut().selection = vec![id];
    h.run();
    let from = h.state().screen(P2(4000.0, -800.0));
    let to = h.state().screen(P2(2000.0, 0.0));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    assert_eq!(field(&h, id, "values"), json!([2000.0]), "{}", h.state().status.text);
    assert_eq!(dimension(&h, id).at, before.at);
    assert_eq!(field(&h, id, "refs")[1]["point"], "midpoint");
    let model = serde_json::to_string(&*h.state().session.model).unwrap();
    let (opened, omitted) = bimcraft_core::model::Model::read(&model).unwrap();
    assert!(omitted.is_empty());
    assert_eq!(opened.elements.get(id), Some(&Element::Dimension(dimension(&h, id))));
    let wall = ids(&h, "wall")[0];
    h.state_mut().run("move", json!({"ids":[wall], "by":[1000, 0], "end":"end"})).unwrap();
    assert_eq!(field(&h, id, "values"), json!([2500.0]));
    h.state_mut().run("undo", json!({}));
    h.state_mut().run("undo", json!({}));
    assert_eq!(dimension(&h, id), before);
}

#[test]
fn dragging_a_dimension_witness_picks_a_wall_face_and_ignores_empty_space() {
    let mut h = app(r#"@w = wall {"points": [[0, 0], [4000, 0]]}
wall {"points": [[3000, 1000], [3000, 5000]]}
dimension {"refs": [{"id": "@w.ids.0", "point": "start"}, {"id": "@w.ids.0", "point": "end"}], "kind": "linear", "orient": "horizontal", "at": [2000, -800]}"#);
    h.state_mut().dim_prefer = bimcraft_core::dims::Prefer::WallFaces;
    let id = ids(&h, "dimension")[0];
    let before = dimension(&h, id);
    let wall = ids(&h, "wall")[1];
    let m = &h.state().session.model;
    let reference = bimcraft_core::model::Reference::line(m.guid(wall), bimcraft_core::model::Face::Left);
    let (a, _) = m.reference_line(&reference).unwrap();
    h.state_mut().selection = vec![id];
    h.run();
    let from = h.state().screen(P2(4000.0, -800.0));
    let blank = h.state().screen(P2(2000.0, 1500.0));
    drag_screen(&mut h, from, blank, PointerButton::Primary);
    assert_eq!(dimension(&h, id), before);
    let to = h.state().screen(P2(a.0, 2000.0));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    assert_eq!(dimension(&h, id).refs, [before.refs[0], reference], "{}", h.state().status.text);
    assert_eq!(dimension(&h, id).at, before.at);
    assert_eq!(field(&h, id, "values"), json!([a.0]));
}

/// A drag over a wall takes the line Prefer names, a core face among them, though another lies right under the pointer.
#[test]
fn dragging_a_dimension_witness_reaches_a_walls_core_faces_as_prefer_says() {
    let mut h = app(
        r#"type {"category": "wall", "name": "Studs", "layers": [{"function": "finish", "thickness": 200}, {"function": "structure", "thickness": 300}, {"function": "finish", "thickness": 100}]}
@w = wall {"points": [[0, 0], [4000, 0]]}
wall {"points": [[3000, 1000], [3000, 5000]], "type": "Studs"}
dimension {"refs": [{"id": "@w.ids.0", "point": "start"}, {"id": "@w.ids.0", "point": "end"}], "kind": "linear", "orient": "horizontal", "at": [2000, -800]}"#,
    );
    let id = ids(&h, "dimension")[0];
    let wall = ids(&h, "wall")[1];
    let line = |h: &Harness<BimApp>, face| {
        let m = &h.state().session.model;
        m.reference_line(&bimcraft_core::model::Reference::line(m.guid(wall), face)).unwrap().0
    };
    use bimcraft_core::model::Face;
    h.state_mut().selection = vec![id];
    h.state_mut().dim_prefer = bimcraft_core::dims::Prefer::CoreFaces;
    h.run();
    let from = h.state().screen(P2(4000.0, -800.0));
    // Between the exterior face and the core's: nearer the core's.
    let (core, left) = (line(&h, Face::CoreLeft), line(&h, Face::Left));
    let to = h.state().screen(P2(core.0 + (left.0 - core.0) * 0.4, 2000.0));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    assert_eq!(dimension(&h, id).refs[1].face, Face::CoreLeft, "{}", h.state().status.text);
    assert_eq!(field(&h, id, "values"), json!([core.0]));
    // On its exterior face, once Prefer says so.
    h.state_mut().dim_prefer = bimcraft_core::dims::Prefer::WallFaces;
    let (from, to) = (h.state().screen(P2(core.0, -800.0)), h.state().screen(P2(left.0, 2000.0)));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    assert_eq!(dimension(&h, id).refs[1].face, Face::Left, "{}", h.state().status.text);
}

/// A locked dimension and one that belongs to a detail group show no grips: a drag from one's end retargets nothing.
#[test]
fn a_locked_or_grouped_dimension_is_not_retargeted_by_a_drag() {
    let script = r#"wall {"points": [[1000, 0], [3000, 0]]}
@a = detail_line {"start": [0, -300], "end": [0, 300]}
@b = detail_line {"start": [4000, -300], "end": [4000, 300]}
@d = dimension {"refs": [{"id": "@a.id"}, {"id": "@b.id"}], "at": [2000, -800]}"#;
    let locked = r#"dimension_constraint {"id": "@d.id", "locked": [0]}"#;
    for (last, free) in [("", true), (locked, false), (r#"create_group {"ids": ["@a.id", "@b.id", "@d.id"]}"#, false)] {
        let mut h = app(&format!("{script}\n{last}"));
        let id = ids(&h, "dimension")[0];
        let before = dimension(&h, id);
        h.state_mut().selection = vec![id];
        h.run();
        let (from, to) = (h.state().screen(P2(4000.0, -800.0)), h.state().screen(P2(2000.0, 0.0)));
        drag_screen(&mut h, from, to, PointerButton::Primary);
        assert_eq!(dimension(&h, id).refs != before.refs, free, "{last}: {}", h.state().status.text);
    }
}

/// The sample house's outside wall (brick 100, insulation 50, blocks 140, plaster 10), running east, between two others; its
/// exterior face at y 150, its core from y 0 down to -140, its interior face at y -150. A dimension from its interior face to
/// the wall south of it, along x = 1000.
const OUTSIDE_WALL: &str = r#"@s = wall {"points": [[0, 0], [10000, 0]], "type": "Exterior - 300mm"}
@n = wall {"points": [[0, -4000], [10000, -4000]]}
wall {"points": [[0, 4000], [10000, 4000]]}
dimension {"refs": [{"id": "@s.ids.0", "face": "right"}, {"id": "@s.ids.0", "face": "left"}, {"id": "@n.ids.0"}], "at": [1000, -2000]}"#;

/// The plan zoomed until the outside wall is `px` pixels thick; the scale, in pixels to a millimetre.
fn wall_across(h: &mut Harness<BimApp>, px: f64) -> f64 {
    let level = h.state().session.model.levels()[0].0;
    let scale = h.state().canvas.view(level).unwrap().scale;
    h.state_mut().canvas.zoom(level, px / 300.0 / scale);
    h.run();
    px / 300.0
}

#[test]
fn a_dimension_takes_the_line_prefer_names_wherever_the_wall_is_clicked() {
    use bimcraft_core::dims::Prefer;
    use bimcraft_core::model::Face;
    for (prefer, faces) in [
        (Prefer::CoreFaces, vec![Face::CoreLeft, Face::CoreRight]),
        (Prefer::WallFaces, vec![Face::Left, Face::Right]),
        (Prefer::WallCentrelines, vec![Face::Centre]),
    ] {
        let mut h = app(OUTSIDE_WALL);
        h.state_mut().dim_prefer = prefer;
        for px in [20.0, 40.0] {
            let scale = wall_across(&mut h, px);
            let mut off = -px / 2.0;
            while off <= px / 2.0 {
                h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
                h.run();
                click(&mut h, P2(5000.0, off / scale));
                let Tool::Dimension(_, refs) = &h.state().tool else { panic!("the tool stays on") };
                assert!(matches!(refs.as_slice(), [r] if faces.contains(&r.face)), "{prefer:?}, {px} px, {off} px off: {refs:?}");
                off += 1.0;
            }
        }
    }
}

/// Edit Dimension References on the outside wall's dimension.
fn editing_references() -> (Harness<'static, BimApp>, Id) {
    let mut h = app(OUTSIDE_WALL);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    h.state_mut().start_dimension_refs_edit();
    h.run();
    (h, id)
}

fn edited_faces(h: &Harness<BimApp>) -> Vec<bimcraft_core::model::Face> {
    h.state().dimension_refs_edit.as_ref().expect("still editing").refs.iter().map(|r| r.face).collect()
}

#[test]
fn a_face_already_measured_to_lights_up_and_a_click_near_it_takes_it_out() {
    use bimcraft_core::model::Face;
    // Within a pixel or three of the face, on either side; 40 px across, the core's face is a pixel and a third from it.
    for off in [-3.0, -2.0, -1.0, 0.0] {
        let (mut h, _) = editing_references();
        let scale = wall_across(&mut h, 40.0);
        let p = P2(5000.0, -150.0 + off / scale);
        hover(&mut h, p);
        assert_eq!(h.state().dimension_reference_preview.map(|r| r.face), Some(Face::Right), "lit {off} px off");
        click(&mut h, p);
        assert_eq!(edited_faces(&h), [Face::Left, Face::Centre], "{off} px off");
        // Clicked again there it comes back as what Prefer names: the core's face.
        click(&mut h, p);
        assert_eq!(edited_faces(&h), [Face::Left, Face::Centre, Face::CoreRight], "{off} px off");
    }
}

#[test]
fn tab_reaches_a_face_the_dimension_has_and_a_click_takes_it_out() {
    use bimcraft_core::model::Face;
    let (mut h, _) = editing_references();
    // In the middle of the core, far from every face.
    hover(&mut h, P2(5000.0, -60.0));
    let wanted = |h: &Harness<BimApp>| h.state().dimension_reference_hover.is_some_and(|(_, r)| r.face == Face::Right);
    for _ in 0..8 {
        if !wanted(&h) {
            key(&mut h, Key::Tab);
        }
    }
    assert!(wanted(&h), "{:?}", h.state().dimension_reference_hover);
    click(&mut h, P2(5000.0, -60.0));
    assert_eq!(edited_faces(&h), [Face::Left, Face::Centre]);
}

/// Where the witness line of the dimension's reference `i` meets its line, and where it starts.
fn witness_line(h: &Harness<BimApp>, id: Id, i: usize) -> (P2, P2) {
    let d = dimension(h, id);
    let of = d.refs[i];
    let lines = bimcraft_core::render::witness_lines(&h.state().session.model, &d);
    let w = lines.into_iter().find(|w| w.of == of).unwrap();
    (w.tick, w.end.expect("it has a start of its own"))
}

/// Lines square to the dimension line, clear of it: two detail lines, dimensioned from below.
const TWO_LINES: &str = r#"@a = detail_line {"start": [0, 0], "end": [0, 3000]}
@b = detail_line {"start": [4000, 0], "end": [4000, 3000]}
wall {"points": [[6000, 0], [6000, 3000]], "type": "Exterior - 300mm"}
dimension {"refs": [{"id": "@a.id"}, {"id": "@b.id"}], "at": [2000, -1500]}"#;

/// Three of them in one string.
const THREE_LINES: &str = r#"@a = detail_line {"start": [0, 0], "end": [0, 3000]}
@b = detail_line {"start": [4000, 0], "end": [4000, 3000]}
@c = detail_line {"start": [9000, 0], "end": [9000, 3000]}
dimension {"refs": [{"id": "@a.id"}, {"id": "@b.id"}, {"id": "@c.id"}], "at": [2000, -1500]}"#;

#[test]
fn the_grip_at_a_witness_lines_start_sets_its_gap_and_nothing_else() {
    let mut h = app(TWO_LINES);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    let before = dimension(&h, id);
    let (tick, start) = witness_line(&h, id, 1);
    assert!((tick.0 - 4000.0).abs() < 1e-6 && (tick.1 + 1500.0).abs() < 1e-6, "{tick:?}");
    // Down to 700 mm off the line it measures, whichever way the pointer strays aside.
    let (from, to) = (h.state().screen(start), h.state().screen(P2(4300.0, -700.0)));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    let after = dimension(&h, id);
    assert_eq!((&after.refs, after.at), (&before.refs, before.at));
    assert!((after.gap(&after.refs[1]).unwrap() - 700.0).abs() < 20.0, "{:?} {}", after.gaps, h.state().status.text);
    assert_eq!(after.gap(&after.refs[0]), None, "the other keeps its type's");
    assert!((witness_line(&h, id, 1).1.1 + 700.0).abs() < 20.0);
    // Past the dimension line it stops there; one step to undo.
    let (from, to) = (h.state().screen(witness_line(&h, id, 1).1), h.state().screen(P2(4000.0, -2500.0)));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    assert_eq!(dimension(&h, id).gaps[0].gap, 1500.0);
    h.state_mut().run("undo", json!({}));
    assert_eq!(dimension(&h, id), after);
}

#[test]
fn tab_steps_a_dragged_witness_line_through_the_walls_other_lines() {
    use bimcraft_core::model::Face;
    let mut h = app(TWO_LINES);
    let id = ids(&h, "dimension")[0];
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![id];
    h.run();
    let m = h.state().session.model.clone();
    let x = |face| m.reference_line(&bimcraft_core::model::Reference::line(m.guid(wall), face)).unwrap().0.0;
    let mut got = Vec::new();
    for tabs in [0, 1, 2] {
        let from = h.state().screen(witness_line(&h, id, 1).0);
        // Right on its finish face: Prefer's core face all the same.
        let to = h.state().screen(P2(x(Face::Left), 1000.0));
        h.hover_at(from);
        h.run();
        h.event(button(from, true));
        h.run();
        h.hover_at(to);
        h.run();
        for _ in 0..tabs {
            key(&mut h, Key::Tab);
        }
        h.event(button(to, false));
        h.run();
        got.push(dimension(&h, id).refs[1].face);
        h.state_mut().run("undo", json!({}));
        h.run();
        assert_eq!(h.state().selection, vec![id]);
    }
    assert_eq!(got[..2], [Face::CoreLeft, Face::Left], "{got:?}");
    assert!(!got[..2].contains(&got[2]), "{got:?}");
}

#[test]
fn each_click_on_a_witness_lines_grip_goes_on_to_the_next_line_of_its_wall() {
    use bimcraft_core::model::Face;
    let mut h = app(TWO_LINES);
    let (id, wall) = (ids(&h, "dimension")[0], ids(&h, "wall")[0]);
    let guid = h.state().session.model.guid(wall);
    let line = dimension(&h, id).refs[0];
    let refs = json!([line, bimcraft_core::model::Reference::line(guid, Face::Centre)]);
    h.state_mut().run("dimension", json!({"id": id, "refs": refs, "gaps": [{"ref": 1, "gap": 700}]}));
    h.state_mut().selection = vec![id];
    h.run();
    // Clicked again and again in one place, though the grip goes with its line.
    let at = h.state().screen(witness_tick(&h, id, 1));
    let mut got = Vec::new();
    for _ in 0..12 {
        click_at(&mut h, at);
        let d = dimension(&h, id);
        assert_eq!((d.refs[0], d.gap(&d.refs[1])), (line, Some(700.0)), "{}", h.state().status.text);
        assert_eq!(h.state().selection, vec![id]);
        got.push(d.refs[1].face);
        // The core's outer face lies on the centre line, and Prefer names the core's faces.
        if d.refs[1].face == Face::CoreLeft {
            break;
        }
    }
    // On to the far face, round to the near one and through its layers back, each line once.
    let place = |f: Face| got.iter().position(|x| *x == f);
    assert!(place(Face::CoreRight) < place(Face::Right) && place(Face::Right).map(|i| i + 1) == place(Face::Left), "{got:?}");
    assert!(got.last() == Some(&Face::CoreLeft) && got.iter().any(|f| matches!(f, Face::Layer(_))), "{got:?}");
    assert!(h.state().dimension_text_dialog.is_none(), "two quick clicks are two steps");
    // A click on the other grip changes nothing; one a line has nowhere to go from says so.
    let before = dimension(&h, id);
    let at = h.state().screen(witness_line(&h, id, 1).1);
    click_at(&mut h, at);
    let at = h.state().screen(witness_tick(&h, id, 0));
    click_at(&mut h, at);
    assert_eq!((dimension(&h, id), h.state().selection.clone()), (before, vec![id]));
}

#[test]
fn a_right_click_on_a_witness_lines_grip_offers_to_delete_that_line() {
    let mut h = app(THREE_LINES);
    let id = ids(&h, "dimension")[0];
    h.state_mut().selection = vec![id];
    h.run();
    let before = dimension(&h, id);
    let at = h.state().screen(witness_tick(&h, id, 1));
    right_click_at(&mut h, at);
    press(&mut h, "Delete Witness Line");
    let after = dimension(&h, id);
    assert_eq!(after.refs, [before.refs[0], before.refs[2]], "{}", h.state().status.text);
    // Off a grip the menu doesn't have it; nor with two lines left.
    let line = h.state().screen(P2(6500.0, -1500.0));
    right_click_at(&mut h, line);
    assert!(h.query_by_label("Delete Witness Line").is_none());
    key(&mut h, Key::Escape);
    let at = h.state().screen(witness_tick(&h, id, 0));
    right_click_at(&mut h, at);
    assert!(h.query_by_label("Edit Dimension References").is_some());
    assert!(h.query_by_label("Delete Witness Line").is_none());
}

fn witness_tick(h: &Harness<BimApp>, id: Id, i: usize) -> P2 {
    let d = dimension(h, id);
    let (n, st) = h.state().session.model.stations(&d);
    let s = st.iter().find(|(_, _, r)| *r == d.refs[i]).unwrap().0;
    d.at + n * s
}

#[test]
fn tab_to_one_segment_and_delete_takes_only_that_piece() {
    let mut h = app(THREE_LINES);
    let id = ids(&h, "dimension")[0];
    assert_eq!(field(&h, id, "values"), json!([4000.0, 5000.0]), "{}", h.state().status.text);
    hover(&mut h, P2(6500.0, -1500.0));
    key(&mut h, Key::Tab);
    click(&mut h, P2(6500.0, -1500.0));
    key(&mut h, Key::Delete);
    assert_eq!(field(&h, id, "values"), json!([4000.0]), "{}", h.state().status.text);
}

#[test]
fn prefer_shows_while_references_are_edited_and_is_kept_for_the_next_start() {
    use bimcraft_core::dims::Prefer;
    let (mut h, _) = editing_references();
    assert!(h.query_by_label("Prefer:").is_some(), "the Options Bar has Prefer");
    key(&mut h, Key::Escape);
    h.run();
    assert!(h.query_by_label("Prefer:").is_some(), "the dimension is still selected, with its grips");
    key(&mut h, Key::Escape);
    h.run();
    assert!(h.query_by_label("Prefer:").is_none(), "and none with nothing selected");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    h.state_mut().use_settings(file.clone());
    h.state_mut().dim_prefer = Prefer::WallFaces;
    h.run();
    let mut again = app("");
    again.state_mut().use_settings(file);
    assert_eq!(again.state().dim_prefer, Prefer::WallFaces);
    for p in Prefer::ALL {
        assert_eq!(Prefer::from_key(p.key()), Some(p));
    }
}

/// How many lines the frame painted halfway from black to the paper.
fn half_toned_lines(h: &Harness<BimApp>) -> usize {
    fn walk(s: &egui::Shape) -> usize {
        let half = egui::Color32::from_gray(128);
        match s {
            egui::Shape::LineSegment { stroke, .. } => usize::from(stroke.color == half),
            egui::Shape::Path(path) => usize::from(path.stroke.color == egui::epaint::ColorMode::Solid(half)),
            egui::Shape::Vec(v) => v.iter().map(walk).sum(),
            _ => 0,
        }
    }
    h.output().shapes.iter().map(|c| walk(&c.shape)).sum()
}

#[test]
fn a_dimension_string_follows_the_pointer_from_the_first_pick() {
    use bimcraft_core::dims::Prefer;
    let mut h = app(r#"wall {"points": [[0, 0], [0, 3000]]}
wall {"points": [[4000, 0], [4000, 3000]]}"#);
    h.state_mut().dim_prefer = Prefer::WallCentrelines;
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    click(&mut h, P2(0.0, 1000.0));
    let following = |h: &Harness<BimApp>, over: Option<usize>, at: P2| {
        let app = h.state();
        let m = &app.session.model;
        let Tool::Dimension(mode, refs) = &app.tool else { panic!("{:?}", app.tool) };
        let level = *ids(h, "level").first().unwrap();
        let r = over.map(|i| bimcraft_core::model::Reference::line(m.guid(ids(h, "wall")[i]), bimcraft_core::model::Face::Centre));
        let new = bimcraft_core::model::Dimension { level: m.guid(level), at, ..Default::default() };
        app.dimension_following(m, *mode, refs, r, new).map(|d| m.dimension_values(&d))
    };
    // In the open, to the pointer; over the next wall, to that; over the one it has, which a click takes out, nothing.
    assert_eq!(following(&h, None, P2(1500.0, 700.0)), Some(vec![1500.0]));
    assert_eq!(following(&h, Some(1), P2(4050.0, 700.0)), Some(vec![4000.0]));
    assert_eq!(following(&h, Some(0), P2(0.0, 700.0)), None);
    // It is drawn over the plan, which moving the pointer doesn't draw again, and stays out of the model.
    hover(&mut h, P2(0.0, 700.0));
    let steps = h.state().session.history().len();
    assert_eq!(half_toned_lines(&h), 0);
    hover(&mut h, P2(1500.0, 1500.0));
    assert!(half_toned_lines(&h) > 2, "its line, its witness line and its ticks");
    assert_eq!(h.state().session.history().len(), steps);
    click(&mut h, P2(1500.0, 1500.0));
    assert!(ids(&h, "dimension").is_empty(), "one pick isn't a dimension yet");
}

#[test]
fn finish_and_cancel_stand_in_the_options_bar_while_references_are_edited() {
    for finish in [true, false] {
        let mut h = app(THREE_LINES);
        let id = ids(&h, "dimension")[0];
        assert!(h.query_by_label("Finish References").is_none());
        h.state_mut().selection = vec![id];
        h.state_mut().start_dimension_refs_edit();
        h.run();
        click(&mut h, P2(9000.0, 1000.0));
        press(&mut h, if finish { "Finish References" } else { "Cancel References" });
        assert!(h.state().dimension_refs_edit.is_none());
        assert_eq!(dimension(&h, id).refs.len(), if finish { 2 } else { 3 }, "{}", h.state().status.text);
    }
}

/// A box of two layered walls and a section across them, open.
fn section_across() -> Harness<'static, BimApp> {
    let mut h = app(r#"wall {"points": [[0, 0], [0, 4000]], "type": "Exterior - 300mm"}
wall {"points": [[5000, 0], [5000, 4000]], "type": "Exterior - 300mm"}
section {"start": [-1000, 2000], "end": [6000, 2000]}"#);
    let across = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(across));
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    h.run();
    h
}

#[test]
fn a_section_takes_the_line_prefer_names_and_tab_reaches_the_others() {
    use bimcraft_core::dims::Prefer;
    use bimcraft_core::model::Face;
    let faces = |h: &Harness<BimApp>| match &h.state().tool {
        Tool::Dimension(_, refs) => refs.iter().map(|r| r.face).collect::<Vec<_>>(),
        t => panic!("{t:?}"),
    };
    // On the wall's exterior face, wherever that is: Prefer's line all the same.
    for (prefer, want) in [(Prefer::WallFaces, Face::Left), (Prefer::CoreCentre, Face::CoreCentre), (Prefer::WallCentrelines, Face::Centre)]
    {
        let mut h = section_across();
        h.state_mut().dim_prefer = prefer;
        click(&mut h, P2(853.0, 1500.0));
        assert_eq!(faces(&h), [want]);
    }
    let mut h = section_across();
    click(&mut h, P2(853.0, 1500.0));
    assert!(matches!(faces(&h)[..], [Face::CoreLeft | Face::CoreRight]), "{:?}", faces(&h));
    // The line picked, clicked again, is taken out.
    click(&mut h, P2(1000.0, 1500.0));
    assert!(faces(&h).is_empty(), "{:?}", faces(&h));
    // One Tab: the face under the pointer.
    hover(&mut h, P2(853.0, 1500.0));
    key(&mut h, Key::Tab);
    click(&mut h, P2(853.0, 1500.0));
    assert_eq!(faces(&h), [Face::Left]);
}

#[test]
fn a_section_turns_the_drawn_line_blue_and_tints_no_wall() {
    use bimcraft_core::dims::Prefer;
    let ink = crate::style::canvas_pal().hover;
    let blue = |h: &Harness<BimApp>| -> Vec<Vec<egui::Pos2>> {
        let of = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(ink) => Some(p.points.clone()),
            egui::Shape::LineSegment { points, stroke } if stroke.color == ink => Some(points.to_vec()),
            _ => None,
        };
        h.output().shapes.iter().filter_map(of).collect()
    };
    let mut h = section_across();
    let walls = ids(&h, "wall");
    for prefer in [Prefer::WallFaces, Prefer::CoreFaces, Prefer::CoreCentre] {
        h.state_mut().dim_prefer = prefer;
        h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
        hover(&mut h, P2(853.0, 1500.0));
        let lines = blue(&h);
        assert!(!lines.is_empty(), "{prefer:?}");
        // Upright all of them, one above another: no hatching, nor the wall's other lines.
        let x = lines[0][0].x;
        assert!(lines.iter().flatten().all(|p| (p.x - x).abs() < 3.0), "{prefer:?} {lines:?}");
        assert!(h.state().cut.tints.iter().all(|(id, _)| !walls.contains(id)), "{prefer:?}");
        // What is picked stays lit along the wall, and not below it.
        click(&mut h, P2(853.0, 1500.0));
        hover(&mut h, P2(3000.0, 1500.0));
        assert!(blue(&h).is_empty(), "{prefer:?}");
    }
}

/// A wall the section sees beyond its cut has no line in its middle to measure to, so nothing there looks as if a click took it.
#[test]
fn a_wall_beyond_a_section_s_cut_is_not_lit_where_a_click_takes_nothing() {
    let mut h = app(r#"wall {"points": [[0, 4000], [5000, 4000]], "type": "Exterior - 300mm"}
section {"start": [-1000, 2000], "end": [6000, 2000], "depth": 5000}"#);
    let (wall, across) = (ids(&h, "wall")[0], ids(&h, "section")[0]);
    h.state_mut().open_sheet(Sheet::Section(across));
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    h.run();
    hover(&mut h, P2(3000.0, 1500.0));
    assert!(h.state().cut.tints.iter().all(|(id, _)| *id != wall));
}

#[test]
fn tab_reaches_a_windows_centre_and_both_its_sides_from_near_any_of_them() {
    use bimcraft_core::model::Face;
    let mut h = app(&format!("{OUTSIDE_WALL}\nwindow {{\"host\": \"@s.ids.0\", \"at\": [5000, 0]}}"));
    wall_across(&mut h, 60.0);
    let window = h.state().session.model.guid(ids(&h, "window")[0]);
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    // On its glass, on its centre line.
    hover(&mut h, P2(5000.0, 0.0));
    let mut found = Vec::new();
    for _ in 0..6 {
        key(&mut h, Key::Tab);
        found.extend(h.state().dimension_reference_hover.map(|(_, r)| r).filter(|r| r.id == window && r.point.is_none()).map(|r| r.face));
    }
    for face in [Face::Centre, Face::Start, Face::End] {
        assert!(found.contains(&face), "{face:?} in {found:?}");
    }
}

#[test]
fn the_line_a_click_would_take_turns_blue_itself_as_thick_as_it_is() {
    use bimcraft_core::dims::Prefer;
    let mut h = app(OUTSIDE_WALL);
    wall_across(&mut h, 240.0);
    let ink = crate::style::canvas_pal().hover;
    let widths = |h: &mut Harness<BimApp>, prefer: Prefer| -> Vec<f32> {
        h.state_mut().dim_prefer = prefer;
        h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
        hover(h, P2(5000.0, -60.0));
        let lines = h.output().shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(ink) => Some(p.stroke.width),
            egui::Shape::LineSegment { stroke, .. } if stroke.color == ink => Some(-stroke.width),
            _ => None,
        });
        lines.collect()
    };
    // The outline's half that shows, thicker than the strip once drawn over it.
    let face = widths(&mut h, Prefer::WallFaces);
    assert!(!face.is_empty() && face.iter().all(|w| *w > 3.5), "{face:?}");
    // Nothing is drawn along a core's centre: a line of its own.
    assert_eq!(widths(&mut h, Prefer::CoreCentre), [-3.5]);
}

#[test]
fn the_eq_button_steps_aside_for_a_witness_lines_grip() {
    let mut h = app(THREE_LINES);
    let id = ids(&h, "dimension")[0];
    // The middle line in the middle of the string, so its grip comes down under the button.
    let lines = ids(&h, "line");
    h.state_mut().run("move", json!({"ids": [lines[1]], "by": [500, 0]}));
    h.state_mut().selection = vec![id];
    h.run();
    let tick = h.state().screen(witness_line(&h, id, 1).0);
    let from = h.state().screen(witness_line(&h, id, 1).1);
    drag_screen(&mut h, from, tick - egui::vec2(0.0, 30.0), PointerButton::Primary);
    h.run();
    let eq = h.get_by_label("Equal").rect();
    let grip = h.state().screen(witness_line(&h, id, 1).1);
    assert!((grip - (tick - egui::vec2(0.0, 30.0))).length() < 2.0, "{grip:?} {tick:?}");
    assert!(!eq.contains(grip), "{eq:?} {grip:?}");
    // It is taken again.
    drag_screen(&mut h, grip, tick - egui::vec2(0.0, 60.0), PointerButton::Primary);
    assert!((h.state().screen(witness_line(&h, id, 1).1).y - (tick.y - 60.0)).abs() < 2.0);
}

/// What a dimension's grips, its menu and its references being edited look like, for a person to look at:
/// `BIMCRAFT_WITNESS_DUMP=<folder>` writes them, light and dark.
#[test]
fn witness_line_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_WITNESS_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    type Build = fn(&str) -> Harness<'static, BimApp>;
    let looks: [(&str, Build, egui::Theme); 4] = [
        ("light", app, egui::Theme::Light),
        ("dark", app, egui::Theme::Dark),
        ("palette-light", bimcraft, egui::Theme::Light),
        ("palette-dark", bimcraft, egui::Theme::Dark),
    ];
    for (look, build, theme) in looks {
        let mut h = build(
            r#"@west = wall {"points": [[0, 0], [0, 3000]], "type": "Exterior - 300mm"}
@north = wall {"points": [[0, 3000], [5000, 3000]], "type": "Exterior - 300mm"}
@east = wall {"points": [[5000, 3000], [5000, 0]], "type": "Exterior - 300mm"}
@w = window {"host": "@north.ids.0", "at": [2500, 3000]}
@d = dimension {"refs": [{"id": "@west.ids.0", "face": "core-left"}, {"id": "@w.id"}, {"id": "@east.ids.0", "face": "core-left"}], "at": [2500, 4100]}"#,
        );
        h.set_pixels_per_point(2.0);
        h.run();
        h.set_size(egui::vec2(1400.0, 850.0));
        h.ctx.set_theme(theme);
        let id = ids(&h, "dimension")[0];
        h.run();
        h.state_mut().selection = vec![id];
        h.run();
        let at = h.state().screen(P2(2500.0, 2000.0));
        h.hover_at(at);
        h.run();
        let shot = |h: &mut Harness<BimApp>, name: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{look}.png"))).unwrap();
        };
        shot(&mut h, "grips");
        let at = h.state().screen(witness_tick(&h, id, 1));
        right_click_at(&mut h, at);
        shot(&mut h, "menu");
        press(&mut h, "Edit Dimension References");
        let at = h.state().screen(P2(5100.0, 1200.0));
        h.hover_at(at);
        h.run();
        shot(&mut h, "editing");
        key(&mut h, Key::Escape);
        key(&mut h, Key::Escape);
        h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
        click(&mut h, P2(0.0, 1200.0));
        hover(&mut h, P2(2200.0, 1200.0));
        shot(&mut h, "following");
        hover(&mut h, P2(4950.0, 1200.0));
        shot(&mut h, "following-to-a-wall");
        // Close to a corner: the line a click would take, for each Prefer, and the lines an edited dimension has.
        key(&mut h, Key::Escape);
        let level = h.state().session.model.levels()[0].0;
        let near = P2(600.0, 2900.0);
        h.state_mut().canvas.centre(level, near);
        h.run();
        wall_across(&mut h, 240.0);
        for prefer in bimcraft_core::dims::Prefer::ALL {
            h.state_mut().dim_prefer = prefer;
            h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
            hover(&mut h, P2(600.0, 3100.0));
            shot(&mut h, &format!("line-{}", prefer.key()));
        }
        h.state_mut().set_tool(Tool::Modify);
        h.state_mut().selection = vec![id];
        h.state_mut().start_dimension_refs_edit();
        hover(&mut h, P2(600.0, 3100.0));
        shot(&mut h, "line-editing");
        // A section across a wall, with another beyond its cut.
        let mut h = build(
            r#"wall {"points": [[0, 0], [0, 4000]], "type": "Exterior - 300mm"}
wall {"points": [[0, 4000], [5000, 4000]], "type": "Exterior - 300mm"}
wall {"points": [[5000, 4000], [5000, 0]], "type": "Exterior - 300mm"}
section {"start": [-1000, 2000], "end": [6000, 2000], "depth": 5000}"#,
        );
        h.set_pixels_per_point(2.0);
        h.run();
        h.set_size(egui::vec2(1200.0, 700.0));
        h.ctx.set_theme(theme);
        let across = ids(&h, "section")[0];
        h.state_mut().open_sheet(Sheet::Section(across));
        h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
        hover(&mut h, P2(853.0, 1500.0));
        shot(&mut h, "line-section");
        click(&mut h, P2(853.0, 1500.0));
        hover(&mut h, P2(3000.0, 1500.0));
        shot(&mut h, "line-section-beyond");
        // A part of a family, in a window and on the sample house's bed, and what is said when a line is lost.
        for (name, script) in [("part-window", sashed()), ("part-pillow", SAMPLE.to_string())] {
            let mut h = build(&script);
            h.set_pixels_per_point(2.0);
            h.run();
            h.set_size(egui::vec2(1400.0, 850.0));
            h.ctx.set_theme(theme);
            h.run();
            if name == "part-pillow" {
                on_a_pillow(&mut h);
                shot(&mut h, name);
                continue;
            }
            wall_across(&mut h, 60.0);
            h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
            hover(&mut h, P2(5800.0, 10.0));
            key(&mut h, Key::Tab);
            shot(&mut h, name);
            click(&mut h, P2(5800.0, 10.0));
            click(&mut h, P2(5000.0, 0.0));
            click(&mut h, P2(5400.0, -900.0));
            let window = ids(&h, "window")[0];
            h.state_mut().run("modify", json!({"id": window, "family": "Fixed", "type": "A"})).unwrap();
            h.run();
            shot(&mut h, "part-lost");
        }
    }
}

/// The outside wall with a window of a family in it, 2400 wide about (5000, 0), whose rail ends 400 mm in from its right side,
/// far from any line of the window's own.
fn sashed() -> String {
    let rail = json!({"profile": [[0, -20], ["Width / 2 - 400", -20], ["Width / 2 - 400", 20], [0, 20]], "from": 0, "to": "Height",
                      "subcategory": "Rail"});
    let family = json!({"name": "Hung", "category": "window", "types": {"3050": {}}, "subcategories": [{"name": "Rail"}], "forms": [rail],
                        "parameters": [{"name": "Width", "kind": "length", "value": 2400}, {"name": "Height", "kind": "length", "value": 1200},
                                       {"name": "Sill Height", "kind": "length", "value": 900}]});
    let plain = json!({"name": "Fixed", "category": "window", "types": {"A": {}},
                       "forms": [{"profile": [[-50, -20], [50, -20], [50, 20], [-50, 20]], "from": 0, "to": 100}],
                       "parameters": [{"name": "Width", "kind": "length", "value": 2400}, {"name": "Height", "kind": "length", "value": 1200},
                                      {"name": "Sill Height", "kind": "length", "value": 900}]});
    format!(
        "{OUTSIDE_WALL}\nfamily {family}\nfamily {plain}\nwindow {}",
        json!({"host": "@s.ids.0", "at": [5000, 0], "family": "Hung", "type": "3050"})
    )
}

fn has_text(h: &Harness<BimApp>, said: &str) -> bool {
    h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == said))
}

#[test]
fn tab_steps_into_a_window_s_family_and_names_the_part_and_a_click_takes_it() {
    use bimcraft_core::model::Face;
    let mut h = app(&sashed());
    wall_across(&mut h, 60.0);
    let window = h.state().session.model.guid(ids(&h, "window")[0]);
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    // No line of the window's own is here: nothing is lit until Tab.
    hover(&mut h, P2(5800.0, 10.0));
    let before = h.state().dimension_reference_preview;
    assert!(before.is_none_or(|r| r.id != window), "{before:?}");
    key(&mut h, Key::Tab);
    let lit = h.state().dimension_reference_hover.map(|(_, r)| r);
    assert!(lit.is_some_and(|r| r.id == window && matches!(r.face, Face::Solid(_))), "{lit:?}");
    assert!(has_text(&h, "Hung 3050 : Rail, side"));
    click(&mut h, P2(5800.0, 10.0));
    let Tool::Dimension(_, refs) = h.state().tool.clone() else { panic!("{:?}", h.state().tool) };
    assert_eq!(refs, [lit.unwrap()]);
    // On past the parts: the window's own centre and sides, the wall's other lines, then the click's again.
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    hover(&mut h, P2(5800.0, 10.0));
    let mut found = Vec::new();
    for _ in 0..30 {
        key(&mut h, Key::Tab);
        let Some((_, r)) = h.state().dimension_reference_hover else { break };
        found.push(r);
    }
    assert_eq!(found[0], lit.unwrap());
    for face in [Face::Centre, Face::Start, Face::End] {
        assert!(found.iter().any(|r| r.id == window && r.face == face), "{face:?} in {found:?}");
    }
    assert!(found.last().is_some_and(|r| r.id != window) && h.state().dimension_reference_hover.is_none(), "{found:?}");
    assert_eq!(h.state().dimension_reference_preview, before);
    // Away from it, Tab's step is over.
    hover(&mut h, P2(2000.0, 1500.0));
    assert_eq!(h.state().dimension_reference_hover, None);
    assert!(!has_text(&h, "Hung 3050 : Rail, side"));
    // A click with no Tab takes the window's centre in its middle, as in a window with no parts.
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    click(&mut h, P2(5000.0, 0.0));
    let Tool::Dimension(_, refs) = h.state().tool.clone() else { panic!("{:?}", h.state().tool) };
    assert!(refs.len() == 1 && refs[0].id == window && refs[0].face == Face::Centre, "{refs:?}");
}

#[test]
fn a_witness_line_s_bubble_is_dragged_onto_a_part_with_tab_and_not_without() {
    use bimcraft_core::model::Face;
    let mut h = app(&format!(
        "{}\ndimension {}",
        sashed(),
        json!({"refs": [{"id": "@s.ids.0", "face": "start"}, {"id": "@s.ids.0", "face": "end"}], "at": [5000, -900]})
    ));
    wall_across(&mut h, 60.0);
    let id = *ids(&h, "dimension").last().unwrap();
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().canvas.show(level, P2(0.0, -2000.0), P2(10000.0, 2000.0));
    h.state_mut().selection = vec![id];
    h.run();
    let before = dimension(&h, id);
    let (from, to) = (h.state().screen(P2(10000.0, -900.0)), h.state().screen(P2(5800.0, 10.0)));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    let refs = dimension(&h, id).refs;
    assert!(refs[0] == before.refs[0] && !refs[1].face.of_family(), "{refs:?}");
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(dimension(&h, id).refs, before.refs);
    // The same drag with a Tab before letting go.
    h.hover_at(from);
    h.run();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for t in [0.5, 1.0] {
        h.hover_at(from + (to - from) * t);
        h.run();
    }
    key(&mut h, Key::Tab);
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    let refs = dimension(&h, id).refs;
    assert!(refs[0] == before.refs[0] && matches!(refs[1].face, Face::Solid(_)), "{refs:?} {}", h.state().status.text);
    assert_eq!(field(&h, id, "values"), json!([5800.0]));
}

#[test]
fn dimensions_that_lost_a_line_are_counted_in_a_note_whose_show_selects_them() {
    let mut h = app(&sashed());
    let window = ids(&h, "window")[0];
    let m = h.state().session.model.clone();
    let part = bimcraft_core::family_parts::picks(&m, None, window, P2(5800.0, 10.0), 20.0, Some((P2(0.0, 0.0), P2(0.0, 1.0))))[0].0;
    let wall = m.guid(ids(&h, "wall")[0]);
    let mut lose = |refs: Value| {
        let made = h.state_mut().run("dimension", json!({"refs": refs, "at": [5000, -900]}));
        let made = made.unwrap_or_else(|| panic!("{}", h.state().status.text));
        made["id"].as_u64().unwrap() as Id
    };
    let chain = lose(json!([{"id": wall, "face": "start"}, {"id": wall, "face": "end"}, part]));
    let alone = lose(json!([{"id": wall, "face": "start"}, part]));
    h.state_mut().run("modify", json!({"id": window, "family": "Fixed", "type": "A"})).unwrap();
    h.run();
    assert!(h.state().session.model.elements.get(alone).is_none());
    h.get_by_label("2 dimensions lost a line they measured to. 1 of them was deleted: it had fewer than two lines left.");
    h.get_by_label("Show").click();
    h.run();
    assert_eq!(h.state().selection, [chain]);
    assert!(h.query_by_label("Show").is_none());
    // The only one there was, deleted: what it measured is selected in its place.
    h.state_mut().run("undo", json!({}));
    h.state_mut().run("delete", json!({"ids": [chain]})).unwrap();
    h.state_mut().run("modify", json!({"id": window, "family": "Fixed", "type": "A"})).unwrap();
    h.state_mut().selection.clear();
    h.run();
    h.get_by_label("1 dimension was deleted: the line it measured to is gone.");
    h.get_by_label("Show").click();
    h.run();
    let mut of = vec![ids(&h, "wall")[0], window];
    of.sort_unstable();
    assert_eq!(h.state().selection, of);
}

/// The sample house, its dimension tool on and the pointer on a pillow's left side, a Tab having lit it.
fn on_a_pillow(h: &mut Harness<BimApp>) -> P2 {
    let at = P2(7280.0, 6550.0);
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().canvas.show(level, P2(6300.0, 4700.0), P2(9700.0, 7200.0));
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    hover(h, at);
    key(h, Key::Tab);
    at
}

#[test]
fn a_pillow_on_the_sample_house_s_bed_is_dimensioned() {
    use bimcraft_core::model::Face;
    let mut h = app(SAMPLE);
    let at = on_a_pillow(&mut h);
    let lit = h.state().dimension_reference_hover.map(|(_, r)| r);
    assert!(lit.is_some_and(|r| matches!(r.face, Face::Solid(_))), "{lit:?}");
    click(&mut h, at);
    // The other pillow's right side, over the bed.
    hover(&mut h, P2(8720.0, 6550.0));
    key(&mut h, Key::Tab);
    click(&mut h, P2(8720.0, 6550.0));
    click(&mut h, P2(8000.0, 5500.0));
    let id = *ids(&h, "dimension").last().unwrap();
    assert_eq!(field(&h, id, "values"), json!([1440.0]), "{}", h.state().status.text);
}

#[test]
fn a_named_plane_a_dimension_was_given_by_its_guid_is_taken_out_by_a_click_on_it() {
    use bimcraft_core::model::Face;
    const LEFT: &str = "8d4b3c6f-5e70-4b92-8dce-3f4a5b6c7d8e";
    let case = json!({"name": "Case", "types": {"A": {}}, "forms": [{"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "from": 0, "to": 500}],
                      "ref_planes": [{"guid": LEFT, "name": "Left", "start": [-300, -500, 0], "end": [-300, 500, 0], "up": [0, 0, 1], "reference": "left"}]});
    let mut h = app(&format!(
        "@w = wall {{\"points\": [[0, 0], [0, 3000]]}}\nfamily {case}\n@c = component {}\ndimension {}",
        json!({"family": "Case", "type": "A", "at": [2500, 1000]}),
        json!({"refs": [{"id": "@w.ids.0"}, {"id": "@c.id", "face": {"plane": LEFT}}, {"id": "@c.id", "face": "across"}], "at": [600, 2500]})
    ));
    let id = *ids(&h, "dimension").last().unwrap();
    assert_eq!(dimension(&h, id).refs.len(), 3);
    h.state_mut().selection = vec![id];
    h.state_mut().start_dimension_refs_edit();
    h.run();
    click(&mut h, P2(2200.0, 1300.0));
    press(&mut h, "Finish References");
    let refs = dimension(&h, id).refs;
    assert!(refs.len() == 2 && refs.iter().all(|r| !matches!(r.face, Face::Named(_) | Face::Plane(_))), "{refs:?}");
}

#[test]
fn a_door_s_side_beyond_a_section_is_taken_from_either_side_of_its_line() {
    use bimcraft_core::model::{Face, Reference};
    let mut h = app(r#"@s = wall {"points": [[0, 4000], [5000, 4000]], "type": "Exterior - 300mm"}
door {"host": "@s.ids.0", "at": [2500, 4000]}
section {"start": [-1000, 2000], "end": [6000, 2000], "depth": 5000}"#);
    let across = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(across));
    h.run();
    let m = std::sync::Arc::clone(&h.state().session.model);
    let door = m.guid(ids(&h, "door")[0]);
    let line = |face| bimcraft_core::drawing_plane::reference(&m, Some(m.guid(across)), &Reference::line(door, face)).unwrap();
    for face in [Face::Start, Face::End] {
        let (a, b) = line(face);
        for off in [-2.0, 2.0] {
            h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
            let on = h.state().screen(P2(a.0, (a.1 + b.1) / 2.0)) + egui::vec2(off, 0.0);
            h.hover_at(on);
            h.run();
            h.event(Event::PointerButton { pos: on, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
            h.event(Event::PointerButton { pos: on, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
            h.run();
            let Tool::Dimension(_, refs) = h.state().tool.clone() else { panic!("{:?}", h.state().tool) };
            assert_eq!(refs, [Reference::line(door, face)], "{off} px off {face:?}: {}", h.state().status.text);
        }
    }
}

#[test]
fn a_dimension_string_stays_in_sight_all_the_way_to_the_next_wall() {
    let mut h = app(SAMPLE);
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    let walk = |h: &mut Harness<BimApp>, from: P2, to: P2| {
        for i in 0..=40 {
            let at = from + (to - from) * (f64::from(i) / 40.0);
            hover(h, at);
            assert!(half_toned_lines(h) > 2, "{at:?}");
        }
    };
    click(&mut h, P2(0.0, 1500.0));
    click(&mut h, P2(6000.0, 1500.0));
    // Over the wall just picked, along it, across the open and over the next one.
    walk(&mut h, P2(6000.0, 1500.0), P2(6000.0, 3000.0));
    walk(&mut h, P2(6000.0, 3000.0), P2(10000.0, 3000.0));
    click(&mut h, P2(10000.0, 3000.0));
    // And back over both, to where it is placed.
    walk(&mut h, P2(10000.0, 3000.0), P2(-900.0, 1000.0));
    click(&mut h, P2(-900.0, 1000.0));
    let id = *ids(&h, "dimension").last().unwrap();
    assert_eq!(dimension(&h, id).refs.len(), 3);
}

#[test]
fn tab_on_a_placed_dimensions_grip_names_the_next_line_and_a_click_takes_it() {
    use bimcraft_core::model::Face;
    let mut h = app(TWO_LINES);
    let (id, wall) = (ids(&h, "dimension")[0], ids(&h, "wall")[0]);
    let guid = h.state().session.model.guid(wall);
    let line = dimension(&h, id).refs[0];
    h.state_mut().run("dimension", json!({"id": id, "refs": [line, bimcraft_core::model::Reference::line(guid, Face::Right)]}));
    h.state_mut().selection = vec![id];
    h.run();
    let before = dimension(&h, id);
    let steps = h.state().session.history().len();
    let at = h.state().screen(witness_tick(&h, id, 1));
    h.hover_at(at);
    h.run();
    assert!(painted(&h).iter().any(|s| s == "Wall Face"), "the line it is on is named");
    // Round to the near face, then the one after it: shown, not taken.
    let mut shown = Vec::new();
    for _ in 0..2 {
        key(&mut h, Key::Tab);
        let (of, from, to) = h.state().canvas.witness_step.unwrap();
        assert_eq!((of, from), (id, before.refs[1]));
        shown.push(to.face);
    }
    assert!(shown[0] == Face::Left && shown[1] != Face::Left, "{shown:?}");
    assert!(painted(&h).iter().any(|s| s == "Layer Face" || s == "Core Face" || s == "Wall Centreline"));
    assert_eq!((dimension(&h, id), h.state().session.history().len()), (before.clone(), steps));
    // Esc forgets it, the dimension staying selected; so does the pointer going.
    key(&mut h, Key::Escape);
    assert!(h.state().canvas.witness_step.is_none() && h.state().selection == [id]);
    key(&mut h, Key::Tab);
    h.hover_at(at + vec2(60.0, 60.0));
    h.run();
    assert!(h.state().canvas.witness_step.is_none());
    h.hover_at(at);
    h.run();
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    click_at(&mut h, at);
    assert_eq!(dimension(&h, id).refs[1].face, shown[1], "the click takes what was shown");
    assert_eq!(h.state().session.history().len(), steps + 1);
    // Tab all the way round is back on the line it has, which a click doesn't take again: it goes on from there.
    let now = dimension(&h, id).refs[1];
    h.hover_at(at);
    h.run();
    let tabs = (1..12).find(|_| {
        key(&mut h, Key::Tab);
        h.state().canvas.witness_step.is_none()
    });
    assert!(tabs.is_some_and(|n| n > 2), "{tabs:?}");
    click_at(&mut h, at);
    assert_ne!(dimension(&h, id).refs[1], now);
}

#[test]
fn a_drag_from_where_a_grip_was_clicked_is_still_the_grips_though_it_went_on() {
    use bimcraft_core::model::Face;
    let mut h = app(TWO_LINES);
    let (id, wall) = (ids(&h, "dimension")[0], ids(&h, "wall")[0]);
    let guid = h.state().session.model.guid(wall);
    let line = dimension(&h, id).refs[0];
    h.state_mut().run("dimension", json!({"id": id, "refs": [line, bimcraft_core::model::Reference::line(guid, Face::Right)]}));
    let level = h.state().session.model.levels()[0].0;
    // Near enough that the wall's lines lie farther apart than a pick reaches.
    h.state_mut().canvas.centre(level, P2(6000.0, 0.0));
    wall_across(&mut h, 240.0);
    h.state_mut().selection = vec![id];
    // On the wall, where a drag that isn't the grip's would move it.
    h.state_mut().run("dimension", json!({"id": id, "at": [5000, 200]}));
    h.run();
    let (at, before) = (h.state().screen(witness_tick(&h, id, 1)), walls(&h));
    let press = |h: &mut Harness<BimApp>, at: Pos2, pressed: bool| {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run();
    };
    h.hover_at(at);
    h.run();
    press(&mut h, at, true);
    press(&mut h, at, false);
    let on = h.state().screen(witness_tick(&h, id, 1));
    assert!(on.distance(at) > 12.0, "it went on from under the pointer: {on:?} {at:?}");
    for _ in 0..60 {
        h.step();
    }
    press(&mut h, at, true);
    for t in [10.0, 20.0, 30.0] {
        h.hover_at(at + vec2(0.0, t));
        h.run();
    }
    assert!(h.state_mut().canvas.cancel_dimension_drag(), "the drag is its witness line's");
    press(&mut h, at + vec2(0.0, 30.0), false);
    assert_eq!((h.state().selection.clone(), walls(&h)), (vec![id], before));
}

#[test]
fn several_dimensions_selected_merge_into_one_string() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    let dim = |h: &mut Harness<BimApp>, refs: [usize; 2], at: [f64; 2]| {
        let refs: Vec<_> = refs.iter().map(|i| json!({"id": walls[*i]})).collect();
        h.state_mut().run("dimension", json!({"refs": refs, "at": at})).unwrap()["id"].as_u64().unwrap()
    };
    // Walls 1 and 3 run north, 0 and 2 east.
    let (a, b) = (dim(&mut h, [1, 3], [4000.0, -1000.0]), dim(&mut h, [3, 1], [4000.0, -2000.0]));
    let across = dim(&mut h, [0, 2], [-1000.0, 3000.0]);
    h.state_mut().selection = vec![a, across];
    h.run();
    assert!(h.state().dimensions_to_merge().is_some_and(|r| r.is_err_and(|e| e.contains("parallel"))));
    let at = h.state().screen(P2(4000.0, 3000.0));
    right_click_at(&mut h, at);
    assert!(h.get_all_by_label("Merge Dimension Strings").all(|n| n.accesskit_node().is_disabled()));
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().selection = vec![b, a];
    h.run();
    right_click_at(&mut h, at);
    choose_item(&mut h, "Merge Dimension Strings");
    assert_eq!(h.state().selection, [a], "{}", h.state().status.text);
    assert!(h.state().session.model.elements.get(b).is_none());
}
