//! The modelling view with no window: its tool, selection and camera on a `Definition` (egui's `tests/adaptive_modelling.rs`, at the level
//! the core's edits and the view's own state meet), and a document's adaptive side: one command for an edit, Undo taking it back, the
//! evaluation kept for the view.

use std::collections::BTreeMap;

use bimcraft_core::adaptive::{Definition, Evaluated, Evaluation, Host, Operation, WorkPlane, four_point_panel};
use bimcraft_core::engine::Session;
use bimcraft_core::family::{CENTER_FRONT_BACK, Category, PlaneRef, Planes, REF_LEVEL};
use bimcraft_core::view3d::P3;

use super::modeller::orthogonal_cursor;
use super::*;
use crate::family::select::Pt;
use crate::family::{DocId, FamilyDoc};
use crate::select::Rubber;

const CORNERS: [P3; 4] = [[0., 0., 0.], [2000., 0., 0.], [2000., 1500., 0.], [0., 1500., 0.]];

/// A modelling view of 900 x 600 points over an empty definition, framed.
struct Rig {
    d: Definition,
    m: Modeller,
}

impl Rig {
    fn new() -> Rig {
        let d = Definition::default();
        let mut m = Modeller::default();
        m.resize(900.0, 600.0);
        let r = d.evaluate(&BTreeMap::new(), &d.preview);
        m.camera = Some(fit(&r, 900.0, 600.0));
        Rig { d, m }
    }

    fn r(&self) -> Evaluation {
        self.d.evaluate(&BTreeMap::new(), &self.d.preview)
    }

    /// Where model point `p` shows.
    fn at(&self, p: P3) -> Pt {
        shown_at(&self.m.cam(&self.r()), p).expect("the point is on screen")
    }

    fn click_with(&mut self, p: P3, shift: bool, ctrl: bool) -> Result<(), String> {
        let (r, at) = (self.r(), self.at(p));
        self.m.click(&mut self.d, &r, Planes::default(), at, shift, ctrl)
    }

    fn click(&mut self, p: P3) {
        self.click_with(p, false, false).expect("a click");
    }

    fn origin(&self, id: &str) -> P3 {
        self.r().origin(id).expect("the point evaluates")
    }

    fn line(&mut self, a: P3, b: P3) {
        self.m.set_tool(Draw::Line(Vec::new()));
        self.click(a);
        self.click(b);
        assert!(self.m.enter(&mut self.d), "Enter ends the chain open");
        self.m.set_tool(Draw::Modify);
    }
}

fn close(p: P3, q: P3) -> bool {
    (0..3).all(|i| (p[i] - q[i]).abs() < 20.0)
}

fn blank() -> FamilyDoc {
    let base = Session::new();
    FamilyDoc::blank(DocId(1), &base.model, Category::Generic, "Family1").expect("a blank family")
}

