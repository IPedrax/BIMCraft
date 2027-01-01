//! Sketch mode: an outline drawn as lines, Finish Edit Mode solving them into the floor's (or a ceiling's, a roof's, a
//! shaft's) outline and holes, and what's wrong with them shown on the lines.

use super::*;
use bimcraft_core::sketch::SketchLine;
use egui_kittest::kittest::NodeT;

/// The plan with the box of walls floored, the floor selected.
fn floored() -> (Harness<'static, BimApp>, Id) {
    let mut h = app(&format!("{BOX}\nfloor {{}}"));
    let f = ids(&h, "floor")[0];
    h.state_mut().selection = vec![f];
    h.run();
    press(&mut h, "Modify | Floors");
    (h, f)
}

fn sketched(h: &Harness<BimApp>) -> usize {
    h.state().sketch.as_ref().map_or(0, |s| s.lines.len())
}

#[test]
fn edit_boundary_draws_a_hole_with_a_rectangle_and_finish_makes_it_the_floors_in_one_step() {
    let (mut h, f) = floored();
    press(&mut h, "Edit Boundary");
    assert!(h.query_by_label("Modify | Edit Boundary").is_some());
    assert_eq!(sketched(&h), 4, "its outline, as lines");
    assert!(h.state().selection.is_empty());
    press(&mut h, "Rectangle");
    click(&mut h, P2(2000.0, 2000.0));
    click(&mut h, P2(4000.0, 3000.0));
    assert_eq!(sketched(&h), 8);
    assert_eq!(field(&h, f, "openings"), json!(null), "nothing is the floor's until Finish");
    let steps = h.state().session.history().len();
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    assert_eq!(field(&h, f, "openings").as_array().map(Vec::len), Some(1));
    assert_eq!(h.state().session.history().len(), steps + 1);
    assert_eq!(h.state().session.history().last(), Some(&"Edit Boundary"));
    assert_eq!(h.state().selection, vec![f], "selected again, as Revit leaves it");
}

#[test]
fn finish_names_what_is_wrong_on_the_lines_and_cancel_leaves_the_floor_as_it_was() {
    let (mut h, f) = floored();
    let before = field(&h, f, "boundary");
    press(&mut h, "Edit Boundary");
    // Modify picks a sketch line, and Delete takes it out.
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(h.state().sketch.is_some(), "Esc leaves the sketch open");
    click(&mut h, P2(4000.0, 6000.0));
    assert_eq!(h.state().sketch.as_ref().map(|s| s.picked.len()), Some(1));
    key(&mut h, Key::Delete);
    assert_eq!(sketched(&h), 3);
    press(&mut h, "Finish Edit Mode");
    let st = h.state();
    assert!(st.status.error && st.status.text.contains("The loop is open: 2 line ends don't meet another line."), "{}", st.status.text);
    assert!(st.status.text.contains("at x ") && st.status.text.contains("shown in red"), "{}", st.status.text);
    let sk = st.sketch.as_ref().expect("still sketching");
    let wrong: Vec<&SketchLine> = sk.wrong.iter().map(|&i| &sk.lines[i]).collect();
    assert_eq!(wrong.len(), 2, "the two lines left with a loose end");
    assert!(wrong.iter().all(|l| [l.start(), l.end()].iter().any(|p| p.1 == 6000.0)), "{wrong:?}");
    press(&mut h, "Cancel Edit Mode");
    assert!(h.state().sketch.is_none());
    assert_eq!(field(&h, f, "boundary"), before);
}

#[test]
fn a_floor_is_sketched_line_by_line_closed_on_its_first_point_and_ctrl_z_takes_back_a_line() {
    let mut h = app(BOX);
    press(&mut h, "Floor");
    assert!(h.query_by_label("Modify | Create Floor Boundary").is_some());
    for p in [P2(1000.0, 1000.0), P2(5000.0, 1000.0), P2(5000.0, 4000.0), P2(1000.0, 4000.0), P2(1000.0, 1000.0)] {
        click(&mut h, p);
    }
    assert_eq!(sketched(&h), 4);
    assert_eq!(h.state().tool, Tool::SketchLine(Vec::new()), "closed, the next line starts anew");
    click(&mut h, P2(6000.0, 1000.0));
    click(&mut h, P2(7000.0, 1000.0));
    assert_eq!(sketched(&h), 5);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(sketched(&h), 4, "Ctrl+Z takes back a sketch line, not a step of the model's");
    key(&mut h, Key::Escape);
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let floors = ids(&h, "floor");
    assert_eq!(floors.len(), 1);
    assert_eq!(field(&h, floors[0], "area_m2"), json!(12.0));
}

/// The sketch's lines.
fn lines(h: &Harness<BimApp>) -> Vec<SketchLine> {
    h.state().sketch.as_ref().map(|s| s.lines.clone()).unwrap_or_default()
}

fn picked(h: &Harness<BimApp>) -> Vec<usize> {
    h.state().sketch.as_ref().map(|s| s.picked.iter().copied().collect()).unwrap_or_default()
}

/// The one line of the sketch from `a` to `b`, either way round.
fn line_of(h: &Harness<BimApp>, a: P2, b: P2) -> Option<usize> {
    let near = |p: P2, q: P2| p.dist(q) < 1.0;
    lines(h).iter().position(|l| (near(l.start(), a) && near(l.end(), b)) || (near(l.start(), b) && near(l.end(), a)))
}

#[test]
fn a_finished_sketchs_lines_have_ids_that_edit_boundary_brings_back() {
    let mut h = app(BOX);
    press(&mut h, "Floor");
    press(&mut h, "Rectangle");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(5000.0, 4000.0));
    assert!(lines(&h).iter().all(|l| l.id == 0), "new lines have no id until Finish");
    press(&mut h, "Finish Edit Mode");
    let f = ids(&h, "floor")[0];
    press(&mut h, "Modify | Floors");
    press(&mut h, "Edit Boundary");
    let ls = lines(&h);
    assert_eq!(ls.len(), 4);
    assert!(ls.iter().all(|l| l.id >= 100_000), "{ls:?}");
    // Kept through another edit: a hole added, Finish keeps the four.
    press(&mut h, "Rectangle");
    click(&mut h, P2(2000.0, 2000.0));
    click(&mut h, P2(3000.0, 3000.0));
    press(&mut h, "Finish Edit Mode");
    assert_eq!(field(&h, f, "openings").as_array().map(Vec::len), Some(1));
    let kept: Vec<u64> = field(&h, f, "sketch").as_array().unwrap().iter().filter_map(|l| l["id"].as_u64()).collect();
    assert_eq!(kept.len(), 8);
    assert!(ls.iter().all(|l| kept.contains(&l.id)), "{kept:?}");
}

#[test]
fn intersecting_lines_say_so_first() {
    let mut h = app(BOX);
    press(&mut h, "Floor");
    // A bow tie.
    for p in [P2(1000.0, 1000.0), P2(5000.0, 4000.0), P2(5000.0, 1000.0), P2(1000.0, 4000.0), P2(1000.0, 1000.0)] {
        click(&mut h, p);
    }
    press(&mut h, "Finish Edit Mode");
    let text = h.state().status.text.clone();
    assert!(text.starts_with("Lines intersect (1): a loop can't cross itself or another loop."), "{text}");
    assert!(!text.contains("open"), "{text}");
    assert_eq!(h.state().sketch.as_ref().map(|s| s.wrong.len()), Some(2));
}

#[test]
fn sketch_lines_are_picked_by_a_slow_click_and_by_window_and_crossing_boxes() {
    let (mut h, _) = floored();
    press(&mut h, "Edit Boundary");
    key(&mut h, Key::Escape);
    // A press held a second before it comes up, the hand still: a click.
    let at = h.state().screen(P2(4000.0, 0.0));
    h.hover_at(at);
    h.run();
    h.event(button(at, true));
    h.run_steps(4);
    h.event(button(at, false));
    h.run();
    assert_eq!(picked(&h), line_of(&h, P2(0.0, 0.0), P2(8000.0, 0.0)).into_iter().collect::<Vec<_>>());
    key(&mut h, Key::Escape);
    // From the left, a window: the south line wholly inside it.
    drag(&mut h, P2(-500.0, -500.0), P2(8500.0, 500.0));
    assert_eq!(picked(&h), line_of(&h, P2(0.0, 0.0), P2(8000.0, 0.0)).into_iter().collect::<Vec<_>>());
    // From the right, crossing: the east line touched.
    drag(&mut h, P2(8500.0, 3500.0), P2(7500.0, 2500.0));
    assert_eq!(picked(&h), line_of(&h, P2(8000.0, 0.0), P2(8000.0, 6000.0)).into_iter().collect::<Vec<_>>());
    assert!(h.state().selection.is_empty(), "the model's selection is left alone");
}

#[test]
fn a_picked_lines_end_is_a_grip_that_takes_the_lines_joined_there_with_it() {
    let (mut h, f) = floored();
    press(&mut h, "Edit Boundary");
    key(&mut h, Key::Escape);
    click(&mut h, P2(4000.0, 0.0));
    drag(&mut h, P2(0.0, 0.0), P2(-1000.0, -1000.0));
    assert!(line_of(&h, P2(-1000.0, -1000.0), P2(8000.0, 0.0)).is_some(), "{:?}", lines(&h));
    assert!(line_of(&h, P2(-1000.0, -1000.0), P2(0.0, 6000.0)).is_some(), "{:?}", lines(&h));
    press(&mut h, "Finish Edit Mode");
    assert!(field(&h, f, "boundary").as_array().unwrap().contains(&json!([-1000.0, -1000.0])));
}

#[test]
fn arcs_and_picked_walls_close_loops_too() {
    let mut h = app(BOX);
    press(&mut h, "Floor");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(5000.0, 1000.0));
    press(&mut h, "Start-End-Radius Arc");
    click(&mut h, P2(5000.0, 1000.0));
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(3000.0, 3000.0));
    assert_eq!(lines(&h).len(), 2);
    assert!(lines(&h)[1].curve.kind() == "arc");
    press(&mut h, "Finish Edit Mode");
    let half = ids(&h, "floor");
    assert_eq!(half.len(), 1, "{}", h.state().status.text);
    let area = field(&h, half[0], "area_m2").as_f64().unwrap();
    assert!((area - std::f64::consts::TAU).abs() < 0.1, "{area}");
    // Pick Walls: a line along each wall clicked.
    press(&mut h, "Architecture");
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    for p in [P2(4000.0, 0.0), P2(8000.0, 3000.0), P2(4000.0, 6000.0), P2(0.0, 3000.0)] {
        click(&mut h, p);
    }
    assert_eq!(lines(&h).len(), 4);
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "floor").len(), 2, "{}", h.state().status.text);
}

#[test]
fn a_line_snaps_to_the_middle_of_a_sketch_line() {
    let mut h = app(BOX);
    press(&mut h, "Floor");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(5000.0, 1000.0));
    key(&mut h, Key::Escape);
    click(&mut h, P2(3040.0, 1030.0));
    click(&mut h, P2(3000.0, 4000.0));
    assert_eq!(lines(&h)[1].start(), P2(3000.0, 1000.0), "{:?}", lines(&h));
}

