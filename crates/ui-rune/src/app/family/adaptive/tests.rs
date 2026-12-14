//! The adaptive modelling view's handlers with no window (egui's `tests/adaptive_modelling.rs`): the pointer in the view's points, the
//! commands each edit commits (one step of the document's history), the keys, and the Test Placement and the project's Component tool.

use std::collections::BTreeMap;

use bimcraft_core::adaptive::{Evaluated, Frame, Host, Operation, WorkPlane, four_point_panel};
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::{CENTER_FRONT_BACK, Category, PlaneRef};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::Element;
use bimcraft_core::view3d::P3;
use rune::{Key, KeyEvent, Mods};
use serde_json::json;

use super::*;
use crate::family::adaptive::{ARROW, shown_at};
use crate::family::exists::Overwrite;
use crate::options::TypePick;
use crate::select::How;

const CORNERS: [P3; 4] = [[0., 0., 0.], [2000., 0., 0.], [2000., 1500., 0.], [0., 1500., 0.]];

/// A new family made adaptive and shown in its modelling view, on a canvas of 900 x 600 points.
fn modelling() -> App {
    let mut app = App::sample();
    assert!(app.new_family(Category::Generic));
    app.family_adaptive_resize(900.0, 600.0);
    assert!(app.family_make_adaptive(false), "{:?}", app.message);
    app
}

fn doc(app: &App) -> &FamilyDoc {
    app.families.active_doc().expect("a document")
}

/// The definition the draft holds.
fn def(app: &App) -> Definition {
    doc(app).family().and_then(|f| f.adaptive.clone()).expect("an adaptive family")
}

fn selection(app: &App) -> Vec<String> {
    doc(app).adaptive.modeller.selection.clone()
}

/// Where model point `p` shows in the view.
fn at(app: &App, p: P3) -> Pt {
    let cam = doc(app).adaptive.modeller.camera.expect("a camera");
    shown_at(&cam, p).expect("the point is on screen")
}

/// Where point `id` is as the view has it (a drag's working copy included).
fn origin(app: &App, id: &str) -> P3 {
    doc(app).adaptive.seen.as_ref().and_then(|s| s.eval.origin(id)).expect("the point evaluates")
}

/// Where point `id` is in the draft itself.
fn draft_origin(app: &App, id: &str) -> Option<P3> {
    let d = def(app);
    d.evaluate(&BTreeMap::new(), &d.preview).origin(id)
}

fn click_with(app: &mut App, p: P3, shift: bool, ctrl: bool) {
    let pt = at(app, p);
    app.family_adaptive_press(pt, shift);
    app.family_adaptive_release(pt, pt, shift, ctrl);
}

fn click(app: &mut App, p: P3) {
    click_with(app, p, false, false);
}

fn key(app: &mut App, key: Key) -> bool {
    app.family_key(&KeyEvent { key, mods: Mods::default() })
}

/// The instances of `family` in the project, each with its adaptive points' places.
fn instances(app: &App, family: &str) -> Vec<(Id, Vec<(u32, P3)>)> {
    let m = &app.session.model;
    m.elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Component(c) if c.family == family => {
                Some((*id, m.adaptive_points(c).into_iter().map(|(n, f)| (n, f.origin)).collect()))
            }
            _ => None,
        })
        .collect()
}

fn close(p: P3, q: P3) -> bool {
    (0..3).all(|i| (p[i] - q[i]).abs() < 20.0)
}

#[test]
fn making_a_family_adaptive_is_one_step_that_undo_takes_back_and_shows_the_modelling_view() {
    let mut app = App::sample();
    assert!(app.new_family(Category::Generic));
    assert!(!doc(&app).is_adaptive() && !doc(&app).modelling());
    assert!(!app.family_adaptive_delete() && !app.family_adaptive_make(), "nothing to edit before it is adaptive");
    assert!(app.family_make_adaptive(true), "{:?}", app.message);
    let d = doc(&app);
    assert!(d.is_adaptive() && d.modelling() && d.scene.on, "the window shows the modelling view");
    assert!(d.adaptive.seen.is_some() && d.adaptive.modeller.camera.is_some(), "evaluated and framed");
    assert_eq!(def(&app).next_number(), 5, "the four-point panel has four placement points");
    assert!(!app.family_make_adaptive(false), "adaptive already");
    assert!(app.family_undo());
    assert!(!doc(&app).is_adaptive(), "one Undo takes it back");
}

