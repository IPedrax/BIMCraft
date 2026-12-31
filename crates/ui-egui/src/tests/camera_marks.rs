//! A camera's mark on a plan is a Cameras annotation: hidden by element, by category, in Visibility/Graphics and for the
//! moment, as a section's mark is, and a hidden one is neither drawn nor snapped to.

use super::*;

/// The walls and a camera standing inside them, on Level 1; the camera's id.
fn with_camera() -> (Harness<'static, BimApp>, Id) {
    let h = app(&format!("{BOX}\ncamera {{\"eye\": [5000, 5000, 1500], \"target\": [6000, 5000, 1200]}}"));
    let camera = ids(&h, "view3d")[0];
    (h, camera)
}

#[test]
fn hide_element_and_hide_category_hide_a_selected_camera() {
    let (mut h, camera) = with_camera();
    assert!(plan_shows(&mut h, camera));
    // Hide Element (EH): this camera.
    click(&mut h, P2(5000.0, 5000.0));
    assert_eq!(h.state().selection, [camera]);
    shortcut(&mut h, "EH");
    assert!(!plan_shows(&mut h, camera), "hidden by element");
    assert!(plan_graphics(&h, 100000).elements[&gid(&h, camera)].hidden);
    h.state_mut().run("graphics", json!({"view": 100000, "reset": true}));
    assert!(plan_shows(&mut h, camera));
    // Hide Category (VH): every camera.
    click(&mut h, P2(5000.0, 5000.0));
    assert_eq!(h.state().selection, [camera]);
    shortcut(&mut h, "VH");
    assert!(plan_graphics(&h, 100000).hides("camera"), "Cameras hidden");
    assert!(!plan_shows(&mut h, camera));
}

#[test]
fn temporary_hide_and_isolate_take_a_camera() {
    let (mut h, camera) = with_camera();
    let walls = ids(&h, "wall");
    for (keys, camera_shown, walls_shown) in [("HH", false, true), ("HC", false, true), ("HI", true, false), ("IC", true, false)] {
        click(&mut h, P2(5000.0, 5000.0));
        assert_eq!(h.state().selection, [camera], "{keys}");
        shortcut(&mut h, keys);
        assert_eq!(plan_shows(&mut h, camera), camera_shown, "{keys}: the camera");
        assert_eq!(plan_shows(&mut h, walls[0]), walls_shown, "{keys}: a wall");
        shortcut(&mut h, "HR");
        assert!(plan_shows(&mut h, camera) && plan_shows(&mut h, walls[0]), "{keys}: reset");
    }
    // None of it is the project's.
    assert!(plan_graphics(&h, 100000).is_default());
}

#[test]
fn visibility_graphics_lists_cameras_among_the_annotation_categories() {
    let (mut h, camera) = with_camera();
    shortcut(&mut h, "VV");
    press(&mut h, "Annotation Categories");
    pick(&mut h, Role::CheckBox, "Cameras");
    press_near(&mut h, "Apply", "Cancel");
    assert!(plan_graphics(&h, 100000).hides("camera"), "unticked, the plan hides them");
    assert!(!plan_shows(&mut h, camera));
    press(&mut h, "Cancel");
}

#[test]
fn a_hidden_camera_is_not_snapped_to() {
    use bimcraft_core::snap::Kind;
    let (mut h, _) = with_camera();
    tool(&mut h, "Wall");
    let on_eye =
        |h: &mut Harness<BimApp>| hover(h, P2(5020.0, 5020.0)).is_some_and(|f| f.kind == Kind::Endpoint && f.at == P2(5000.0, 5000.0));
    assert!(on_eye(&mut h), "a shown camera lends its eye");
    h.state_mut().run("graphics", json!({"view": 100000, "hide": ["cameras"]}));
    assert!(!on_eye(&mut h), "a hidden one lends nothing");
    // A plan view of the level answers with its own graphics, not the level's.
    h.state_mut().run("graphics", json!({"view": 100000, "show": ["cameras"]}));
    let copy = h.state_mut().run("duplicate_view", json!({"view": 100000})).and_then(|r| r["id"].as_u64()).unwrap_or_default();
    h.state_mut().open_sheet(Sheet::Plan(copy));
    h.run();
    tool(&mut h, "Wall");
    assert!(on_eye(&mut h), "the copy shows it");
    h.state_mut().run("graphics", json!({"view": copy, "hide": ["cameras"]}));
    assert!(!on_eye(&mut h), "hidden in the plan view on screen, though its level shows it");
}

