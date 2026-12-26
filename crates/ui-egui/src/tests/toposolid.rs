//! The Site tab's ground tools, driven as a user drives them: Toposolid sketched or by points and made, Add or Remove Point,
//! Sub-Divide inside the one selected, Edit Boundary offered for it, Smooth Shading, Label Contours by two clicks, Simplify
//! Surface and Create from Import's box.

use super::*;

/// A toposolid on the level, 10 m square, rising 2 m to the east, a contour every 500 mm, its points every 2.5 m.
fn ground() -> String {
    let mut points = Vec::new();
    for i in 0..=4 {
        for j in 0..=4 {
            let (x, y) = (i as f64 * 2500.0, j as f64 * 2500.0);
            points.push(json!([x, y, 0.2 * x]));
        }
    }
    // The ground type one plain solid with no Contour Display, as these tests were written for: a new project's own is
    // grass on variable gravel with contours every metre.
    let plain = json!({"category": "toposolid", "name": "Generic - 300mm", "thickness": 300, "layers": [], "contours": []});
    let ground = json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]], "points": points, "interval": 500});
    format!("type {plain}\ntoposolid {ground}")
}

fn rectangle(h: &mut Harness<BimApp>, a: P2, b: P2) {
    press(h, "Rectangle");
    click(h, a);
    click(h, b);
}

fn toposolid(h: &Harness<BimApp>, id: Id) -> bimcraft_core::model::Toposolid {
    match h.state().session.model.elements.get(id) {
        Some(Element::Toposolid(t)) => t.clone(),
        other => panic!("{id} is no toposolid: {other:?}"),
    }
}

/// The app on the ground, the toposolid selected.
fn on_ground() -> (Harness<'static, BimApp>, Id) {
    let mut h = app(&ground());
    let id = ids(&h, "toposolid")[0];
    h.state_mut().selection = vec![id];
    h.run();
    (h, id)
}

#[test]
fn site_toposolid_sketches_its_boundary_and_finish_makes_one() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    press(&mut h, "By Sketch");
    assert!(h.query_by_label("Modify | Create Toposolid Boundary").is_some());
    rectangle(&mut h, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    let steps = h.state().session.history().len();
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let made = ids(&h, "toposolid");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(h.state().selection, made, "selected, as Revit leaves it");
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
}

#[test]
fn toposolid_by_points_clicks_three_points_with_heights_and_finish_makes_one() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    let by_points = h.get_by_label("By Points");
    by_points.click();
    h.run();
    assert!(h.query_by_label("Modify | Create Toposolid by Points").is_some(), "{:?}", h.state().tool);
    // Three clicks in the plan, each at the Options Bar's elevation, relative to the plan's level.
    click(&mut h, P2(1000.0, 1000.0));
    type_into(&mut h, "Elevation:", "1000");
    click(&mut h, P2(7000.0, 1000.0));
    type_into(&mut h, "Elevation:", "2000");
    click(&mut h, P2(4000.0, 6000.0));
    // The points show as crosses with their heights while they are placed.
    let drawn = painted(&h);
    for text in ["1000", "2000"] {
        assert!(drawn.iter().any(|t| t == text), "the point's height {text} is not written: {drawn:?}");
    }
    let steps = h.state().session.history().len();
    press(&mut h, "Finish Edit Mode");
    let made = ids(&h, "toposolid");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(h.state().selection, made, "the new toposolid is selected");
    assert_eq!(h.state().tool, Tool::Modify);
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
    // One toposolid of the ordinary sort, with the three clicked points at their heights.
    let t = toposolid(&h, made[0]);
    assert_eq!(t.boundary.len(), 3, "{:?}", t.boundary);
    assert_eq!(t.shape.points.len(), 3);
    let z = |x: f64, y: f64| t.shape.points.iter().find(|p| p.at.dist(P2(x, y)) < 1.0).map(|p| p.z);
    assert_eq!((z(1000.0, 1000.0), z(7000.0, 1000.0), z(4000.0, 6000.0)), (Some(0.0), Some(1000.0), Some(2000.0)));
}

#[test]
fn toposolid_by_points_escape_takes_back_the_last_point_and_a_second_cancels() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    press(&mut h, "By Points");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(7000.0, 1000.0));
    assert_eq!(h.state().pending_toposolid_points(), 2);
    // The first Escape takes back the last point, staying in the tool.
    key(&mut h, Key::Escape);
    assert!(h.query_by_label("Modify | Create Toposolid by Points").is_some());
    assert_eq!(h.state().pending_toposolid_points(), 1);
    // The second cancels the tool and makes nothing.
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(ids(&h, "toposolid").is_empty());
    assert!(h.query_by_label("Modify | Create Toposolid by Points").is_none());
}

#[test]
fn toposolid_by_points_finishes_a_concave_outline() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    press(&mut h, "By Points");
    // Hull or Concave on the Options Bar; a concave outline is asked of the command.
    pick(&mut h, Role::RadioButton, "Concave");
    assert!(h.state().site_points_concave());
    // Three collinear points are refused, still in the tool, with nothing made.
    for x in [1000.0, 4000.0, 7000.0] {
        click(&mut h, P2(x, 1000.0));
    }
    press(&mut h, "Finish Edit Mode");
    assert!(ids(&h, "toposolid").is_empty());
    assert!(h.query_by_label("Modify | Create Toposolid by Points").is_some(), "a refusal stays in the tool");
    assert!(
        h.state().status.text.contains("A toposolid by points needs at least three points that are not in one line"),
        "{}",
        h.state().status.text
    );
    // Cancel leaves nothing behind.
    press(&mut h, "Cancel Edit Mode");
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn toposolid_by_points_absolute_elevation_and_clicking_the_same_spot_replaces_its_height() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    press(&mut h, "By Points");
    pick(&mut h, Role::CheckBox, "Absolute Elevation");
    click(&mut h, P2(1000.0, 1000.0));
    type_into(&mut h, "Elevation:", "3000");
    click(&mut h, P2(1000.0, 1000.0));
    assert_eq!(h.state().pending_toposolid_points(), 1, "the same spot is one point");
    click(&mut h, P2(7000.0, 1000.0));
    type_into(&mut h, "Elevation:", "1500");
    click(&mut h, P2(4000.0, 6000.0));
    press(&mut h, "Finish Edit Mode");
    let made = ids(&h, "toposolid");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let t = toposolid(&h, made[0]);
    let z = |x: f64, y: f64| t.shape.points.iter().find(|p| p.at.dist(P2(x, y)) < 1.0).map(|p| p.z);
    assert_eq!((z(1000.0, 1000.0), z(7000.0, 1000.0), z(4000.0, 6000.0)), (Some(3000.0), Some(3000.0), Some(1500.0)));
}

