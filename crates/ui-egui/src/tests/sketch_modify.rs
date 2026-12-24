//! Move, Copy, Rotate and Mirror on the lines picked in a sketch (a toposolid's boundary, here, as the user hit it), in a
//! plan and in the 3D view: each a step of the sketch's own undo, the model untouched until Finish Edit Mode.

use super::*;
use bimcraft_core::sketch::SketchLine;
use egui_kittest::kittest::NodeT;

fn lines(h: &Harness<BimApp>) -> Vec<SketchLine> {
    h.state().sketch.as_ref().map(|s| s.lines.clone()).unwrap_or_default()
}

fn picked(h: &Harness<BimApp>) -> Vec<usize> {
    h.state().sketch.as_ref().map(|s| s.picked.iter().copied().collect()).unwrap_or_default()
}

/// Whether the sketch has a line from `a` to `b`, either way round, within a millimetre.
fn has_line(h: &Harness<BimApp>, a: P2, b: P2) -> bool {
    let near = |p: P2, q: P2| p.dist(q) < 1.0;
    lines(h).iter().any(|l| (near(l.start(), a) && near(l.end(), b)) || (near(l.start(), b) && near(l.end(), a)))
}

/// Whether the sketch's lines are the rectangle from `lo` to `hi`, and only those.
fn is_rectangle(h: &Harness<BimApp>, lo: P2, hi: P2) -> bool {
    let corners = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)];
    lines(h).len() == 4 && (0..4).all(|i| has_line(h, corners[i], corners[(i + 1) % 4]))
}

/// The box of walls in plan, a toposolid's boundary being sketched in it: a rectangle from (1000, 1000) to (4000, 3000),
/// every line of it picked with a window.
fn boundary() -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    press(&mut h, "By Sketch");
    assert!(h.query_by_label("Modify | Create Toposolid Boundary").is_some());
    press(&mut h, "Rectangle");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(4000.0, 3000.0));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    drag(&mut h, P2(500.0, 500.0), P2(4500.0, 3500.0));
    assert_eq!(picked(&h), vec![0, 1, 2, 3], "{:?}", lines(&h));
    h
}

#[test]
fn the_sketchs_modify_panel_offers_move_copy_rotate_and_mirror_once_lines_are_picked() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    press(&mut h, "By Sketch");
    for label in ["Move", "Copy", "Rotate", "Mirror Pick Axis", "Mirror Draw Axis"] {
        let node = h.get_by_label(label);
        assert!(node.accesskit_node().is_disabled(), "{label} waits for picked lines");
    }
    // Typed with nothing picked: it says what to do first, and the tool stays.
    key(&mut h, Key::Escape);
    shortcut(&mut h, "MV");
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(h.state().status.error, "{}", h.state().status.text);
    drop(h);
    let h = boundary();
    for label in ["Move", "Copy", "Rotate", "Mirror Pick Axis", "Mirror Draw Axis"] {
        assert!(!h.get_by_label(label).accesskit_node().is_disabled(), "{label} takes the picked lines");
    }
}

#[test]
fn move_takes_the_picked_boundary_lines_by_two_clicks_as_one_undo_step_and_finish_makes_the_moved_toposolid() {
    let mut h = boundary();
    let steps = h.state().session.history().len();
    press(&mut h, "Move");
    assert_eq!(h.state().tool, Tool::Move(None), "{}", h.state().status.text);
    click(&mut h, P2(1000.0, 1000.0));
    assert_eq!(h.state().tool, Tool::Move(Some(P2(1000.0, 1000.0))));
    // Esc steps back to the base point, the tool staying on.
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Move(None));
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(2000.0, 2000.0));
    assert!(is_rectangle(&h, P2(2000.0, 2000.0), P2(5000.0, 4000.0)), "{:?}", lines(&h));
    assert_eq!(h.state().tool, Tool::Modify);
    assert_eq!(picked(&h), vec![0, 1, 2, 3], "what moved stays picked");
    assert_eq!(h.state().session.history().len(), steps, "the model is untouched until Finish");
    // One step back: the rectangle as it was.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(is_rectangle(&h, P2(1000.0, 1000.0), P2(4000.0, 3000.0)), "{:?}", lines(&h));
    // Again, by the shortcut, and made.
    drag(&mut h, P2(500.0, 500.0), P2(4500.0, 3500.0));
    shortcut(&mut h, "MV");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(2000.0, 2000.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let made = ids(&h, "toposolid");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let Some(Element::Toposolid(t)) = h.state().session.model.elements.get(made[0]).cloned() else { panic!("no toposolid") };
    let (lo, hi) = t.boundary.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), p| {
        (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
    });
    assert!(lo.dist(P2(2000.0, 2000.0)) < 1.0 && hi.dist(P2(5000.0, 4000.0)) < 1.0, "{:?}", t.boundary);
}