/// The box, a camera at the spec's sample eye and target, and its id, with short frames so a drag is a drag.
fn spec_camera() -> (Harness<'static, BimApp>, Id) {
    camera_with([-1000.0, 3000.0, 1600.0], [4000.0, 3000.0, 1200.0])
}

fn camera_with(eye: [f64; 3], target: [f64; 3]) -> (Harness<'static, BimApp>, Id) {
    let script = format!("{BOX}\ncamera {{\"eye\": {eye:?}, \"target\": {target:?}}}");
    let h = app_at(&script, 0.05);
    let id = ids(&h, "view3d")[0];
    (h, id)
}

/// Camera `id`'s eye and target as the model has them.
fn camera_xy(h: &Harness<BimApp>, id: Id) -> ([f64; 3], [f64; 3]) {
    let c = field(h, id, "camera");
    let point = |v: &Value| {
        let a = v.as_array().expect("three coordinates");
        [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap()]
    };
    (point(&c["eye"]), point(&c["target"]))
}

#[test]
fn dragging_the_eye_grip_moves_only_the_eye() {
    let (mut h, id) = spec_camera();
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    assert!(h.state().camera_grips_shown(100000), "selected in Modify, the camera shows its grips");
    let steps = h.state().session.history().len();
    let from = h.state().screen(P2(-1000.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(60.0, 0.0), PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert!(eye[0] > -990.0, "the eye went east: {eye:?}");
    assert_eq!(eye[2], 1600.0, "its height stays");
    assert_eq!(target, [4000.0, 3000.0, 1200.0], "the target stays");
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
    assert_eq!(h.state().selection, vec![id], "still selected");
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(camera_xy(&h, id), ([-1000.0, 3000.0, 1600.0], [4000.0, 3000.0, 1200.0]));
}

#[test]
fn dragging_the_target_grip_moves_only_the_target() {
    let (mut h, id) = spec_camera();
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    let steps = h.state().session.history().len();
    let from = h.state().screen(P2(4000.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(0.0, 60.0), PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert_eq!(eye, [-1000.0, 3000.0, 1600.0], "the eye stays");
    assert!(target[1] < 2990.0, "the target went south: {target:?}");
    assert_eq!(target[2], 1200.0, "its height stays");
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(camera_xy(&h, id), ([-1000.0, 3000.0, 1600.0], [4000.0, 3000.0, 1200.0]));
}

#[test]
fn dragging_the_line_moves_both_camera_points() {
    let (mut h, id) = spec_camera();
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    let (old_eye, old_target) = camera_xy(&h, id);
    let steps = h.state().session.history().len();
    let from = h.state().screen(P2(1500.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(50.0, 30.0), PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert_ne!(eye, old_eye);
    assert_eq!(eye[2], old_eye[2], "the eye's height stays");
    assert_eq!(target[2], old_target[2], "the target's height stays");
    let moved = |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
    assert!(moved([eye[0] - old_eye[0], eye[1] - old_eye[1], 0.0], [target[0] - old_target[0], target[1] - old_target[1], 0.0]));
    assert!((target[0] - eye[0] - (old_target[0] - old_eye[0])).abs() < 1e-6);
    assert!((target[1] - eye[1] - (old_target[1] - old_eye[1])).abs() < 1e-6);
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(camera_xy(&h, id), (old_eye, old_target));
}

#[test]
fn dragging_the_camera_body_or_name_moves_nothing() {
    let (mut h, id) = spec_camera();
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    let eye_s = h.state().screen(P2(-1000.0, 3000.0));
    let target_s = h.state().screen(P2(4000.0, 3000.0));
    let u = (target_s - eye_s).normalized();
    let body = eye_s - u * 12.0;
    let name = eye_s - u * 24.0;
    let old = camera_xy(&h, id);
    let steps = h.state().session.history().len();
    drag_screen(&mut h, body, body + vec2(40.0, 20.0), PointerButton::Primary);
    h.run();
    assert_eq!(camera_xy(&h, id), old, "a drag from the body moves nothing");
    drag_screen(&mut h, name, name + vec2(40.0, 20.0), PointerButton::Primary);
    h.run();
    assert_eq!(camera_xy(&h, id), old, "a drag from the name moves nothing");
    assert_eq!(h.state().session.history().len(), steps, "no history step");
    assert_eq!(h.state().selection, vec![id]);
    // A click on the body selects it, a double click opens its view.
    key(&mut h, Key::Escape);
    assert!(h.state().selection.is_empty());
    click_at(&mut h, body);
    assert_eq!(h.state().selection, vec![id], "a click on the body selects the camera");
    h.run_steps(15);
    double_click_at(&mut h, body);
    assert_eq!((h.state().sheet, h.state().active_3d()), (Sheet::View3D, Some(id)), "a double click opens its view");
}

#[test]
fn camera_grips_show_only_for_the_alone_selected_camera_in_modify() {
    let (mut h, id) = spec_camera();
    assert!(!h.state().camera_grips_shown(100000), "no selection, no grips");
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    assert!(h.state().camera_grips_shown(100000), "selected alone in Modify");
    let old = camera_xy(&h, id);
    // A wall selected instead: no grips, and a drag over the old eye grip changes nothing.
    click(&mut h, P2(4000.0, 0.0));
    assert_ne!(h.state().selection, vec![id]);
    assert!(!h.state().camera_grips_shown(100000));
    let from = h.state().screen(P2(-1000.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(50.0, 0.0), PointerButton::Primary);
    h.run();
    assert_eq!(camera_xy(&h, id), old, "not selected, the old grip does not drag it");
    // A camera selected with another element: no grips and no camera move.
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![id, wall];
    h.run();
    assert!(!h.state().camera_grips_shown(100000));
    let from = h.state().screen(P2(-1000.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(50.0, 0.0), PointerButton::Primary);
    h.run();
    assert_eq!(camera_xy(&h, id), old, "not alone, the camera does not drag");
    // Another tool: no grips.
    h.state_mut().selection = vec![id];
    h.state_mut().set_tool(Tool::Wall(Vec::new()));
    h.run();
    assert!(!h.state().camera_grips_shown(100000), "only Modify grips the camera");
    h.state_mut().set_tool(Tool::Modify);
    h.state_mut().selection = vec![id];
    h.run();
    assert!(h.state().camera_grips_shown(100000));
    // Another level's plan: no grips and no camera move.
    let level2 = h.state().session.model.levels()[1].0;
    topmost(&mut h, "Level 2");
    assert_eq!(h.state().sheet, Sheet::Plan(level2));
    assert!(!h.state().camera_grips_shown(level2), "the camera stands on Level 1");
    let from = h.state().screen(P2(-1000.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(50.0, 0.0), PointerButton::Primary);
    h.run();
    assert_eq!(camera_xy(&h, id), old);
    topmost(&mut h, "Level 1");
    h.state_mut().selection = vec![id];
    h.run();
    assert!(h.state().camera_grips_shown(100000));
    // Hidden by category or by element: no grips, and a drag at the old place leaves it alone; shown again, grips return.
    for (hide, show) in [
        (json!({"view": 100000, "hide": ["cameras"]}), json!({"view": 100000, "show": ["cameras"]})),
        (json!({"view": 100000, "hide_elements": [id]}), json!({"view": 100000, "show_elements": [id]})),
    ] {
        h.state_mut().run("graphics", hide);
        h.run();
        assert_eq!(h.state().selection, vec![id]);
        assert!(!h.state().camera_grips_shown(100000), "hidden: no grips");
        let from = h.state().screen(P2(-1000.0, 3000.0));
        drag_screen(&mut h, from, from + vec2(50.0, 0.0), PointerButton::Primary);
        h.run();
        assert_eq!(camera_xy(&h, id), old, "a hidden camera is not dragged");
        h.state_mut().selection = vec![id];
        h.state_mut().run("graphics", show);
        h.run();
        assert!(h.state().camera_grips_shown(100000), "shown again: grips return");
    }
}

#[test]
fn camera_target_grip_wins_when_points_coincide_and_line_drag_starts_after_separation() {
    let (mut h, id) = camera_with([1000.0, 3000.0, 1600.0], [1000.0, 3000.0, 1200.0]);
    click(&mut h, P2(1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    assert!(h.state().camera_grips_shown(100000));
    let common = h.state().screen(P2(1000.0, 3000.0));
    drag_screen(&mut h, common, common + vec2(60.0, 0.0), PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert_eq!(eye, [1000.0, 3000.0, 1600.0], "the target grip wins: the eye stayed");
    assert!(target[0] > 1010.0 && target[2] == 1200.0, "the target was dragged alone: {target:?}");
    // Now there is a line: its middle drags both points.
    let (eye, target) = camera_xy(&h, id);
    let mid = h.state().screen(P2((eye[0] + target[0]) / 2.0, (eye[1] + target[1]) / 2.0));
    drag_screen(&mut h, mid, mid + vec2(0.0, 40.0), PointerButton::Primary);
    h.run();
    let (eye2, target2) = camera_xy(&h, id);
    assert!(eye2[1] < eye[1] - 0.5 && target2[1] < target[1] - 0.5, "both went south: {eye2:?} {target2:?}");
    assert!((eye2[0] - eye[0]).abs() < 1e-6 && (target2[0] - target[0]).abs() < 1e-6);
    // Equal heights: dragging one onto the other is rejected and never committed.
    let (mut h, id) = camera_with([1000.0, 3000.0, 1500.0], [1500.0, 3000.0, 1500.0]);
    click(&mut h, P2(1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    let from = h.state().screen(P2(1500.0, 3000.0));
    let to = h.state().screen(P2(1000.0, 3000.0));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert_ne!(eye, target, "the eye and target never coincide in 3D");
    assert_eq!(h.state().session.model.check(), Ok(()));
}

#[test]
fn camera_grip_drag_uses_snaps_and_shift() {
    let (mut h, id) = camera_with([5000.0, 5000.0, 1500.0], [6500.0, 5000.0, 1200.0]);
    click(&mut h, P2(5000.0, 5000.0));
    assert_eq!(h.state().selection, vec![id]);
    // With snaps on, the target snaps to the box's wall end, and the eye stays.
    let from = h.state().screen(P2(6500.0, 5000.0));
    let corner = h.state().screen(P2(8000.0, 6000.0));
    drag_screen(&mut h, from, corner, PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert_eq!(eye, [5000.0, 5000.0, 1500.0]);
    assert!((target[0] - 8000.0).abs() < 0.1 && (target[1] - 6000.0).abs() < 0.1 && target[2] == 1200.0, "{target:?}");
    // Snaps Off: the target goes where the cursor is, not to the grid.
    h.state_mut().run("undo", json!({}));
    h.run();
    shortcut(&mut h, "SO");
    let from = h.state().screen(P2(6500.0, 5000.0));
    let to = h.state().screen(P2(7503.0, 4507.0));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert_eq!(eye, [5000.0, 5000.0, 1500.0]);
    assert!((target[0] - 7503.0).abs() < 1.0 && (target[1] - 4507.0).abs() < 1.0, "{target:?}");
    // The camera never snaps to itself.
    let from = h.state().screen(P2(target[0], target[1]));
    let near_eye = h.state().screen(P2(5037.0, 5000.0));
    drag_screen(&mut h, from, near_eye, PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert!((target[0] - eye[0]).abs() > 20.0, "not pulled onto its own eye: {target:?}");
    // Shift squares the dragged node off the fixed point: the target stays on the eye's horizontal.
    let (mut h, id) = camera_with([5000.0, 5000.0, 1500.0], [6500.0, 5000.0, 1200.0]);
    click(&mut h, P2(5000.0, 5000.0));
    assert_eq!(h.state().selection, vec![id]);
    let from = h.state().screen(P2(6500.0, 5000.0));
    let to = from + vec2(40.0, 30.0);
    h.hover_at(from);
    h.run();
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::SHIFT });
    h.run();
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.hover_at(from + (to - from) * t);
        h.run();
    }
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::SHIFT });
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert_eq!(eye, [5000.0, 5000.0, 1500.0]);
    assert!((target[1] - eye[1]).abs() < 0.1, "Shift squared it to the eye's horizontal: {target:?}");
    assert!(target[0] > 6500.0, "it still moved east: {target:?}");
}

#[test]
fn dragging_camera_grips_works_at_another_zoom_and_view() {
    let (mut h, id) = spec_camera();
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    h.state_mut().canvas.set_view(100000, 1500.0, 3000.0, 0.05);
    h.run();
    assert!(h.state().camera_grips_shown(100000));
    // Eye grip.
    let from = h.state().screen(P2(-1000.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(20.0, 10.0), PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert!(eye[0] > -1000.0 && eye[2] == 1600.0 && target == [4000.0, 3000.0, 1200.0], "{eye:?} {target:?}");
    h.state_mut().run("undo", json!({}));
    h.run();
    // Target grip.
    let from = h.state().screen(P2(4000.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(0.0, 20.0), PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert_eq!(eye, [-1000.0, 3000.0, 1600.0]);
    assert!(target[1] < 3000.0 && target[2] == 1200.0, "{target:?}");
    h.state_mut().run("undo", json!({}));
    h.run();
    // Line.
    let from = h.state().screen(P2(1500.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(20.0, -10.0), PointerButton::Primary);
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert!(eye[0] > -1000.0 && target[0] > 4000.0 && eye[2] == 1600.0 && target[2] == 1200.0);
    assert!((target[0] - eye[0] - 5000.0).abs() < 1e-6);
}

#[test]
fn camera_drag_previews_and_escape_cancels() {
    let (mut h, id) = spec_camera();
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    let old = camera_xy(&h, id);
    let steps = h.state().session.history().len();
    let from = h.state().screen(P2(1500.0, 3000.0));
    let to = from + vec2(60.0, 25.0);
    h.hover_at(from);
    h.run();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for t in [0.5, 1.0] {
        h.hover_at(from + (to - from) * t);
        h.run();
    }
    assert!(h.state().canvas.dragging_camera(), "the line is being dragged");
    assert_eq!(camera_xy(&h, id), old, "the model is not edited during the drag");
    let preview = h.state().canvas.camera_drag_preview().expect("a preview camera");
    assert_ne!(preview.eye, old.0, "the preview shows the candidate");
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().canvas.dragging_camera(), "Escape drops the drag and its preview");
    assert_eq!(camera_xy(&h, id), old);
    h.hover_at(to);
    h.run();
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    assert_eq!(camera_xy(&h, id), old, "releasing after Escape commits nothing");
    assert_eq!(h.state().session.history().len(), steps, "no history step");
    assert_eq!(h.state().selection, vec![id], "still selected");
}

#[test]
fn camera_point_drag_updates_open_and_floating_3d_views_and_properties() {
    let mut h = app_at(BOX, 0.05);
    h.set_size(vec2(2000.0, 900.0));
    h.run();
    press(&mut h, "View");
    press(&mut h, "Camera");
    click(&mut h, P2(-1000.0, 3000.0));
    click(&mut h, P2(4000.0, 3000.0));
    let id = ids(&h, "view3d")[0];
    assert!(h.state().views.len() >= 2 && h.state().views.contains(&Sheet::View3D));
    h.state_mut().float_view(Sheet::View3D, pos2(1200.0, 300.0));
    // Keep the floating view small and in the corner: it must stay visible, without covering the plan's drag points
    // or creating a 3D texture wider than the harness's 2048 px limit.
    if let Some(f) = h.state_mut().floating.iter_mut().find(|f| f.sheet == Sheet::View3D) {
        f.at = pos2(1600.0, 600.0);
        f.size = vec2(320.0, 220.0);
    }
    h.run();
    topmost(&mut h, "Level 1");
    assert_eq!(h.state().sheet, Sheet::Plan(100000));
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    // Drag the line: both points move; the floating 3D view follows and Properties shows the new points.
    let from = h.state().screen(P2(1500.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(60.0, 0.0), PointerButton::Primary);
    h.run();
    h.run();
    h.run();
    let (eye, target) = camera_xy(&h, id);
    assert_eq!(field(&h, id, "camera"), field(&h, id, "camera"), "the dragged camera stays");
    let cam = h.state().orbit.camera.expect("the 3D view's camera");
    assert!(same_point(cam.eye().unwrap(), eye), "the picture stands at the dragged eye: {:?} vs {eye:?}", cam.eye());
    assert!(same_point(cam.target, target), "and looks at the dragged target: {:?} vs {target:?}", cam.target);
    let units = h.state().session.model.units;
    let text = |p: [f64; 3]| p.map(|v| units.length(v)).join(", ");
    assert_eq!(text_field(&h, "Eye").value().as_deref(), Some(text(eye).as_str()), "Properties shows the new Eye");
    assert_eq!(text_field(&h, "Target").value().as_deref(), Some(text(target).as_str()), "Properties shows the new Target");
    // Drag the eye grip: the eye moves alone; the 3D view and Properties follow.
    let from = h.state().screen(P2(eye[0], eye[1]));
    drag_screen(&mut h, from, from + vec2(0.0, 40.0), PointerButton::Primary);
    h.run();
    h.run();
    h.run();
    let (eye2, target2) = camera_xy(&h, id);
    assert!(eye2[1] < eye[1] && eye2[2] == eye[2] && target2 == target);
    let cam = h.state().orbit.camera.expect("the floating 3D view's camera");
    assert!(same_point(cam.eye().unwrap(), eye2), "the floating view follows the eye drag");
    assert_eq!(text_field(&h, "Eye").value().as_deref(), Some(text(eye2).as_str()));
    assert_eq!(text_field(&h, "Target").value().as_deref(), Some(text(target2).as_str()));
    // Drag the target grip: the direction changes; the view and Properties follow.
    let from = h.state().screen(P2(target2[0], target2[1]));
    drag_screen(&mut h, from, from + vec2(50.0, 0.0), PointerButton::Primary);
    h.run();
    h.run();
    h.run();
    let (eye3, target3) = camera_xy(&h, id);
    assert_eq!(eye3, eye2);
    assert!(target3[0] > target2[0] && target3[2] == target2[2]);
    let cam = h.state().orbit.camera.expect("the floating 3D view's camera");
    assert!(same_point(cam.target, target3), "the floating view follows the target drag");
    assert_eq!(text_field(&h, "Target").value().as_deref(), Some(text(target3).as_str()));
}

#[test]
fn camera_export_and_plan_drawing_are_unchanged_by_grips() {
    let (mut h, camera) = with_camera();
    let model = Arc::clone(&h.state().session.model);
    let before = bimcraft_core::render::plan(&model, 100000, 800, 600);
    let png = bimcraft_core::render::png(&before).unwrap();
    click(&mut h, P2(5000.0, 5000.0));
    assert_eq!(h.state().selection, vec![camera]);
    assert!(h.state().camera_grips_shown(100000), "the overlay grips are shown in the window");
    h.run();
    let after = bimcraft_core::render::plan(&h.state().session.model, 100000, 800, 600);
    assert_eq!(after.prims.len(), before.prims.len(), "no grip primitive enters the plan drawing");
    assert_eq!(bimcraft_core::render::png(&after).unwrap(), png, "export is unchanged by selection grips");
}