#[test]
fn add_or_remove_point_adds_at_the_elevation_and_a_click_on_one_removes_it() {
    let (mut h, id) = on_ground();
    press(&mut h, "Modify | Toposolids");
    press(&mut h, "Add or Remove Point");
    assert!(h.query_by_label("Modify | Toposolids").is_some());
    // A click off the points adds one at the Options Bar's elevation, relative to the level.
    type_into(&mut h, "Elevation:", "350");
    click(&mut h, P2(1250.0, 1250.0));
    let t = toposolid(&h, id);
    assert_eq!(t.shape.points.len(), 26);
    let added = t.shape.points.iter().find(|p| p.at.dist(P2(1250.0, 1250.0)) < 1.0).cloned();
    assert_eq!(added.as_ref().map(|p| p.z), Some(350.0), "{added:?}");
    // The same click on that point takes it away again; the tool stays for the next.
    click(&mut h, P2(1250.0, 1250.0));
    assert_eq!(toposolid(&h, id).shape.points.len(), 25);
    assert!(matches!(h.state().tool, Tool::AddRemovePoint));
}

#[test]
fn add_or_remove_point_works_on_a_toposolid_in_the_3d_view() {
    let (mut h, id) = on_ground();
    press(&mut h, "Default 3D View");
    press(&mut h, "Modify | Toposolids");
    press(&mut h, "Add or Remove Point");
    assert_eq!(h.state().tool, Tool::AddRemovePoint);
    let corner = h.state().screen3([0.0, 0.0, 0.0]);
    click_at(&mut h, corner);
    assert_eq!(toposolid(&h, id).shape.points.len(), 24, "{}", h.state().status.text);
    // Put a point back at the corner, 350 mm above its level.
    type_into(&mut h, "Elevation:", "350");
    click_at(&mut h, corner);
    let t = toposolid(&h, id);
    assert_eq!(t.shape.points.len(), 25, "{}", h.state().status.text);
    let added = t.shape.points.iter().find(|p| p.at.dist(P2(0.0, 0.0)) <= 1.0);
    assert_eq!(added.map(|p| p.z), Some(350.0));
}

#[test]
fn sub_divide_sketches_a_region_of_the_selected_toposolid() {
    let (mut h, ground) = on_ground();
    press(&mut h, "Site");
    press(&mut h, "Sub-Divide");
    assert!(h.query_by_label("Modify | Create Sub-Division Boundary").is_some());
    rectangle(&mut h, P2(2000.0, 2000.0), P2(6000.0, 6000.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let subs: Vec<Id> = ids(&h, "toposolid").into_iter().filter(|id| *id != ground).collect();
    assert_eq!(subs.len(), 1, "{}", h.state().status.text);
    assert_eq!(field(&h, subs[0], "host"), json!(ground));
}

#[test]
fn sub_divide_simplify_and_label_contours_wait_for_a_toposolid() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Sub-Divide");
    assert!(h.state().sketch.is_none(), "nothing selected: no sketch");
    press(&mut h, "Label Contours");
    assert!(!matches!(h.state().tool, Tool::LabelContours(..)));
}

#[test]
fn a_toposolid_offers_edit_boundary() {
    let (mut h, id) = on_ground();
    press(&mut h, "Modify | Toposolids");
    press(&mut h, "Edit Boundary");
    assert!(matches!(h.state().sketch.as_ref().map(|sk| sk.of), Some(crate::sketch::Of::Edit(e)) if e == id));
    press(&mut h, "Cancel Edit Mode");
    assert!(h.state().sketch.is_none());
}

#[test]
fn smooth_shading_is_a_checkbox_of_the_selected_toposolid_alone() {
    let (mut h, id) = on_ground();
    let smooth = |h: &Harness<'static, BimApp>, id: Id| toposolid(h, id).smooth;
    h.get_by_role_and_label(Role::CheckBox, "Smooth Shading").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Smooth Shading");
    assert!(smooth(&h, id), "{}", h.state().status.text);
    pick(&mut h, Role::CheckBox, "Smooth Shading");
    assert!(!smooth(&h, id));
    // The Site tab has no switch for every toposolid at once.
    press(&mut h, "Site");
    assert!(h.query_by_role_and_label(Role::Button, "Smooth Shading").is_none());
}

#[test]
fn split_draws_a_line_across_the_toposolid_and_finish_makes_two() {
    let (mut h, id) = on_ground();
    press(&mut h, "Modify | Toposolids");
    press(&mut h, "Split Toposolid");
    assert!(h.query_by_label("Modify | Split Toposolid").is_some());
    // A line ending inside cuts nothing: Finish says so, and the sketch stays open.
    press(&mut h, "Line");
    click(&mut h, P2(-500.0, 5000.0));
    click(&mut h, P2(5000.0, 5000.0));
    key(&mut h, Key::Escape);
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().status.error && h.state().status.text.contains("does not cut"), "{}", h.state().status.text);
    assert_eq!(ids(&h, "toposolid"), vec![id]);
    // On across the far edge, it cuts it in two: both selected, the first the toposolid it was.
    press(&mut h, "Line");
    click(&mut h, P2(5000.0, 5000.0));
    click(&mut h, P2(10500.0, 5000.0));
    key(&mut h, Key::Escape);
    press(&mut h, "Finish Edit Mode");
    let made = ids(&h, "toposolid");
    assert_eq!(made.len(), 2, "{}", h.state().status.text);
    assert_eq!((h.state().selection.clone(), h.state().selection[0]), (made, id));
    assert!(h.query_by_label("Modify | Split Toposolid").is_none(), "the sketch is done");
    let (a, b) = (toposolid(&h, id), toposolid(&h, h.state().selection[1]));
    let m = &h.state().session.model;
    assert!((m.toposolid_area(&a) - 5.0e7).abs() < 1.0 && (m.toposolid_area(&b) - 5.0e7).abs() < 1.0);
}

