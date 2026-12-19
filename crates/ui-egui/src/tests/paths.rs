//! Site > Path, driven as a user drives it: a centreline with a width and curbs, a paved area, and curbs on its
//! outline.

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

fn toposolid(h: &Harness<BimApp>, id: Id) -> bimcraft_core::model::Toposolid {
    match h.state().session.model.elements.get(id) {
        Some(Element::Toposolid(t)) => t.clone(),
        other => panic!("{id} is no toposolid: {other:?}"),
    }
}

#[test]
fn path_by_centreline_makes_a_path_of_the_width_typed_with_the_curbs_ticked() {
    let (mut h, ground) = on_slope();
    press(&mut h, "Site");
    press(&mut h, "Path");
    press(&mut h, "By Centreline");
    assert!(h.query_by_label("Modify | Create Path Centreline").is_some());
    type_into(&mut h, "Width:", "2400");
    type_into(&mut h, "Cross Slope %:", "3");
    pick(&mut h, Role::CheckBox, "Curb Left");
    press(&mut h, "Line");
    click(&mut h, P2(3000.0, 10000.0));
    click(&mut h, P2(17000.0, 10000.0));
    key(&mut h, Key::Escape);
    let steps = h.state().session.history().len();
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let made: Vec<Id> = ids(&h, "toposolid").into_iter().filter(|id| *id != ground).collect();
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(h.state().selection, made);
    assert_eq!(h.state().session.history().len(), steps + 1);
    let t = toposolid(&h, made[0]);
    let spec = t.path.expect("a path by its centreline");
    assert_eq!((spec.width, spec.cross_slope, spec.crown), (2400.0, 3.0, false));
    assert_eq!(spec.centreline, vec![P2(3000.0, 10000.0), P2(17000.0, 10000.0)]);
    assert!(spec.curbs.left.is_some() && spec.curbs.right.is_none());
    assert_eq!(t.boundary, vec![P2(3000.0, 8800.0), P2(17000.0, 8800.0), P2(17000.0, 11200.0), P2(3000.0, 11200.0)]);
    // A path that would leave the ground is refused in the sketch, which stays open.
    h.state_mut().selection = vec![ground];
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Path");
    press(&mut h, "By Centreline");
    press(&mut h, "Line");
    click(&mut h, P2(3000.0, 500.0));
    click(&mut h, P2(17000.0, 500.0));
    key(&mut h, Key::Escape);
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_some());
    assert!(h.state().status.error && h.state().status.text.contains("runs outside its toposolid"), "{}", h.state().status.text);
}

#[test]
fn path_by_centreline_works_on_flat_ground_with_nothing_typed() {
    // A new project's ground, flat, and the tool used as it comes: no width typed, the line's chain left open.
    let points = json!([[0, 0, 0], [0, 20000, 0], [20000, 0, 0], [20000, 20000, 0]]);
    let script = format!("toposolid {}", json!({"boundary": [[0, 0], [20000, 0], [20000, 20000], [0, 20000]], "points": points}));
    let mut h = app(&script);
    let ground = ids(&h, "toposolid")[0];
    h.state_mut().selection = vec![ground];
    h.state_mut().fit();
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Path");
    press(&mut h, "By Centreline");
    click(&mut h, P2(3000.0, 10000.0));
    click(&mut h, P2(17000.0, 10000.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let made: Vec<Id> = ids(&h, "toposolid").into_iter().filter(|id| *id != ground).collect();
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let t = toposolid(&h, made[0]);
    assert_eq!(t.path.as_ref().map(|p| p.width), Some(3000.0));
    assert_eq!(t.boundary, vec![P2(3000.0, 8500.0), P2(17000.0, 8500.0), P2(17000.0, 11500.0), P2(3000.0, 11500.0)]);
}

#[test]
fn path_by_area_makes_a_paved_area_and_add_curb_runs_a_kerb_round_it() {
    let (mut h, ground) = on_slope();
    press(&mut h, "Site");
    press(&mut h, "Path");
    press(&mut h, "By Area");
    assert!(h.query_by_label("Modify | Create Path Boundary").is_some());
    press(&mut h, "Rectangle");
    click(&mut h, P2(4000.0, 4000.0));
    click(&mut h, P2(10000.0, 8000.0));
    press(&mut h, "Finish Edit Mode");
    let made: Vec<Id> = ids(&h, "toposolid").into_iter().filter(|id| *id != ground).collect();
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let area = made[0];
    assert!(toposolid(&h, area).path.is_none());
    assert_eq!(h.state().selection, vec![area]);
    // The Curb box sets what Add Curb makes: a splayed one, 100 over the paving.
    press(&mut h, "Site");
    press(&mut h, "Path");
    press(&mut h, "Curb…");
    assert!(h.query_by_label("Curb").is_some());
    type_into(&mut h, "Reveal", "100");
    press(&mut h, "OK");
    press(&mut h, "Path");
    press(&mut h, "Add Curb All Round");
    let t = toposolid(&h, area);
    assert_eq!(t.curbs.len(), 1, "{}", h.state().status.text);
    assert_eq!((t.curbs[0].curb.reveal, t.curbs[0].curb.height, t.curbs[0].curb.width), (100.0, 300.0, 150.0));
    let run = bimcraft_core::site::path::length(&h.state().session.model, &t);
    assert!((run - 20000.0).abs() < 0.1, "all the way round a 6 m by 4 m area: {run}");
    press(&mut h, "Path");
    press(&mut h, "Remove Curbs");
    assert!(toposolid(&h, area).curbs.is_empty());
}
