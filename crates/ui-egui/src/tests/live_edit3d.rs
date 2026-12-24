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

/// The mesh the view draws from now.
fn mesh_now(h: &Harness<BimApp>) -> Arc<bimcraft_core::view3d::gpu::Mesh> {
    match h.state().orbit.mesh.as_ref() {
        Some((_, Ok(mesh))) => Arc::clone(mesh),
        other => panic!("no mesh: {}", other.is_some()),
    }
}

#[test]
fn an_edit_on_the_card_is_a_patch_over_the_mesh_kept_until_editing_pauses() {
    let Some(gpu) = crate::gpu::headless() else {
        eprintln!("no graphics adapter here: the card's patch is not driven");
        return;
    };
    let mut h = app(BOX);
    // Columns beside the box, so that an edit reaches less than a quarter of the elements, past which the scene is made whole.
    for k in 0..60 {
        h.state_mut().run("column", json!({"at": [12_000 + 900 * (k % 10), 600 + 900 * (k / 10)]}));
    }
    let south = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    h.state_mut().run("modify", json!({"id": south, "top_level": null, "height": 3000}));
    h.state_mut().card = crate::gpu::Card::with(gpu);
    press(&mut h, "Default 3D View");
    let first = mesh_now(&h);
    // The south wall moved out: drawn as a patch over the mesh the card holds.
    h.state_mut().run("move", json!({"ids": [south], "by": [0, -1500]}));
    h.run_steps(3);
    assert!(h.state().orbit.on_card, "{:?}", h.state().card.note);
    let patched = h.state().orbit.patched.clone().expect("a patch");
    assert!(Arc::ptr_eq(&mesh_now(&h), &first), "the mesh on the card is kept");
    assert!(patched.gone.contains(&south));
    let (model, _) = held(&h);
    assert!(Arc::ptr_eq(&model, &h.state().session.model), "it stands for the model now");
    // Picked where the patch draws it, and not where it was.
    let moved = h.state().screen3([5000.0, -1600.0, 1500.0]);
    click_at(&mut h, moved);
    assert_eq!(h.state().selection, [south], "picked where it is now");
    let corner = h.state().orbit.rect.min + vec2(4.0, 4.0);
    click_at(&mut h, corner);
    // Near the top of the face it had: the default view looks down from the south, so lower the wall moved out stands in front.
    let was = h.state().screen3([5000.0, -100.0, 2900.0]);
    click_at(&mut h, was);
    assert!(!h.state().selection.contains(&south), "not where it was: {:?}", h.state().selection);
    // Another edit: a patch again, over the same mesh.
    h.state_mut().run("modify", json!({"id": south, "height": 4000}));
    h.run_steps(3);
    assert!(Arc::ptr_eq(&mesh_now(&h), &first), "still the mesh first made");
    assert!(!h.state().orbit.patched.as_ref().is_some_and(|p| Arc::ptr_eq(p, &patched)), "a patch of its own");
    // Editing pauses: the scene made whole, the patch let go, once the patch is big (a wall and its joins are, over a box).
    h.state_mut().orbit.patched_at = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(5));
    h.run_steps(4);
    assert!(h.state().orbit.patched.is_none(), "made whole");
    assert!(!Arc::ptr_eq(&mesh_now(&h), &first), "a mesh of the model now");
    let (model, scene) = held(&h);
    assert!(Arc::ptr_eq(&model, &h.state().session.model));
    let whole = bimcraft_core::view3d::Scene::new(&model);
    let cam = whole.fit(bimcraft_core::view3d::AZIMUTH, bimcraft_core::view3d::ELEVATION, 160, 120);
    assert!(scene.render(&cam, &[]).png().unwrap() == whole.render(&cam, &[]).png().unwrap(), "the scene made whole");
    let moved = h.state().screen3([5000.0, -1600.0, 3500.0]);
    click_at(&mut h, moved);
    assert_eq!(h.state().selection, [south], "and picked there");
}

#[test]
fn on_the_processor_an_edit_is_no_patch() {
    let mut h = view3d();
    let south = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    h.state_mut().run("move", json!({"ids": [south], "by": [0, -1500]}));
    h.run_steps(3);
    assert!(h.state().orbit.patched.is_none(), "the processor draws the scene brought up to date");
    let (model, _) = held(&h);
    assert!(Arc::ptr_eq(&model, &h.state().session.model));
}

