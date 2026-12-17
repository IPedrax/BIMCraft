//! An edit in the 3D view leaves the view live: while the scene of the edited model is brought up to date on the worker, the
//! scene before it is drawn, turned and picked, never an element the edit removed; and the new scene takes its place once made.
//! Another project's model waits for its own scene, as a view opened afresh does.

use super::*;
use bimcraft_core::model::Model;

/// A point on the south wall's outer face (`BOX`'s walls are 200 mm thick about their lines).
const FACE: [f64; 3] = [5000.0, -100.0, 1500.0];

/// A drag with Shift and the middle button between points on screen, in steps: the view's turn.
fn turn(h: &mut Harness<BimApp>, a: Pos2, b: Pos2) {
    let mods = Modifiers::SHIFT;
    h.event(Event::ModifiersChanged(mods));
    h.hover_at(a);
    h.run_steps(1);
    h.event(Event::PointerButton { pos: a, button: PointerButton::Middle, pressed: true, modifiers: mods });
    h.run_steps(1);
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.event(Event::PointerMoved(a + (b - a) * t));
        h.run_steps(1);
    }
    h.event(Event::PointerButton { pos: b, button: PointerButton::Middle, pressed: false, modifiers: mods });
    h.run_steps(1);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(1);
}

/// The sample box's 3D view, open and made.
fn view3d() -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    shortcut(&mut h, "3D");
    assert_eq!(h.state().sheet, Sheet::View3D);
    assert!(h.state().orbit.scene.is_some(), "made");
    h
}

/// The scene the view holds, and the model it is of.
fn held(h: &Harness<BimApp>) -> (Arc<Model>, Arc<bimcraft_core::view3d::Scene>) {
    let (m, s) = h.state().orbit.scene.as_ref().expect("a scene");
    (Arc::clone(m), Arc::clone(s))
}

#[test]
fn an_edit_keeps_the_scene_before_drawn_turned_and_picked_until_its_own_is_made() {
    let mut h = view3d();
    let (_, first) = held(&h);
    let south = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    // An edit, its scene being made on the worker.
    h.state_mut().orbit.hold_build = true;
    h.state_mut().run("wall", json!({"points": [[0, 9000], [3000, 9000]]}));
    h.run_steps(2);
    assert_eq!(h.state().orbit.waiting, None, "no wait: the scene before is drawn");
    assert!(Arc::ptr_eq(&held(&h).1, &first), "the scene before is kept meanwhile");
    // Picked through the scene before.
    let at = h.state().screen3(FACE);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [south], "picked as the picture shows it");
    // Turned.
    let before = h.state().orbit.camera.unwrap();
    let at = h.state().screen3(FACE);
    turn(&mut h, at, at + vec2(90.0, 0.0));
    let turned = h.state().orbit.camera.unwrap();
    assert!((turned.azimuth - before.azimuth).abs() > 10.0, "the view turns meanwhile: {turned:?} from {before:?}");
    // Made: the scene of the model now, drawn and picked.
    h.state_mut().orbit.hold_build = false;
    h.state_mut().orbit.requested = None;
    h.run();
    let (model, scene) = held(&h);
    assert!(Arc::ptr_eq(&model, &h.state().session.model), "the scene of the model now");
    assert!(!Arc::ptr_eq(&scene, &first));
    assert_eq!(h.state().orbit.waiting, None);
    assert_eq!(h.state().orbit.camera.map(|c| c.azimuth), Some(turned.azimuth), "the turn is kept");
}

#[test]
fn an_element_an_edit_removed_is_not_picked_from_the_scene_before() {
    let mut h = view3d();
    let south = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    h.state_mut().orbit.hold_build = true;
    h.state_mut().run("delete", json!({"ids": [south]}));
    h.run_steps(2);
    assert_eq!(h.state().orbit.waiting, None, "the scene before is drawn");
    let at = h.state().screen3(FACE);
    click_at(&mut h, at);
    assert!(h.state().selection.is_empty(), "gone from the model, so not picked: {:?}", h.state().selection);
}

#[test]
fn another_project_waits_for_its_own_scene() {
    use crate::orbit::Waiting;
    let mut h = view3d();
    let mut other = bimcraft_core::engine::Session::new();
    other.execute("wall", &json!({"points": [[0, 0], [8000, 0], [8000, 5000]]})).unwrap();
    let other = (*other.model).clone();
    h.state_mut().session.reset(other, None);
    h.run_steps(2);
    assert!(h.state().orbit.scene.is_none(), "this project's scene is let go");
    h.state_mut().orbit.hold_build = true;
    shortcut(&mut h, "3D");
    h.run_steps(2);
    assert_eq!(h.state().orbit.waiting, Some(Waiting::Bare), "nothing of the project before is drawn");
}