#[test]
fn edit_boundary_stands_at_the_ribbons_right_end_and_a_sketchs_mode_before_draw() {
    // Edit Boundary is the Modify tab's last panel; in the sketch, Mode comes first, as Revit's sketch tabs have it, its
    // Cancel over its Finish, then Draw.
    let (mut h, _) = floored();
    let width = h.ctx.content_rect().width();
    let x = |h: &Harness<BimApp>, label: &str| h.get_by_label(label).rect().center().x;
    assert!(x(&h, "Edit Boundary") > width * 0.75, "{} of {width}", x(&h, "Edit Boundary"));
    press(&mut h, "Edit Boundary");
    let (fx, cx) = (x(&h, "Finish Edit Mode"), x(&h, "Cancel Edit Mode"));
    assert!(fx < x(&h, "Line") && cx < x(&h, "Line"), "{fx} {cx}");
    assert!(x(&h, "Line") < width * 0.5);
}

#[test]
fn with_an_offset_left_on_the_options_bar_a_rectangle_stays_joined_and_a_spline_is_still_drawn() {
    let mut h = app(BOX);
    press(&mut h, "Annotate");
    press(&mut h, "Filled Region");
    type_into(&mut h, "Offset:", "200");
    press(&mut h, "Rectangle");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(3000.0, 3000.0));
    press(&mut h, "Spline");
    for p in [P2(5000.0, 1000.0), P2(6000.0, 2000.0), P2(5000.0, 3000.0)] {
        click(&mut h, p);
    }
    key(&mut h, Key::Enter);
    assert_eq!(lines(&h).last().map(|l| l.curve.kind()), Some("spline"), "{:?}", lines(&h));
    press(&mut h, "Line");
    type_into(&mut h, "Offset:", "0");
    click(&mut h, P2(5000.0, 3000.0));
    click(&mut h, P2(5000.0, 1000.0));
    key(&mut h, Key::Escape);
    press(&mut h, "Finish Edit Mode");
    let r = ids(&h, "region");
    assert_eq!(r.len(), 1, "{}", h.state().status.text);
}

#[test]
fn leaving_the_sketchs_plan_takes_the_window_back_and_keeps_the_tool_it_was_drawing_with() {
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    let (plan, section) = (h.state().sheet, ids(&h, "section")[0]);
    press(&mut h, "Annotate");
    press(&mut h, "Filled Region");
    press(&mut h, "Rectangle");
    assert!(matches!(h.state().tool, Tool::SketchLine(_)));
    // A tab or the Project Browser opens another view: the window goes back to the plan, and the sketch goes on with its tool.
    h.state_mut().open_sheet(Sheet::Section(section));
    h.run();
    assert_eq!(h.state().sheet, plan, "back in the plan");
    assert!(h.state().sketch.is_some());
    assert!(matches!(h.state().tool, Tool::SketchLine(_)), "{:?}: the tool is the sketch's, not Modify", h.state().tool);
    assert_eq!(h.state().shape(), crate::draw::Shape::Rectangle, "and so is the shape");
}

#[test]
fn a_sketch_whose_plan_was_deleted_does_not_hold_the_tool_in_a_view_that_cannot_use_it() {
    let script =
        format!("{BOX}\nlevel {{\"name\": \"Spare\", \"elevation\": 12000}}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}");
    let mut h = app(&script);
    let section = ids(&h, "section")[0];
    let upper = h.state().session.model.levels().iter().find(|(_, l)| l.name == "Spare").map(|(id, _)| *id).unwrap();
    h.state_mut().open_sheet(Sheet::Plan(upper));
    h.run();
    press(&mut h, "Annotate");
    press(&mut h, "Filled Region");
    press(&mut h, "Rectangle");
    assert!(matches!(h.state().tool, Tool::SketchLine(_)));
    // The plan it began in goes (a script, or an undo that takes the level with it): the sketch stays where it is, and a view that
    // takes no clicks for a sketch takes the window's tool back to Modify, as it does for anything else.
    h.state_mut().session.execute("delete", &json!({"ids": [upper]})).unwrap();
    h.run();
    h.state_mut().open_sheet(Sheet::Section(section));
    h.run();
    assert_eq!(h.state().sheet, Sheet::Section(section), "no plan to go back to");
    assert!(h.state().sketch.is_some());
    assert_eq!(h.state().tool, Tool::Modify, "{:?}: the sketch's plan is gone, so the tool is not held", h.state().tool);
}

#[test]
fn a_project_put_in_the_sessions_place_under_a_sketch_or_a_dialog_takes_both_with_it() {
    let mut h = app(BOX);
    press(&mut h, "Annotate");
    press(&mut h, "Filled Region");
    press(&mut h, "Rectangle");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(3000.0, 3000.0));
    let model = h.state().session.model.clone();
    h.state_mut().fill_patterns_dialog = Some(crate::fillpatterns::FillPatternsDialog::new(&model));
    h.run();
    // New, through the session as a script or a test does (the control port turns an agent's New away): another project.
    h.state_mut().session.execute("new", &json!({})).unwrap();
    h.run();
    assert!(h.state().sketch.is_none(), "the sketch was of the old project");
    assert!(h.state().fill_patterns_dialog.is_none(), "so was the dialog's draft");
    assert!(h.query_by_label("Finish Edit Mode").is_none());
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(ids(&h, "region").is_empty());
}

#[test]
fn a_sketch_line_picked_alone_has_a_palette_of_what_can_be_done_to_it() {
    let (mut h, _) = floored();
    press(&mut h, "Edit Boundary");
    key(&mut h, Key::Escape);
    assert!(h.query_by_label("Add Vertex").is_none(), "nothing picked, no palette");
    click(&mut h, P2(4000.0, 6000.0));
    assert_eq!(picked(&h).len(), 1);
    press(&mut h, "Add Vertex");
    assert!(matches!(h.state().tool, Tool::Vertex { delete: false }));
}

/// A box of 200 mm walls with a 100 mm core between 50 mm finishes: Pick Walls' faces are 50 and 100 mm from the
/// centre line.
fn core_box() -> String {
    r#"type {"category": "wall", "name": "C60", "layers": [{"function": "finish", "thickness": 50}, {"function": "structure", "thickness": 100}, {"function": "finish", "thickness": 50}]}
wall {"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "type": "C60"}"#
        .to_string()
}

/// The same walls round an L, six of them, their location lines at their centres.
fn core_l() -> String {
    r#"type {"category": "wall", "name": "C60", "layers": [{"function": "finish", "thickness": 50}, {"function": "structure", "thickness": 100}, {"function": "finish", "thickness": 50}]}
wall {"points": [[0, 0], [8000, 0], [8000, 3000], [4000, 3000], [4000, 6000], [0, 6000]], "closed": true, "type": "C60"}"#
        .to_string()
}

/// Where the sketch's one line lies across the y axis, by its middle.
fn line_y(h: &Harness<BimApp>, i: usize) -> f64 {
    lines(h).get(i).map_or(f64::NAN, |l| l.middle().1)
}

#[test]
fn pick_walls_puts_a_line_on_the_core_or_the_finish_face_under_the_cursor() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    // From inside the room, the south wall's core face is 50 mm into it.
    click(&mut h, P2(4000.0, 50.0));
    assert_eq!(lines(&h).len(), 1);
    assert!((line_y(&h, 0) - 50.0).abs() < 1e-6, "{:?}", lines(&h));
    // From outside, the other core face.
    click(&mut h, P2(4000.0, -50.0));
    assert_eq!(lines(&h).len(), 2);
    assert!((line_y(&h, 1) + 50.0).abs() < 1e-6, "{:?}", lines(&h));
    // The finish instead of the core.
    press(&mut h, "Extend Into Wall");
    click(&mut h, P2(4000.0, 50.0));
    assert_eq!(lines(&h).len(), 3);
    assert!((line_y(&h, 2) - 100.0).abs() < 1e-6, "{:?}", lines(&h));
}

#[test]
fn space_flips_a_picked_wall_line_to_the_other_face() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    key(&mut h, Key::Space);
    click(&mut h, P2(4000.0, 50.0));
    assert!((line_y(&h, 0) + 50.0).abs() < 1e-6, "Space puts it on the other core face: {:?}", lines(&h));
}

#[test]
fn pick_walls_offset_moves_the_line_away_from_the_wall() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    type_into(&mut h, "Offset:", "100");
    click(&mut h, P2(4000.0, 50.0));
    assert!((line_y(&h, 0) - 150.0).abs() < 1e-6, "{:?}", lines(&h));
    type_into(&mut h, "Offset:", "-100");
    click(&mut h, P2(4000.0, 50.0));
    assert!((line_y(&h, 1) + 50.0).abs() < 1e-6, "{:?}", lines(&h));
}

#[test]
fn walls_outline_follows_the_face_options_and_finish_makes_the_floor() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Walls' Outline");
    press(&mut h, "DRAW");
    let ls = lines(&h);
    assert_eq!(ls.len(), 4, "{ls:?}");
    assert!(ls.iter().all(|l| [l.start(), l.end()].iter().all(|p| p.0 == 50.0 || p.0 == 7950.0 || p.1 == 50.0 || p.1 == 5950.0)), "{ls:?}");
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let f = ids(&h, "floor")[0];
    assert_eq!(field(&h, f, "area_m2"), json!(46.61));
}

#[test]
fn draw_does_not_lay_a_second_copy_of_an_outline_already_in_the_sketch() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Walls' Outline");
    press(&mut h, "DRAW");
    let drawn = lines(&h).len();
    assert_eq!(drawn, 4, "{:?}", lines(&h));
    assert!(h.query_by_label("DRAW").is_some(), "the panel stays until Walls' Outline is left");
    press(&mut h, "Walls' Outline");
    press(&mut h, "DRAW");
    assert_eq!(lines(&h).len(), drawn, "the same outline is not drawn twice: {:?}", lines(&h));
    assert!(h.state().status.text.contains("already"), "{}", h.state().status.text);
}

#[test]
fn walls_outline_picks_walls_with_the_arrow_and_esc_clears_them() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Walls' Outline");
    click_with(&mut h, P2(4000.0, 0.0), Modifiers::COMMAND);
    assert_eq!(h.state().outline_walls.len(), 1, "the south wall is picked");
    assert_eq!(h.state().selection.len(), 1, "and lit as the selection");
    key(&mut h, Key::Escape);
    assert!(h.state().outline_walls.is_empty(), "Esc clears the picked walls");
    assert!(h.state().selection.is_empty());
    assert!(h.state().outline_pending, "Esc leaves Walls' Outline on");
}

#[test]
fn picked_walls_with_offset_close_their_corners() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    type_into(&mut h, "Offset:", "25");
    for p in [P2(4000.0, 0.0), P2(8000.0, 3000.0), P2(4000.0, 6000.0), P2(0.0, 3000.0)] {
        click(&mut h, p);
    }
    let ls = lines(&h);
    assert_eq!(ls.len(), 4, "{ls:?}");
    for l in &ls {
        for q in [l.start(), l.end()] {
            assert!(
                ls.iter().any(|other| other != l && (other.start().dist(q) < 1e-6 || other.end().dist(q) < 1e-6)),
                "every end meets another line: {ls:?}"
            );
        }
    }
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "floor").len(), 1, "{}", h.state().status.text);
}