#[test]
fn making_a_family_adaptive_waits_for_the_sketch_open_to_be_finished_or_cancelled() {
    let mut app = App::sample();
    assert!(app.new_family(Category::Generic));
    assert!(app.family_create_form(FormKind::Extrusion, false), "{:?}", app.message);
    assert!(!app.family_make_adaptive(false));
    assert!(doc(&app).sketching() && !doc(&app).is_adaptive(), "the sketch stays and the family is as it was");
    assert_eq!(app.message.as_deref(), Some("Finish or cancel the sketch first."));
    app.family_cancel_sketch();
    assert!(app.family_make_adaptive(false), "{:?}", app.message);
}

#[test]
fn points_clicked_on_the_work_plane_and_a_closed_profile_through_them_make_a_solid_form_loaded_into_the_project() {
    let mut app = modelling();
    app.family_adaptive_tool(Draw::Point);
    for p in CORNERS {
        click(&mut app, p);
    }
    assert_eq!(def(&app).nodes.len(), 4, "{:?}", app.message);
    app.family_adaptive_tool(Draw::Line(Vec::new()));
    for p in CORNERS.iter().chain(&CORNERS[..1]) {
        click(&mut app, *p);
    }
    let d = def(&app);
    assert_eq!(d.nodes.len(), 5, "the profile reused the points clicked: {:?}", d.nodes);
    let profile = d.nodes.iter().find(|n| matches!(n.operation, Operation::Polyline { closed: true, .. })).expect("a closed profile");
    assert_eq!(selection(&app), vec![profile.id.clone()], "the profile drawn is selected");
    assert!(app.family_adaptive_form(false), "{:?}", app.message);
    let d = def(&app);
    let form = d.nodes.iter().find(|n| matches!(n.operation, Operation::Extrude { .. })).expect("a solid form");
    let seen = doc(&app).adaptive.seen.as_ref().expect("evaluated");
    assert!(matches!(seen.eval.values.get(&form.id), Some(Evaluated::Form { mesh, .. }) if mesh.closed), "{:?}", seen.eval.diagnostics);
    // Back to Modify, the points selected in the order 2, 1, 3, 4 with Ctrl and made adaptive: numbered so.
    app.family_adaptive_tool(Draw::Modify);
    click(&mut app, CORNERS[1]);
    for k in [0, 2, 3] {
        click_with(&mut app, CORNERS[k], false, true);
    }
    assert_eq!(selection(&app).len(), 4);
    assert!(app.family_adaptive_make());
    let numbers: Vec<u32> = def(&app)
        .nodes
        .iter()
        .filter_map(|n| match &n.operation {
            Operation::Point { host: Host::Adaptive { number, .. }, .. } => Some(*number),
            _ => None,
        })
        .collect();
    assert_eq!(numbers, [2, 1, 3, 4]);
    // Loaded into the project, the project has it, adaptive, with its form.
    let id = app.families.active.expect("the document shown");
    assert!(app.load_family(id, false), "{:?}", app.message);
    let loaded = app.session.model.families.get("Family1").and_then(|f| f.adaptive.as_ref()).map(|a| a.next_number());
    assert_eq!(loaded, Some(5));
}

