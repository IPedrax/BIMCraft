//! Site > Hardscape and Site > Curb, driven as a user drives them: paving by a centerline, as an area and by a sketch,
//! curbs put on edges and taken off, in a plan and in the 3D view.

use super::*;

/// A toposolid over a 20 m square rising 10 % to the east, selected.
fn on_slope() -> (Harness<'static, BimApp>, Id) {
    let points = json!([[0, 0, 0], [0, 20000, 0], [20000, 0, 2000], [20000, 20000, 2000]]);
    let script =
        format!("toposolid {}", json!({"boundary": [[0, 0], [20000, 0], [20000, 20000], [0, 20000]], "points": points, "interval": 0}));
    let mut h = app(&script);
    let id = ids(&h, "toposolid")[0];
    h.state_mut().selection = vec![id];
    h.state_mut().fit();
    h.run();
    (h, id)
}

/// A flat toposolid over a 20 m square, as a new project's ground comes.
fn on_flat() -> (Harness<'static, BimApp>, Id) {
    let points = json!([[0, 0, 0], [0, 20000, 0], [20000, 0, 0], [20000, 20000, 0]]);
    let script = format!("toposolid {}", json!({"boundary": [[0, 0], [20000, 0], [20000, 20000], [0, 20000]], "points": points}));
    let mut h = app(&script);
    let id = ids(&h, "toposolid")[0];
    h.state_mut().fit();
    h.run();
    (h, id)
}

fn paving(h: &Harness<BimApp>, id: Id) -> bimcraft_core::model::Floor {
    match h.state().session.model.elements.get(id) {
        Some(Element::Floor(f)) if f.hardscape.is_some() => f.clone(),
        other => panic!("{id} is no hardscape: {other:?}"),
    }
}

#[test]
fn hardscape_by_centerline_makes_paving_of_the_width_typed_that_stops_at_the_grounds_edge() {
    let (mut h, ground) = on_slope();
    press(&mut h, "Site");
    press(&mut h, "Hardscape");
    press(&mut h, "By Centerline (on Toposolid)");
    assert!(h.query_by_label("Modify | Create Hardscape Centerline").is_some());
    type_into(&mut h, "Width:", "2400");
    press(&mut h, "Line");
    // Begun past the ground's west edge: the paving starts at the edge.
    click(&mut h, P2(-400.0, 10000.0));
    click(&mut h, P2(15000.0, 10000.0));
    key(&mut h, Key::Escape);
    let steps = h.state().session.history().len();
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let made = ids(&h, "hardscape");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(ids(&h, "toposolid"), vec![ground], "paving is no sub-division");
    assert_eq!(h.state().selection, made);
    assert_eq!(h.state().session.history().len(), steps + 1);
    let f = paving(&h, made[0]);
    let spec = f.hardscape.clone().unwrap();
    assert_eq!((spec.width, spec.lift, spec.ground), (2400.0, 0.0, Some(h.state().session.model.guid(ground))));
    assert_eq!(spec.centreline, vec![P2(0.0, 10000.0), P2(15000.0, 10000.0)]);
    assert_eq!(f.boundary, vec![P2(0.0, 8800.0), P2(15000.0, 8800.0), P2(15000.0, 11200.0), P2(0.0, 11200.0)]);
    assert_eq!(f.type_name, "Paver - 75mm");
    // Its Properties are a hardscape's.
    assert!(h.query_by_label("Modify | Hardscape").is_some(), "its own category on the ribbon");
}

