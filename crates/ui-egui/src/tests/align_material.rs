//! Align Material driven by hand: from the right click menu, a face lit and clicked in a plan, an elevation and the 3D view, its
//! point and its line dragged, Finish, Cancel, Esc and the Options Bar.
use super::*;
use bimcraft_core::view3d::face_align::{Face, Faces};

/// A wall of bricks, a round column of them, a tiled floor and an elevation from the south.
const SCENE: &str = r#"type {"category": "wall", "name": "Bricks", "layers": [{"function": "structure", "material": "Brick", "thickness": 200}]}
type {"category": "floor", "name": "Paved", "layers": [{"function": "structure", "material": "Brick", "thickness": 200}]}
type {"category": "column", "name": "Round brick", "round": true, "width": 900, "material": "Brick"}
wall {"points": [[0, 0], [6000, 0]], "type": "Bricks", "height": 3000}
column {"at": [8000, 0], "type": "Round brick", "height": 3000}
floor {"boundary": [[0, 1000], [6000, 1000], [6000, 5000], [0, 5000]], "type": "Paved"}
elevation {"at": [4000, -4000], "facing": "south"}"#;

fn start(h: &mut Harness<BimApp>, id: Id) {
    h.state_mut().selection = vec![id];
    h.run();
    assert!(menu_has(h, crate::context::Action::AlignMaterial));
    h.state_mut().act(crate::context::Action::AlignMaterial);
    h.run();
    assert_eq!(h.state().tool, Tool::AlignMaterial);
}

fn menu_has(h: &Harness<BimApp>, action: crate::context::Action) -> bool {
    h.state().context_items().iter().flatten().any(|i| i.action == action)
}

fn pull(h: &mut Harness<BimApp>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for t in [0.2, 0.5, 0.8, 1.0] {
        h.hover_at(from + (to - from) * t);
        h.run();
    }
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
}

fn tap(h: &mut Harness<BimApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    assert!(h.state().aligning.lit().is_some(), "a face lights there");
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
    assert!(h.state().aligning.editing(), "{}", h.state().status.text);
}

/// The face of element `id` nearest `p`, as the model holds it.
fn face(h: &Harness<BimApp>, id: Id, p: [f64; 3], way: [f64; 3]) -> Face {
    let m = &h.state().session.model;
    Faces::of(m, id).unwrap().at(m, p, Some(way)).unwrap()
}

fn close(a: [f64; 3], b: [f64; 3], by: f64) {
    assert!((0..3).all(|k| (a[k] - b[k]).abs() <= by), "{a:?}, not {b:?}");
}

#[test]
fn a_floors_paving_is_dragged_turned_and_scaled_in_a_plan_and_finish_is_one_undo_step() {
    let mut h = wide(SCENE);
    let floor = ids(&h, "floor")[0];
    let before = h.state().session.model.elements.get(floor).cloned();
    let up = [0.0, 0.0, 1.0];
    start(&mut h, floor);
    let at = |h: &Harness<BimApp>, x: f64, y: f64| h.state().screen(P2(x, y));
    let q = at(&h, 2000.0, 2000.0);
    tap(&mut h, q);
    let [from, _] = h.state().aligning.gizmo().unwrap();
    let (a, b) = (at(&h, from[0], from[1]), at(&h, 3000.0, 3000.0));
    pull(&mut h, a, b);
    let [now, end] = h.state().aligning.gizmo().unwrap();
    close(now, [3000.0, 3000.0, 0.0], 30.0);
    close(face(&h, floor, now, up).point(face(&h, floor, now, up).start), now, 0.01);
    // Twice as long, straight up the plan: a quarter turn, twice the size.
    let long = end[0] - now[0];
    let (a, b) = (at(&h, end[0], end[1]), at(&h, now[0], now[1] + 2.0 * long));
    pull(&mut h, a, b);
    let f = face(&h, floor, now, up);
    assert_eq!(f.angle, 90.0);
    assert!((f.scale - 2.0).abs() < 0.05, "{}", f.scale);
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().tool, Tool::Modify);
    assert_eq!(h.state().selection, [floor], "it stays selected");
    h.state_mut().run("undo", json!({}));
    assert_eq!(json!(h.state().session.model.elements.get(floor)), json!(before), "one step takes it all back");
}

#[test]
fn a_corner_of_the_face_draws_the_point_in() {
    let mut h = wide(SCENE);
    let floor = ids(&h, "floor")[0];
    start(&mut h, floor);
    let q = h.state().screen(P2(2000.0, 2000.0));
    tap(&mut h, q);
    let [from, _] = h.state().aligning.gizmo().unwrap();
    let (a, b) = (h.state().screen(P2(from[0], from[1])), h.state().screen(P2(6000.0, 5000.0)));
    pull(&mut h, a, b + vec2(-4.0, 3.0));
    close(h.state().aligning.gizmo().unwrap()[0], [6000.0, 5000.0, 0.0], 0.01);
}