#[test]
fn a_floor_picked_on_the_walls_follows_them_and_edit_boundary_picks_its_lines_again() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    // Each wall's core face from inside the room, with Extend into wall (to core) on as a floor starts it.
    for p in [P2(4000.0, 50.0), P2(7950.0, 3000.0), P2(4000.0, 5950.0), P2(50.0, 3000.0)] {
        click(&mut h, p);
    }
    // Run on or cut back along their faces to meet at the corners, the lines are still picked.
    key(&mut h, Key::Escape);
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.picks.len()), Some(4));
    press(&mut h, "Finish Edit Mode");
    let f = ids(&h, "floor")[0];
    assert_eq!(field(&h, f, "area_m2"), json!(46.61), "{}", h.state().status.text);
    // The east wall moves out a metre: the floor's edge picked on it goes with it.
    let east = ids(&h, "wall")[1];
    h.state_mut().session.execute("move", &json!({"ids": [east], "by": [1000, 0]})).unwrap();
    h.run();
    assert_eq!(field(&h, f, "area_m2"), json!(52.51));
    // Edit Boundary opens with its lines picked on their walls, so Offset applies to them.
    h.state_mut().selection = vec![f];
    h.run();
    press(&mut h, "Modify | Floors");
    press(&mut h, "Edit Boundary");
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.picks.len()), Some(4));
    press(&mut h, "Finish Edit Mode");
    let sketch = field(&h, f, "sketch");
    let kept = sketch.as_array().map_or(0, |ls| ls.iter().filter(|l| l["picked"]["face"] == json!("exterior-core")).count());
    assert_eq!(kept, 4, "{sketch}");
}

#[test]
fn a_roof_picked_on_the_walls_follows_them_and_takes_rafter_or_truss() {
    let mut h = app(&core_box());
    press(&mut h, "Roof");
    press(&mut h, "Pick Walls");
    type_into(&mut h, "Overhang:", "600");
    for p in [P2(4000.0, -50.0), P2(8050.0, 3000.0), P2(4000.0, 6050.0), P2(-50.0, 3000.0)] {
        click(&mut h, p);
    }
    key(&mut h, Key::Escape);
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.picks.len()), Some(4));
    press(&mut h, "Finish Edit Mode");
    let r = ids(&h, "roof")[0];
    let picked = |h: &Harness<BimApp>| {
        field(h, r, "sketch").as_array().map_or(0, |ls| ls.iter().filter(|l| l["picked"]["offset"] == json!(600.0)).count())
    };
    assert_eq!(picked(&h), 4, "{} {}", h.state().status.text, field(&h, r, "sketch"));
    let east = |h: &Harness<BimApp>| {
        let Some(Element::Roof(roof)) = h.state().session.model.elements.get(r) else { panic!("no roof") };
        roof.boundary.iter().map(|p| p.0).fold(f64::MIN, f64::max)
    };
    // 100 of wall and 600 of overhang past the east wall's centre line; the wall moved out a metre takes its eave with it.
    assert!((east(&h) - 8700.0).abs() < 1e-6, "{}", east(&h));
    let wall = ids(&h, "wall")[1];
    h.state_mut().session.execute("move", &json!({"ids": [wall], "by": [1000, 0]})).unwrap();
    h.run();
    assert!((east(&h) - 9700.0).abs() < 1e-6, "{}", east(&h));
    // Edit Boundary opens with its lines picked, and finishes with them so.
    h.state_mut().selection = vec![r];
    h.run();
    press(&mut h, "Modify | Roofs");
    press(&mut h, "Edit Boundary");
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.picks.len()), Some(4));
    press(&mut h, "Finish Edit Mode");
    assert_eq!(picked(&h), 4, "{} {}", h.state().status.text, field(&h, r, "sketch"));
    assert!((east(&h) - 9700.0).abs() < 1e-6, "the overhang isn't added again: {}", east(&h));
    // Picked with an overhang it bears on the walls as a truss; Properties: Rafter or Truss, none, and a rafter.
    assert_eq!(field(&h, r, "rafter_or_truss"), json!("truss"));
    h.state_mut().selection = vec![r];
    h.run();
    choose(&mut h, "Rafter or Truss", "None");
    assert_eq!(field(&h, r, "rafter_or_truss"), Value::Null, "{}", h.state().status.text);
    choose(&mut h, "Rafter or Truss", "Rafter");
    assert_eq!(field(&h, r, "rafter_or_truss"), json!("rafter"), "{}", h.state().status.text);
}

#[test]
fn picked_walls_of_an_l_with_offset_close_every_corner() {
    let mut h = app(&core_l());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    type_into(&mut h, "Offset:", "25");
    for p in [P2(4000.0, 0.0), P2(8000.0, 1500.0), P2(6000.0, 3000.0), P2(4000.0, 4500.0), P2(2000.0, 6000.0), P2(0.0, 3000.0)] {
        click(&mut h, p);
    }
    let ls = lines(&h);
    assert_eq!(ls.len(), 6, "{ls:?}");
    for l in &ls {
        for q in [l.start(), l.end()] {
            assert!(
                ls.iter().any(|other| other != l && (other.start().dist(q) < 1e-6 || other.end().dist(q) < 1e-6)),
                "every end meets another line: {ls:?}"
            );
        }
    }
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "floor").len(), 1, "{}", h.state().status.text);
}

#[test]
fn a_picked_boundary_line_shows_its_wall_face_and_flips_and_undoes() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    click(&mut h, P2(4000.0, 50.0));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    click(&mut h, P2(4000.0, 50.0));
    assert!(h.get_all_by_label("Extend into wall (to core)").count() >= 1);
    // The checkbox in Properties puts it on the finish, and Ctrl+Z takes that back as one step.
    {
        let checkbox = h.get_all_by_label("Extend into wall (to core)").last().expect("the line's own checkbox");
        checkbox.click();
    }
    h.run();
    assert!((line_y(&h, 0) - 100.0).abs() < 1e-6, "{:?}", lines(&h));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!((line_y(&h, 0) - 50.0).abs() < 1e-6, "{:?}", lines(&h));
    // Undo clears the sketch's picked lines; pick it again for the palette.
    click(&mut h, P2(4000.0, 50.0));
    // Flip, from the palette over the line, puts it on the other side.
    press(&mut h, "Flip");
    assert!((line_y(&h, 0) + 50.0).abs() < 1e-6, "{:?}", lines(&h));
}

#[test]
fn a_grip_moved_on_a_picked_boundary_line_makes_it_an_ordinary_line() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    click(&mut h, P2(4000.0, 50.0));
    key(&mut h, Key::Escape);
    click(&mut h, P2(4000.0, 50.0));
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.picks.len()), Some(1));
    drag(&mut h, P2(50.0, 50.0), P2(-500.0, -500.0));
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.picks.len()), Some(0), "{:?}", lines(&h));
    // It is a line like any other: the wall's face no longer has a say in it.
    assert!(line_of(&h, P2(-500.0, -500.0), P2(7950.0, 50.0)).is_some(), "{:?}", lines(&h));
}

/// A roof over the box's footprint, its east and west edges at 45° and the others at the roof's 30°.
const SLOPED: &str = r#"roof {"boundary": [[0,0],[8000,0],[8000,6000],[0,6000]], "slope": 30, "slopes": [0, 45, 0, 45]}"#;

/// Finish Edit Mode, scrolled to first: BIMCraft's palette lists every tool of a sketch, so its Mode panel is far down it.
fn finish_edit_mode(h: &mut Harness<BimApp>) {
    press_scrolled(h, "Finish Edit Mode");
}

/// A button of the Tools palette, which BIMCraft's lists one under another: scrolled to, then pressed.
fn press_scrolled(h: &mut Harness<BimApp>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run();
    press(h, label);
}

#[test]
fn several_roof_lines_show_mixed_slopes_and_edit_together_in_one_finish() {
    for rev in [false, true] {
        let script = r#"roof {"boundary":[[0,0],[8000,0],[8000,6000],[0,6000]], "slopes":[20,45,30,45], "gables":[2]}"#;
        let mut h = if rev { app(script) } else { bimcraft(script) };
        let roof = ids(&h, "roof")[0];
        let original = h.state().session.model.clone();
        let steps = h.state().session.history().len();
        for cancel in [true, false] {
            h.state_mut().selection = vec![roof];
            h.state_mut().edit_boundary();
            h.run();
            key(&mut h, Key::Escape);
            click(&mut h, P2(4000.0, 0.0));
            click_with(&mut h, P2(4000.0, 6000.0), Modifiers::CTRL);
            assert_eq!(h.state().sketch.as_ref().unwrap().picked, [0, 2].into());
            assert_eq!(h.state().session.history().len(), steps);
            if let Ok(folder) = std::env::var("BIMCRAFT_ROOF_MULTI_DUMP") {
                std::fs::create_dir_all(&folder).unwrap();
                for (look, dark, light) in [("light", false, false), ("dark", true, false), ("dark-light-canvas", true, true)] {
                    h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
                    h.state_mut().light_canvas = light;
                    h.run();
                    h.render()
                        .unwrap()
                        .save(std::path::Path::new(&folder).join(format!("multi-{}-{look}.png", if rev { "rev" } else { "bimcraft" })))
                        .unwrap();
                }
            }
            assert_eq!(
                h.get_by_role_and_label(Role::CheckBox, "Defines Slope").accesskit_node().toggled(),
                Some(egui::accesskit::Toggled::Mixed)
            );
            pick(&mut h, Role::CheckBox, "Defines Slope");
            assert!(h.state().sketch.as_ref().unwrap().lines.iter().all(|l| l.defines_slope == Some(true)));
            assert_eq!(h.get_by_role_and_label(Role::TextInput, "Slope").value().as_deref(), Some("Varies"));
            let draft = h.state().sketch.as_ref().unwrap().lines.clone();
            type_into(&mut h, "Slope", "400%");
            key(&mut h, Key::Enter);
            assert!(h.state().status.error);
            assert_eq!(h.state().sketch.as_ref().unwrap().lines, draft);
            for typed in ["22.5", "6:12", "50%"] {
                type_into(&mut h, "Slope", typed);
                key(&mut h, Key::Enter);
                let lines = &h.state().sketch.as_ref().unwrap().lines;
                let expected = if typed == "22.5" { 22.5 } else { 0.5f64.atan().to_degrees() };
                for i in [0, 2] {
                    assert!((lines[i].slope.unwrap() - expected).abs() < 1e-10);
                }
                for i in [1, 3] {
                    assert_eq!(lines[i], draft[i]);
                }
            }
            assert_eq!(*h.state().session.model, *original);
            press_scrolled(&mut h, if cancel { "Cancel Edit Mode" } else { "Finish Edit Mode" });
            assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
            if cancel {
                assert_eq!(*h.state().session.model, *original);
            }
        }
        assert_eq!(h.state().session.history().len(), steps + 1);
        let edited = h.state().session.model.clone();
        let Some(Element::Roof(r)) = edited.elements.get(roof) else { panic!("roof") };
        assert!(r.gables.is_empty());
        assert_eq!(r.slopes[1], 45.0);
        assert_eq!(r.slopes[3], 45.0);
        let (reopened, left) = bimcraft_core::model::Model::read(&edited.to_json().unwrap()).unwrap();
        assert!(left.is_empty());
        assert_eq!(reopened.roof_faces(r).unwrap(), edited.roof_faces(r).unwrap());
        h.state_mut().session.execute("undo", &json!({})).unwrap();
        assert_eq!(*h.state().session.model, *original);
        h.state_mut().session.execute("redo", &json!({})).unwrap();
        assert_eq!(*h.state().session.model, *edited);
    }
}