#[test]
fn a_gizmo_arrow_dragged_moves_the_point_on_a_working_copy_that_is_committed_once_and_undo_puts_back() {
    let mut app = modelling();
    app.family_adaptive_tool(Draw::Point);
    click(&mut app, [500., 500., 0.]);
    app.family_adaptive_tool(Draw::Modify);
    let id = def(&app).nodes[0].id.clone();
    assert_eq!(selection(&app), vec![id.clone()], "the point made is selected");
    let before = origin(&app, &id);
    let cam = doc(&app).adaptive.modeller.camera.expect("a camera");
    let (base, tip) = (at(&app, before), shown_at(&cam, [before[0], before[1], before[2] + ARROW / cam.scale]).expect("on screen"));
    let grab = (base.0 + (tip.0 - base.0) * 0.7, base.1 + (tip.1 - base.1) * 0.7);
    let to = (grab.0, grab.1 - 80.0);
    app.family_adaptive_press(grab, false);
    app.family_adaptive_drag(grab, to, false);
    let after = origin(&app, &id);
    assert!(after[2] > before[2] + 50.0, "the view follows the drag: {before:?} -> {after:?}");
    assert!((after[0] - before[0]).abs() < 1e-6 && (after[1] - before[1]).abs() < 1e-6, "only along z");
    assert_eq!(draft_origin(&app, &id), Some(before), "the draft is not changed until the press is let go");
    app.family_adaptive_release(grab, to, false, false);
    assert!(doc(&app).adaptive.work.is_none());
    assert_eq!(draft_origin(&app, &id), Some(after), "let go, it is one command");
    assert!(app.family_undo());
    app.ask_family_scene();
    assert_eq!(origin(&app, &id), before, "one Undo puts it back");
    assert!(app.family_adaptive_delete(), "Delete takes it away");
    assert!(def(&app).nodes.is_empty());
}

#[test]
fn a_drag_that_is_cancelled_changes_nothing() {
    let mut app = modelling();
    app.family_adaptive_tool(Draw::Point);
    click(&mut app, [500., 500., 0.]);
    app.family_adaptive_tool(Draw::Modify);
    let id = def(&app).nodes[0].id.clone();
    let (from, before) = (at(&app, [500., 500., 0.]), origin(&app, &id));
    app.family_adaptive_press(from, false);
    app.family_adaptive_drag(from, (from.0 + 90.0, from.1 + 30.0), false);
    assert!(doc(&app).adaptive.work.is_some() && origin(&app, &id) != before, "the working copy moved");
    app.family_adaptive_cancel();
    assert!(doc(&app).adaptive.work.is_none() && doc(&app).adaptive.modeller.drag.is_none());
    assert_eq!(origin(&app, &id), before);
    assert_eq!(draft_origin(&app, &id), Some(before));
}

#[test]
fn a_point_clicked_on_a_line_is_hosted_on_it_and_enter_ends_a_chain_open() {
    let mut app = modelling();
    app.family_adaptive_tool(Draw::Line(Vec::new()));
    click(&mut app, CORNERS[0]);
    click(&mut app, CORNERS[1]);
    assert!(key(&mut app, Key::Enter), "Enter ends the chain");
    let d = def(&app);
    assert!(d.nodes.iter().any(|n| matches!(n.operation, Operation::Line { .. })), "{:?}", d.nodes);
    app.family_adaptive_tool(Draw::Point);
    click(&mut app, [1000., 0., 0.]);
    let d = def(&app);
    assert!(d.nodes.iter().any(|n| matches!(&n.operation, Operation::Point { host: Host::Curve { .. }, .. })), "{:?}", d.nodes);
    assert_eq!(doc(&app).adaptive.modeller.tool, Draw::Point, "the tool stays in hand");
    assert!(!key(&mut app, Key::Enter), "with no chain Enter is nobody's here");
}