#[test]
fn a_walls_side_is_aligned_in_an_elevation_and_cancel_puts_it_back() {
    let mut h = wide(SCENE);
    let wall = ids(&h, "wall")[0];
    let view = ids(&h, "elevation")[0];
    by_camera::open(&mut h, view);
    h.run();
    let before = json!(h.state().session.model.elements.get(wall));
    start(&mut h, wall);
    let at = |h: &Harness<BimApp>, x: f64, z: f64| by_camera::px(h, view, [x, -100.0, z]);
    let q = at(&h, 3000.0, 1500.0);
    tap(&mut h, q);
    let [from, _] = h.state().aligning.gizmo().unwrap();
    let (a, b) = (at(&h, from[0], from[2]), at(&h, 4000.0, 1000.0));
    pull(&mut h, a, b);
    close(h.state().aligning.gizmo().unwrap()[0], [4000.0, -100.0, 1000.0], 40.0);
    assert!(face(&h, wall, [4000.0, -100.0, 1000.0], [0.0, -1.0, 0.0]).told);
    h.state_mut().cancel_align_material();
    h.run();
    assert_eq!(h.state().tool, Tool::Modify);
    assert_eq!(json!(h.state().session.model.elements.get(wall)), before);
}

#[test]
fn a_round_columns_side_is_aligned_in_the_3d_view_and_the_options_bar_types_it() {
    let mut h = wide(SCENE);
    let column = ids(&h, "column")[0];
    press(&mut h, "Default 3D View");
    start(&mut h, column);
    // The side toward the camera, half way up.
    let cam = h.state().orbit.camera().unwrap();
    let eye = cam.point_at((f64::from(cam.width) / 2.0, f64::from(cam.height) / 2.0), 1e5);
    let d = P2(eye[0] - 8000.0, eye[1]).unit();
    let on = [8000.0 + 450.0 * d.0, 450.0 * d.1, 1500.0];
    let place = |h: &Harness<BimApp>, p: [f64; 3]| h.state().screen3(p);
    let q = place(&h, on);
    tap(&mut h, q);
    let [from, _] = h.state().aligning.gizmo().unwrap();
    let higher = [on[0], on[1], 2000.0];
    let (a, b) = (place(&h, from), place(&h, higher));
    pull(&mut h, a, b);
    close(h.state().aligning.gizmo().unwrap()[0], higher, 60.0);
    let way = [d.0, d.1, 0.0];
    assert!(face(&h, column, higher, way).told);
    assert_eq!(h.state().aligning.edited().map(|f| f.id), Some(column));
    // Esc: as it was.
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(!face(&h, column, higher, way).told);
}

#[test]
fn a_face_with_nothing_to_align_says_so_and_an_annotation_isnt_offered_it() {
    let mut h = wide(
        "wall {\"points\": [[0, 0], [6000, 0]]}\nfloor {\"boundary\": [[0, 1000], [6000, 1000], [6000, 5000], [0, 5000]]}\ntext {\"at\": [3000, 7000], \"text\": \"Note\"}",
    );
    let floor = ids(&h, "floor")[0];
    let note = ids(&h, "text")[0];
    h.state_mut().selection = vec![note];
    h.run();
    assert!(!menu_has(&h, crate::context::Action::AlignMaterial));
    start(&mut h, floor);
    let q = h.state().screen(P2(2000.0, 2000.0));
    h.hover_at(q);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: q, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
    let shows = h.state().aligning.editing() || h.state().status.text.contains("no picture");
    assert!(shows, "{}", h.state().status.text);
}

/// The edit mode to look at, in the 3D view and in an elevation: `BIMCRAFT_ALIGN_DUMP` is the folder.
#[test]
fn an_align_material_gallery() {
    let Ok(folder) = std::env::var("BIMCRAFT_ALIGN_DUMP") else { return };
    let mut h = wide(SCENE);
    let wall = ids(&h, "wall")[0];
    let view = ids(&h, "elevation")[0];
    let shot = |h: &mut Harness<BimApp>, name: &str| h.render().unwrap().save(std::path::Path::new(&folder).join(name)).unwrap();
    by_camera::open(&mut h, view);
    start(&mut h, wall);
    let q = by_camera::px(&h, view, [3000.0, -100.0, 1500.0]);
    h.hover_at(q);
    h.run();
    shot(&mut h, "elevation-hover.png");
    tap(&mut h, q);
    shot(&mut h, "elevation-edit.png");
    h.state_mut().cancel_align_material();
    press(&mut h, "Default 3D View");
    start(&mut h, wall);
    let q = h.state().screen3([3000.0, -100.0, 1500.0]);
    tap(&mut h, q);
    let end = h.state().aligning.gizmo().unwrap()[1];
    let (a, b) = (h.state().screen3(end), h.state().screen3([end[0] + 500.0, end[1], end[2] + 600.0]));
    h.hover_at(a);
    h.run();
    h.event(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    h.hover_at(a + (b - a) * 0.5);
    h.run();
    h.hover_at(b);
    h.run();
    shot(&mut h, "3d-drag.png");
    h.event(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    shot(&mut h, "3d-edit.png");
}
