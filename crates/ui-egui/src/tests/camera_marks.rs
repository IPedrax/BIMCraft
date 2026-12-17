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