#[test]
fn hardscape_by_centerline_works_on_flat_ground_with_nothing_typed_or_selected() {
    // A new project's ground, flat, and the tool used as it comes: nothing selected (the one ground is taken), no width
    // typed, the line's chain left open.
    let (mut h, ground) = on_flat();
    press(&mut h, "Site");
    press(&mut h, "Hardscape");
    press(&mut h, "By Centerline (on Toposolid)");
    click(&mut h, P2(3000.0, 10000.0));
    click(&mut h, P2(17000.0, 10000.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let made = ids(&h, "hardscape");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let f = paving(&h, made[0]);
    assert_eq!(f.hardscape.as_ref().map(|s| s.width), Some(1500.0));
    assert_eq!(f.boundary, vec![P2(3000.0, 9250.0), P2(17000.0, 9250.0), P2(17000.0, 10750.0), P2(3000.0, 10750.0)]);
    // The ground is cut where the paving lies in it.
    let Some(Element::Toposolid(t)) = h.state().session.model.elements.get(ground) else { panic!() };
    assert_eq!(t.excavated_by, vec![h.state().session.model.guid(made[0])]);
}

#[test]
fn hardscape_by_area_lies_on_the_ground_and_curbs_go_on_its_edges_and_come_off_by_clicks() {
    let (mut h, _) = on_slope();
    press(&mut h, "Site");
    press(&mut h, "Hardscape");
    press(&mut h, "By Area (on Toposolid)");
    assert!(h.query_by_label("Modify | Create Hardscape Boundary").is_some());
    press(&mut h, "Rectangle");
    click(&mut h, P2(4000.0, 4000.0));
    click(&mut h, P2(10000.0, 8000.0));
    press(&mut h, "Finish Edit Mode");
    let made = ids(&h, "hardscape");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let f = paving(&h, made[0]);
    assert!(f.hardscape.as_ref().is_some_and(|s| s.centreline.is_empty() && s.ground.is_some()));
    assert!(!f.shape.points.is_empty(), "it follows the ground's slope");
    // Curb: its own button; Add to Edges stands one along each edge clicked.
    press(&mut h, "Site");
    press(&mut h, "Curb");
    assert_eq!(h.state().tool, Tool::Run("curb", None));
    press(&mut h, "Add to Edges");
    assert_eq!(h.state().tool, Tool::CurbEdges(false));
    click(&mut h, P2(7000.0, 4000.0));
    assert_eq!(ids(&h, "curb").len(), 1, "{}", h.state().status.text);
    click(&mut h, P2(10000.0, 6000.0));
    // The next edge's is the same curb, round the corner.
    let curbs = ids(&h, "curb");
    assert_eq!(curbs.len(), 1, "{}", h.state().status.text);
    let bends =
        |h: &Harness<BimApp>, id: Id| h.state().session.model.run_of(id).map_or(0, |r| r.curb.as_ref().map_or(0, |l| l.bends.len()));
    assert_eq!(bends(&h, curbs[0]), 1);
    assert_eq!(h.state().tool, Tool::CurbEdges(false), "the tool stays on for the next edge");
    // An edge that has one is said to have one.
    click(&mut h, P2(7000.0, 4000.0));
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(ids(&h, "curb").len(), 1);
    // Remove from Edges takes it off the edge clicked, and leaves the rest.
    press(&mut h, "Remove from Edges");
    click(&mut h, P2(7000.0, 4000.0));
    assert_eq!((ids(&h, "curb"), bends(&h, curbs[0])), (curbs.clone(), 0), "{}", h.state().status.text);
}

#[test]
fn one_click_curbs_a_whole_curve_and_space_mirrors_the_curb_selected() {
    // A half-round end on a straight-sided floor.
    let arc: Vec<[f64; 2]> = (0..=12)
        .map(|k| {
            let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * f64::from(k) / 12.0;
            [10000.0 + 3000.0 * a.cos(), 3000.0 + 3000.0 * a.sin()]
        })
        .collect();
    let mut ring = vec![[0.0, 6000.0], [0.0, 0.0]];
    ring.extend(arc);
    let mut h = app(&format!("floor {}", json!({"boundary": ring})));
    h.state_mut().fit();
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Curb");
    press(&mut h, "Add to Edges");
    h.state_mut().types.insert("curb", "Splayed 150 x 300".into());
    click(&mut h, P2(10000.0 + 3000.0 * (7.5f64).to_radians().cos(), 3000.0 + 3000.0 * (7.5f64).to_radians().sin()));
    let curbs = ids(&h, "curb");
    let edges = |h: &Harness<BimApp>| h.state().session.model.run_of(curbs[0]).and_then(|r| r.curb.clone()).unwrap().edges.len();
    assert_eq!((curbs.len(), edges(&h)), (1, 12), "{}", h.state().status.text);
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    // Selected, Space mirrors it where it stands, in one Undo step, and back.
    h.state_mut().selection = curbs.clone();
    h.run();
    assert!(h.state().prompt().contains("Space mirrors the curb"), "{}", h.state().prompt());
    let at = |h: &Harness<BimApp>| {
        let r = h.state().session.model.run_of(curbs[0]).unwrap();
        (r.start, r.curb.as_ref().is_some_and(|l| l.flip))
    };
    let (stands, _) = at(&h);
    assert!(stands.1 < -70.0 && !at(&h).1, "outside the floor: {stands:?}");
    key(&mut h, Key::Space);
    assert_eq!((h.state().session.history().last(), h.state().selection.clone()), (Some(&"Flip"), curbs.clone()));
    assert_eq!(at(&h), (stands, true));
    key(&mut h, Key::Space);
    assert_eq!(at(&h), (stands, false));
}

#[test]
fn a_click_on_a_circular_hole_curbs_all_round_it() {
    let hole: Vec<[f64; 2]> = (0..36)
        .map(|k| {
            let a = std::f64::consts::TAU * f64::from(k) / 36.0;
            [5000.0 + 1500.0 * a.cos(), 5000.0 + 1500.0 * a.sin()]
        })
        .collect();
    let paving = json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]], "openings": [hole]});
    let mut h = app(&format!("hardscape {paving}"));
    h.state_mut().fit();
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Curb");
    press(&mut h, "Add to Edges");
    let a = 5.0f64.to_radians();
    click(&mut h, P2(5000.0 + 1500.0 * a.cos(), 5000.0 + 1500.0 * a.sin()));
    let curbs = ids(&h, "curb");
    assert_eq!(curbs.len(), 1, "{}", h.state().status.text);
    let line = h.state().session.model.run_of(curbs[0]).and_then(|r| r.curb.clone()).unwrap();
    assert!(line.closed && line.edges == (4..40).collect::<Vec<usize>>(), "{line:?}");
    press(&mut h, "Remove from Edges");
    click(&mut h, P2(5000.0 + 1500.0 * a.cos(), 5000.0 + 1500.0 * a.sin()));
    assert!(ids(&h, "curb").is_empty(), "{}", h.state().status.text);
}