/// A ground rising to the east with a floor in it, its top 500 over the level: `(window, ground, floor)`.
fn ground_and_floor() -> (Harness<'static, BimApp>, Id, Id) {
    let script =
        format!("{}\nfloor {}", ground(), json!({"boundary": [[3000, 3000], [7000, 3000], [7000, 7000], [3000, 7000]], "offset": 500}));
    let h = app(&script);
    let (id, floor) = (ids(&h, "toposolid")[0], ids(&h, "floor")[0]);
    (h, id, floor)
}

#[test]
fn properties_tell_what_walls_and_footings_excavate_from_the_ground() {
    let mut h = app(&format!(
        "@g = toposolid {}\nwall {}\nstrip_footing {}",
        json!({"boundary": [[0, 0], [20000, 0], [20000, 20000], [0, 20000]]}),
        json!({"points": [[4000, 8000], [9000, 8000]], "base_offset": -200}),
        json!({"points": [[4000, 8000], [9000, 8000]], "offset": -100}),
    ));
    let (ground, wall, footing) = (ids(&h, "toposolid")[0], ids(&h, "wall")[0], ids(&h, "stripfooting")[0]);
    h.state_mut().selection = vec![ground];
    h.run();
    assert!(h.query_by_label("Excavation").is_none(), "nothing digs in it yet");
    h.state_mut().run("excavate", json!({"id": ground, "by": [wall, footing]})).unwrap();
    h.state_mut().selection = vec![ground];
    h.run();
    assert!(h.query_by_label("Excavation").is_some());
}

#[test]
fn excavate_asks_what_digs_and_how_and_then_digs_the_ground_open() {
    let (mut h, id, floor) = ground_and_floor();
    let whole = h.state().session.model.toposolid_volume(&toposolid(&h, id));
    // With the toposolid alone selected Excavate is on; nothing cuts it yet, so there is nothing to remove.
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Site");
    assert!(!is_disabled(&h, Role::Button, "Excavate") && is_disabled(&h, Role::Button, "Remove Excavation"));
    // It asks for the elements that dig: a click picks one, another on it takes it out again.
    press(&mut h, "Excavate");
    assert_eq!(h.state().tool, Tool::Excavate(id, Vec::new()));
    assert!(h.query_by_label_contains("Step 1 of 2").is_some());
    assert!(is_disabled(&h, Role::Button, "Finish Picking"));
    click(&mut h, P2(3000.0, 5000.0));
    assert_eq!(h.state().tool, Tool::Excavate(id, vec![floor]), "{}", h.state().status.text);
    click(&mut h, P2(3000.0, 5000.0));
    assert_eq!(h.state().tool, Tool::Excavate(id, Vec::new()));
    click(&mut h, P2(3000.0, 5000.0));
    // Finish Picking opens the box, which asks what to do and how, in plain words; nothing is dug yet.
    press(&mut h, "Finish Picking");
    assert!(h.state().site.excavate.is_some() && toposolid(&h, id).excavated_by.is_empty());
    for said in ["Dig only", "Dig and fill", "Straight down", "Sloped"] {
        assert!(h.query_by_role_and_label(Role::RadioButton, said).is_some(), "{said}");
    }
    // Straight down, dig only, as it opens: the floor digs the ground open, from its underside up.
    press(&mut h, "Dig");
    assert!(h.state().site.excavate.is_none(), "{}", h.state().status.text);
    let t = toposolid(&h, id);
    assert_eq!((t.excavated_by.len(), t.dug_open.len(), t.filled_under.len()), (1, 1, 0), "{}", h.state().status.text);
    // The floor's underside lies under the ground's bottom here: the ground is carried down round it, so it holds other than it did.
    assert_ne!(h.state().session.model.toposolid_volume(&t), whole);
    assert_eq!((h.state().selection.clone(), h.state().tool.clone()), (vec![id], Tool::Modify));
    assert!(h.state().status.text.contains("m³"), "{}", h.state().status.text);
    // Remove Excavation, on the toposolid alone, makes it whole again.
    press(&mut h, "Site");
    press(&mut h, "Remove Excavation");
    assert!(toposolid(&h, id).excavated_by.is_empty(), "{}", h.state().status.text);
    assert_eq!(h.state().session.model.toposolid_volume(&toposolid(&h, id)), whole);
}

#[test]
fn a_sloped_excavation_warns_that_it_edits_the_ground_and_reshapes_it() {
    let (mut h, id, floor) = ground_and_floor();
    // The ground and what digs selected together: Excavate goes straight to the box.
    h.state_mut().selection = vec![id, floor];
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Excavate");
    assert!(h.state().site.excavate.is_some());
    // The warning and the steepness come with Sloped.
    assert!(h.query_by_label_contains("changes the ground itself").is_none());
    pick(&mut h, Role::RadioButton, "Sloped");
    assert!(h.query_by_label_contains("changes the ground itself").is_some());
    // No steepness, no digging: the box says what it needs.
    press(&mut h, "Dig");
    let said = h.state().site.excavate.as_ref().and_then(|b| b.error.clone()).unwrap_or_default();
    assert!(said.contains("Steepness"), "{said}");
    type_into(&mut h, "Steepness (%):", "50");
    assert!(h.query_by_label_contains("1 up for every 2 along").is_some());
    pick(&mut h, Role::RadioButton, "Dig and fill");
    let before = toposolid(&h, id).shape.points.len();
    press(&mut h, "Dig");
    assert!(h.state().site.excavate.is_none(), "{}", h.state().status.text);
    let t = toposolid(&h, id);
    // An edit of the ground: nothing excavates it, and it has new points round the floor.
    assert!(t.excavated_by.is_empty() && t.shape.points.len() > before, "{}", h.state().status.text);
    let m = &h.state().session.model;
    let z = bimcraft_core::site::ground::Ground::read(m, Some(id)).height(P2(5000.0, 5000.0));
    assert_eq!(z.map(f64::round), Some(300.0), "the ground under the floor is at its underside");
    assert!(h.state().status.text.contains("reshaped"), "{}", h.state().status.text);
}

