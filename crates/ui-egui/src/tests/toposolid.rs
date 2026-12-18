//! The Site tab's ground tools, driven as a user drives them: Toposolid sketched and made, Sub-Divide inside the one
//! selected, Edit Boundary offered for it, Smooth Shading, Label Contours by two clicks, Simplify Surface and Create from
//! Import's box.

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
    format!("toposolid {}", json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]], "points": points, "interval": 500}))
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
/// `BIMCRAFT_SITE_DUMP` when it is set (nothing otherwise): the ribbon, the plan's contours, and Contour Display's box.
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
    }
}