#[test]
fn escape_puts_the_tool_down_then_lets_the_selection_go_and_delete_takes_what_is_selected() {
    let mut app = modelling();
    app.family_adaptive_tool(Draw::Point);
    click(&mut app, CORNERS[0]);
    assert!(key(&mut app, Key::Escape));
    assert_eq!(doc(&app).adaptive.modeller.tool, Draw::Modify, "the tool goes back to Modify");
    assert_eq!(selection(&app).len(), 1, "the point made is still selected");
    assert!(key(&mut app, Key::Delete));
    assert!(def(&app).nodes.is_empty() && selection(&app).is_empty(), "Delete took the point");
    app.family_adaptive_tool(Draw::Point);
    click(&mut app, CORNERS[0]);
    app.family_adaptive_tool(Draw::Modify);
    assert!(key(&mut app, Key::Escape) && selection(&app).is_empty(), "Escape lets the selection go");
    assert!(key(&mut app, Key::Delete), "with nothing selected Delete is the document's own, which takes it and deletes nothing");
    assert_eq!(def(&app).nodes.len(), 1, "the point is still there");
}

#[test]
fn a_point_drawn_on_the_placement_plane_chosen_lies_on_it_and_set_picks_a_plane_in_the_view() {
    let mut app = modelling();
    app.family_adaptive_tool(Draw::Point);
    // Ref. Level to begin with; the next entry is Center (Front/Back).
    assert_eq!(doc(&app).adaptive.modeller.work_plane, WorkPlane::default());
    app.family_adaptive_next_plane();
    let front = WorkPlane::Plane(PlaneRef::Plane(CENTER_FRONT_BACK));
    assert_eq!(doc(&app).adaptive.modeller.work_plane, front);
    click(&mut app, [800., 0., 600.]);
    let d = def(&app);
    let id = d.nodes.last().map(|n| n.id.clone()).expect("a point made");
    let place = origin(&app, &id);
    assert!(place[1].abs() < 1e-6 && (place[0] - 800.0).abs() < 20.0 && (place[2] - 600.0).abs() < 20.0, "on the plane y = 0: {place:?}");
    assert_eq!(d.work_plane(&id), Some(front.clone()));
    // Set: the next click picks the plane under it, and places nothing (away from the point's own planes, which come first).
    app.families.active_doc_mut().expect("a document").adaptive.modeller.work_plane = WorkPlane::default();
    app.family_adaptive_pick_plane();
    assert!(doc(&app).adaptive.modeller.picking_plane);
    click(&mut app, [1200., 0., 900.]);
    let m = &doc(&app).adaptive.modeller;
    assert!(!m.picking_plane && m.work_plane == front, "picked");
    assert_eq!(def(&app).nodes.len(), 1, "a pick places nothing");
}

#[test]
fn a_box_dragged_selects_what_is_inside_it_or_what_it_touches_and_the_view_is_zoomed_and_panned() {
    let mut app = modelling();
    app.family_adaptive_tool(Draw::Point);
    click(&mut app, CORNERS[0]);
    click(&mut app, CORNERS[1]);
    app.family_adaptive_tool(Draw::Modify);
    let (a, b) = (def(&app).nodes[0].id.clone(), def(&app).nodes[1].id.clone());
    let (pa, pb) = (at(&app, CORNERS[0]), at(&app, CORNERS[1]));
    let (lo, hi) = ((pa.0.min(pb.0) - 30.0, pa.1.min(pb.1) - 30.0), (pa.0.max(pb.0) + 30.0, pa.1.max(pb.1) + 30.0));
    // Left to right round both: both, once the press is let go.
    app.family_adaptive_press(lo, false);
    app.family_adaptive_drag(lo, hi, false);
    assert!(doc(&app).adaptive.modeller.rubber.is_some(), "the box is being sized");
    // The second point made is still selected; the press on empty space does not clear it, and the box changes it only once let go.
    assert_eq!(selection(&app), vec![b.clone()], "and changes nothing until it is let go");
    app.family_adaptive_release(lo, hi, false, false);
    let mut chosen = selection(&app);
    chosen.sort();
    assert_eq!(chosen, vec![a.clone(), b.clone()], "a window takes what is inside it");
    // Right to left round the second only: the second.
    let (from, to) = ((pb.0 + 20.0, pb.1 + 20.0), (pb.0 - 20.0, pb.1 - 20.0));
    app.family_adaptive_press(from, false);
    app.family_adaptive_drag(from, to, false);
    app.family_adaptive_release(from, to, false, false);
    assert_eq!(selection(&app), vec![b], "a crossing takes what it touches");
    // The wheel zooms, the middle button pans, Zoom to Fit frames the family again.
    let scale = |app: &App| doc(app).adaptive.modeller.camera.expect("a camera").scale;
    let target = |app: &App| doc(app).adaptive.modeller.camera.expect("a camera").target;
    let fitted = scale(&app);
    app.family_adaptive_zoom(450.0, 300.0, 2.0);
    assert!(scale(&app) > fitted * 1.5, "closer");
    let before = target(&app);
    app.family_adaptive_grab((450.0, 300.0), false);
    app.family_adaptive_camera(60.0, 0.0);
    app.family_adaptive_let_go();
    assert!(target(&app) != before, "panned");
    app.family_fit();
    assert!(scale(&app) < fitted, "Zoom to Fit frames the family, which has grown wider than the empty one the view began on");
}