#[test]
fn points_clicked_on_the_work_plane_and_a_closed_profile_through_them_make_a_solid_form() {
    let mut rig = Rig::new();
    rig.m.set_tool(Draw::Point);
    for p in CORNERS {
        rig.click(p);
    }
    assert_eq!(rig.d.nodes.len(), 4);
    rig.m.set_tool(Draw::Line(Vec::new()));
    for p in CORNERS.iter().chain(&CORNERS[..1]) {
        rig.click(*p);
    }
    assert_eq!(rig.d.nodes.len(), 5, "the profile reused the points clicked: {:?}", rig.d.nodes);
    let r = rig.r();
    let points: Vec<P3> = r.order.iter().filter_map(|id| r.origin(id)).collect();
    assert_eq!(points.len(), 4);
    for (p, want) in points.iter().zip(CORNERS) {
        assert!(close(*p, want), "{p:?} near {want:?}");
    }
    let profile = rig.d.nodes.iter().find(|n| matches!(n.operation, Operation::Polyline { closed: true, .. })).expect("a closed profile");
    assert_eq!(rig.m.selection, vec![profile.id.clone()], "the profile drawn is selected");
    // Create Form: a solid of the profile selected.
    let lines = selected(&r, &rig.m.selection).1;
    rig.m.create_form(&mut rig.d, &lines, false).expect("a solid form");
    let r = rig.r();
    let form = rig.d.nodes.iter().find(|n| matches!(n.operation, Operation::Extrude { .. })).expect("a solid form");
    assert!(matches!(r.values.get(&form.id), Some(Evaluated::Form { mesh, .. }) if mesh.closed), "{:?}", r.diagnostics);
    assert_eq!(rig.m.selection, vec![form.id.clone()], "the form made is selected");
    // The points selected in the order 2, 1, 3, 4 and made adaptive: numbered so.
    rig.m.set_tool(Draw::Modify);
    rig.click(CORNERS[1]);
    for k in [0, 2, 3] {
        rig.click_with(CORNERS[k], false, true).expect("Ctrl adds");
    }
    let points = selected(&rig.r(), &rig.m.selection).0;
    assert_eq!(points.len(), 4);
    make_adaptive(&mut rig.d, &points).expect("made adaptive");
    let numbers: Vec<u32> = rig
        .d
        .nodes
        .iter()
        .filter_map(|n| match &n.operation {
            Operation::Point { host: Host::Adaptive { number, .. }, .. } => Some(*number),
            _ => None,
        })
        .collect();
    assert_eq!(numbers, [2, 1, 3, 4]);
}

#[test]
fn create_form_of_an_open_line_says_why_and_leaves_the_definition_as_it_was() {
    let mut rig = Rig::new();
    rig.line(CORNERS[0], CORNERS[1]);
    let line = rig.d.nodes.iter().find(|n| matches!(n.operation, Operation::Line { .. })).map(|n| n.id.clone()).expect("a line");
    let before = rig.d.clone();
    let refused = rig.m.create_form(&mut rig.d, &[line], false);
    assert!(refused.is_err());
    assert_eq!(rig.d, before);
}

#[test]
fn make_adaptive_is_a_toggle_and_the_numbers_close_up() {
    let mut d = four_point_panel();
    let first = ["p1".to_string()];
    make_adaptive(&mut d, &first).expect("made a reference point");
    assert_eq!(d.number("p1"), None, "adaptive already, it is a reference point again");
    assert_eq!(d.next_number(), 4, "three placement points are left, numbered 1 to 3");
    make_adaptive(&mut d, &first).expect("made adaptive");
    assert_eq!(d.number("p1"), Some(4), "and adaptive again, numbered next");
}

#[test]
fn what_the_core_refuses_to_a_click_or_to_make_adaptive_comes_back_in_its_words() {
    let mut rig = Rig::new();
    rig.line(CORNERS[0], CORNERS[1]);
    rig.m.set_tool(Draw::Point);
    rig.click([1000., 0., 0.]);
    let hosted = rig.d.nodes.last().map(|n| n.id.clone()).expect("a point hosted on the line");
    let before = rig.d.clone();
    // A hosted point can't be made adaptive, and Make Adaptive says so.
    let why = make_adaptive(&mut rig.d, std::slice::from_ref(&hosted)).expect_err("a hosted point is refused");
    assert!(why.contains("hosted"), "{why}");
    assert_eq!(rig.d, before);
    // With a point on the work plane beside it the edit is taken: the core took one.
    rig.click(CORNERS[2]);
    let free = rig.d.nodes.last().map(|n| n.id.clone()).expect("a free point");
    make_adaptive(&mut rig.d, &[hosted, free.clone()]).expect("the free point is taken");
    assert_eq!(rig.d.number(&free), Some(1));
    // A click on a work plane that has gone is refused in the core's words, and places nothing.
    rig.m.work_plane = WorkPlane::Point { point: "gone".into(), plane: bimcraft_core::adaptive::Plane::Xy };
    let before = rig.d.clone();
    let why = rig.click_with([500., 500., 0.], false, false).expect_err("no point is placed on a plane that has gone");
    assert!(why.contains("gone"), "{why}");
    assert_eq!(rig.d, before);
}