#[test]
fn excavate_keeps_the_ground_over_a_footing_unless_asked_and_says_so() {
    let script = format!("{}\nstrip_footing {}", ground(), json!({"points": [[2000, 5000], [8000, 5000]], "offset": 300}));
    let mut h = app(&script);
    let (id, footing) = (ids(&h, "toposolid")[0], ids(&h, "stripfooting")[0]);
    // The ground and the footing selected: Excavate goes straight to the box.
    h.state_mut().selection = vec![id, footing];
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Excavate");
    for said in ["Open to the air", "Keep the ground over it"] {
        assert!(h.query_by_role_and_label(Role::RadioButton, said).is_some(), "{said}");
    }
    // A footing is buried: the earth over it stays unless the other is chosen.
    assert_eq!(h.state().site.excavate.as_ref().map(|b| b.covered), Some(true));
    press(&mut h, "Dig");
    let t = toposolid(&h, id);
    assert_eq!((t.excavated_by.len(), t.dug_open.len()), (1, 0), "{}", h.state().status.text);
    // Asked again, open to the air: the ground over it goes too.
    h.state_mut().selection = vec![id, footing];
    h.run();
    press(&mut h, "Excavate");
    pick(&mut h, Role::RadioButton, "Open to the air");
    press(&mut h, "Dig");
    assert_eq!(toposolid(&h, id).dug_open.len(), 1, "{}", h.state().status.text);
}

#[test]
fn cut_geometry_cuts_the_ground_by_a_floor_picked_in_plan() {
    let (mut h, id, floor) = ground_and_floor();
    topmost(&mut h, "Modify");
    press_in_panel(&mut h, "Geometry", "Cut");
    press(&mut h, "Cut Geometry");
    // The ground is picked first, at its edge; then the floor by its outline.
    click(&mut h, P2(0.0, 1000.0));
    assert!(h.state().prompt().starts_with("Pick what cuts the ground"), "{}", h.state().prompt());
    click(&mut h, P2(3000.0, 5000.0));
    let t = toposolid(&h, id);
    let guid = h.state().session.model.guid(floor);
    assert_eq!((t.excavated_by.clone(), t.dug_open.len()), (vec![guid], 0), "{:?}", h.state().status);
    // Uncut takes it back.
    press_in_panel(&mut h, "Geometry", "Cut");
    press(&mut h, "Uncut Geometry");
    click(&mut h, P2(0.0, 1000.0));
    click(&mut h, P2(3000.0, 5000.0));
    assert!(toposolid(&h, id).excavated_by.is_empty(), "{:?}", h.state().status);
}