#[test]
fn a_picked_line_of_a_roofs_sketch_shows_its_slope_in_properties_and_sets_it_in_both_profiles() {
    for rev in [false, true] {
        let script = format!("{BOX}\n{SLOPED}");
        let mut h = if rev { app(&script) } else { bimcraft(&script) };
        let roof = ids(&h, "roof")[0];
        h.state_mut().selection = vec![roof];
        h.run();
        h.state_mut().edit_boundary();
        h.run();
        key(&mut h, Key::Escape);
        assert!(h.query_by_role_and_label(Role::TextInput, "Slope").is_none(), "rev {rev}: no line picked, no slope");
        let slope = |h: &Harness<BimApp>| h.get_by_role_and_label(Role::TextInput, "Slope").value().unwrap_or_default();
        // The east line, which the roof's edge there rises along at 45°; the south one has the roof's, blank.
        click(&mut h, P2(8000.0, 3000.0));
        assert_eq!(slope(&h), "45°", "rev {rev}");
        click(&mut h, P2(4000.0, 0.0));
        assert_eq!(slope(&h), "", "rev {rev}");
        // The south line given 20°, which Finish sends with the lines: the roof's south edge, number 0, rises at 20°.
        type_into(&mut h, "Slope", "20");
        key(&mut h, Key::Enter);
        assert_eq!(slope(&h), "20°", "rev {rev}");
        assert_eq!(field(&h, roof, "slopes").as_array().map(Vec::len), Some(4), "nothing is the roof's until Finish");
        assert_eq!(field(&h, roof, "slopes"), json!([0.0, 45.0, 0.0, 45.0]), "rev {rev}");
        for typed in ["6:12", "6/12", "1/2", " 6 : 12 ", "50%", " 50 % "] {
            type_into(&mut h, "Slope", typed);
            key(&mut h, Key::Enter);
            assert!(!h.state().status.error, "{typed}: rev {rev}: {}", h.state().status.text);
            assert_eq!(slope(&h), "26.56505117707799°", "{typed}: rev {rev}");
        }
        for typed in [
            "6:0", "6/0", "0:12", "0/12", "-6:12", "6/-12", "6:12:1", "1/2/3", "NaN:12", "6:inf", "60:1", "0%", "-50%", "NaN%", "inf%",
            "400%", "50%%", "%", "6:12%", "1e-324%",
        ] {
            type_into(&mut h, "Slope", typed);
            key(&mut h, Key::Enter);
            assert!(h.state().status.error, "{typed}: rev {rev}");
            assert_eq!(slope(&h), "26.56505117707799°", "{typed}: rev {rev}");
        }
        pick(&mut h, Role::CheckBox, "Defines Slope");
        assert!(h.query_by_role_and_label(Role::TextInput, "Slope").is_none());
        pick(&mut h, Role::CheckBox, "Defines Slope");
        assert_eq!(slope(&h), "26.56505117707799°", "disabling an edge preserves its pitch");
        type_into(&mut h, "Slope", "20");
        key(&mut h, Key::Enter);
        // Blank is the roof's again, and a number out of range is refused, saying so, the line keeping the slope it had.
        type_into(&mut h, "Slope", "90");
        key(&mut h, Key::Enter);
        assert!(h.state().status.error && h.state().status.text.contains("from 0 to 75"), "rev {rev}: {}", h.state().status.text);
        assert_eq!(slope(&h), "20°", "rev {rev}");
        finish_edit_mode(&mut h);
        assert!(h.state().sketch.is_none(), "rev {rev}: {}", h.state().status.text);
        assert_eq!(field(&h, roof, "slopes"), json!([20.0, 45.0, 0.0, 45.0]), "rev {rev}");
        assert_eq!(h.state().session.history().last(), Some(&"Edit Boundary"), "rev {rev}");
        // Edit Boundary again hands the lines back with the slopes the edges have; one set blank is the roof's, not the edge's old slope.
        h.state_mut().edit_boundary();
        h.run();
        key(&mut h, Key::Escape);
        click(&mut h, P2(8000.0, 3000.0));
        assert_eq!(slope(&h), "45°", "rev {rev}");
        type_into(&mut h, "Slope", "");
        key(&mut h, Key::Backspace);
        key(&mut h, Key::Enter);
        assert_eq!(slope(&h), "", "rev {rev}");
        finish_edit_mode(&mut h);
        assert_eq!(field(&h, roof, "slopes"), json!([20.0, 0.0, 0.0, 45.0]), "rev {rev}");
        // A floor's sketch has no slope to give.
        let floor = format!("{BOX}\nfloor {{}}");
        let mut f = if rev { app(&floor) } else { bimcraft(&floor) };
        let id = ids(&f, "floor")[0];
        f.state_mut().selection = vec![id];
        f.run();
        f.state_mut().edit_boundary();
        f.run();
        key(&mut f, Key::Escape);
        click(&mut f, P2(4000.0, 6000.0));
        assert!(f.query_by_role_and_label(Role::TextInput, "Slope").is_none(), "rev {rev}");
    }
}

#[test]
fn roof_pitch_in_the_3d_inspector_accepts_ratios_and_percentages_and_keeps_edge_overrides() {
    let mut h = bimcraft(SLOPED);
    let roof = ids(&h, "roof")[0];
    press(&mut h, "Default 3D View");
    h.state_mut().selection = vec![roof];
    h.run();
    let overrides = field(&h, roof, "slopes");
    for (typed, expected) in [
        ("6:12", 26.56505117707799),
        ("6/12", 26.56505117707799),
        ("50%", 26.56505117707799),
        ("6:0", 26.56505117707799),
        ("100%", 45.0),
        ("12.5%", 7.125016348901798),
        ("400%", 7.125016348901798),
        ("22.5", 22.5),
        ("0", 0.0),
    ] {
        type_into(&mut h, "Slope", typed);
        key(&mut h, Key::Enter);
        if h.state().roof_slope_dialog.is_some() {
            press(&mut h, "Apply slope");
        }
        assert!((field(&h, roof, "slope").as_f64().unwrap() - expected).abs() < 1e-12, "{typed}");
        assert_eq!(field(&h, roof, "slopes"), overrides);
        if matches!(typed, "6:0" | "400%") {
            assert!(h.state().status.error);
        }
    }
}

#[test]
fn roof_edge_selection_names_the_scope_and_changes_only_picked_planes() {
    for rev in [false, true] {
        let script =
            r#"roof {"boundary":[[0,0],[8000,0],[8000,6000],[0,6000]], "slope":30, "slopes":[0,0,45,0], "gables":[1,3], "overhang":600}"#;
        let mut h = if rev { app(script) } else { bimcraft(script) };
        let roof = ids(&h, "roof")[0];
        h.state_mut().selection = vec![roof];
        h.run();
        let before = h.state().session.model.clone();
        let steps = h.state().session.history().len();
        if let Ok(folder) = std::env::var("BIMCRAFT_ROOF_EDGE_BEFORE") {
            std::fs::create_dir_all(&folder).unwrap();
            h.render().unwrap().save(std::path::Path::new(&folder).join("whole-roof-before.png")).unwrap();
        }
        press(&mut h, "Edit roof pitches");
        assert!(h.state().prompt().contains("roof pitch"), "the status bar explains edge editing, not whole-object box selection");
        assert!(h.query_by_label("Roof edges: 0 selected").is_some());
        assert!(h.state().selection.is_empty(), "the roof body is not the selected sub-element");
        click(&mut h, P2(4000.0, -600.0));
        assert!(h.query_by_label("Roof edges: 1 selected").is_some());
        roof_edge_capture(&mut h, rev, "one");
        assert!(h.query_by_role_and_label(Role::TextInput, "Slope").is_none(), "no competing overall field");
        type_into(&mut h, "Selected pitch", "8:12");
        key(&mut h, Key::Enter);
        assert_eq!(*h.state().session.model, *before, "draft until Apply");
        press(&mut h, "Apply pitches");
        let slopes = field(&h, roof, "slopes");
        assert!((slopes[0].as_f64().unwrap() - (2.0_f64 / 3.0).atan().to_degrees()).abs() < 1e-9);
        assert_eq!(slopes[2], json!(45.0));
        assert_eq!(field(&h, roof, "slope"), json!(30.0), "the common eave datum is unchanged");
        assert_eq!(h.state().session.history().len(), steps + 1);
        h.state_mut().run("undo", json!({}));
        h.run();
        assert_eq!(*h.state().session.model, *before);
        press(&mut h, "Edit roof pitches");
        click(&mut h, P2(4000.0, -600.0));
        click_with(&mut h, P2(4000.0, 6600.0), Modifiers::CTRL);
        assert!(h.query_by_label("Roof edges: 2 selected").is_some());
        roof_edge_capture(&mut h, rev, "two");
        type_into(&mut h, "Selected pitch", "50%");
        key(&mut h, Key::Enter);
        press(&mut h, "Cancel pitch edit");
        assert_eq!(*h.state().session.model, *before);
        assert_eq!(h.state().session.history().len(), steps);
    }
}

#[test]
fn unchanged_roof_angle_text_keeps_exact_pitches_and_history_in_all_three_editors() {
    for rev in [false, true] {
        let pitch = 0.5_f64.atan().to_degrees();
        let script = format!(
            "roof {{\"boundary\":[[0,0],[8000,0],[8000,6000],[0,6000]],\"slope\":{pitch},\"slopes\":[{pitch},0,{pitch},0],\"gables\":[1,3],\"overhang\":600}}"
        );
        let mut h = if rev { app(&script) } else { bimcraft(&script) };
        let roof = ids(&h, "roof")[0];
        h.state_mut().selection = vec![roof];
        h.run();
        let before = h.state().session.model.clone();
        let steps = h.state().session.history().len();
        let displayed = format!("{pitch}°");
        assert_eq!(h.get_by_role_and_label(Role::TextInput, "Slope").value(), Some(displayed.clone()));
        type_into(&mut h, "Slope", &displayed);
        key(&mut h, Key::Enter);
        assert!(h.state().roof_slope_dialog.is_none());
        assert_eq!(h.state().session.history().len(), steps);
        press(&mut h, "Edit roof pitches");
        click(&mut h, P2(4000.0, -600.0));
        assert_eq!(h.get_by_role_and_label(Role::TextInput, "Selected pitch").value(), Some(displayed.clone()));
        type_into(&mut h, "Selected pitch", &displayed);
        key(&mut h, Key::Enter);
        assert!(is_disabled(&h, Role::Button, "Apply pitches"), "unchanged text stages no rounded override");
        press(&mut h, "Cancel pitch edit");
        h.state_mut().edit_boundary();
        h.run();
        key(&mut h, Key::Escape);
        click(&mut h, P2(4000.0, -600.0));
        assert_eq!(h.get_by_role_and_label(Role::TextInput, "Slope").value(), Some(displayed.clone()));
        type_into(&mut h, "Slope", &displayed);
        key(&mut h, Key::Enter);
        assert_eq!(h.state().sketch.as_ref().unwrap().lines[0].slope.unwrap().to_bits(), pitch.to_bits());
        press(&mut h, "Cancel Edit Mode");
        assert_eq!(h.state().session.history().len(), steps);
        assert_eq!(*h.state().session.model, *before);
    }
}