#[test]
fn copy_puts_a_copy_of_the_picked_line_where_the_base_point_goes_and_picks_it() {
    let mut h = boundary();
    // The south line alone.
    click(&mut h, P2(2500.0, 1000.0));
    let south = picked(&h);
    assert_eq!(south.len(), 1);
    press(&mut h, "Copy");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(1000.0, 500.0));
    assert_eq!(lines(&h).len(), 5);
    assert!(has_line(&h, P2(1000.0, 500.0), P2(4000.0, 500.0)), "{:?}", lines(&h));
    assert!(has_line(&h, P2(1000.0, 1000.0), P2(4000.0, 1000.0)), "the original stays");
    assert_eq!(picked(&h), vec![4], "the copy is picked");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(lines(&h).len(), 4, "one step takes the copy back");
}

#[test]
fn rotate_turns_the_picked_lines_about_their_middle_by_two_clicks() {
    let mut h = boundary();
    shortcut(&mut h, "RO");
    assert!(matches!(h.state().tool, Tool::Rotate { centre, .. } if centre.dist(P2(2500.0, 2000.0)) < 1e-6), "{:?}", h.state().tool);
    // From the east line's middle to the north line's: a quarter turn.
    click(&mut h, P2(4000.0, 2000.0));
    click(&mut h, P2(2500.0, 3000.0));
    assert!(is_rectangle(&h, P2(1500.0, 500.0), P2(3500.0, 3500.0)), "{:?}", lines(&h));
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn rotate_turns_the_picked_lines_by_an_angle_typed_over_the_view() {
    let mut h = boundary();
    press(&mut h, "Rotate");
    h.event(Event::Text("90".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(is_rectangle(&h, P2(1500.0, 500.0), P2(3500.0, 3500.0)), "{:?}", lines(&h));
}

#[test]
fn mirror_pick_axis_copies_the_picked_lines_across_a_sketch_line() {
    let mut h = boundary();
    // An axis drawn as a line of the sketch, then the rectangle picked again.
    press(&mut h, "Line");
    click(&mut h, P2(5000.0, 500.0));
    click(&mut h, P2(5000.0, 5500.0));
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    drag(&mut h, P2(500.0, 500.0), P2(4500.0, 3500.0));
    assert_eq!(picked(&h).len(), 4);
    press(&mut h, "Mirror Pick Axis");
    click(&mut h, P2(5000.0, 3000.0));
    assert_eq!(lines(&h).len(), 9, "Copy is on, as Revit has it: {:?}", lines(&h));
    assert!(has_line(&h, P2(6000.0, 1000.0), P2(9000.0, 1000.0)), "{:?}", lines(&h));
    assert!(has_line(&h, P2(9000.0, 1000.0), P2(9000.0, 3000.0)), "{:?}", lines(&h));
    assert_eq!(picked(&h), vec![5, 6, 7, 8], "the copies are picked");
}

#[test]
fn mirror_draw_axis_flips_the_picked_lines_across_two_clicks() {
    let mut h = boundary();
    h.state_mut().mirror_copy = false;
    press(&mut h, "Mirror Draw Axis");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(4000.0, 1000.0));
    assert!(is_rectangle(&h, P2(1000.0, -1000.0), P2(4000.0, 1000.0)), "{:?}", lines(&h));
}

#[test]
fn an_arc_turns_and_mirrors_as_an_arc() {
    let mut h = boundary();
    let arc = SketchLine::arc(P2(4000.0, 1000.0), P2(4000.0, 3000.0), P2(5000.0, 2000.0));
    let sk = h.state_mut().sketch.as_mut().unwrap();
    sk.lines[1] = arc;
    sk.picked = [1].into_iter().collect();
    h.run();
    assert!(lines(&h)[1].middle().dist(P2(5000.0, 2000.0)) < 1.0, "{:?}", lines(&h)[1]);
    h.state_mut().mirror_copy = false;
    press(&mut h, "Mirror Draw Axis");
    click(&mut h, P2(4000.0, 1000.0));
    click(&mut h, P2(4000.0, 3000.0));
    let l = lines(&h)[1].clone();
    assert!(l.middle().dist(P2(3000.0, 2000.0)) < 1.0, "bulges west now: {:?}", l.curve);
    assert!(l.points().iter().all(|p| p.0 <= 4000.0 + 1e-6), "{:?}", l.curve);
    // A quarter turn clockwise about the middle of its box, (3500, 2000): its middle goes north of that, its ends south.
    press(&mut h, "Rotate");
    h.event(Event::Text("-90".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let l = lines(&h)[1].clone();
    assert!(l.middle().dist(P2(3500.0, 2500.0)) < 1.0, "{:?}", l.curve);
    assert!(l.start().dist(P2(2500.0, 1500.0)) < 1.0 && l.end().dist(P2(4500.0, 1500.0)) < 1.0, "{:?}", l.curve);
    assert_eq!(l.curve.kind(), "arc", "{:?}", l.curve);
}

#[test]
fn a_line_picked_from_a_wall_moved_off_its_face_is_an_ordinary_line() {
    let mut h = app(BOX);
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    click(&mut h, P2(4000.0, 0.0));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.picks.len()), Some(1));
    let y = lines(&h)[0].middle().1;
    click(&mut h, P2(4000.0, y));
    assert_eq!(picked(&h), vec![0]);
    press(&mut h, "Move");
    click(&mut h, P2(4000.0, y));
    click(&mut h, P2(4000.0, y + 1000.0));
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.picks.len()), Some(0), "{:?}", lines(&h));
    assert!((lines(&h)[0].middle().1 - (y + 1000.0)).abs() < 1.0, "{:?}", lines(&h));
}