#[test]
fn move_copy_and_rotate_take_the_selection_from_two_clicks_and_shift_keeps_a_move_square() {
    let mut app = modelling();
    app.family_adaptive_tool(Draw::Line(Vec::new()));
    click(&mut app, [0., 0., 0.]);
    click(&mut app, [1000., 0., 0.]);
    assert!(key(&mut app, Key::Enter));
    app.family_adaptive_tool(Draw::Modify);
    let d = def(&app);
    let line = d.nodes.iter().find(|n| matches!(n.operation, Operation::Line { .. })).expect("a line");
    let (line, a, b) = match &line.operation {
        Operation::Line { a, b } => (line.id.clone(), a.clone(), b.clone()),
        other => panic!("{other:?}"),
    };
    assert_eq!(selection(&app), vec![line.clone()], "the line drawn is selected");
    // Move: from its first point to 500 mm north of it.
    app.family_adaptive_tool(Draw::Move { from: None, copy: false });
    click(&mut app, [0., 0., 0.]);
    click(&mut app, [0., 500., 0.]);
    assert!(close(origin(&app, &a), [0., 500., 0.]) && close(origin(&app, &b), [1000., 500., 0.]), "moved");
    assert_eq!(doc(&app).adaptive.modeller.tool, Draw::Modify, "back to Modify after one move");
    // Shift keeps a move along the work plane's x: the second click's 200 mm north is dropped.
    app.family_adaptive_tool(Draw::Move { from: None, copy: false });
    click(&mut app, [0., 500., 0.]);
    click_with(&mut app, [650., 700., 0.], true, false);
    assert!(close(origin(&app, &a), [650., 500., 0.]), "square: {:?}", origin(&app, &a));
    // Copy: the line again, 500 mm further; the original stays.
    let count = def(&app).nodes.len();
    app.family_adaptive_tool(Draw::Move { from: None, copy: true });
    click(&mut app, [650., 500., 0.]);
    click(&mut app, [650., 1000., 0.]);
    assert_eq!(def(&app).nodes.len(), count + 3, "a line and its two points copied");
    assert!(close(origin(&app, &a), [650., 500., 0.]), "the original stays");
    // Rotate the original a quarter turn about its middle: its ends swap round it.
    app.families.active_doc_mut().expect("a document").adaptive.modeller.selection = vec![line];
    assert!(app.family_adaptive_rotate());
    click(&mut app, [1650., 500., 0.]);
    click(&mut app, [1150., 1000., 0.]);
    assert!(close(origin(&app, &b), [1150., 1000., 0.]) && close(origin(&app, &a), [1150., 0., 0.]), "turned");
    assert_eq!(doc(&app).adaptive.modeller.tool, Draw::Modify);
}