#[test]
fn a_gizmo_arrow_dragged_moves_the_point_along_its_axis_and_one_press_is_one_move() {
    let mut rig = Rig::new();
    rig.m.set_tool(Draw::Point);
    rig.click([500., 500., 0.]);
    rig.m.set_tool(Draw::Modify);
    let id = rig.d.nodes[0].id.clone();
    assert_eq!(rig.m.selection, vec![id.clone()], "the point made is selected");
    let before = rig.origin(&id);
    let cam = rig.m.cam(&rig.r());
    let base = shown_at(&cam, before).expect("on screen");
    let tip = shown_at(&cam, [before[0], before[1], before[2] + ARROW / cam.scale]).expect("on screen");
    // The z arrow points up the screen from the point: a drag along it raises the point.
    let grab = (base.0 + (tip.0 - base.0) * 0.7, base.1 + (tip.1 - base.1) * 0.7);
    let r = rig.r();
    rig.m.press(&rig.d, &r, Planes::default(), grab, false);
    assert!(matches!(rig.m.drag, Some(Drag::Axis(_, 2, _, _))), "{:?}", rig.m.drag);
    assert!(!rig.m.drag(&mut rig.d, &r, grab, (grab.0, grab.1 - 2.0), false), "a press that has not travelled past a click moves nothing");
    let to = (grab.0, grab.1 - 80.0);
    assert!(rig.m.drag(&mut rig.d, &r, grab, to, false));
    let after = rig.origin(&id);
    assert!(after[2] > before[2] + 50.0, "raised: {before:?} -> {after:?}");
    assert!((after[0] - before[0]).abs() < 1e-6 && (after[1] - before[1]).abs() < 1e-6, "only along z");
    assert_eq!(rig.m.finish(), Ended::Point);
    assert_eq!(rig.m.finish(), Ended::Click, "the press is forgotten");
    // Delete takes it away.
    assert!(rig.m.delete(&mut rig.d));
    assert!(rig.d.nodes.is_empty() && rig.m.selection.is_empty());
}

#[test]
fn a_point_dragged_moves_over_the_work_plane_and_is_selected_by_the_drag() {
    let mut rig = Rig::new();
    rig.m.set_tool(Draw::Point);
    rig.click([500., 500., 0.]);
    rig.m.set_tool(Draw::Modify);
    rig.m.selection.clear();
    let id = rig.d.nodes[0].id.clone();
    let before = rig.origin(&id);
    let (from, r) = (rig.at(before), rig.r());
    rig.m.press(&rig.d, &r, Planes::default(), from, false);
    assert!(matches!(rig.m.drag, Some(Drag::Plane(..))), "{:?}", rig.m.drag);
    assert!(rig.m.selection.is_empty(), "a press alone selects nothing: it may be a click");
    assert!(rig.m.drag(&mut rig.d, &r, from, (from.0 + 60.0, from.1 - 20.0), false));
    let after = rig.origin(&id);
    assert!(after[2].abs() < 1e-6 && ((after[0] - before[0]).abs() > 50.0 || (after[1] - before[1]).abs() > 50.0), "{after:?}");
    assert_eq!(rig.m.selection, vec![id]);
    assert_eq!(rig.m.finish(), Ended::Point);
}

#[test]
fn a_point_clicked_on_a_line_is_hosted_on_it() {
    let mut rig = Rig::new();
    rig.line(CORNERS[0], CORNERS[1]);
    assert!(rig.d.nodes.iter().any(|n| matches!(n.operation, Operation::Line { .. })), "{:?}", rig.d.nodes);
    rig.m.set_tool(Draw::Point);
    rig.click([1000., 0., 0.]);
    assert!(rig.d.nodes.iter().any(|n| matches!(&n.operation, Operation::Point { host: Host::Curve { .. }, .. })), "{:?}", rig.d.nodes);
    assert_eq!(rig.m.tool, Draw::Point, "the tool stays in hand");
}