#[test]
fn a_raised_eave_is_typed_beside_its_pitch_and_picked_by_its_row_or_its_name() {
    let mut h = app(r#"roof {"boundary":[[0,0],[8000,0],[8000,6000],[0,6000]], "slope":30, "gables":[1,3]}"#);
    let roof = ids(&h, "roof")[0];
    h.state_mut().selection = vec![roof];
    h.run();
    press(&mut h, "Edit roof pitches");
    press(&mut h, "Edge 1");
    assert!(h.query_by_label("Roof edges: 1 selected").is_some(), "its row picks it");
    type_into(&mut h, "Selected plate offset", "450");
    key(&mut h, Key::Enter);
    assert!(h.query_by_label("Pending plate offsets: edges 1").is_some());
    roof_edge_capture(&mut h, true, "raised");
    press(&mut h, "Apply pitches");
    assert_eq!(field(&h, roof, "plate_offsets"), json!([450.0, 0.0, 0.0, 0.0]), "{}", h.state().status.text);
    assert!(field(&h, roof, "slopes").as_array().is_none_or(|s| s.iter().all(|x| x.as_f64() == Some(0.0))), "no pitch of its own");
    // By its name on the canvas, over the eave.
    press(&mut h, "Edit roof pitches");
    let at = h.state().screen(P2(4000.0, 6000.0)) + egui::vec2(15.0, -14.0);
    click_at(&mut h, at);
    assert!(h.query_by_label("Roof edges: 1 selected").is_some());
}

#[test]
fn a_feet_projects_roof_takes_and_shows_its_slope_as_a_pitch() {
    let mut h = app(r#"units {"length":"ft-in"}"#);
    press(&mut h, "Roof");
    h.state_mut().roof_slope = "8/12".into();
    h.state_mut().roof_overhang = "1'-7 11/16\"".into();
    press(&mut h, "Rectangle");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(7000.0, 5000.0));
    press(&mut h, "Finish Edit Mode");
    let roofs = ids(&h, "roof");
    assert_eq!(roofs.len(), 1, "{}", h.state().status.text);
    assert!((field(&h, roofs[0], "slope").as_f64().unwrap() - 8f64.atan2(12.0).to_degrees()).abs() < 1e-9);
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Slope").value(), Some("8:12".into()));
    // One that is no such pitch stays in degrees.
    type_into(&mut h, "Slope", "35");
    key(&mut h, Key::Enter);
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Slope").value(), Some("35°".into()));
}

/// Revit's Project Units with Slope as a percentage: every pitch field of a roof reads a plain number as one and says it so.
#[test]
fn a_percent_projects_roof_takes_and_shows_its_slope_as_a_percentage() {
    let atan = |percent: f64| percent.atan2(100.0).to_degrees();
    for rev in [false, true] {
        let script = format!("{BOX}\n{SLOPED}\nunits {{\"slope\":\"percent\"}}");
        let mut h = if rev { app(&script) } else { bimcraft(&script) };
        let roof = ids(&h, "roof")[0];
        h.state_mut().selection = vec![roof];
        h.run();
        let slope = |h: &Harness<BimApp>| h.get_by_role_and_label(Role::TextInput, "Slope").value().unwrap_or_default();
        // The whole roof's, and the window that asks about its edges' own pitches.
        type_into(&mut h, "Slope", "35");
        key(&mut h, Key::Enter);
        assert!(h.query_by_label("New pitch: 35.00%").is_some(), "rev {rev}");
        press(&mut h, "Apply slope");
        assert_eq!(field(&h, roof, "slope").as_f64().unwrap(), atan(35.0), "rev {rev}");
        // One edge's, on its line in Edit Boundary.
        h.state_mut().edit_boundary();
        h.run();
        key(&mut h, Key::Escape);
        click(&mut h, P2(8000.0, 3000.0));
        assert_eq!(slope(&h), "100.00%", "rev {rev}");
        for (typed, shown) in [("40", "40.00%"), ("12.5%", "12.50%"), ("45°", "100.00%"), ("6:12", "50.00%")] {
            type_into(&mut h, "Slope", typed);
            key(&mut h, Key::Enter);
            assert_eq!(slope(&h), shown, "{typed}: rev {rev}");
        }
        type_into(&mut h, "Slope", "400");
        key(&mut h, Key::Enter);
        assert!(h.state().status.error, "past the steepest a roof may be");
        assert_eq!(slope(&h), "50.00%", "rev {rev}");
        finish_edit_mode(&mut h);
        assert_eq!(field(&h, roof, "slopes")[1].as_f64().unwrap(), atan(50.0), "rev {rev}");
        // And in Edit roof pitches, field and table.
        press(&mut h, "Edit roof pitches");
        press(&mut h, "Edge 2");
        assert_eq!(h.get_by_role_and_label(Role::TextInput, "Selected pitch").value(), Some("50.00%".into()), "rev {rev}");
        type_into(&mut h, "Selected pitch", "30");
        key(&mut h, Key::Enter);
        press(&mut h, "Apply pitches");
        assert_eq!(field(&h, roof, "slopes")[1].as_f64().unwrap(), atan(30.0), "rev {rev}");
        // The Options Bar's own 30° stays 30° whatever the project's unit; a plain number there is the project's.
        assert_eq!(h.state().typed_pitch(&h.state().roof_slope), Some(30.0), "rev {rev}");
        assert_eq!(h.state().typed_pitch("30"), Some(atan(30.0)), "rev {rev}");
    }
}

#[test]
fn roof_edge_edits_keep_pending_scope_and_cancel_without_touching_project_history() {
    let mut h = app(r#"roof {"boundary":[[0,0],[8000,0],[8000,6000],[0,6000]], "slope":30, "gables":[1,3]}"#);
    let roof = ids(&h, "roof")[0];
    h.state_mut().selection = vec![roof];
    h.run();
    let before = h.state().session.model.clone();
    press(&mut h, "Edit roof pitches");
    click(&mut h, P2(4000.0, 0.0));
    type_into(&mut h, "Selected pitch", "6:12");
    key(&mut h, Key::Enter);
    click(&mut h, P2(4000.0, 6000.0));
    assert!(h.query_by_label("Pending pitch edits: edges 1").is_some());
    type_into(&mut h, "Selected pitch", "12:12");
    key(&mut h, Key::Enter);
    assert!(h.query_by_label("Pending pitch edits: edges 1, 3").is_some());
    press(&mut h, "Undo");
    assert_eq!(*h.state().session.model, *before, "project Undo waits for Apply or Cancel");
    press(&mut h, "Apply pitches");
    let after = h.state().session.model.clone();
    assert_eq!(field(&h, roof, "slopes")[2], json!(45.0));
    assert!((field(&h, roof, "slopes")[0].as_f64().unwrap() - (0.5_f64).atan().to_degrees()).abs() < 1e-9);
    press(&mut h, "Undo");
    assert_eq!(*h.state().session.model, *before);
    press(&mut h, "Redo");
    assert_eq!(*h.state().session.model, *after);
    press(&mut h, "Edit roof pitches");
    click(&mut h, P2(4000.0, 0.0));
    type_into(&mut h, "Selected pitch", "40");
    key(&mut h, Key::Enter);
    key(&mut h, Key::Escape);
    assert!(h.state().roof_edge_edit.is_none());
    assert_eq!(*h.state().session.model, *after);
    press(&mut h, "Edit roof pitches");
    h.state_mut().selection = vec![roof];
    h.run();
    assert!(h.state().roof_edge_edit.is_none());
    assert_eq!(h.state().selection, vec![roof]);
    press(&mut h, "Edit roof pitches");
    h.state_mut().session.execute("modify", &json!({"id":roof,"offset":100})).unwrap();
    h.run();
    assert!(h.state().roof_edge_edit.is_none());
    assert!(h.state().status.error);
}

#[test]
fn roof_edge_selection_tracks_actual_eaves_in_3d_on_both_painters() {
    for rev in [false, true] {
        for card in [false, true] {
            let script = r#"roof {"boundary":[[0,0],[8000,0],[8000,6000],[0,6000]], "slope":30,"slopes":[0,0,45,0],"gables":[1,3],"overhang":600,"offset":3000}"#;
            let mut h = if std::env::var_os("BIMCRAFT_ROOF_EDGE_DUMP").is_some() {
                let state = egui_kittest::wgpu::create_render_state(
                    egui_kittest::wgpu::default_wgpu_setup(),
                    eframe::egui_wgpu::RendererOptions::PREDICTABLE,
                );
                let mut session = Session::new();
                session.script(script).unwrap();
                let mut app = BimApp::new(session);
                if rev {
                    (app.profile, app.docking) = (crate::style::Profile::Rev, crate::dock::Docking::revit());
                }
                if card {
                    app.use_graphics_card(&state);
                    assert!(app.card.ready().is_some(), "{:?}", app.card.note);
                }
                let mut h = Harness::builder()
                    .with_accessibility_check(false)
                    .allow_missing_glyphs()
                    .with_size([1280.0, 800.0])
                    .with_max_steps(32)
                    .with_step_dt(0.25)
                    .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(state))
                    .build_ui_state(|ui, app: &mut BimApp| app.show(ui), app);
                h.run();
                h
            } else {
                let mut h = if rev { app(script) } else { bimcraft(script) };
                if card {
                    let Some(gpu) = crate::gpu::headless() else {
                        eprintln!("no graphics adapter: roof edge GPU picking not exercised");
                        continue;
                    };
                    h.state_mut().card = crate::gpu::Card::with(gpu);
                }
                h
            };
            shortcut(&mut h, "3D");
            assert_eq!(h.state().orbit.on_card, card);
            let roof = ids(&h, "roof")[0];
            h.state_mut().selection = vec![roof];
            h.run();
            press(&mut h, "Edit roof pitches");
            let model = &h.state().session.model;
            let Some(Element::Roof(r)) = model.elements.get(roof) else { panic!("roof") };
            let plane = model.roof_faces_by_edge(r).unwrap().into_iter().find(|(i, _)| *i == 0).unwrap().1.1;
            let at = h.state().screen3([4000.0, -600.0, plane.at(P2(4000.0, -600.0)) + model.roof_rise(r, &plane)]);
            click_at(&mut h, at);
            assert!(h.query_by_label("Roof edges: 1 selected").is_some(), "rev={rev},card={card},at={at:?}");
            assert!(h.state().selection.is_empty());
            roof_edge_capture(&mut h, rev, if card { "3d-card" } else { "3d-software" });
            type_into(&mut h, "Selected pitch", "8:12");
            key(&mut h, Key::Enter);
            press(&mut h, "Apply pitches");
            assert!((field(&h, roof, "slopes")[0].as_f64().unwrap() - (2.0_f64 / 3.0).atan().to_degrees()).abs() < 1e-9);
            assert_eq!(field(&h, roof, "slopes")[2], json!(45.0));
        }
    }
}

fn roof_edge_capture(h: &mut Harness<BimApp>, rev: bool, which: &str) {
    if let Ok(folder) = std::env::var("BIMCRAFT_ROOF_EDGE_DUMP") {
        std::fs::create_dir_all(&folder).unwrap();
        for (look, dark, light) in [("light", false, false), ("dark", true, false), ("dark-light-canvas", true, true)] {
            h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
            h.state_mut().light_canvas = light;
            h.run();
            h.render()
                .unwrap()
                .save(std::path::Path::new(&folder).join(format!("edge-{}-{which}-{look}.png", if rev { "rev" } else { "bimcraft" })))
                .unwrap();
        }
    }
}

#[test]
fn overall_roof_pitch_offers_each_choice_and_warns_before_changing_the_eave() {
    for rev in [false, true] {
        let script = r#"roof {"boundary":[[0,0],[8000,0],[8000,6000],[0,6000]], "slope":30, "slopes":[0,45,0,45], "overhang":600}"#;
        let mut h = if rev { app(script) } else { bimcraft(script) };
        let roof = ids(&h, "roof")[0];
        h.state_mut().selection = vec![roof];
        h.run();
        let before = h.state().session.model.clone();
        let steps = h.state().session.history().len();
        for choice in ["Cancel", "Escape", "Keep individual edge pitches", "Apply to all defining edges"] {
            assert_eq!(h.get_by_role_and_label(Role::TextInput, "Slope").value().as_deref(), Some("Varies"));
            type_into(&mut h, "Slope", "40");
            key(&mut h, Key::Enter);
            assert_eq!(*h.state().session.model, *before, "opening the choice never changes the roof");
            assert_eq!(h.state().session.history().len(), steps);
            assert!(h.query_by_label("Roof slope change").is_some());
            assert!(h.query_by_label("Eaves move down 157 mm.").is_some());
            if choice == "Cancel" {
                press(&mut h, "Cancel");
                continue;
            }
            if choice == "Escape" {
                key(&mut h, Key::Tab);
                shift_key(&mut h, Key::Tab);
                assert!(h.state().roof_slope_dialog.is_some(), "Tab keeps the pending choice open");
                key(&mut h, Key::Escape);
                assert!(h.state().roof_slope_dialog.is_none());
                assert_eq!(*h.state().session.model, *before);
                assert_eq!(h.state().session.history().len(), steps);
                assert_eq!(h.state().selection, vec![roof], "Escape closes the dialog, not the roof selection");
                continue;
            }
            pick(&mut h, Role::RadioButton, choice);
            if let Ok(folder) = std::env::var("BIMCRAFT_ROOF_CHOICE_DUMP") {
                std::fs::create_dir_all(&folder).unwrap();
                for (look, dark, light) in [("light", false, false), ("dark", true, false), ("dark-light-canvas", true, true)] {
                    h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
                    h.state_mut().light_canvas = light;
                    h.run();
                    h.render()
                        .unwrap()
                        .save(std::path::Path::new(&folder).join(format!(
                            "choice-{}-{}-{look}.png",
                            if rev { "rev" } else { "bimcraft" },
                            if choice.starts_with("Keep") { "keep" } else { "all" }
                        )))
                        .unwrap();
                }
            }
            press(&mut h, "Apply slope");
            assert_eq!(field(&h, roof, "slope"), json!(40.0));
            assert_eq!(
                field(&h, roof, "slopes"),
                if choice.starts_with("Keep") { json!([0.0, 45.0, 0.0, 45.0]) } else { json!([0.0, 40.0, 0.0, 40.0]) }
            );
            assert_eq!(h.state().session.history().len(), steps + 1);
            assert_eq!(
                h.get_by_role_and_label(Role::TextInput, "Slope").value().as_deref(),
                Some(if choice.starts_with("Keep") { "Varies" } else { "40°" })
            );
            h.state_mut().session.execute("undo", &json!({})).unwrap();
            h.run();
            assert_eq!(*h.state().session.model, *before);
        }
        type_into(&mut h, "Slope", "40");
        key(&mut h, Key::Enter);
        assert!(h.state().roof_slope_dialog.is_some());
        h.state_mut().session.execute("modify", &json!({"id":roof,"offset":100})).unwrap();
        h.run();
        assert!(h.state().roof_slope_dialog.is_none(), "an external change invalidates the height preview");
        assert_eq!(field(&h, roof, "slope"), json!(30.0));
    }
}

#[test]
fn roof_sketch_defines_slope_can_be_cancelled_then_finished_as_a_shed() {
    for rev in [false, true] {
        let script = format!("{BOX}\n{SLOPED}");
        let mut h = if rev { app(&script) } else { bimcraft(&script) };
        let roof = ids(&h, "roof")[0];
        let original = h.state().session.model.clone();
        let steps = h.state().session.history().len();
        for cancel in [true, false] {
            h.state_mut().selection = vec![roof];
            h.state_mut().edit_boundary();
            h.run();
            key(&mut h, Key::Escape);
            for at in [P2(8000.0, 3000.0), P2(4000.0, 6000.0), P2(0.0, 3000.0)] {
                click(&mut h, at);
                pick(&mut h, Role::CheckBox, "Defines Slope");
                assert!(h.query_by_role_and_label(Role::TextInput, "Slope").is_none());
            }
            click(&mut h, P2(4000.0, 0.0));
            type_into(&mut h, "Slope", if rev { "50%" } else { "6/12" });
            key(&mut h, Key::Enter);
            if !cancel && let Ok(folder) = std::env::var("BIMCRAFT_ROOF_DUMP") {
                std::fs::create_dir_all(&folder).unwrap();
                for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-light-canvas", true, true)] {
                    h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
                    h.state_mut().light_canvas = light_canvas;
                    h.run();
                    h.render()
                        .unwrap()
                        .save(std::path::Path::new(&folder).join(format!("roof-{}-{look}.png", if rev { "rev" } else { "bimcraft" })))
                        .unwrap();
                }
            }
            assert_eq!(*h.state().session.model, *original, "draft changes only until Finish");
            press_scrolled(&mut h, if cancel { "Cancel Edit Mode" } else { "Finish Edit Mode" });
            if cancel {
                assert_eq!(*h.state().session.model, *original);
                assert_eq!(h.state().session.history().len(), steps);
            }
        }
        assert_eq!(field(&h, roof, "gables"), json!([1, 2, 3]));
        assert_eq!(h.state().session.history().len(), steps + 1);
        let Some(Element::Roof(r)) = h.state().session.model.elements.get(roof) else { panic!("roof") };
        let faces = h.state().session.model.roof_faces(r).unwrap();
        assert_eq!(faces.len(), 1);
        let plane = faces[0].1;
        assert!((plane.at(P2(4000.0, 1219.2)) - plane.at(P2(4000.0, 0.0)) - 609.6).abs() < 1e-6);
        h.state_mut().session.execute("undo", &json!({})).unwrap();
        assert_eq!(*h.state().session.model, *original);
        h.state_mut().session.execute("redo", &json!({})).unwrap();
        assert_eq!(field(&h, roof, "gables"), json!([1, 2, 3]));
    }
}

