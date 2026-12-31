//! The 3D view's section box in the window (fork issue 1): BX and Properties > Extents turn it on and off and type its faces,
//! and in the view a drag from a face's grip moves that face, cutting away what's past it.

use super::*;
use egui_kittest::kittest::NodeT;

fn boxed(h: &Harness<BimApp>) -> Option<([f64; 3], [f64; 3])> {
    let m = &h.state().session.model;
    m.default_3d().and_then(|v| m.section_box(v))
}

#[test]
fn bx_turns_the_section_box_on_round_the_model_and_properties_type_its_faces() {
    let mut h = app(BOX);
    shortcut(&mut h, "BX");
    assert_eq!(h.state().sheet, Sheet::View3D, "in the 3D view");
    let (lo, hi) = boxed(&h).expect("on");
    assert!(lo[0] < 0.0 && hi[0] > 8000.0 && hi[2] > 3000.0, "round the walls: {lo:?} {hi:?}");
    // Nothing selected, Properties is the view's: its Section Box ticked, and its top a length to type.
    let ticked = h.get_by_role_and_label(Role::CheckBox, "Section Box").accesskit_node().toggled();
    assert_eq!(ticked, Some(egui::accesskit::Toggled::True));
    type_into(&mut h, "Top", "1500");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(boxed(&h).map(|b| b.1[2]), Some(1500.0));
    // Unticked, it's off, its extents kept; BX brings it back as it was.
    pick(&mut h, Role::CheckBox, "Section Box");
    assert_eq!(boxed(&h), None);
    shortcut(&mut h, "BX");
    assert_eq!(boxed(&h).map(|b| b.1[2]), Some(1500.0));
}

#[test]
fn a_drag_from_a_section_box_grip_moves_its_face_and_what_it_cuts_away_is_not_picked() {
    let mut h = app(BOX);
    h.state_mut().run("section_box", json!({"min": [-1000, -1000, -1000], "max": [9000, 7000, 4000]}));
    press(&mut h, "Default 3D View");
    let before = h.state().orbit.camera;
    // The top's grip, dragged down 2.5 m.
    let (a, b) = (h.state().screen3([4000.0, 3000.0, 4000.0]), h.state().screen3([4000.0, 3000.0, 1500.0]));
    drag_screen(&mut h, a, b, PointerButton::Primary);
    let top = boxed(&h).map(|b| b.1[2]).unwrap();
    assert!((top - 1500.0).abs() <= 20.0, "{top}");
    assert_eq!(boxed(&h).map(|b| b.0), Some([-1000.0, -1000.0, -1000.0]), "the other faces stay");
    assert_eq!(h.state().orbit.camera, before, "the grip took the drag, not the camera");
    // A wall's face below the box's top picks the wall; above it there's nothing to pick.
    let south = find(&h, |e| matches!(e, Element::Wall(w) if w.start.1 == 0.0 && w.end.1 == 0.0));
    let at = h.state().screen3([5000.0, -100.0, 1000.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [south]);
    let at = h.state().screen3([5000.0, -100.0, 2500.0]);
    click_at(&mut h, at);
    assert!(h.state().selection.is_empty(), "{:?}", h.state().selection);
}

#[test]
fn a_plans_section_box_in_properties_makes_it_show_what_the_box_keeps() {
    let mut h = app(BOX);
    h.state_mut().run("section_box", json!({"min": [-1000, -1000, 500], "max": [4000, 7000, 1500]}));
    let level = h.state().session.model.levels()[0].0;
    // Nothing selected on Level 1's plan, Properties is the plan's; its row is below the palette's fold, so it is pressed as a
    // screen reader does.
    h.get_by_role_and_label(Role::CheckBox, "Section Box").click_accesskit();
    h.run();
    let m = &h.state().session.model;
    assert_eq!(m.shown_range(level).cut, 1500.0);
    assert_eq!(m.shown_crop(level), Some([P2(-1000.0, -1000.0), P2(4000.0, 7000.0)]));
}

#[test]
fn what_the_box_cuts_shows_filled_a_moved_face_cuts_again_on_the_same_scene_and_the_setting_leaves_it_hollow() {
    let mut h = app(BOX);
    h.state_mut().run("section_box", json!({"min": [-1000, -1000, -1000], "max": [9000, 7000, 1500]}));
    press(&mut h, "Default 3D View");
    let (caps, scene) = h.state().orbit.caps_shown();
    let caps = caps.expect("the box's top cuts the walls: capped");
    let south = find(&h, |e| matches!(e, Element::Wall(w) if w.start.1 == 0.0 && w.end.1 == 0.0));
    assert!(caps.tris.iter().any(|t| t.owner == south && t.p.iter().all(|p| (p[2] - 1500.0).abs() < 1e-6)), "the south wall, on the top");
    // The cap is the wall's: a click on it picks it.
    let at = h.state().screen3([5000.0, 0.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [south]);
    // The top lowered: cut again, from the same scene.
    h.state_mut().run("section_box", json!({"min": [-1000, -1000, -1000], "max": [9000, 7000, 1000]}));
    h.run();
    let (lower, again) = h.state().orbit.caps_shown();
    let lower = lower.expect("capped again");
    assert!(lower.tris.iter().any(|t| t.owner == south && t.p.iter().all(|p| (p[2] - 1000.0).abs() < 1e-6)), "at the new top");
    assert!(Arc::ptr_eq(&scene.unwrap(), &again.unwrap()), "the scene is kept");
    // Settings > Performance turns it off: the box's faces hollow.
    press(&mut h, "Settings");
    press(&mut h, "Performance");
    pick(&mut h, Role::CheckBox, "Fill what the section box cuts");
    assert!(!h.state().cut_fills_3d);
    press(&mut h, "Close");
    h.run();
    assert!(h.state().orbit.caps_shown().0.is_none(), "hollow");
}

#[test]
fn filling_what_the_box_cuts_is_kept_in_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = app("");
    h.state_mut().use_settings(file.clone());
    assert!(h.state().cut_fills_3d, "on from the start");
    h.state_mut().cut_fills_3d = false;
    h.run();
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept["cut_fills_3d"], false);
    let mut again = app("");
    again.state_mut().use_settings(file);
    assert!(!again.state().cut_fills_3d, "and so the next start");
}