#[test]
fn a_point_clicked_near_another_snaps_onto_it_and_a_chain_of_one_point_does_not_end_open() {
    let mut rig = Rig::new();
    rig.m.set_tool(Draw::Point);
    rig.click([500., 500., 0.]);
    let parent = rig.d.nodes[0].id.clone();
    // Drawn on the parent's own XY plane, clicked a few points off it: on it exactly, no offset.
    rig.m.work_plane = WorkPlane::Point { point: parent.clone(), plane: bimcraft_core::adaptive::Plane::Xy };
    let near = rig.at([500., 500., 0.]);
    let (r, at) = (rig.r(), (near.0 + 4.0, near.1 - 3.0));
    rig.m.click(&mut rig.d, &r, Planes::default(), at, false, false).expect("a click");
    let child = rig.d.nodes.last().map(|n| n.id.clone()).expect("a node");
    assert_ne!(child, parent, "a new point");
    assert_eq!(rig.r().origin(&child), rig.r().origin(&parent), "snapped onto its parent");
    assert!(
        matches!(&rig.d.nodes.last().expect("a node").operation, Operation::Point { host: Host::Plane { point, .. }, .. } if *point == parent),
        "hosted on its plane"
    );
    rig.m.set_tool(Draw::Line(vec![parent]));
    assert!(!rig.m.enter(&mut rig.d), "one point makes no line");
}

#[test]
fn a_point_drawn_on_the_placement_plane_chosen_lies_on_it() {
    let mut rig = Rig::new();
    rig.m.work_plane = WorkPlane::Plane(PlaneRef::Plane(CENTER_FRONT_BACK));
    rig.m.set_tool(Draw::Point);
    rig.click([800., 0., 600.]);
    let id = rig.d.nodes.last().map(|n| n.id.clone()).expect("a point made");
    let at = rig.origin(&id);
    assert!(at[1].abs() < 1e-6 && (at[0] - 800.0).abs() < 20.0 && (at[2] - 600.0).abs() < 20.0, "on the plane y = 0: {at:?}");
    assert_eq!(rig.d.work_plane(&id), Some(WorkPlane::Plane(PlaneRef::Plane(CENTER_FRONT_BACK))));
}

#[test]
fn set_takes_the_plane_clicked_in_the_view_and_places_nothing() {
    let mut rig = Rig::new();
    rig.m.picking_plane = true;
    rig.click([800., 0., 600.]);
    assert!(!rig.m.picking_plane, "picked");
    assert_eq!(rig.m.work_plane, WorkPlane::Plane(PlaneRef::Plane(CENTER_FRONT_BACK)));
    assert!(rig.d.nodes.is_empty(), "a pick places nothing");
    // Hovering lights the plane that a click would pick.
    rig.m.picking_plane = true;
    let (r, at) = (rig.r(), rig.at([800., 0., 600.]));
    rig.m.hover(&r, Planes::default(), Some(at), false);
    assert_eq!(rig.m.lit, Some(WorkPlane::Plane(PlaneRef::Plane(CENTER_FRONT_BACK))));
    assert!(rig.m.escape(&mut rig.d) && !rig.m.picking_plane, "Escape gives it up");
}