#[test]
fn create_form_takes_the_depth_typed_and_a_bad_depth_goes_back_to_the_one_in_force() {
    let mut app = modelling();
    app.family_adaptive_tool(Draw::Point);
    for p in CORNERS {
        click(&mut app, p);
    }
    app.family_adaptive_tool(Draw::Line(Vec::new()));
    for p in CORNERS.iter().chain(&CORNERS[..1]) {
        click(&mut app, *p);
    }
    app.family_depth_edit().text = "500".to_string();
    app.family_depth_commit();
    assert_eq!(doc(&app).adaptive.modeller.depth, 500.0);
    assert!(app.message.is_none(), "{:?}", app.message);
    for typed in ["abc", "-5", "0", "NaN", "inf", "1e9"] {
        app.family_depth_edit().text = typed.to_string();
        app.family_depth_commit();
        assert_eq!(doc(&app).adaptive.modeller.depth, 500.0, "{typed} is no depth");
        assert_eq!(app.family_depth_edit().text, "500", "the box goes back to what is in force");
        assert!(app.message.as_deref().is_some_and(|m| m.contains(typed)), "{typed}: {:?}", app.message);
    }
    assert!(app.family_adaptive_form(true), "{:?}", app.message);
    let d = def(&app);
    let form = d.nodes.iter().find(|n| matches!(n.operation, Operation::Extrude { .. })).expect("a form");
    assert!(form.appearance.void, "Void Form makes a void");
    assert!(matches!(&form.operation, Operation::Extrude { distance, .. } if *distance == bimcraft_core::family::Expr::Number(500.0)));
}

#[test]
fn what_the_core_refuses_is_the_message_and_changes_nothing() {
    let mut app = modelling();
    app.family_adaptive_tool(Draw::Line(Vec::new()));
    click(&mut app, CORNERS[0]);
    click(&mut app, CORNERS[1]);
    assert!(key(&mut app, Key::Enter));
    let count = def(&app).nodes.len();
    // One open line makes no form.
    assert!(!app.family_adaptive_form(false));
    assert!(app.message.as_deref().is_some_and(|m| m.contains("closed profile")), "{:?}", app.message);
    assert_eq!(def(&app).nodes.len(), count);
}

#[test]
fn hostile_pointers_never_reach_the_definition() {
    let mut app = modelling();
    let before = def(&app);
    app.family_adaptive_tool(Draw::Point);
    for p in [(f32::NAN, 1.0), (f32::INFINITY, f32::NEG_INFINITY), (1.0e30, 1.0e30), (-1.0e30, 5.0)] {
        app.family_adaptive_hover(p.0, p.1, true);
        app.family_adaptive_press(p, false);
        app.family_adaptive_drag(p, (p.0 + 100.0, p.1), true);
        app.family_adaptive_release(p, (p.0 + 100.0, p.1), false, true);
        app.family_adaptive_zoom(p.0, p.1, 2.0);
        app.family_adaptive_grab(p, true);
        app.family_adaptive_camera(p.0, p.1);
        app.family_adaptive_let_go();
    }
    app.family_adaptive_zoom(10.0, 10.0, f64::NAN);
    app.family_adaptive_resize(f32::NAN, 600.0);
    app.family_adaptive_leave();
    assert_eq!(def(&app), before, "no point was placed by a pointer that is no place");
    // And with no document, or none that is adaptive, every handler is nobody's.
    let mut none = App::sample();
    none.family_adaptive_hover(1.0, 1.0, false);
    none.family_adaptive_press((1.0, 1.0), false);
    none.family_adaptive_release((1.0, 1.0), (1.0, 1.0), false, false);
    assert!(!none.family_adaptive_make() && !none.family_replay_instance() && !none.family_place_instance());
    assert!(!none.family_apply_to_instance() && !none.family_capture_placement() && !none.family_reset_placement());
    assert!(none.message.is_some(), "Capture Placement says to select an instance first");
}