/// The 3D view of a box of walls, its section box round them, and a point on screen on one of the frame's edges, clear of its grips.
fn framed() -> (Harness<'static, BimApp>, Pos2) {
    let mut h = app(BOX);
    h.state_mut().run("section_box", json!({"min": [-1000, -1000, -1000], "max": [9000, 7000, 2000]}));
    press(&mut h, "Default 3D View");
    // On the top's west edge, a quarter of the way along.
    let at = h.state().screen3([-1000.0, 1000.0, 2000.0]);
    (h, at)
}

/// The top's grip on screen, and that it takes a drag 500 mm down or not.
fn top_moves(h: &mut Harness<BimApp>) -> bool {
    let before = boxed(h).expect("on").1[2];
    let (a, b) = (h.state().screen3([4000.0, 3000.0, before]), h.state().screen3([4000.0, 3000.0, before - 500.0]));
    let camera = h.state().orbit.camera;
    drag_screen(h, a, b, PointerButton::Primary);
    h.state_mut().orbit.camera = camera;
    h.run();
    (boxed(h).expect("on").1[2] - before).abs() > 1.0
}

/// Whether the project's {3D} view hides its section box by element, and by category.
fn hides(h: &Harness<BimApp>) -> (bool, bool) {
    let m = &h.state().session.model;
    let view = m.default_3d().unwrap();
    let Some(Element::View3D(v)) = m.elements.get(view) else { panic!("no 3D view") };
    let hidden = |o: Option<&bimcraft_core::graphics::Override>| o.is_some_and(|o| o.hidden);
    (hidden(v.graphics.elements.get(&m.guid(view))), hidden(v.graphics.categories.get("sectionbox")))
}

#[test]
fn a_section_box_clicked_on_its_frame_and_hidden_goes_with_its_grips_and_leaves_the_cut() {
    let (mut h, at) = framed();
    let view = h.state().session.model.default_3d();
    click_at(&mut h, at);
    assert_eq!(h.state().section_box_selected(), view, "the frame clicked selects the box");
    assert!(h.state().selection.is_empty(), "and nothing behind it");
    // Delete is for elements: the view stays, and so does its box.
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(h.state().session.model.default_3d(), view);
    let cut = boxed(&h).expect("still on");
    // Esc lets it go; selected again, EH hides it.
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().section_box_selected(), None);
    click_at(&mut h, at);
    let scene = h.state().orbit.caps_shown().1.expect("drawn");
    shortcut(&mut h, "EH");
    assert_eq!(hides(&h), (true, false));
    assert!(Arc::ptr_eq(&scene, &h.state().orbit.caps_shown().1.expect("drawn")), "nothing is built again for it");
    assert_eq!(h.state().section_box_selected(), None, "what is hidden isn't selected");
    assert_eq!(boxed(&h), Some(cut), "the view is cut as before");
    assert!(h.state().orbit.caps_shown().0.is_some(), "and what it cuts is filled");
    click_at(&mut h, at);
    assert_eq!(h.state().section_box_selected(), None, "there is no frame to click");
    assert!(!top_moves(&mut h), "and no grip to drag");
    // Reveal Hidden Elements draws it, to click it and bring it back.
    shortcut(&mut h, "RH");
    click_at(&mut h, at);
    assert_eq!(h.state().section_box_selected(), view, "revealed, it can be picked");
    shortcut(&mut h, "EU");
    assert_eq!(hides(&h), (false, false));
    shortcut(&mut h, "RH");
    assert!(top_moves(&mut h), "its grips are back");
}