#[test]
fn bimcrafts_tools_palette_lists_every_draw_and_modify_tool_of_a_sketch_one_under_another() {
    // Issue #552: Rev's ribbon showed every shape, BIMCraft's palette only the first of each row (the rest were laid out to its
    // right, out of the column).
    use egui_kittest::kittest::NodeT;
    let mut h = bimcraft(BOX);
    let floor = crate::contour::ContourTarget::Floor { level: 100000 };
    h.state_mut().start_sketch(crate::sketch::Of::Contour(crate::contour::ContourDraft::new(floor)), Vec::new());
    h.run();
    let row = |h: &Harness<BimApp>, label: &str| {
        let nodes: Vec<_> = h.get_all_by_label(label).filter(|n| n.accesskit_node().role() == Role::Button).collect();
        assert!(!nodes.is_empty(), "{label} is in the palette");
        nodes.iter().map(|n| n.rect()).min_by(|a, b| a.left().total_cmp(&b.left())).unwrap()
    };
    let line = row(&h, "Line");
    for label in ["Rectangle", "Circle", "Fillet Arc", "Spline", "Pick Lines", "Pick Walls", "Align", "Offset", "Split Element"] {
        let r = row(&h, label);
        assert!((r.left() - line.left()).abs() < 1.0, "{label} is a row of the column, at {r:?}; Line is at {line:?}");
    }
}

#[test]
fn the_site_tabs_property_line_sketches_the_sites_boundary_and_finish_makes_it() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Property Line");
    assert!(h.query_by_label("Modify | Create Property Line Sketch").is_some());
    for p in [P2(1000.0, 1000.0), P2(5000.0, 1000.0), P2(5000.0, 4000.0), P2(1000.0, 4000.0), P2(1000.0, 1000.0)] {
        click(&mut h, p);
    }
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let lines: Vec<_> = h
        .state()
        .session
        .model
        .elements
        .values()
        .filter_map(|e| if let Element::PropertyLine(pl) = e { Some(pl.points.len()) } else { None })
        .collect();
    assert_eq!(lines, [4], "one property line of four corners");
}

/// Each picked line's ends, for checking they stay on one side of the walls.
fn inside_core(ls: &[SketchLine]) -> bool {
    ls.iter().all(|l| {
        [l.start(), l.end()].iter().all(|q| (50.0 - 1e-6..=7950.0 + 1e-6).contains(&q.0) && (50.0 - 1e-6..=5950.0 + 1e-6).contains(&q.1))
    })
}

#[test]
fn tab_in_pick_walls_lights_the_chain_of_walls_and_a_click_takes_every_one_as_revits() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    let at = h.state().screen(P2(4000.0, 50.0));
    h.hover_at(at);
    h.run();
    key(&mut h, Key::Tab);
    assert!(h.state().status.text.contains("Chain of walls"), "{}", h.state().status.text);
    assert_eq!(h.state().sketch.as_ref().map_or(0, |s| s.pick_chain.len()), 4, "the four walls round the room light");
    click(&mut h, P2(4000.0, 50.0));
    let ls = lines(&h);
    assert_eq!(ls.len(), 4, "one line on every wall of the chain: {ls:?}");
    assert!(inside_core(&ls), "all on the core face of the side clicked, inside the room: {ls:?}");
    for l in &ls {
        for q in [l.start(), l.end()] {
            assert!(
                ls.iter().any(|other| other != l && (other.start().dist(q) < 1e-6 || other.end().dist(q) < 1e-6)),
                "joined at the corners: {ls:?}"
            );
        }
    }
    assert!(h.state().sketch.as_ref().is_some_and(|s| s.pick_chain.is_empty()), "the chain is let go once taken");
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "floor").len(), 1, "{}", h.state().status.text);
}