#[test]
fn excavate_picks_what_digs_in_the_3d_view_too() {
    // A floor standing clear over the ground, so its top is there to click.
    let script =
        format!("{}\nfloor {}", ground(), json!({"boundary": [[3000, 3000], [7000, 3000], [7000, 7000], [3000, 7000]], "offset": 2500}));
    let mut h = app(&script);
    let (id, floor) = (ids(&h, "toposolid")[0], ids(&h, "floor")[0]);
    press(&mut h, "Default 3D View");
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Excavate");
    let at = h.state().screen3([5000.0, 5000.0, 2500.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().tool, Tool::Excavate(id, vec![floor]), "{}", h.state().status.text);
    key(&mut h, Key::Enter);
    assert!(h.state().site.excavate.is_some(), "Enter finishes picking as the button does");
}

#[test]
fn graded_region_makes_the_proposed_ground_and_opens_shape_editing() {
    let (mut h, id) = on_ground();
    press(&mut h, "Site");
    press(&mut h, "Graded Region");
    // The box says what will happen before anything does, and offers the phases after the ground's.
    assert_eq!(ids(&h, "toposolid").len(), 1, "nothing is made until the box is accepted");
    assert!(h.query_by_label("What will happen").is_some());
    assert!(h.query_by_label_contains("Cut is the earth to dig out").is_some());
    assert_eq!(h.state().site.graded.as_ref().map(|b| b.phase.as_str()), Some("New Construction"));
    // Cancel leaves the ground alone.
    press(&mut h, "Cancel");
    assert!(h.state().site.graded.is_none() && ids(&h, "toposolid").len() == 1);
    press(&mut h, "Graded Region");
    press(&mut h, "Make Graded Region");
    assert!(h.state().site.graded.is_none(), "{}", h.state().status.text);
    let made = ids(&h, "toposolid");
    assert_eq!(made.len(), 2, "{}", h.state().status.text);
    let proposed = made.into_iter().find(|x| *x != id).unwrap();
    // The proposed ground is selected with Modify Sub Elements on; the existing one comes down in the next phase.
    assert_eq!((h.state().selection.clone(), h.state().tool.clone()), (vec![proposed], Tool::ModifySubElements));
    assert_eq!(toposolid(&h, proposed).graded_from, Some(h.state().session.model.guid(id)));
    assert_eq!(toposolid(&h, id).params.get("Phase Demolished"), Some(&json!("New Construction")));
    // Properties shows its Cut and Fill: nought while it is the ground over again.
    key(&mut h, Key::Escape);
    h.state_mut().selection = vec![proposed];
    h.run();
    assert!(h.query_by_label("Net Cut/Fill").is_some());
    // The existing ground, graded already, is not graded twice: the box says why.
    h.state_mut().selection = vec![id];
    h.run();
    assert!(h.query_by_label("Net Cut/Fill").is_none(), "the existing ground has no cut or fill of its own");
    press(&mut h, "Site");
    press(&mut h, "Graded Region");
    press(&mut h, "Make Graded Region");
    let said = h.state().site.graded.as_ref().and_then(|b| b.error.clone()).unwrap_or_default();
    assert!(said.contains("already graded"), "the box stays, and says why: {said}");
}

#[test]
fn flat_bottom_is_a_checkbox_and_an_elevation_in_properties() {
    let (mut h, id) = on_ground();
    assert!(h.query_by_role_and_label(Role::TextInput, "Bottom Elevation").is_none());
    h.get_by_role_and_label(Role::CheckBox, "Flat Bottom").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Flat Bottom");
    // Level where its lowest point's bottom was: 300 under the foot of the slope.
    assert_eq!(toposolid(&h, id).flat_bottom, Some(-300.0), "{}", h.state().status.text);
    type_into(&mut h, "Bottom Elevation", "-2000");
    key(&mut h, Key::Enter);
    assert_eq!(toposolid(&h, id).flat_bottom, Some(-2000.0), "{}", h.state().status.text);
    pick(&mut h, Role::CheckBox, "Flat Bottom");
    assert_eq!(toposolid(&h, id).flat_bottom, None);
}

#[test]
fn a_component_placed_over_the_ground_stands_on_it() {
    let (mut h, id) = on_ground();
    let ground = h.state().session.model.guid(id);
    // As it comes, Place on Toposolid is on: a chair placed over the ground is hosted on its top, on the slope.
    h.state_mut().selection.clear();
    h.state_mut().place_component(json!({"family": "Chair", "at": [5000, 5000], "level": 100000}), 0.0);
    h.run();
    let chairs = ids(&h, "component");
    assert_eq!(chairs.len(), 1, "{}", h.state().status.text);
    let hosted = |h: &Harness<BimApp>, c: Id| match h.state().session.model.elements.get(c) {
        Some(Element::Component(c)) => (c.host.map(|x| x.host.guid()), (c.offset * 100.0).round() / 100.0),
        other => panic!("{other:?}"),
    };
    assert_eq!(hosted(&h, chairs[0]), (Some(ground), 1000.0));
    // Off, it stands on the level; and past the ground's edge, on the level too.
    h.state_mut().place_on_ground = false;
    h.state_mut().place_component(json!({"family": "Chair", "at": [2000, 2000], "level": 100000}), 0.0);
    h.state_mut().place_on_ground = true;
    h.state_mut().place_component(json!({"family": "Chair", "at": [20000, 2000], "level": 100000}), 0.0);
    h.run();
    let chairs = ids(&h, "component");
    assert_eq!((hosted(&h, chairs[1]), hosted(&h, chairs[2])), ((None, 0.0), (None, 0.0)), "{}", h.state().status.text);
}

#[test]
fn a_plant_clicked_onto_sloping_ground_in_3d_stands_on_it() {
    let (mut h, id) = on_ground();
    let ground = h.state().session.model.guid(id);
    press(&mut h, "Default 3D View");
    h.state_mut().selection.clear();
    h.state_mut().place_plant("Plant", "Generic Shrub");
    h.run();
    // The ground rises 0.2 a mm to the east: 1000 up at its middle, a slope no level face would take.
    let at = h.state().screen3([5000.0, 5000.0, 1000.0]);
    click_at(&mut h, at);
    let made = ids(&h, "component");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let Some(Element::Component(c)) = h.state().session.model.elements.get(made[0]).cloned() else { panic!("a component") };
    assert_eq!(c.host.map(|x| x.host.guid()), Some(ground), "{c:?}");
    assert!(c.at.dist(P2(5000.0, 5000.0)) < 60.0 && (c.offset - 0.2 * c.at.0).abs() < 0.1, "{c:?}");
}

#[test]
fn a_plant_in_a_plan_of_another_level_stands_on_the_ground() {
    let (mut h, id) = on_ground();
    let ground = h.state().session.model.guid(id);
    let level = h.state_mut().run("level", json!({"name": "Up", "elevation": 3000})).unwrap()["id"].as_u64().unwrap() as Id;
    let hosts = |h: &Harness<BimApp>| -> Vec<Option<Guid>> {
        let m = &h.state().session.model;
        ids(h, "component")
            .into_iter()
            .map(|c| if let Some(Element::Component(c)) = m.elements.get(c) { c.host.map(|x| x.host.guid()) } else { None })
            .collect()
    };
    h.state_mut().open_sheet(crate::Sheet::Plan(level));
    h.state_mut().selection.clear();
    h.run();
    // A plant goes down to the ground; a chair stays on the plan's own level.
    h.state_mut().place_plant("Plant", "Generic Shrub");
    h.state_mut().place_component(json!({"family": "Plant", "type": "Generic Shrub", "at": [5000, 5000], "level": level}), 3000.0);
    assert_eq!(hosts(&h), [Some(ground)], "{}", h.state().status.text);
    h.state_mut().place_plant("Chair", "Chair 450 x 450");
    h.state_mut().place_component(json!({"family": "Chair", "at": [2000, 2000], "level": level}), 3000.0);
    assert_eq!(hosts(&h), [Some(ground), None], "{}", h.state().status.text);
}

#[test]
fn attach_base_takes_the_ground_as_its_target() {
    let script = format!("{}\nwall {}", ground(), json!({"points": [[1000, 5000], [9000, 5000]]}));
    let mut h = app(&script);
    let (id, wall) = (ids(&h, "toposolid")[0], ids(&h, "wall")[0]);
    h.state_mut().selection = vec![wall];
    h.run();
    // A top is not attached to the ground: it says so, and nothing changes.
    h.state_mut().attach_base = false;
    h.state_mut().attach_to(id);
    assert!(h.state().status.error && h.state().status.text.contains("walls' bases"), "{}", h.state().status.text);
    // Its base is: the wall's base then follows the slope.
    h.state_mut().attach_base = true;
    h.state_mut().attach_to(id);
    h.run();
    let m = &h.state().session.model;
    let w = m.wall(wall).cloned().unwrap();
    assert_eq!(w.attach_base, Some(m.guid(id)), "{}", h.state().status.text);
    assert!((bimcraft_core::walls::heights(m, &w).0 - 200.0).abs() < 30.0);
}

#[test]
fn a_click_inside_selects_the_toposolid() {
    let (mut h, id) = on_ground();
    h.state_mut().selection.clear();
    h.run();
    // Away from its edge and its contours (one every 500 mm of height: every 2.5 m here), on its open top.
    click(&mut h, P2(1300.0, 6200.0));
    assert_eq!(h.state().selection, vec![id]);
    // Outside its outline, nothing; with Select Elements by Face off, only its lines pick it.
    click(&mut h, P2(-800.0, 6200.0));
    assert!(h.state().selection.is_empty());
    h.state_mut().select_by_face = false;
    click(&mut h, P2(1300.0, 6200.0));
    assert!(h.state().selection.is_empty());
    click(&mut h, P2(0.0, 6200.0));
    assert_eq!(h.state().selection, vec![id], "its boundary still picks it");
}

#[test]
fn contours_show_in_shape_edit_mode() {
    let (mut h, id) = on_ground();
    let contours = |h: &Harness<BimApp>| {
        let view = bimcraft_core::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800 };
        let d = bimcraft_core::render::draw(&h.state().session.model, 100000, view);
        d.owners.iter().filter(|o| **o == Some(id)).count()
    };
    let before = contours(&h);
    assert!(before > 3, "its outline and a line at each contour height");
    // Modify Sub Elements on, and a point of it raised: the plan draws its contours still, the ones the raised top has.
    press(&mut h, "Modify | Toposolids");
    press(&mut h, "Modify Sub Elements");
    assert_eq!(h.state().tool, Tool::ModifySubElements);
    assert_eq!(contours(&h), before);
    h.state_mut().run("add_point", json!({"id": id, "at": [5000, 5000], "offset": 900})).unwrap();
    h.run();
    assert_eq!(h.state().tool, Tool::ModifySubElements, "still editing");
    assert!(contours(&h) > before, "{} lines, of {before}", contours(&h));
}

