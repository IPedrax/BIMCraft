use super::family_drag_move::{pick, plan, points as form_points, press_and_move, release, shift};
use super::family_views::{click_family, editor, view};
use super::*;
use crate::Once;
use crate::shortcuts::{canonical_action, parse_binding};
use bimcraft_core::family::views::{Side, Which};
use bimcraft_core::snap::Kind;

fn begin_sketch(h: &mut Harness<BimApp>) {
    for label in ["Extrusion", "Line"] {
        h.get_by_role_and_label(Role::Button, label).click();
        h.run();
    }
}

fn click_plan(h: &mut Harness<BimApp>, x: f64, y: f64) {
    click_family(h, [x, y, 0.0]);
    h.run();
}

#[test]
fn family_shortcuts_arm_each_snap_kind_and_show_the_pending_override() {
    let mut h = plan();
    for (letters, override_) in [
        ("SE", Once::Only(Kind::Endpoint)),
        ("SM", Once::Only(Kind::Midpoint)),
        ("SI", Once::Only(Kind::Intersection)),
        ("SC", Once::Only(Kind::Centre)),
        ("SP", Once::Only(Kind::Perpendicular)),
        ("SQ", Once::Only(Kind::Quadrant)),
        ("ST", Once::Only(Kind::Tangent)),
        ("SN", Once::Only(Kind::Nearest)),
        ("SO", Once::Off),
    ] {
        shortcut(&mut h, letters);
        assert_eq!(h.state().snap_once, Some(override_), "{letters}");
        assert_eq!(h.state().tool, Tool::Modify);
    }
    assert!(h.query_by_label("Snaps off (next point)").is_some());
    shortcut(&mut h, "SE");
    assert!(h.query_by_label("Snap: Endpoint (next point)").is_some());
    shortcut(&mut h, "SS");
    assert_eq!(h.state().snap_once, None);
    assert!(h.query_by_label("Snap: Endpoint (next point)").is_none());
    for letters in ["SX", "SW"] {
        shortcut(&mut h, letters);
        assert_eq!(h.state().snap_once, None, "{letters}");
    }
}

#[test]
fn snap_overrides_accept_custom_sequences_and_chords_in_the_project_and_family() {
    let mut h = plan();
    let project = h.state().views.iter().copied().find(|sheet| matches!(sheet, Sheet::Plan(_))).unwrap();
    let family = h.state().sheet;
    let quadrants = canonical_action("legacy.snap_to_quadrants");
    let tangents = canonical_action("legacy.snap_to_tangents");
    for (id, binding) in [(quadrants, "JX"), (tangents, "Ctrl+Shift+Q"), (quadrants, "F12"), (tangents, "Shift+Q")] {
        h.state_mut().shortcuts.add_binding(id, parse_binding(binding).unwrap(), false).unwrap();
    }
    for sheet in [project, family] {
        h.state_mut().open_sheet(sheet);
        h.run();
        // The project reserves a bare Q for pinning a temporary reference.
        shortcut(&mut h, "JX");
        assert_eq!(h.state().snap_once, Some(Once::Only(Kind::Quadrant)), "{sheet:?}");
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Q);
        h.run();
        assert_eq!(h.state().snap_once, Some(Once::Only(Kind::Tangent)));
        key(&mut h, Key::F12);
        assert_eq!(h.state().snap_once, Some(Once::Only(Kind::Quadrant)));
        h.key_press_modifiers(Modifiers::SHIFT, Key::Q);
        h.run();
        assert_eq!(h.state().snap_once, Some(Once::Only(Kind::Tangent)));
    }
    h.state_mut().shortcuts.add_binding(quadrants, parse_binding("QQ").unwrap(), false).unwrap();
    shortcut(&mut h, "QQ");
    assert_eq!(h.state().snap_once, Some(Once::Only(Kind::Quadrant)));
}

#[test]
fn sketch_picks_use_the_override_then_return_to_the_family_settings() {
    let mut h = plan();
    begin_sketch(&mut h);
    let ed = h.state_mut().active_family_mut().unwrap();
    ed.snaps = bimcraft_core::snap::Snaps::only(Kind::Endpoint);
    ed.snaps_edited = true;
    shortcut(&mut h, "SN");
    click_plan(&mut h, 505.0, 493.0);
    let point = editor(&h).sketch.as_ref().unwrap().points[0];
    assert!(point.dist(P2(500.0, 493.0)) < 1.0, "{point:?}");
    assert_eq!(h.state().snap_once, None);
    key(&mut h, Key::Escape);

    shortcut(&mut h, "SO");
    let pointer = editor(&h).views.screen_of([507.0, 486.0, 0.0]).unwrap();
    h.hover_at(pointer);
    h.run();
    assert!(editor(&h).sketch.as_ref().unwrap().snapped().is_none());
    click_plan(&mut h, 507.0, 486.0);
    // Snaps off: the pointer's point, on a micron, as every free point of a family's (not the project's 10 mm step).
    assert_eq!(editor(&h).sketch.as_ref().unwrap().points, [P2(507.0, 486.0)]);
    assert_eq!(h.state().snap_once, None);
    key(&mut h, Key::Escape);
    click_plan(&mut h, 507.0, 486.0);
    let point = editor(&h).sketch.as_ref().unwrap().points[0];
    assert!(point.dist(P2(500.0, 500.0)) < 1.0, "{point:?}");
    assert_eq!(editor(&h).snaps, bimcraft_core::snap::Snaps::only(Kind::Endpoint));
}