#[test]
fn a_box_dragged_selects_what_is_inside_it_or_what_it_touches() {
    let mut rig = Rig::new();
    rig.m.set_tool(Draw::Point);
    rig.click(CORNERS[0]);
    rig.click(CORNERS[1]);
    rig.m.set_tool(Draw::Modify);
    let (a, b) = (rig.d.nodes[0].id.clone(), rig.d.nodes[1].id.clone());
    let (pa, pb) = (rig.at(CORNERS[0]), rig.at(CORNERS[1]));
    let (lo, hi) = ((pa.0.min(pb.0) - 30.0, pa.1.min(pb.1) - 30.0), (pa.0.max(pb.0) + 30.0, pa.1.max(pb.1) + 30.0));
    let r = rig.r();
    // Left to right round both: both.
    rig.m.take_box(&r, Rubber { from: lo, to: hi }, false, false);
    let mut chosen = rig.m.selection.clone();
    chosen.sort();
    assert_eq!(chosen, vec![a.clone(), b.clone()], "a window takes what is inside it");
    // Right to left round the second only: the second.
    rig.m.take_box(&r, Rubber { from: (pb.0 + 20.0, pb.1 + 20.0), to: (pb.0 - 20.0, pb.1 - 20.0) }, false, false);
    assert_eq!(rig.m.selection, vec![b.clone()], "a crossing takes what it touches");
    // Ctrl adds, Shift takes away.
    rig.m.take_box(&r, Rubber { from: (pa.0 - 20.0, pa.1 - 20.0), to: (pa.0 + 20.0, pa.1 + 20.0) }, false, true);
    assert_eq!(rig.m.selection.len(), 2);
    rig.m.take_box(&r, Rubber { from: (pa.0 - 20.0, pa.1 - 20.0), to: (pa.0 + 20.0, pa.1 + 20.0) }, true, false);
    assert_eq!(rig.m.selection, vec![b]);
    // A press on empty space begins a box; it selects nothing until it is let go, and leaves the camera where it was.
    rig.m.selection.clear();
    let camera = rig.m.camera.map(|c| (c.azimuth, c.elevation));
    let (from, to) = ((pa.0 + 300.0, pa.1 + 200.0), (pa.0 + 360.0, pa.1 + 240.0));
    rig.m.press(&rig.d, &r, Planes::default(), from, false);
    assert_eq!(rig.m.drag, Some(Drag::Box));
    rig.m.drag(&mut rig.d, &r, from, to, false);
    assert!(rig.m.rubber.is_some());
    assert!(matches!(rig.m.finish(), Ended::Box(Some(_))));
    assert_eq!(rig.m.camera.map(|c| (c.azimuth, c.elevation)), camera);
}

#[test]
fn a_press_with_another_tool_in_hand_turns_the_view_and_the_middle_button_pans_it() {
    let mut rig = Rig::new();
    rig.m.set_tool(Draw::Point);
    let (r, from) = (rig.r(), (400.0, 300.0));
    let before = rig.m.cam(&r);
    rig.m.press(&rig.d, &r, Planes::default(), from, false);
    assert!(rig.m.drag.is_none());
    rig.m.drag(&mut rig.d, &r, from, (from.0 + 80.0, from.1 + 20.0), false);
    let turned = rig.m.cam(&r);
    assert!((turned.azimuth - before.azimuth).abs() > 10.0, "turned: {} from {}", turned.azimuth, before.azimuth);
    assert_eq!(rig.m.finish(), Ended::Camera);
    rig.m.grab_camera(&r, from, false);
    rig.m.drag_camera(50.0, 0.0);
    rig.m.let_go();
    let panned = rig.m.cam(&r);
    assert!(panned.target != turned.target && panned.azimuth == turned.azimuth, "panned, not turned");
    rig.m.zoom(&r, from, 2.0);
    assert!(rig.m.cam(&r).scale > panned.scale * 1.5);
    rig.m.reframe();
    assert!(rig.m.camera.is_none());
}