#[test]
fn a_second_tab_in_pick_walls_goes_back_to_the_one_wall_and_moving_off_lets_the_chain_go() {
    let mut h = app(&core_l());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    let at = h.state().screen(P2(4000.0, 50.0));
    h.hover_at(at);
    h.run();
    key(&mut h, Key::Tab);
    assert_eq!(h.state().sketch.as_ref().map_or(0, |s| s.pick_chain.len()), 6, "the L's six walls");
    key(&mut h, Key::Tab);
    assert!(h.state().sketch.as_ref().is_some_and(|s| s.pick_chain.is_empty()), "a second Tab: the wall alone");
    key(&mut h, Key::Tab);
    assert_eq!(h.state().sketch.as_ref().map_or(0, |s| s.pick_chain.len()), 6);
    h.hover_at(h.state().screen(P2(2000.0, 2000.0)));
    h.run();
    assert!(h.state().sketch.as_ref().is_some_and(|s| s.pick_chain.is_empty()), "off the walls the chain goes");
    click(&mut h, P2(4000.0, 50.0));
    assert_eq!(lines(&h).len(), 1, "a plain click still takes one wall");
}

#[test]
fn a_chain_picked_from_outside_puts_every_line_on_the_outer_core_face() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    h.hover_at(h.state().screen(P2(8050.0, 3000.0)));
    h.run();
    key(&mut h, Key::Tab);
    click(&mut h, P2(8050.0, 3000.0));
    let ls = lines(&h);
    assert_eq!(ls.len(), 4, "{ls:?}");
    assert!(
        ls.iter()
            .all(|l| [l.start(), l.end()].iter().all(|q| ((q.0 + 50.0).abs() < 1e-6 || (q.0 - 8050.0).abs() < 1e-6)
                && ((q.1 + 50.0).abs() < 1e-6 || (q.1 - 6050.0).abs() < 1e-6))),
        "every line on the outer core face, ends at its corners: {ls:?}"
    );
}

/// In the Tools palette's layout Finish and Cancel start the Options Bar, one place whatever is sketched: the palette's own
/// pair moves with the list over it. The ribbon has its pair at its right end, and the bar gives one only while the ribbon
/// doesn't show it.
#[test]
fn finish_and_cancel_start_the_options_bar_where_the_ribbon_does_not_show_them() {
    let mut spots = Vec::new();
    for tool in ["Floor", "Ceiling"] {
        let mut h = bimcraft(BOX);
        press(&mut h, tool);
        assert!(h.state().sketch.is_some(), "{tool} opens a sketch");
        let (f, c) = (h.get_by_label("Finish Sketch").rect(), h.get_by_label("Cancel Sketch").rect());
        let view = h.state().view_rect;
        assert!(f.left() >= view.left() && c.right() < view.left() + 220.0, "{f:?} {c:?} over the view's left, {view:?}");
        assert!(f.right() <= c.left() && (f.center().y - c.center().y).abs() < 1.0, "Finish, then Cancel, on one line");
        spots.push((f, c));
    }
    assert_eq!(spots[0], spots[1], "the same place for a floor and a ceiling");
    let mut h = bimcraft(BOX);
    press(&mut h, "Floor");
    press(&mut h, "Cancel Sketch");
    assert!(h.state().sketch.is_none());
    assert!(h.query_by_label("Finish Sketch").is_none(), "gone with the sketch");

    let mut h = app(BOX);
    press(&mut h, "Floor");
    assert!(h.query_by_label("Finish Edit Mode").is_some() && h.query_by_label("Finish Sketch").is_none(), "the ribbon's pair alone");
    press(&mut h, "View");
    h.run();
    assert!(h.state().sketch.is_some());
    assert!(h.query_by_label("Finish Edit Mode").is_none(), "another tab hides the Mode panel");
    let f = h.get_by_label("Finish Sketch").rect();
    assert!(f.left() >= h.state().view_rect.left(), "so the bar gives the pair: {f:?}");
    press(&mut h, "Cancel Sketch");
    assert!(h.state().sketch.is_none());
}