#[test]
fn escape_changes_of_tool_and_changes_of_view_clear_the_override() {
    let mut h = plan();
    begin_sketch(&mut h);
    click_plan(&mut h, -800.0, -600.0);
    shortcut(&mut h, "SE");
    key(&mut h, Key::Escape);
    assert_eq!(h.state().snap_once, None);
    assert_eq!(editor(&h).sketch.as_ref().unwrap().points.len(), 1);

    shortcut(&mut h, "SE");
    h.get_by_role_and_label(Role::Button, "Rectangle").click();
    h.run();
    assert_eq!(h.state().snap_once, None);

    shortcut(&mut h, "SE");
    view(&mut h, Some(Which::Elevation(Side::Front)));
    assert_eq!(h.state().snap_once, None);
    let family = h.state().sheet;
    let project = h.state().views.iter().copied().find(|sheet| matches!(sheet, Sheet::Plan(_))).unwrap();
    shortcut(&mut h, "SO");
    h.state_mut().open_sheet(project);
    assert_eq!(h.state().snap_once, None);
    shortcut(&mut h, "SO");
    h.state_mut().open_sheet(family);
    assert_eq!(h.state().snap_once, None);
}

#[test]
fn move_and_measure_use_one_override_per_picked_point() {
    use crate::editor::select_box::Picked;
    let mut h = plan();
    pick(&mut h, &[Picked::Form(0)]);
    let before = form_points(&h, 0);
    assert!(h.state_mut().family_find_action("Move"));
    shortcut(&mut h, "SO");
    click_plan(&mut h, 20.0, 200.0);
    assert_eq!(h.state().snap_once, None);
    click_plan(&mut h, 604.0, 200.0);
    let moved = shift(&before, &form_points(&h, 0));
    assert!((moved[0] - 584.0).abs() < 1.0 && moved[1].abs() < 1.0, "{moved:?}");

    assert!(h.state_mut().family_find_action("Measure"));
    click_plan(&mut h, 0.0, 800.0);
    shortcut(&mut h, "SO");
    click_plan(&mut h, 1004.0, 800.0);
    assert_eq!(h.state().snap_once, None);
    let ruler = editor(&h).measured().unwrap();
    assert!((ruler.dx - 1004.0).abs() < 1.0, "{ruler:?}");
}

#[test]
fn perpendicular_override_measures_to_the_foot_on_a_reference_plane() {
    let mut h = plan();
    assert!(h.state_mut().family_find_action("Measure"));
    click_plan(&mut h, 200.0, 800.0);
    shortcut(&mut h, "SP");
    click_plan(&mut h, 1004.0, 806.0);
    let ruler = editor(&h).measured().unwrap();
    assert!((ruler.dx - 800.0).abs() < 1.0 && ruler.dy.abs() < 1.0, "{ruler:?}");
    assert_eq!(h.state().snap_once, None);
}

#[test]
fn a_drag_uses_an_override_at_its_start_or_its_release() {
    use crate::editor::select_box::Picked;
    let mut h = plan();
    pick(&mut h, &[Picked::Form(0)]);
    let before = form_points(&h, 0);

    shortcut(&mut h, "SO");
    let end = press_and_move(&mut h, [496.0, 200.0, 0.0], [508.0, 600.0, 0.0], Modifiers::NONE);
    assert!(editor(&h).moving());
    assert_eq!(h.state().snap_once, None, "the press took the override");

    shortcut(&mut h, "SO");
    assert_eq!(h.state().snap_once, Some(Once::Off), "a preview leaves it pending");
    release(&mut h, end);
    assert_eq!(h.state().snap_once, None);
    let moved = shift(&before, &form_points(&h, 0));
    assert!((moved[0] - 508.0).abs() < 1.0 && (moved[1] - 600.0).abs() < 1.0, "{moved:?}");
}

#[test]
fn perpendicular_override_uses_the_drag_base_for_the_drop_point() {
    use crate::editor::select_box::Picked;
    let mut h = plan();
    pick(&mut h, &[Picked::Form(0)]);
    let before = form_points(&h, 0);
    let end = press_and_move(&mut h, [300.0, 300.0, 0.0], [704.0, 6.0, 0.0], Modifiers::NONE);
    assert!(editor(&h).moving());
    shortcut(&mut h, "SP");
    assert_eq!(h.state().snap_once, Some(Once::Only(Kind::Perpendicular)));
    release(&mut h, end);
    let moved = shift(&before, &form_points(&h, 0));
    assert!((moved[0] - 700.0).abs() < 1.0 && moved[1].abs() < 1.0, "{moved:?}");
    assert_eq!(h.state().snap_once, None);
}

#[test]
fn changing_geometry_tools_clears_the_override() {
    let mut h = plan();
    for action in ["Cut Geometry", "Join Geometry", "Paint", "Remove Paint"] {
        shortcut(&mut h, "SE");
        assert_eq!(h.state().snap_once, Some(Once::Only(Kind::Endpoint)), "{action}");
        assert!(h.state_mut().family_find_action(action));
        h.run();
        assert_eq!(h.state().snap_once, None, "{action}");
    }
}

#[test]
fn a_reassigned_snap_sequence_keeps_priority_over_geometry_shortcuts() {
    for keys in ["GU", "JO", "PT"] {
        let mut h = plan();
        let action = canonical_action("legacy.snap_to_quadrants");
        h.state_mut().shortcuts.add_binding(action, parse_binding(keys).unwrap(), true).unwrap();
        shortcut(&mut h, keys);
        assert_eq!(h.state().snap_once, Some(Once::Only(Kind::Quadrant)), "{keys}");
        assert!(editor(&h).views.cutting.is_none() && editor(&h).views.painting.is_none());
    }
}