#[test]
fn move_copy_and_rotate_take_the_selection_from_two_clicks() {
    let mut rig = Rig::new();
    rig.line([0., 0., 0.], [1000., 0., 0.]);
    let line = rig.d.nodes.iter().find(|n| matches!(n.operation, Operation::Line { .. })).expect("a line");
    let (line, a, b) = match &line.operation {
        Operation::Line { a, b } => (line.id.clone(), a.clone(), b.clone()),
        other => panic!("{other:?}"),
    };
    // Move: the line selected, from its first point to 500 mm north of it.
    rig.m.selection = vec![line.clone()];
    rig.m.set_tool(Draw::Move { from: None, copy: false });
    rig.click([0., 0., 0.]);
    rig.click([0., 500., 0.]);
    assert!(close(rig.origin(&a), [0., 500., 0.]) && close(rig.origin(&b), [1000., 500., 0.]), "{:?} {:?}", rig.origin(&a), rig.origin(&b));
    assert_eq!(rig.m.tool, Draw::Modify, "back to Modify after one move");
    // Copy: the line again, 500 mm further; the original stays, the copy is selected.
    let count = rig.d.nodes.len();
    rig.m.set_tool(Draw::Move { from: None, copy: true });
    rig.click([0., 500., 0.]);
    rig.click([0., 1000., 0.]);
    assert_eq!(rig.d.nodes.len(), count + 3, "a line and its two points copied");
    assert!(close(rig.origin(&a), [0., 500., 0.]), "the original stays");
    assert_ne!(rig.m.selection, vec![line.clone()], "the copy is what is selected");
    // Rotate the original a quarter turn about its middle: its ends swap round it.
    rig.m.selection = vec![line];
    let r = rig.r();
    assert!(rig.m.start_rotate(&r));
    rig.click([1000., 500., 0.]);
    rig.click([500., 1000., 0.]);
    assert!(close(rig.origin(&b), [500., 1000., 0.]) && close(rig.origin(&a), [500., 0., 0.]), "{:?} {:?}", rig.origin(&a), rig.origin(&b));
}

#[test]
fn shift_keeps_a_move_along_the_work_planes_x_or_y() {
    for (plane, target) in [(REF_LEVEL, [650., 200., 0.]), (CENTER_FRONT_BACK, [650., 0., 200.])] {
        let mut rig = Rig::new();
        rig.line([0., 0., 0.], [1000., 0., 0.]);
        let a = match &rig.d.nodes.iter().find(|n| matches!(n.operation, Operation::Line { .. })).expect("a line").operation {
            Operation::Line { a, .. } => a.clone(),
            other => panic!("{other:?}"),
        };
        let line = rig.d.nodes.iter().find(|n| matches!(n.operation, Operation::Line { .. })).map(|n| n.id.clone()).expect("a line");
        rig.m.selection = vec![line];
        rig.m.work_plane = WorkPlane::Plane(PlaneRef::Plane(plane));
        rig.m.set_tool(Draw::Move { from: None, copy: false });
        rig.click([0., 0., 0.]);
        rig.click_with(target, true, false).expect("a click");
        assert!(close(rig.origin(&a), [650., 0., 0.]), "{plane:?}: constrained move: {:?}", rig.origin(&a));
    }
}

#[test]
fn shift_draws_past_an_off_axis_point_without_moving_it_and_the_preview_agrees_with_the_point_made() {
    let mut d = Definition::default();
    let start = d.add_point([0.0, 0.0, 500.0]);
    let r = d.evaluate(&BTreeMap::new(), &d.preview);
    let mut m = Modeller::default();
    m.set_tool(Draw::Line(vec![start]));
    let preview = orthogonal_cursor([650.0, 200.0, 0.0], &m, &r, Planes::default(), true).expect("a constrained point");
    let made = d.add_point_on(&m.work_plane, preview, &r, Planes::default()).expect("a point");
    let actual = d.evaluate(&BTreeMap::new(), &d.preview).origin(&made).expect("it evaluates");
    assert_eq!(preview, actual, "the preview and placement must agree, even from an off-plane start");
    assert_eq!(preview, [650.0, 0.0, 0.0]);
    m.set_tool(Draw::Move { from: Some([0.0, 0.0, 500.0]), copy: false });
    assert_eq!(orthogonal_cursor([650.0, 200.0, 0.0], &m, &r, Planes::default(), true), Some([650.0, 0.0, 500.0]));
    assert_eq!(orthogonal_cursor([650.0, 200.0, 0.0], &m, &r, Planes::default(), false), None, "without Shift nothing is constrained");
}