#[test]
fn edit_family_on_a_deformed_instance_shows_the_family_straight_until_it_is_replayed_and_apply_gives_it_back() {
    let mut app = App::sample();
    app.session
        .execute("family", &json!({"name": "Adaptive panel", "types": {"A": {}}, "adaptive": four_point_panel()}))
        .expect("a family");
    // Point 3 raised 260 mm in this instance: the instance leans.
    let raised = json!({"family": "Adaptive panel", "at": [0, 0], "adaptive": {"frames": {"3": {"origin": [1200, 900, 500]}}}});
    let made = app.session.execute("component", &raised).expect("an instance");
    let id: Id = serde_json::from_value(made["id"].clone()).expect("its id");
    app.select(vec![id]);
    assert!(app.edit_selected_family());
    app.family_adaptive_resize(900.0, 600.0);
    app.family_show_3d();
    assert_eq!(doc(&app).adaptive.source, Some(id), "the document remembers the instance it was opened on");
    let z_of_p3 = |app: &App| match doc(app).adaptive.seen.as_ref().and_then(|s| s.eval.values.get("p3")) {
        Some(Evaluated::Point { frame }) => frame.z,
        other => panic!("{other:?}"),
    };
    assert_eq!(z_of_p3(&app), [0., 0., 1.], "as Revit's: the family as defined, its points on its axes");
    // Replayed, it is the instance as it is: point 3 raised, its axes leaning with the instance's.
    assert!(app.family_replay_instance(), "{:?}", app.message);
    let z = z_of_p3(&app);
    assert!(z[2] < 0.999 && z[2] > 0.9, "{z:?}");
    assert_eq!(doc(&app).adaptive.replay, Some(id));
    // Apply to Instance: the placement edited goes back to the instance (the family goes into the project first; a version that differs
    // asks, and is answered).
    let mut d = def(&app);
    d.preview.frames.insert(3, Frame::at([1200., 900., 900.]));
    assert!(app.families.active_doc_mut().expect("a document").set_adaptive(&d).is_ok());
    for _ in 0..2 {
        assert!(app.family_apply_to_instance(), "{:?}", app.message);
        if app.families.asking.is_none() {
            break;
        }
        assert!(app.answer_exists(Some(Overwrite::Version)), "{:?}", app.message);
    }
    assert!(app.families.asking.is_none() && app.message.is_none(), "{:?}", app.message);
    let placed = instances(&app, "Adaptive panel");
    let third = placed.iter().find(|(i, _)| *i == id).and_then(|(_, points)| points.iter().find(|(n, _)| *n == 3)).map(|(_, p)| *p);
    assert!(third.is_some_and(|p| (p[2] - 900.0).abs() < 1.0), "the instance's third point took the placement: {third:?}");
}

#[test]
fn capture_placement_takes_the_points_of_the_instances_selected_in_the_project_and_reset_puts_them_back() {
    let mut app = App::sample();
    app.session
        .execute("family", &json!({"name": "Adaptive panel", "types": {"A": {}}, "adaptive": four_point_panel()}))
        .expect("a family");
    let raised = json!({"family": "Adaptive panel", "at": [3000, 0], "adaptive": {"frames": {"3": {"origin": [1200, 900, 500]}}}});
    let made = app.session.execute("component", &raised).expect("an instance");
    let id: Id = serde_json::from_value(made["id"].clone()).expect("its id");
    let want = instances(&app, "Adaptive panel")[0].1.iter().find(|(n, _)| *n == 3).map(|(_, p)| *p).expect("the third point");
    app.select(Vec::new());
    assert!(app.edit_family("Adaptive panel"));
    app.family_show_3d();
    assert!(!app.family_capture_placement(), "with nothing selected it says so");
    assert!(app.message.as_deref().is_some_and(|m| m.contains("select adaptive instances")), "{:?}", app.message);
    app.select(vec![id]);
    assert_eq!(app.capture_sources().len(), 4, "its four points, in number order");
    assert!(app.family_capture_placement(), "{:?}", app.message);
    let frames = def(&app).preview.frames;
    assert_eq!(frames.len(), 4, "{frames:?}");
    assert!(
        frames.get(&3).is_some_and(|f| close(f.origin, want)),
        "the captured point stands where the instance has it: {:?} at {want:?}",
        frames.get(&3)
    );
    assert!(app.family_reset_placement());
    assert!(def(&app).preview.frames.is_empty(), "each point is where the family has it again");
    assert!(app.family_undo(), "and Reset is a step of the history");
    assert_eq!(def(&app).preview.frames.len(), 4);
}