#[test]
fn a_curb_types_shape_is_picked_from_pictures() {
    let mut h = app(r#"curb {"points": [[0, 0], [4000, 0]]}"#);
    h.state_mut().selection = ids(&h, "curb");
    h.run();
    press(&mut h, "Edit Type");
    let shape = |h: &Harness<BimApp>| h.state().session.model.types.runs["curb"]["Curb 150 x 300"].profile.as_ref().map(|p| p.shape.word());
    assert_eq!(shape(&h), None);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Shape").click();
    h.run();
    for name in ["Square", "Splayed", "Half Battered", "Bullnose"] {
        assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, name).is_some(), "no picture of {name}");
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Bullnose").click();
    h.run();
    press(&mut h, "OK");
    assert_eq!(shape(&h), Some("Bullnose"));
}

#[test]
fn hardscape_by_sketch_is_drawn_free_as_a_floor_is() {
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Hardscape");
    press(&mut h, "By Sketch");
    assert!(h.query_by_label("Modify | Create Hardscape Boundary").is_some());
    type_into(&mut h, "Offset from Level:", "50");
    press(&mut h, "Rectangle");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(4000.0, 3000.0));
    press(&mut h, "Finish Edit Mode");
    let made = ids(&h, "hardscape");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let f = paving(&h, made[0]);
    assert_eq!((f.hardscape.clone().unwrap().ground, f.offset), (None, 50.0));
    assert!(ids(&h, "floor").is_empty(), "paving is not listed with the floors");
}

#[test]
fn the_site_tools_take_their_points_in_the_3d_view() {
    let (mut h, ground) = on_flat();
    press(&mut h, "Default 3D View");
    h.state_mut().selection = vec![ground];
    h.run();
    // Ground Height reads the ground where the picture shows it.
    press(&mut h, "Site");
    press(&mut h, "Surface Tools");
    press(&mut h, "Ground Height");
    let at = h.state().screen3([5000.0, 5000.0, 0.0]);
    click_at(&mut h, at);
    assert!(h.state().status.text.starts_with("Ground:") && !h.state().status.error, "{}", h.state().status.text);
    key(&mut h, Key::Escape);
    // Hardscape By Area, sketched in the 3D view on the ground.
    h.state_mut().selection = vec![ground];
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Hardscape");
    press(&mut h, "By Area (on Toposolid)");
    assert_eq!(h.state().sheet, Sheet::View3D, "the sketch stays in the 3D view: {}", h.state().status.text);
    assert!(h.state().sketch.is_some(), "{}", h.state().status.text);
    press(&mut h, "Rectangle");
    let a = h.state().screen3([4000.0, 4000.0, 0.0]);
    click_at(&mut h, a);
    let b = h.state().screen3([10000.0, 8000.0, 0.0]);
    click_at(&mut h, b);
    press(&mut h, "Finish Edit Mode");
    let made = ids(&h, "hardscape");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let f = paving(&h, made[0]);
    let (lo, hi) = f.boundary.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), q| {
        (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
    });
    assert!(lo.dist(P2(4000.0, 4000.0)) < 60.0 && hi.dist(P2(10000.0, 8000.0)) < 60.0, "{lo:?} {hi:?}");
    // Curb's Add to Edges takes the edge clicked in the 3D view.
    press(&mut h, "Site");
    press(&mut h, "Curb");
    press(&mut h, "Add to Edges");
    let edge = h.state().screen3([(lo.0 + hi.0) / 2.0, lo.1, 75.0]);
    click_at(&mut h, edge);
    assert_eq!(ids(&h, "curb").len(), 1, "{}", h.state().status.text);
}