#[test]
fn escape_and_enter_finish_a_chain_then_the_tool_then_the_selection() {
    let mut rig = Rig::new();
    rig.m.set_tool(Draw::Line(Vec::new()));
    rig.click(CORNERS[0]);
    rig.click(CORNERS[1]);
    assert!(rig.m.escape(&mut rig.d), "Escape ends a chain of two open");
    assert!(rig.d.nodes.iter().any(|n| matches!(n.operation, Operation::Line { .. })));
    assert!(matches!(&rig.m.tool, Draw::Line(chain) if chain.is_empty()), "and the tool stays");
    assert!(rig.m.escape(&mut rig.d) && rig.m.tool == Draw::Modify, "Escape again puts the tool down");
    assert!(!rig.m.selection.is_empty(), "the line drawn is selected");
    assert!(rig.m.escape(&mut rig.d) && rig.m.selection.is_empty(), "and again lets the selection go");
    assert!(!rig.m.escape(&mut rig.d), "with nothing left it is nobody's");
    assert!(!rig.m.enter(&mut rig.d));
}

#[test]
fn hostile_pointers_and_sizes_change_nothing() {
    let mut rig = Rig::new();
    let r = rig.r();
    rig.m.set_tool(Draw::Point);
    rig.m.click(&mut rig.d, &r, Planes::default(), (f32::NAN, 0.0), false, false).expect("nothing");
    rig.m.click(&mut rig.d, &r, Planes::default(), (f32::INFINITY, 1.0), false, false).expect("nothing");
    assert!(rig.d.nodes.is_empty());
    let camera = rig.m.camera;
    rig.m.zoom(&r, (f32::NAN, 0.0), 2.0);
    rig.m.zoom(&r, (1.0, 1.0), f64::NAN);
    rig.m.zoom(&r, (1.0, 1.0), -1.0);
    rig.m.grab_camera(&r, (f32::NAN, 0.0), true);
    rig.m.drag_camera(1.0, 1.0);
    assert_eq!(rig.m.camera, camera);
    assert!(
        !rig.m.resize(f32::NAN, 100.0) && !rig.m.resize(1.0, 1.0) && !rig.m.resize(900.0, 600.0),
        "no size, or the same, changes nothing"
    );
    assert!(rig.m.resize(f32::MAX, 700.0));
    assert!(rig.m.size.0 <= 16384.0, "{:?}", rig.m.size);
    rig.m.press(&rig.d, &r, Planes::default(), (f32::NAN, 1.0), false);
    assert!(!rig.m.drag(&mut rig.d, &r, (f32::NAN, 0.0), (1.0, 1.0), false));
    assert_eq!(rig.m.finish(), Ended::Click);
}

#[test]
fn the_camera_frames_the_family_and_its_datums() {
    let empty = Definition::default().evaluate(&BTreeMap::new(), &Default::default());
    let cam = fit(&empty, 900.0, 600.0);
    assert!(cam.scale.is_finite() && cam.scale > 0.0);
    let (lo, hi) = room(&empty);
    assert!(lo[0] <= -1500.0 && hi[0] >= 1500.0, "at least 1.5 m from the origin: {lo:?} {hi:?}");
    assert!(lo[2] <= 0.0, "the planes stand on the level and reach below it only as far as the family does");
    let mut d = Definition::default();
    d.add_point([5000.0, 0.0, 0.0]);
    let r = d.evaluate(&BTreeMap::new(), &Default::default());
    let (_, hi) = extent(&r).expect("an extent");
    assert_eq!(hi[0], 5000.0);
    assert!(fit(&r, 900.0, 600.0).scale < cam.scale, "a wider family is framed smaller");
}

#[test]
fn work_planes_list_the_datums_then_each_points_three_planes() {
    let mut d = Definition::default();
    d.add_point([0.0; 3]);
    let list = work_planes(&d, Planes::default());
    assert_eq!(list.len(), 3 + 3, "the three datums and one point's three planes: {list:?}");
    assert_eq!(list[0], (WorkPlane::Plane(PlaneRef::Plane(REF_LEVEL)), "Level : Ref. Level".to_string()));
    assert!(list.iter().any(|(_, label)| label.contains("YZ plane")), "{list:?}");
}