#[test]
fn place_instance_loads_the_family_and_puts_an_instance_on_its_test_placement() {
    let mut app = App::sample();
    assert!(app.new_family(Category::Generic));
    assert!(app.family_make_adaptive(true));
    assert!(app.family_place_instance(), "{:?}", app.message);
    assert!(app.session.model.families.get("Family1").is_some_and(|f| f.adaptive.is_some()), "the family went into the project first");
    let placed = instances(&app, "Family1");
    assert_eq!(placed.len(), 1, "{:?}", app.message);
    assert_eq!(placed[0].1.len(), 4, "an instance of four adaptive points");
    let (first, third) = (placed[0].1[0].1, placed[0].1[2].1);
    assert!(
        close([third[0], third[1], third[2] - first[2]], [1200., 900., 240.]),
        "on the test placement, the family's own frames: {:?}",
        placed[0].1
    );
    // The family is in the project as the document has it: placing again asks nothing and places another.
    assert!(app.family_place_instance(), "{:?}", app.message);
    assert!(
        app.families.asking.is_none(),
        "project {:?}\ndocument {:?}",
        app.session.model.families.get("Family1").and_then(|f| serde_json::to_value(f).ok()),
        app.families.active.and_then(|id| app.families.get(id)).and_then(|d| d.definition().ok())
    );
    assert_eq!(instances(&app, "Family1").len(), 2);
    assert!(!app.family_apply_to_instance(), "a document opened on no instance has none to apply to");
}

#[test]
fn a_family_tool_in_hand_places_an_adaptive_family_by_clicking_its_points_in_order() {
    let mut app = App::sample();
    app.session
        .execute("family", &json!({"name": "Adaptive panel", "types": {"A": {}}, "adaptive": four_point_panel()}))
        .expect("a family");
    app.bar.settings.picks.insert("component", TypePick { name: "A".into(), family: Some("Adaptive panel".into()) });
    app.set_tool("component");
    let corners = [P2(-30000., -30000.), P2(-27000., -29500.), P2(-26800., -27500.), P2(-30200., -28000.)];
    let click = |app: &mut App, p: P2| {
        let (x, y) = app.camera.view(app.size.0, app.size.1).px(p);
        app.release((x, y), (x, y), How::Replace);
    };
    for (k, p) in corners.iter().enumerate() {
        assert!(instances(&app, "Adaptive panel").is_empty(), "nothing placed before the last point");
        click(&mut app, *p);
        if k < 3 {
            assert_eq!(app.picked.len(), k + 1);
            let said = app.message.clone().unwrap_or_default();
            assert!(said.contains(&format!("click point {} of 4", k + 2)), "{said}");
        }
    }
    let placed = instances(&app, "Adaptive panel");
    assert_eq!(placed.len(), 1, "the fourth click places it: {:?}", app.message);
    let height = app.session.model.elevation(app.level.expect("a level"));
    for ((n, at), want) in placed[0].1.iter().zip(corners) {
        assert!(
            // A click snaps to a guide within the pixel reach, which is tens of millimetres at this zoom; the corners are metres apart.
            (at[0] - want.0).abs() < 200.0 && (at[1] - want.1).abs() < 200.0 && (at[2] - height).abs() < 1e-6,
            "point {n}: {at:?} at {want:?}"
        );
    }
    assert!(app.picked.is_empty() && app.tool == Some("component"), "the points are used, and the tool stays in hand");
}