#[test]
fn section_boxes_are_a_category_a_3d_view_hides_and_visibility_graphics_lists() {
    let (mut h, at) = framed();
    click_at(&mut h, at);
    shortcut(&mut h, "VH");
    assert_eq!(hides(&h), (false, true));
    shortcut(&mut h, "RH");
    click_at(&mut h, at);
    shortcut(&mut h, "VU");
    assert_eq!(hides(&h), (false, false));
    shortcut(&mut h, "RH");
    // The row of Visibility/Graphics does the same.
    shortcut(&mut h, "VV");
    press(&mut h, "Annotation Categories");
    pick(&mut h, Role::CheckBox, "Section Boxes");
    press(&mut h, "OK");
    assert_eq!(hides(&h), (false, true));
    click_at(&mut h, at);
    assert_eq!(h.state().section_box_selected(), None);
}

#[test]
fn a_section_box_is_hidden_for_now_and_from_the_right_click_menu() {
    let (mut h, at) = framed();
    // Temporary Hide Element leaves the project as it was.
    click_at(&mut h, at);
    shortcut(&mut h, "HH");
    assert_eq!(hides(&h), (false, false));
    assert!(!top_moves(&mut h), "hidden for now, grips and all");
    shortcut(&mut h, "HR");
    assert!(top_moves(&mut h));
    // Selected, the menu offers what can be done with it: hiding it, and nothing that edits an element.
    let top = boxed(&h).unwrap().1[2];
    let at = h.state().screen3([-1000.0, 1000.0, top]);
    click_at(&mut h, at);
    assert_eq!(offered(&mut h, at, &["Hide Element", "Hide Category", "Delete", "Pin"]), ["Hide Element", "Hide Category"]);
    choose_item(&mut h, "Hide Element");
    assert_eq!(hides(&h), (true, false));
}

#[test]
fn a_section_boxs_frame_is_picked_in_modify_alone_and_an_element_picked_takes_its_place() {
    let (mut h, at) = framed();
    h.state_mut().set_tool(Tool::Split);
    click_at(&mut h, at);
    assert_eq!(h.state().section_box_selected(), None, "the tool's click");
    h.state_mut().set_tool(Tool::Modify);
    click_at(&mut h, at);
    assert!(h.state().section_box_selected().is_some());
    // An element picked next takes its place.
    let south = find(&h, |e| matches!(e, Element::Wall(w) if w.start.1 == 0.0 && w.end.1 == 0.0));
    let wall = h.state().screen3([5000.0, -100.0, 1000.0]);
    click_at(&mut h, wall);
    assert_eq!((h.state().section_box_selected(), h.state().selection.clone()), (None, vec![south]));
}

#[test]
fn reveal_hidden_elements_draws_the_box_of_each_3d_view_it_is_turned_to() {
    let (mut h, at) = framed();
    let first = h.state().session.model.default_3d().unwrap();
    h.state_mut().run("graphics", json!({"view": first, "hide_elements": [first]}));
    let second = h.state_mut().run("duplicate_view", json!({"view": first})).and_then(|r| r["id"].as_u64()).expect("a copy");
    // Revealed in one 3D view, then in the other, with nothing in the project changed between them: each draws its own box.
    h.state_mut().open_3d(Some(first));
    h.run();
    shortcut(&mut h, "RH");
    click_at(&mut h, at);
    assert_eq!(h.state().section_box_selected(), Some(first));
    for view in [second, first] {
        h.state_mut().open_3d(Some(view));
        h.run();
        let at = h.state().screen3([-1000.0, 1000.0, 2000.0]);
        click_at(&mut h, at);
        assert_eq!(h.state().section_box_selected(), Some(view), "revealed in the view it was turned to");
    }
}

#[test]
fn a_section_box_let_go_for_an_element_or_a_tool_is_not_selected_again_when_they_go() {
    let (mut h, at) = framed();
    let wall = ids(&h, "wall")[0];
    click_at(&mut h, at);
    assert!(h.state().section_box_selected().is_some());
    // Selected from elsewhere (the Project Browser, Select by ID) and let go again.
    h.state_mut().selection = vec![wall];
    h.run();
    h.state_mut().selection.clear();
    h.run();
    assert_eq!(h.state().section_box_selected(), None, "after an element");
    click_at(&mut h, at);
    h.state_mut().set_tool(Tool::Split);
    h.run();
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    assert_eq!(h.state().section_box_selected(), None, "after a tool");
}

#[test]
fn the_linked_3d_views_box_is_only_drawn_and_a_click_on_its_frame_takes_what_stands_there() {
    let mut h = app(BOX);
    let wall = ids(&h, "wall")[0];
    press(&mut h, "Default 3D View");
    // What Linked 3D View cuts the view to: a box of the window's, with an edge along the south wall's face.
    h.state_mut().temporary.entry(Sheet::View3D).or_default().section_box = Some(([-1000.0, -100.0, -1000.0], [9000.0, 7000.0, 1500.0]));
    h.run();
    let at = h.state().screen3([5000.0, -100.0, 1495.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().section_box_selected(), None, "the project has no box to select");
    assert_eq!(h.state().selection, [wall], "the click is the wall's");
}