#[test]
fn an_edit_is_one_command_that_undo_takes_back_and_the_view_follows_the_draft() {
    let mut doc = blank();
    assert!(!doc.is_adaptive() && !doc.modelling());
    doc.refresh_adaptive();
    assert!(doc.adaptive.seen.is_none(), "a family that is not adaptive has nothing to draw");
    doc.set_adaptive(&Definition::default()).expect("made adaptive");
    assert!(doc.is_adaptive() && doc.unsaved());
    assert!(!doc.modelling(), "{{3D}} is not the view chosen yet");
    doc.scene.on = true;
    assert!(doc.modelling());
    doc.adaptive.modeller.resize(900.0, 600.0);
    doc.refresh_adaptive();
    assert!(doc.adaptive.seen.is_some() && doc.adaptive.modeller.camera.is_some(), "evaluated, and framed");
    let mut d = doc.adaptive_basis().expect("a basis").d;
    let id = d.add_point([0.0, 0.0, 0.0]);
    doc.set_adaptive(&d).expect("committed");
    doc.adaptive.modeller.selection = vec![id];
    doc.refresh_adaptive();
    assert_eq!(doc.adaptive.seen.as_ref().map(|s| s.basis.d.nodes.len()), Some(1));
    assert_eq!(doc.adaptive.seen.as_ref().map(|s| s.eval.order.len()), Some(1));
    assert!(doc.undo());
    doc.refresh_adaptive();
    assert_eq!(doc.adaptive.seen.as_ref().map(|s| s.basis.d.nodes.len()), Some(0), "Undo took the point back");
    assert!(doc.adaptive.modeller.selection.is_empty(), "and what was selected of it goes");
    assert!(doc.undo() && !doc.is_adaptive(), "one more and the family is not adaptive");
}

#[test]
fn what_the_core_refuses_changes_nothing() {
    let mut doc = blank();
    doc.set_adaptive(&Definition::default()).expect("made adaptive");
    let mut d = Definition::default();
    d.add_point([0.0; 3]);
    let twin = d.nodes[0].clone();
    d.nodes.push(twin);
    let refused = doc.set_adaptive(&d);
    assert!(refused.as_ref().is_err_and(|why| !why.is_empty()), "{refused:?}");
    assert_eq!(doc.adaptive_basis().map(|b| b.d.nodes.len()), Some(0), "the draft is as it was");
    assert!(doc.undo() && !doc.is_adaptive(), "and the refusal left no step of its own: one Undo takes back being adaptive");
}

#[test]
fn a_working_copy_is_what_the_view_shows_until_it_is_committed_or_let_go() {
    let mut doc = blank();
    let mut d = Definition::default();
    let id = d.add_point([0.0; 3]);
    doc.set_adaptive(&d).expect("a point");
    doc.scene.on = true;
    doc.refresh_adaptive();
    let mut moved = d.clone();
    let r = d.evaluate(&BTreeMap::new(), &d.preview);
    moved.move_point(&id, &r, [0.0, 0.0, 700.0]).expect("moved");
    doc.adaptive.set_work(Some(moved.clone()));
    doc.refresh_adaptive();
    let z = |doc: &FamilyDoc| doc.adaptive.seen.as_ref().and_then(|s| s.eval.origin(&id)).map(|p| p[2]);
    let draft_z = |doc: &FamilyDoc| {
        doc.family().and_then(|f| f.adaptive.as_ref()).and_then(|a| a.evaluate(&BTreeMap::new(), &a.preview).origin(&id)).map(|p| p[2])
    };
    assert_eq!(z(&doc), Some(700.0), "the working copy is shown");
    assert_eq!(draft_z(&doc), Some(0.0), "the draft is not changed by it");
    doc.adaptive.set_work(None);
    doc.refresh_adaptive();
    assert_eq!(z(&doc), Some(0.0), "let go, the draft shows again");
    doc.adaptive.set_work(Some(moved.clone()));
    doc.set_adaptive(&moved).expect("committed");
    assert!(doc.adaptive.work.is_none(), "committing is what ends it");
    doc.refresh_adaptive();
    assert_eq!(z(&doc), Some(700.0));
}