#[test]
fn a_toposolid_is_sketched_and_made_by_points_in_the_3d_view() {
    let mut h = app("");
    press(&mut h, "Default 3D View");
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    press(&mut h, "By Sketch");
    assert!(h.state().sketch.is_some(), "{}", h.state().status.text);
    assert_eq!(h.state().sheet, Sheet::View3D);
    press(&mut h, "Rectangle");
    let a = h.state().screen3([0.0, 0.0, 0.0]);
    click_at(&mut h, a);
    let b = h.state().screen3([8000.0, 6000.0, 0.0]);
    click_at(&mut h, b);
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "toposolid").len(), 1, "{}", h.state().status.text);
    // By Points: each click a point at the Options Bar's elevation.
    key(&mut h, Key::Escape);
    h.state_mut().selection.clear();
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    press(&mut h, "By Points");
    for q in [[12000.0, 0.0], [16000.0, 0.0], [16000.0, 4000.0], [12000.0, 4000.0]] {
        let at = h.state().screen3([q[0], q[1], 0.0]);
        click_at(&mut h, at);
    }
    assert_eq!(h.state().pending_toposolid_points(), 4, "{}", h.state().status.text);
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "toposolid").len(), 2, "{}", h.state().status.text);
}

/// Pictures of Hardscape and Curb in the window, for a person to look at: written only when `BIMCRAFT_SITE_DUMP` names
/// a folder.
#[test]
fn hardscape_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("hardscape-{name}.png"))).unwrap();
    };
    let (mut h, ground) = on_slope();
    press(&mut h, "Site");
    press(&mut h, "Hardscape");
    save(&mut h, "choices");
    press(&mut h, "By Centerline (on Toposolid)");
    type_into(&mut h, "Width:", "2400");
    press(&mut h, "Line");
    click(&mut h, P2(-400.0, 6000.0));
    click(&mut h, P2(8000.0, 6000.0));
    click(&mut h, P2(12000.0, 10000.0));
    save(&mut h, "centerline");
    key(&mut h, Key::Escape);
    press(&mut h, "Finish Edit Mode");
    let path = ids(&h, "hardscape")[0];
    save(&mut h, "made");
    h.state_mut()
        .run("hardscape", json!({"host": ground, "boundary": [[12000, 13000], [18000, 13000], [18000, 18000], [12000, 18000]]}))
        .unwrap();
    h.state_mut().run("curb", json!({"host": path, "type": "Splayed 150 x 300"})).unwrap();
    h.state_mut().selection.clear();
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Curb");
    press(&mut h, "Add to Edges");
    click(&mut h, P2(15000.0, 13000.0));
    click(&mut h, P2(18000.0, 15000.0));
    h.hover_at(h.state().screen(P2(15000.0, 18000.0)));
    save(&mut h, "curb-edges");
    key(&mut h, Key::Escape);
    // A curb's Type Properties: its shape, sizes, Vertical Offset and material.
    let curb = ids(&h, "curb")[0];
    h.state_mut().selection = vec![curb];
    h.run();
    press(&mut h, "Edit Type");
    save(&mut h, "curb-type");
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Shape").click();
    h.run();
    save(&mut h, "curb-shapes");
    key(&mut h, Key::Escape);
    press(&mut h, "Cancel");
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Type Selector").click();
    h.run();
    save(&mut h, "curb-types");
    key(&mut h, Key::Escape);
    press(&mut h, "Default 3D View");
    h.run_steps(6);
    save(&mut h, "3d");
}

#[test]
fn a_toposolid_is_split_and_its_boundary_edited_in_the_3d_view() {
    let (mut h, ground) = on_flat();
    press(&mut h, "Default 3D View");
    h.state_mut().selection = vec![ground];
    h.run();
    // Edit Boundary keeps the sketch in the 3D view, its lines on the ground's own plane.
    press(&mut h, "Modify | Toposolids");
    press(&mut h, "Edit Boundary");
    assert_eq!(h.state().sheet, Sheet::View3D, "{}", h.state().status.text);
    assert!(h.state().sketch_surface().is_some(), "a plane to draw its outline on");
    press(&mut h, "Cancel Edit Mode");
    // Split: a line drawn across it in the 3D view cuts it in two.
    h.state_mut().selection = vec![ground];
    h.run();
    press(&mut h, "Modify | Toposolids");
    press(&mut h, "Split Toposolid");
    assert!(h.state().sketch_surface().is_some(), "{}", h.state().status.text);
    let a = h.state().screen3([10000.0, -1000.0, 0.0]);
    click_at(&mut h, a);
    let b = h.state().screen3([10000.0, 21000.0, 0.0]);
    click_at(&mut h, b);
    key(&mut h, Key::Escape);
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "toposolid").len(), 2, "{}", h.state().status.text);
}