#[test]
fn a_small_patch_is_kept_however_long_editing_pauses_and_a_big_one_made_whole() {
    let Some(gpu) = crate::gpu::headless() else {
        eprintln!("no graphics adapter here: the card's patch is not driven");
        return;
    };
    let mut h = app(BOX);
    // Many columns beside the box: one of them is a small share of the scene, a dozen a big one, and both less than a quarter
    // of the elements, past which an edit is made whole at once.
    for k in 0..300 {
        h.state_mut().run("column", json!({"at": [12_000 + 900 * (k % 20), 600 + 900 * (k / 20)]}));
    }
    let columns: Vec<Id> = h.state().session.model.elements.iter().filter(|(_, e)| e.category() == "column").map(|(id, _)| *id).collect();
    h.state_mut().card = crate::gpu::Card::with(gpu);
    press(&mut h, "Default 3D View");
    let first = mesh_now(&h);
    let pause = || std::time::Instant::now().checked_sub(std::time::Duration::from_secs(60));
    // One column moved: a patch, kept after a long pause, over the mesh first made.
    h.state_mut().run("move", json!({"ids": [columns[0]], "by": [0, 300]}));
    h.run_steps(3);
    let small = h.state().orbit.patched.clone().expect("a patch");
    assert!(
        !crate::orbit::big(&small),
        "{} of {} triangles, {} of {} elements",
        small.patch.triangles(),
        small.base.triangles(),
        small.gone.len(),
        small.base.owners.len()
    );
    h.state_mut().orbit.patched_at = pause();
    h.run_steps(4);
    assert!(h.state().orbit.patched.is_some(), "a small patch is kept");
    assert!(Arc::ptr_eq(&mesh_now(&h), &first), "and the mesh first made, never made again");
    // A dozen more: a big patch, made whole once editing pauses.
    h.state_mut().run("move", json!({"ids": columns[1..13], "by": [0, 300]}));
    h.run_steps(3);
    let big = h.state().orbit.patched.clone().expect("still a patch");
    assert!(crate::orbit::big(&big), "{} of {} triangles", big.patch.triangles(), big.base.triangles());
    h.state_mut().orbit.patched_at = pause();
    h.run_steps(4);
    assert!(h.state().orbit.patched.is_none(), "made whole");
    assert!(!Arc::ptr_eq(&mesh_now(&h), &first), "a mesh of the model now");
    let (model, _) = held(&h);
    assert!(Arc::ptr_eq(&model, &h.state().session.model));
}

#[test]
fn the_3d_view_opened_again_over_a_scene_already_made_comes_up() {
    let mut h = view3d();
    let (_, first) = held(&h);
    // As the app runs: on the worker, not where it is asked for.
    h.state_mut().orbit.in_background = true;
    h.state_mut().open_3d(None);
    let since = std::time::Instant::now();
    h.run_steps(2);
    while h.state().orbit.camera.is_none() && since.elapsed() < std::time::Duration::from_secs(20) {
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.run_steps(1);
    }
    assert!(h.state().orbit.camera.is_some(), "stood over the model, not left at Building 3D view");
    assert!(Arc::ptr_eq(&held(&h).1, &first), "over the scene it had");
}

#[test]
fn a_change_of_light_keeps_the_mesh_on_the_card_which_is_handed_the_light_as_it_draws() {
    use bimcraft_core::view3d::light::{Lit, toward};
    let Some(gpu) = crate::gpu::headless() else {
        eprintln!("no graphics adapter here: the card's light is not driven");
        return;
    };
    let mut h = app(BOX);
    for k in 0..60 {
        h.state_mut().run("column", json!({"at": [12_000 + 900 * (k % 10), 600 + 900 * (k / 10)]}));
    }
    // The view made, so the light alone changes after.
    h.state_mut().run("graphic_display_options", json!({"silhouette": 1}));
    h.state_mut().card = crate::gpu::Card::with(gpu);
    press(&mut h, "Default 3D View");
    let first = mesh_now(&h);
    for (azimuth, altitude) in [(200.0, 35.0), (90.0, 10.0)] {
        h.state_mut().run("graphic_display_options", json!({"light": {"azimuth": azimuth, "altitude": altitude}}));
        h.run_steps(3);
        assert!(h.state().orbit.on_card, "{:?}", h.state().card.note);
        assert!(Arc::ptr_eq(&mesh_now(&h), &first), "the mesh on the card is kept through a change of light");
        assert_eq!(h.state().card.gpu.as_ref().and_then(|g| g.light), Some(Lit::From(toward(azimuth, altitude))));
    }
    // Back to the viewer's: still the same mesh.
    h.state_mut().run("graphic_display_options", json!({"light": "viewer"}));
    h.run_steps(3);
    assert!(Arc::ptr_eq(&mesh_now(&h), &first));
    assert_eq!(h.state().card.gpu.as_ref().and_then(|g| g.light), Some(Lit::Viewer));
}