/// The toposolid selected with two label lines across its contours: at y 3 m and at y 7 m.
fn labelled() -> (Harness<'static, BimApp>, Id) {
    let (mut h, id) = on_ground();
    for y in [3000, 7000] {
        h.state_mut().run("label_contours", json!({"id": id, "from": [1000, y], "to": [9000, y]})).unwrap();
    }
    h.run();
    (h, id)
}

#[test]
fn tab_picks_a_contour_label_line_and_delete_takes_it_away() {
    let (mut h, id) = labelled();
    // Over the second line, Tab picks it; the toposolid stays the selection.
    hover(&mut h, P2(5000.0, 7000.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().site.label_picked, Some((id, 1)));
    assert_eq!(h.state().selection, vec![id]);
    // Delete takes that line, never the toposolid; the other line is left.
    key(&mut h, Key::Delete);
    let t = toposolid(&h, id);
    assert_eq!((t.labels.len(), t.labels[0].a), (1, P2(1000.0, 3000.0)), "{}", h.state().status.text);
    assert_eq!(h.state().site.label_picked, None);
    // One Undo puts it back.
    h.state_mut().run("undo", json!({})).unwrap();
    assert_eq!(toposolid(&h, id).labels.len(), 2);
    // Away from any label line, Tab picks none; nor on a toposolid that isn't selected or under the cursor.
    h.run();
    hover(&mut h, P2(5000.0, 5000.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().site.label_picked, None);
    // With nothing selected, Tab over a line picks it and selects its toposolid.
    h.state_mut().selection.clear();
    h.run();
    hover(&mut h, P2(5000.0, 3000.0));
    key(&mut h, Key::Tab);
    assert_eq!((h.state().site.label_picked, h.state().selection.clone()), (Some((id, 0)), vec![id]));
    // Selecting something else lets the line go.
    h.state_mut().selection.clear();
    h.run();
    assert_eq!(h.state().site.label_picked, None);
}

#[test]
fn right_click_offers_remove_contour_labels_on_a_labelled_toposolid() {
    let (mut h, id) = labelled();
    let offered = |h: &Harness<BimApp>| h.state().context_items().into_iter().flatten().any(|i| i.action == Action::RemoveContourLabels);
    assert!(offered(&h));
    h.state_mut().act(Action::RemoveContourLabels);
    h.run();
    assert!(toposolid(&h, id).labels.is_empty(), "{}", h.state().status.text);
    assert!(!offered(&h), "nothing left to remove");
    // One Undo brings both lines back.
    h.state_mut().run("undo", json!({})).unwrap();
    assert_eq!(toposolid(&h, id).labels.len(), 2);
}

#[test]
fn label_contours_draws_a_line_across_the_contours_in_two_clicks() {
    let (mut h, id) = on_ground();
    press(&mut h, "Site");
    press(&mut h, "Label Contours");
    assert!(matches!(h.state().tool, Tool::LabelContours(t, None) if t == id));
    click(&mut h, P2(1000.0, 5000.0));
    click(&mut h, P2(9000.0, 5000.0));
    assert_eq!(toposolid(&h, id).labels.len(), 1, "{}", h.state().status.text);
    assert!(matches!(h.state().tool, Tool::LabelContours(_, None)), "ready for the next line");
}

#[test]
fn simplify_surface_keeps_the_share_typed() {
    let (mut h, id) = on_ground();
    assert_eq!(toposolid(&h, id).shape.points.len(), 25);
    press(&mut h, "Site");
    press(&mut h, "Simplify Surface");
    type_into(&mut h, "Points to keep (%)", "40");
    press(&mut h, "OK");
    assert!(h.state().site_box_closed(), "{}", h.state().status.text);
    assert_eq!(toposolid(&h, id).shape.points.len(), 10);
}

#[test]
fn create_from_import_reads_a_points_file_onto_the_plans_level() {
    let dir = std::env::temp_dir().join(format!("bimcraft-site-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ground.csv");
    let mut text = String::from("x,y,z\n");
    for i in 0..=4 {
        for j in 0..=4 {
            text.push_str(&format!("{},{},{}\n", i * 5, j * 5, 100 + i));
        }
    }
    std::fs::write(&file, text).unwrap();
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Create from Import");
    type_into(&mut h, "Points file", &file.display().to_string());
    press(&mut h, "OK");
    let made = ids(&h, "toposolid");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert!(h.state().site_box_closed());
    assert_eq!(h.state().selection, made);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn create_from_import_drops_outliers_and_says_which() {
    let dir = std::env::temp_dir().join(format!("bimcraft-site-outliers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("spiked.xyz");
    // A gentle slope every metre, and one point 5 m up in the middle of a square.
    let mut text = String::new();
    for i in 0..=10 {
        for j in 0..=10 {
            text.push_str(&format!("{i} {j} {}\n", 0.01 * f64::from(i)));
        }
    }
    text.push_str("4.5 4.5 5.0\n");
    std::fs::write(&file, text).unwrap();
    let import = |keep_all: bool| {
        let mut h = app(BOX);
        press(&mut h, "Site");
        press(&mut h, "Create from Import");
        type_into(&mut h, "Points file", &file.display().to_string());
        if keep_all {
            pick(&mut h, Role::CheckBox, "Drop outliers");
        }
        press(&mut h, "OK");
        let made = ids(&h, "toposolid");
        assert_eq!(made.len(), 1, "{}", h.state().status.text);
        (toposolid(&h, made[0]).shape.points.len(), h.state().status.text.clone())
    };
    // Ticked as it comes: the spike is left out, and the status says where it stood.
    let (points, said) = import(false);
    assert_eq!(points, 121);
    assert!(said.starts_with("Left out 1 outliers: (") && said.contains("5000"), "{said}");
    // Unticked, every point comes in and nothing is said.
    let (points, said) = import(true);
    assert_eq!((points, said.as_str()), (122, ""));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn create_from_import_works_from_the_3d_view_on_the_level_picked_centred_by_default() {
    let dir = std::env::temp_dir().join(format!("bimcraft-site-3d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("far.xyz");
    // A survey's points 1 km east and 2 km north, 112 m up, in metres.
    let mut text = String::new();
    for i in 0..=4 {
        for j in 0..=4 {
            text.push_str(&format!("{} {} {}\n", 1000 + 5 * i, 2000 + 5 * j, 112.0 + 0.1 * f64::from(i)));
        }
    }
    std::fs::write(&file, text).unwrap();
    let mut h = app(BOX);
    press(&mut h, "Default 3D View");
    press(&mut h, "Site");
    press(&mut h, "Create from Import");
    type_into(&mut h, "Points file", &file.display().to_string());
    // Level 2, picked in the box.
    h.get_by_label("Level").click();
    h.run();
    // The drop-down's row: the one nearest under the box's Level, not the Project Browser's.
    let under = h.get_by_label("Level").rect().center();
    let level2 = h
        .get_all_by_label("Level 2")
        .map(|n| n.rect().center())
        .filter(|c| c.y > under.y)
        .min_by(|a, b| a.distance(under).total_cmp(&b.distance(under)))
        .unwrap();
    click_at(&mut h, level2);
    press(&mut h, "OK");
    let made = ids(&h, "toposolid");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let t = toposolid(&h, made[0]);
    let m = &h.state().session.model;
    assert_eq!(m.elevation(t.level), 3000.0, "on Level 2");
    // Center to Center: its middle on the origin, its lowest point on its level.
    let xs: Vec<f64> = t.boundary.iter().map(|p| p.0).collect();
    assert_eq!(
        (xs.iter().copied().fold(f64::INFINITY, f64::min), xs.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        (-10000.0, 10000.0)
    );
    assert_eq!(m.toposolid_range(&t).0, m.elevation(t.level));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_selected_toposolid_offers_shape_editing_and_a_subdivision_does_not() {
    let (mut h, ground) = on_ground();
    press(&mut h, "Modify | Toposolids");
    press(&mut h, "Add Point");
    assert_eq!(h.state().tool, Tool::AddPoint);
    key(&mut h, Key::Escape);
    h.state_mut().run("subdivide", json!({"id": ground, "boundary": [[2000, 2000], [6000, 2000], [6000, 6000], [2000, 6000]]}));
    let sub = ids(&h, "toposolid").into_iter().find(|id| *id != ground).unwrap();
    h.state_mut().selection = vec![sub];
    h.run();
    assert!(h.query_by_label("Add Point").is_none(), "a sub-division's top is its toposolid's");
}

#[test]
fn properties_set_a_toposolids_height_offset_and_a_subdivisions_offset() {
    let (mut h, ground) = on_ground();
    type_into(&mut h, "Height Offset From Level", "500");
    key(&mut h, Key::Enter);
    assert_eq!(toposolid(&h, ground).offset, 500.0, "{}", h.state().status.text);
    type_into(&mut h, "Contour Interval", "250");
    key(&mut h, Key::Enter);
    assert_eq!(toposolid(&h, ground).interval, 250.0, "{}", h.state().status.text);
    h.state_mut().run("subdivide", json!({"id": ground, "boundary": [[2000, 2000], [6000, 2000], [6000, 6000], [2000, 6000]]}));
    let sub = ids(&h, "toposolid").into_iter().find(|id| *id != ground).unwrap();
    h.state_mut().selection = vec![sub];
    h.run();
    assert!(h.query_by_role_and_label(Role::TextInput, "Height Offset From Level").is_none());
    type_into(&mut h, "Sub-Divide Offset", "150");
    key(&mut h, Key::Enter);
    assert_eq!(toposolid(&h, sub).offset, 150.0, "{}", h.state().status.text);
}

#[test]
fn sub_divide_takes_the_offset_typed_while_sketching() {
    let (mut h, ground) = on_ground();
    press(&mut h, "Site");
    press(&mut h, "Sub-Divide");
    type_into(&mut h, "Sub-Divide Offset", "-300");
    key(&mut h, Key::Enter);
    rectangle(&mut h, P2(2000.0, 2000.0), P2(6000.0, 6000.0));
    press(&mut h, "Finish Edit Mode");
    let sub = ids(&h, "toposolid").into_iter().find(|id| *id != ground);
    assert_eq!(sub.map(|id| toposolid(&h, id).offset), Some(-300.0), "{}", h.state().status.text);
}

#[test]
fn contour_display_says_where_the_heights_are_measured_from() {
    let (mut h, id) = on_ground();
    let name = toposolid(&h, id).type_name;
    h.state_mut().open_contour_display(&name);
    h.run();
    pick(&mut h, Role::ComboBox, "Measured From");
    press(&mut h, "Survey Point");
    type_into(&mut h, "Offset", "nonsense");
    press(&mut h, "OK");
    assert!(h.query_by_label("Offset: `nonsense` is not a length").is_some());
    type_into(&mut h, "Offset", "250");
    press(&mut h, "OK");
    let datum = h.state().session.model.types.toposolid[&name].contour_datum;
    assert_eq!((datum.origin, datum.at), (bimcraft_core::model::ContourOrigin::Survey, 250.0), "{}", h.state().status.text);
    // Opened again and taken as it is, the type keeps its datum.
    h.state_mut().open_contour_display(&name);
    h.run();
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.types.toposolid[&name].contour_datum, datum);
}

#[test]
fn contour_display_rows_go_on_the_toposolid_type() {
    let (mut h, id) = on_ground();
    let name = toposolid(&h, id).type_name;
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Contour Display").is_some(), "Type Properties has its row");
    press(&mut h, "Cancel");
    h.state_mut().open_contour_display(&name);
    h.run();
    press(&mut h, "Insert Row");
    press(&mut h, "OK");
    let rows = h.state().session.model.types.toposolid[&name].contours.clone();
    assert_eq!(rows.len(), 1, "{}", h.state().status.text);
    assert_eq!((rows[0].start, rows[0].stop, rows[0].interval), (0.0, 10_000_000.0, 1000.0));
}

#[test]
fn a_toposolid_types_layers_are_edited_and_one_of_them_made_variable() {
    use egui_kittest::kittest::{By, NodeT};
    let (mut h, id) = on_ground();
    // Properties draws its type's layers, top down, as a floor's.
    assert!(h.query_by_label("Layers, top down").is_some());
    let before = h.state().session.model.toposolid_volume(&toposolid(&h, id));
    press(&mut h, "Edit Type");
    // A layer on top of its structure, then the structure under it made the variable one.
    press(&mut h, "Insert Layer");
    let boxes = |h: &Harness<BimApp>| {
        h.query_all(By::new().role(Role::CheckBox).label("Variable")).map(|n| n.accesskit_node().id()).collect::<Vec<_>>()
    };
    assert_eq!(boxes(&h).len(), 2, "a Variable box beside each layer");
    let (top, under) = (boxes(&h)[0], boxes(&h)[1]);
    h.get_by(|n| n.id() == top).click();
    h.run();
    h.get_by(|n| n.id() == under).click();
    h.run();
    press(&mut h, "OK");
    let t = &h.state().session.model.types.toposolid["Generic - 300mm"];
    assert_eq!(t.layers.len(), 2, "{}", h.state().status.text);
    assert_eq!((t.layers[0].variable, t.layers[1].variable), (false, true), "one at most: the one ticked last");
    // Its bottom is level now, under the lowest point of its top: it holds the wedge of the slope more.
    let ground = toposolid(&h, id);
    let m = &h.state().session.model;
    assert!(m.toposolid_under(&ground).is_some());
    assert!(m.toposolid_volume(&ground) > before + 99.0e9, "{} against {before}", m.toposolid_volume(&ground));
}

/// The Site tab on a toposolid with a sub-division, Contour Display rows and labels, in the three looks, written to
/// `BIMCRAFT_SITE_DUMP` when it is set (nothing otherwise): the ribbon, the plan's contours, By Points' points and preview,
/// and Contour Display's box.
#[test]
fn site_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for look in ["Light", "Dark", "Dark UI, Light Canvas"] {
        let (mut h, id) = on_ground();
        let name = toposolid(&h, id).type_name;
        let rows = json!([{"start": 0, "stop": 10000, "interval": 1000}, {"start": 0, "stop": 10000, "interval": 250, "sub": "secondary"}]);
        h.state_mut().run("type", json!({"category": "toposolid", "name": name, "contours": rows})).unwrap();
        let square = json!([[1000, 1000], [3000, 1000], [3000, 9000], [1000, 9000]]);
        h.state_mut().run("subdivide", json!({"id": id, "boundary": square, "offset": 100})).unwrap();
        h.state_mut().run("label_contours", json!({"id": id, "from": [3500, 3000], "to": [9500, 3000]})).unwrap();
        press(&mut h, "View");
        press(&mut h, "Dark Mode");
        pick(&mut h, Role::RadioButton, look);
        h.state_mut().selection = vec![id];
        press(&mut h, "Site");
        let tag = look.replace([' ', ','], "");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("site-{tag}.png"))).unwrap();
        // By Points: four clicks at their heights, and the outline they would make.
        press(&mut h, "Toposolid");
        press(&mut h, "By Points");
        click(&mut h, P2(3500.0, 3500.0));
        type_into(&mut h, "Elevation:", "300");
        click(&mut h, P2(9000.0, 3500.0));
        type_into(&mut h, "Elevation:", "900");
        click(&mut h, P2(9000.0, 9000.0));
        type_into(&mut h, "Elevation:", "600");
        click(&mut h, P2(3500.0, 9000.0));
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("site-{tag}-points.png"))).unwrap();
        press(&mut h, "Cancel Edit Mode");
        h.state_mut().selection = vec![id];
        h.run();
        // Modify | Toposolids: Shape Editing, and Properties' Constraints.
        press(&mut h, "Modify | Toposolids");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("site-{tag}-modify.png"))).unwrap();
        press(&mut h, "Site");
        press(&mut h, "Create from Import");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("site-{tag}-import.png"))).unwrap();
        press(&mut h, "Cancel");
        h.state_mut().open_contour_display(&name);
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("site-{tag}-contour-display.png"))).unwrap();
        // The boxes that say what they will do: Graded Region, Excavate with sloped sides, and Excavate picking.
        press(&mut h, "Cancel");
        h.state_mut().selection = vec![id];
        h.run();
        press(&mut h, "Site");
        press(&mut h, "Graded Region");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("site-{tag}-graded-region.png"))).unwrap();
        press(&mut h, "Cancel");
        let slab = json!({"boundary": [[4500, 4500], [8500, 4500], [8500, 8500], [4500, 8500]], "offset": 500});
        let floor = h.state_mut().run("floor", slab).unwrap()["id"].as_u64().unwrap();
        h.state_mut().selection = vec![id];
        h.run();
        press(&mut h, "Site");
        press(&mut h, "Excavate");
        click(&mut h, P2(4500.0, 6000.0));
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("site-{tag}-excavate-pick.png"))).unwrap();
        assert_eq!(h.state().tool, Tool::Excavate(id, vec![floor]));
        press(&mut h, "Finish Picking");
        pick(&mut h, Role::RadioButton, "Sloped");
        type_into(&mut h, "Steepness (%):", "50");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("site-{tag}-excavate.png"))).unwrap();
    }
}