#[test]
fn move_works_on_a_boundary_sketched_in_the_3d_view() {
    let mut h = app("");
    press(&mut h, "Default 3D View");
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    press(&mut h, "By Sketch");
    assert_eq!(h.state().sheet, Sheet::View3D);
    press(&mut h, "Rectangle");
    let a = h.state().screen3([0.0, 0.0, 0.0]);
    click_at(&mut h, a);
    let b = h.state().screen3([8000.0, 6000.0, 0.0]);
    click_at(&mut h, b);
    key(&mut h, Key::Escape);
    assert_eq!(lines(&h).len(), 4);
    // Each line picked where it shows, Ctrl adding.
    for q in [[4000.0, 0.0], [8000.0, 3000.0], [4000.0, 6000.0], [0.0, 3000.0]] {
        let at = h.state().screen3([q[0], q[1], 0.0]);
        h.hover_at(at);
        h.run();
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::COMMAND });
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::COMMAND });
        h.run();
    }
    assert_eq!(picked(&h), vec![0, 1, 2, 3], "{}", h.state().status.text);
    press(&mut h, "Move");
    let from = h.state().screen3([0.0, 0.0, 0.0]);
    click_at(&mut h, from);
    assert!(matches!(h.state().tool, Tool::Move(Some(p)) if p.dist(P2(0.0, 0.0)) < 1.0), "{:?}", h.state().tool);
    // Along the 45° guide from the base, so the snap's angle step leaves it where it is.
    let to = h.state().screen3([2000.0, 2000.0, 0.0]);
    click_at(&mut h, to);
    let moved = lines(&h);
    assert!(moved.iter().any(|l| l.start().dist(P2(2000.0, 2000.0)) < 50.0 || l.end().dist(P2(2000.0, 2000.0)) < 50.0), "{moved:?}");
    assert!(!moved.iter().any(|l| l.start().dist(P2(0.0, 0.0)) < 50.0), "{moved:?}");
    assert_eq!(h.state().sheet, Sheet::View3D);
    // And a turn there too, by its Options Bar's angle.
    press(&mut h, "Rotate");
    type_into(&mut h, "Angle:", "90");
    key(&mut h, Key::Enter);
    let turned = lines(&h);
    let xs: Vec<f64> = turned.iter().flat_map(|l| [l.start().0, l.end().0]).collect();
    let width = xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min);
    assert!((width - 6000.0).abs() < 100.0, "a quarter turn makes it 6 m wide: {turned:?}");
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "toposolid").len(), 1, "{}", h.state().status.text);
}

/// Pictures of the tools on a toposolid's boundary, for a person to look at: written only when `BIMCRAFT_SKETCH_DUMP` names a
/// folder.
#[test]
fn sketch_modify_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SKETCH_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("sketch-{name}.png"))).unwrap();
    };
    let mut h = boundary();
    save(&mut h, "picked");
    press(&mut h, "Move");
    click(&mut h, P2(1000.0, 1000.0));
    h.hover_at(h.state().screen(P2(2500.0, 2200.0)));
    h.run();
    save(&mut h, "move");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    press(&mut h, "Rotate");
    click(&mut h, P2(4000.0, 2000.0));
    h.hover_at(h.state().screen(P2(3500.0, 3500.0)));
    h.run();
    save(&mut h, "rotate");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    press(&mut h, "Mirror Draw Axis");
    click(&mut h, P2(5000.0, 500.0));
    h.hover_at(h.state().screen(P2(5000.0, 5000.0)));
    h.run();
    save(&mut h, "mirror");
    let mut h = app("");
    press(&mut h, "Default 3D View");
    press(&mut h, "Site");
    press(&mut h, "Toposolid");
    press(&mut h, "By Sketch");
    press(&mut h, "Rectangle");
    let a = h.state().screen3([0.0, 0.0, 0.0]);
    click_at(&mut h, a);
    let b = h.state().screen3([8000.0, 6000.0, 0.0]);
    click_at(&mut h, b);
    key(&mut h, Key::Escape);
    h.state_mut().sketch.as_mut().unwrap().picked = (0..4).collect();
    h.run();
    press(&mut h, "Move");
    let a = h.state().screen3([0.0, 0.0, 0.0]);
    click_at(&mut h, a);
    h.hover_at(h.state().screen3([3000.0, 3000.0, 0.0]));
    h.run();
    save(&mut h, "move-3d");
}