/// Screenshots for a look (not a check) of Finish and Cancel on the Options Bar, in both layouts, light and dark:
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui finish_bar_shots -- --ignored`.
#[test]
#[ignore]
fn finish_bar_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, profile, dark) in [
        ("tools-light", Profile::BimCraft, false),
        ("tools-dark", Profile::BimCraft, true),
        ("ribbon-light", Profile::Rev, false),
        ("ribbon-dark", Profile::Rev, true),
    ] {
        // Edit Group, as it stands in each layout.
        let mut h = super::software::drawn(BOX, profile, dark, false);
        let walls = ids(&h, "wall");
        if h.state_mut().run("create_group", json!({"ids": walls})).is_some() {
            let g = ids(&h, "modelgroup")[0];
            h.state_mut().selection = vec![g];
            h.run();
            h.state_mut().edit_group();
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("group-{name}.png"))).unwrap();
        }
        // A railing's Edit Hosts.
        let mut h = super::software::drawn(bimcraft_core::sample::SAMPLE, profile, dark, false);
        if h.state_mut().run("railing", json!({"path": [[1000, -1500], [6000, -1500]]})).is_some() {
            let railing = ids(&h, "railing")[0];
            h.state_mut().selection = vec![railing];
            h.state_mut().raise_context();
            h.run();
            if h.query_by_label("Edit Hosts").is_some() {
                press(&mut h, "Edit Hosts");
            } else {
                h.state_mut().railing_hosts = Some(crate::railingtype::HostEdit { railing, pick: None });
            }
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("hosts-{name}.png"))).unwrap();
        }
        // A family's sketch.
        let mut h = super::software::drawn(bimcraft_core::sample::SAMPLE, profile, dark, false);
        h.state_mut().edit_family("Table");
        h.run();
        if h.query_by_label("Extrusion").is_some() {
            press(&mut h, "Extrusion");
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("family-{name}.png"))).unwrap();
        }
        for tool in ["Floor"] {
            let mut h = super::software::drawn(bimcraft_core::sample::SAMPLE, profile, dark, false);
            press(&mut h, tool);
            if profile == Profile::Rev {
                press(&mut h, "View");
            }
            for (x, y) in [(360.0, 200.0), (530.0, 180.0), (500.0, 285.0), (415.0, 285.0)] {
                click_at(&mut h, egui::pos2(x, y));
            }
            h.run();
            let file = format!("{}-{name}.png", tool.split(' ').next().unwrap_or("x").to_lowercase());
            h.render().unwrap().save(std::path::Path::new(&folder).join(file)).unwrap();
        }
    }
}

/// Types `text` as a keyboard does, a key press and its letter for each space, into the field that has the focus.
fn type_keys(h: &mut Harness<BimApp>, text: &str) {
    for c in text.chars() {
        // The window hands a key press and its letter over in one frame.
        let events = &mut h.input_mut().events;
        if c == ' ' {
            for pressed in [true, false] {
                events.push(egui::Event::Key { key: Key::Space, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
            }
        }
        events.push(egui::Event::Text(c.to_string()));
        h.run();
    }
}

#[test]
fn a_space_inside_feet_and_inches_is_typed_and_after_them_flips() {
    let mut h = app(&core_box());
    h.state_mut().run("units", json!({"length": "ft-in"})).unwrap();
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    text_field(&h, "Offset:").focus();
    h.run();
    type_keys(&mut h, "1' 6\"");
    assert_eq!(h.state().pick_offset, "1' 6\"");
    assert!(!h.state().pick_flip, "the space is part of the length");
    // The south wall's inner core face is at 50, and 1'-6" is 457.2.
    click(&mut h, P2(4000.0, 50.0));
    assert!((line_y(&h, 0) - 507.2).abs() < 1e-6, "{:?}", lines(&h));
    // After a finished length, Space flips the side as it does in millimetres.
    text_field(&h, "Offset:").focus();
    h.run();
    key(&mut h, Key::Space);
    assert_eq!(h.state().pick_offset, "1' 6\"");
    assert!(h.state().pick_flip);
}

#[test]
fn a_second_space_after_a_number_flips_and_takes_the_first_one_out() {
    for (units, number) in [("ft-in", "18"), ("ft-in", "1'")] {
        let mut h = app(&core_box());
        h.state_mut().run("units", json!({"length": units})).unwrap();
        press(&mut h, "Floor");
        press(&mut h, "Pick Walls");
        text_field(&h, "Offset:").focus();
        h.run();
        type_keys(&mut h, number);
        type_keys(&mut h, " ");
        assert!(!h.state().pick_flip, "{number}: the first space may be the length's");
        type_keys(&mut h, " ");
        assert!(h.state().pick_flip, "{number}: the second one flips");
        assert_eq!(h.state().pick_offset, number);
    }
}

#[test]
fn a_space_in_feet_and_inches_is_typed_in_a_millimetre_project_and_one_after_decimal_feet_flips() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    text_field(&h, "Offset:").focus();
    h.run();
    type_keys(&mut h, "1' 6\"");
    assert_eq!(h.state().pick_offset, "1' 6\"");
    assert!(!h.state().pick_flip);
    let mut h = app(&core_box());
    h.state_mut().run("units", json!({"length": "ft"})).unwrap();
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    text_field(&h, "Offset:").focus();
    h.run();
    type_keys(&mut h, "1.5 ");
    assert!(h.state().pick_flip, "no decimal length has a space in it");
    assert_eq!(h.state().pick_offset, "1.5");
}

#[test]
fn a_space_in_a_drawn_lines_offset_is_typed_in_feet_and_inches() {
    let mut h = app(&core_box());
    h.state_mut().run("units", json!({"length": "ft-in"})).unwrap();
    press(&mut h, "Wall");
    text_field(&h, "Offset:").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    type_keys(&mut h, "6 1/2\"");
    assert_eq!(h.state().drawing.offset, "6 1/2\"");
    assert!(!h.state().drawing.offset_flip);
}

#[test]
fn picked_walls_on_different_faces_close_their_corners() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    press(&mut h, "Extend Into Wall");
    // The south and west walls on their outer finish faces, the other two on their inner ones.
    for p in [P2(4000.0, -50.0), P2(7950.0, 3000.0), P2(4000.0, 5950.0), P2(-50.0, 3000.0)] {
        click(&mut h, p);
    }
    let ls = lines(&h);
    assert_eq!(ls.len(), 4, "{ls:?}");
    assert!((line_y(&h, 0) + 100.0).abs() < 1e-6 && (line_y(&h, 2) - 5900.0).abs() < 1e-6, "{ls:?}");
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "floor").len(), 1, "{}", h.state().status.text);
}

/// A floor's boundary picked wall by wall round `model`, at the points given; its message when Finish refuses.
fn floor_picked(model: &str, core: bool, offset: &str, at: [P2; 4]) -> Result<(), String> {
    let mut h = app(model);
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    if !core {
        press(&mut h, "Extend Into Wall");
    }
    type_into(&mut h, "Offset:", offset);
    for p in at {
        click(&mut h, p);
    }
    press(&mut h, "Finish Edit Mode");
    if ids(&h, "floor").len() == 1 { Ok(()) } else { Err(format!("{} {:?}", h.state().status.text, lines(&h))) }
}

#[test]
fn walls_picked_one_by_one_close_every_corner_whichever_faces_and_offset_they_take() {
    let (out, inn) = (
        [P2(4000.0, -50.0), P2(8050.0, 3000.0), P2(4000.0, 6050.0), P2(-50.0, 3000.0)],
        [P2(4000.0, 50.0), P2(7950.0, 3000.0), P2(4000.0, 5950.0), P2(50.0, 3000.0)],
    );
    let mixed = [out[0], inn[1], out[2], inn[3]];
    for (what, core, offset, at) in [
        ("outside, inside, outside, inside", false, "0", mixed),
        ("outside", false, "300", out),
        ("outside, from the core", true, "300", out),
        ("inside", false, "300", inn),
    ] {
        floor_picked(&core_box(), core, offset, at).unwrap_or_else(|e| panic!("{what}, {offset} out: {e}"));
    }
}

#[test]
fn a_wall_drawn_the_other_way_round_still_meets_its_neighbours_when_picked() {
    // The east wall runs north to south, so its outside by name is the box's inside.
    let model = r#"type {"category": "wall", "name": "C60", "layers": [{"function": "finish", "thickness": 50}, {"function": "structure", "thickness": 100}, {"function": "finish", "thickness": 50}]}
wall {"points": [[0, 0], [8000, 0]], "type": "C60"}
wall {"points": [[8000, 6000], [8000, 0]], "type": "C60"}
wall {"points": [[8000, 6000], [0, 6000], [0, 0]], "type": "C60"}"#;
    let at = [P2(4000.0, -50.0), P2(7950.0, 3000.0), P2(4000.0, 6050.0), P2(-50.0, 3000.0)];
    floor_picked(model, false, "0", at).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_picked_line_joined_at_its_corner_still_follows_its_wall() {
    let mut h = app(&core_box());
    press(&mut h, "Floor");
    press(&mut h, "Pick Walls");
    type_into(&mut h, "Offset:", "300");
    click(&mut h, P2(4000.0, -50.0));
    click(&mut h, P2(8050.0, 3000.0));
    h.run();
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.picks.len()), Some(2), "{:?}", lines(&h));
    key(&mut h, Key::Escape);
    // The corner they share dragged by hand: the line dragged is an ordinary one after.
    click(&mut h, P2(4000.0, -350.0));
    let corner = lines(&h)[0].end();
    drag(&mut h, corner, P2(9000.0, -900.0));
    assert!(h.state().sketch.as_ref().is_some_and(|sk| sk.picks.len() < 2), "{:?}", lines(&h));
}

#[test]
fn a_roof_sketchs_edges_lose_and_raise_their_slope_by_the_tools_and_by_what_is_picked() {
    let mut h = app(&format!("{BOX}\n{SLOPED}"));
    let roof = ids(&h, "roof")[0];
    h.state_mut().selection = vec![roof];
    h.state_mut().edit_boundary();
    h.run();
    assert_eq!(h.state().tool, Tool::Modify, "a roof's boundary opens with its edges to pick");
    let says = |h: &Harness<BimApp>| -> Vec<bool> {
        h.state().sketch.as_ref().unwrap().lines.iter().map(|l| l.defines_slope.unwrap_or(true)).collect()
    };
    let was = says(&h);
    // Three lines by the tool, a second click on one changing nothing; undone one at a time.
    press(&mut h, "No Slope");
    for at in [P2(8000.0, 3000.0), P2(4000.0, 6000.0), P2(0.0, 3000.0), P2(0.0, 3000.0)] {
        click(&mut h, at);
    }
    assert_eq!(says(&h).iter().filter(|s| **s).count(), 1);
    h.state_mut().sketch.as_mut().unwrap().undo();
    assert_eq!(says(&h).iter().filter(|s| **s).count(), 2);
    h.run();
    click(&mut h, P2(0.0, 3000.0));
    // One picked in Modify, by the same button.
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    click(&mut h, P2(4000.0, 6000.0));
    press(&mut h, "Defines Slope");
    assert_eq!(h.state().tool, Tool::Modify, "with a line picked the button sets it at once");
    assert_eq!(says(&h).iter().filter(|s| **s).count(), 2);
    finish_edit_mode(&mut h);
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    assert_eq!(field(&h, roof, "gables"), json!([1, 3]), "from {was:?}");
}

#[test]
fn the_roof_edge_picked_in_its_sketch_takes_a_typed_length_and_a_typed_distance() {
    let mut h = app(&format!("{BOX}\n{SLOPED}"));
    let roof = ids(&h, "roof")[0];
    h.state_mut().selection = vec![roof];
    h.state_mut().edit_boundary();
    h.run();
    let of = |h: &Harness<BimApp>, i: usize| {
        let c = &h.state().sketch.as_ref().unwrap().lines[i].curve;
        (c.start(), c.end())
    };
    let near = |a: P2, b: P2| a.dist(b) < 1e-6;
    let steps = h.state().session.history().len();
    // The south edge, 8 m long and 6 m from the north one.
    click(&mut h, P2(4000.0, 0.0));
    assert!(h.query_by_label("Temporary dimension 8000").is_some() && h.query_by_label("Temporary dimension 6000").is_some());
    h.get_by_label("Temporary dimension 6000").click();
    h.run();
    h.event(Event::Text("7000".into()));
    key(&mut h, Key::Enter);
    let (a, b) = of(&h, 0);
    assert!(near(a, P2(0.0, -1000.0)) && near(b, P2(8000.0, -1000.0)), "the whole edge moves square to itself: {a:?} {b:?}");
    assert!(near(of(&h, 1).0, b) && near(of(&h, 3).1, a), "its neighbours follow");
    assert_eq!(h.state().sketch.as_ref().unwrap().picked, [0].into(), "it stays picked");
    h.get_by_label("Temporary dimension 8000").click();
    h.run();
    h.event(Event::Text("9000".into()));
    key(&mut h, Key::Enter);
    assert!(near(of(&h, 0).1, P2(9000.0, -1000.0)));
    // Not a length: said, nothing moved. Then the two changes undone, one each.
    h.get_by_label("Temporary dimension 9000").click();
    h.run();
    h.event(Event::Text("long".into()));
    key(&mut h, Key::Enter);
    assert!(h.state().status.error && near(of(&h, 0).1, P2(9000.0, -1000.0)));
    h.state_mut().sketch.as_mut().unwrap().undo();
    assert!(near(of(&h, 0).1, P2(8000.0, -1000.0)));
    h.state_mut().sketch.as_mut().unwrap().undo();
    assert!(near(of(&h, 0).0, P2(0.0, 0.0)));
    assert_eq!(h.state().session.history().len(), steps, "nothing is the roof's until Finish");
}

#[test]
fn a_roof_sketch_marks_the_lines_that_raise_a_slope_and_no_others() {
    let marks = |h: &mut Harness<BimApp>| {
        // The mark stands inside the footprint, its tip 13 px in from the line's middle.
        let tip = |h: &Harness<BimApp>, at: P2, by: egui::Vec2| h.state().screen(at) + by;
        let spots = [
            tip(h, P2(4000.0, 0.0), egui::vec2(0.0, -11.0)),
            tip(h, P2(8000.0, 3000.0), egui::vec2(-11.0, 0.0)),
            tip(h, P2(4000.0, 6000.0), egui::vec2(0.0, 11.0)),
            tip(h, P2(0.0, 3000.0), egui::vec2(11.0, 0.0)),
        ];
        h.state_mut().sketch.as_mut().unwrap().picked.clear();
        h.hover_at(h.state().screen(P2(12000.0, 9000.0)));
        h.run();
        let picture = h.render().unwrap();
        let scale = picture.width() as f32 / h.ctx.content_rect().width();
        let ink = crate::style::canvas_pal().accent;
        spots.map(|s| {
            (-3..=3).any(|dx| {
                (-3..=3).any(|dy| {
                    let (x, y) = ((s.x * scale) as i32 + dx, (s.y * scale) as i32 + dy);
                    let px = picture.get_pixel(x as u32, y as u32).0;
                    [ink.r(), ink.g(), ink.b()].iter().zip(px).all(|(a, b)| a.abs_diff(b) < 40)
                })
            })
        })
    };
    let mut h = app(r#"roof {"boundary":[[0,0],[8000,0],[8000,6000],[0,6000]], "slope":30, "gables":[1,2]}"#);
    let roof = ids(&h, "roof")[0];
    h.state_mut().selection = vec![roof];
    h.state_mut().edit_boundary();
    h.run();
    assert_eq!(marks(&mut h), [true, false, false, true]);
    press(&mut h, "Cancel Edit Mode");
    h.state_mut().run("modify", json!({"id": roof, "slope": 0}));
    h.state_mut().selection = vec![roof];
    h.state_mut().edit_boundary();
    h.run();
    assert_eq!(marks(&mut h), [false; 4], "a flat roof's edges raise none");
}

#[test]
fn edit_roof_pitches_turns_an_edges_slope_off_and_on_with_its_pitch() {
    let mut h = app(r#"roof {"boundary":[[0,0],[8000,0],[8000,6000],[0,6000]], "slope":30, "slopes":[0,0,45,0], "gables":[1,3]}"#);
    let roof = ids(&h, "roof")[0];
    h.state_mut().selection = vec![roof];
    h.run();
    let before = h.state().session.model.clone();
    let steps = h.state().session.history().len();
    press(&mut h, "Edit roof pitches");
    // An edge without a slope is there to pick too, and with a sloping one the choice is mixed.
    click(&mut h, P2(8000.0, 1000.0));
    assert!(h.query_by_label("Roof edges: 1 selected").is_some());
    let ticked = |h: &Harness<BimApp>| h.get_by_role_and_label(Role::CheckBox, "Defines Slope").accesskit_node().toggled();
    assert_eq!(ticked(&h), Some(egui::accesskit::Toggled::False));
    click_with(&mut h, P2(4000.0, 6000.0), Modifiers::CTRL);
    assert_eq!(ticked(&h), Some(egui::accesskit::Toggled::Mixed));
    click(&mut h, P2(4000.0, 6000.0));
    pick(&mut h, Role::CheckBox, "Defines Slope");
    assert!(h.query_by_label("Pending slopes on or off: edges 3").is_some());
    assert_eq!(*h.state().session.model, *before, "draft until Apply");
    press(&mut h, "Apply pitches");
    assert_eq!(field(&h, roof, "gables"), json!([1, 2, 3]));
    assert_eq!(field(&h, roof, "slopes"), json!([0.0, 0.0, 45.0, 0.0]), "its pitch is kept for when it slopes again");
    assert_eq!(h.state().session.history().len(), steps + 1);
    press(&mut h, "Edit roof pitches");
    for at in [P2(4000.0, 0.0), P2(8000.0, 1000.0)] {
        click(&mut h, at);
        pick(&mut h, Role::CheckBox, "Defines Slope");
    }
    press(&mut h, "Apply pitches");
    assert_eq!(field(&h, roof, "gables"), json!([0, 2, 3]));
}
