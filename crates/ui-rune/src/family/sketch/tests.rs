//! Sketch mode with no window (egui's `family_sketch`, `family_blend` and `family_sketch_dimensions`, the parts that need no canvas): the
//! shapes' clicks make lines, Finish refuses what does not close (naming the lines, the draft as it was) and otherwise makes the form as one
//! step of the history, Cancel changes nothing, Edit keeps a form's ids, GUIDs and formulas, a Blend, a Sweep and a Swept Blend take their
//! parts, and a dimension made while sketching goes with the form.

use std::collections::BTreeMap;

use bimcraft_core::draw::Shape;
use bimcraft_core::engine::Session;
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::sketch::Targets;
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{CENTER_FRONT_BACK, Category, DimKind, DimRef, Expr, Frame, PlaneRef, REF_LEVEL};
use bimcraft_core::geom::P2;
use bimcraft_core::snap::{Kind, Snaps};
use bimcraft_core::units::Units;

use super::*;
use crate::family::select::Picked;
use crate::family::{DocId, FamilyDoc};

/// A new piece of furniture: one box of 1000 x 600 x 750, its corners formulas of `Width` and `Depth`.
fn blank() -> FamilyDoc {
    let base = Session::new();
    FamilyDoc::blank(DocId(1), &base.model, Category::Furniture, "Family1").expect("a blank family")
}

/// A sketch of `kind` begun on Ref. Level.
fn start(kind: FormKind, void: bool) -> FamilyDoc {
    let mut doc = blank();
    doc.start_sketch(kind, void, PlaneRef::Plane(REF_LEVEL)).expect("a sketch begins");
    doc
}

fn s(doc: &mut FamilyDoc) -> &mut FormSketch {
    doc.sketch.form.as_mut().expect("a form is sketched")
}

/// A click at plane point `(x, y)`, with what Pick Lines finds there not wanted.
fn click(doc: &mut FamilyDoc, x: f64, y: f64) {
    let sk = s(doc);
    assert_eq!(sk.click(P2(x, y), 5.0, false, &|| Err(String::new())), None);
    sk.track();
}

/// A rectangle drawn with Rectangle between `a` and `b`.
fn rectangle(doc: &mut FamilyDoc, a: (f64, f64), b: (f64, f64)) {
    s(doc).set_tool(Some(Shape::Rectangle), false);
    click(doc, a.0, a.1);
    click(doc, b.0, b.1);
}

fn finish(doc: &mut FamilyDoc) -> Result<(), String> {
    doc.finish_sketch(Units::default())
}

fn forms(doc: &FamilyDoc) -> usize {
    doc.family().map_or(0, |f| f.forms.len())
}

/// Form `i`'s solid, built for the type previewed: its least and greatest corners.
fn bounds(doc: &FamilyDoc, i: usize) -> ([f64; 3], [f64; 3]) {
    let f = doc.family().expect("a family");
    let values = f.values(&doc.preview_type(), &BTreeMap::new()).expect("the type's values");
    let shape = f.shapes(&values).into_iter().find(|x| x.index == i).expect("the form builds");
    (shape.min, shape.max)
}

fn near(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

#[test]
fn the_shapes_make_lines_and_a_chain_starts_each_line_where_the_last_ended() {
    let mut doc = start(FormKind::Extrusion, false);
    rectangle(&mut doc, (-1000.0, -800.0), (-600.0, -500.0));
    assert_eq!(s(&mut doc).lines.lines.len(), 4);
    assert_eq!(forms(&doc), 1, "nothing in the draft until Finish");
    // Line, chained: three clicks make two lines and the third point waits as the next one's start.
    s(&mut doc).set_tool(Some(Shape::Line), false);
    for (x, y) in [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)] {
        click(&mut doc, x, y);
    }
    assert_eq!(s(&mut doc).lines.lines.len(), 6);
    assert_eq!(s(&mut doc).points, [P2(100.0, 100.0)]);
    // Chain off: the third click begins a new line.
    s(&mut doc).escape();
    s(&mut doc).chain = false;
    for (x, y) in [(500.0, 0.0), (600.0, 0.0), (600.0, 100.0)] {
        click(&mut doc, x, y);
    }
    assert_eq!(s(&mut doc).lines.lines.len(), 7);
    assert_eq!(s(&mut doc).points, [P2(600.0, 100.0)]);
}

#[test]
fn escape_lets_go_of_the_points_then_the_tool_and_a_click_that_is_no_number_does_nothing() {
    let mut doc = start(FormKind::Extrusion, false);
    s(&mut doc).set_tool(Some(Shape::Line), false);
    click(&mut doc, 0.0, 0.0);
    assert_eq!(s(&mut doc).points.len(), 1);
    s(&mut doc).escape();
    assert!(s(&mut doc).points.is_empty() && s(&mut doc).tool == Some(Shape::Line));
    s(&mut doc).escape();
    assert_eq!(s(&mut doc).tool, None, "Modify");
    s(&mut doc).set_tool(Some(Shape::Line), false);
    assert_eq!(s(&mut doc).click(P2(f64::NAN, 0.0), 5.0, false, &|| Err(String::new())), None);
    assert!(s(&mut doc).points.is_empty() && s(&mut doc).lines.lines.is_empty());
    assert!(s(&mut doc).set_depth(f64::NAN).is_err() && s(&mut doc).set_depth(1e9).is_err());
}

#[test]
fn a_sketch_is_held_to_its_size_and_a_typed_formula_is_cut() {
    let mut lines = Lines::default();
    for k in 0..1100 {
        lines.add(bimcraft_core::sketch::SketchLine::new(P2(f64::from(k), 0.0), P2(f64::from(k), 10.0)));
    }
    assert_eq!(lines.lines.len(), bimcraft_core::family::sketch::MAX_SKETCH);
    let long = "x".repeat(5000);
    assert!(matches!(text_expr(&long), Expr::Formula(f) if f.chars().count() <= 200));
    assert_eq!(text_expr("  "), Expr::Number(0.0));
    assert_eq!(text_expr("450"), Expr::Number(450.0));
    assert_eq!(number_text(450.0), "450");
}

#[test]
fn modify_picks_a_line_drags_its_end_with_the_lines_joined_there_and_boxes_by_window_and_crossing() {
    let mut doc = start(FormKind::Extrusion, false);
    rectangle(&mut doc, (0.0, 0.0), (400.0, 300.0));
    s(&mut doc).set_tool(None, false);
    click(&mut doc, 200.0, 0.0);
    assert_eq!(s(&mut doc).lines.picked.len(), 1);
    assert_eq!(s(&mut doc).lines.grip_at(P2(3.0, 2.0), 8.0), Some(P2(0.0, 0.0)));
    // The corner dragged: the two lines that meet there follow it.
    let sk = s(&mut doc);
    sk.lines.move_end(P2(0.0, 0.0), P2(0.0, -100.0));
    assert_eq!(sk.lines.lines.iter().filter(|l| l.points().contains(&P2(0.0, -100.0))).count(), 2);
    // A window takes what it holds, a crossing box what it touches.
    sk.lines.picked.clear();
    assert!(sk.lines.in_box(P2(-10.0, -200.0), P2(410.0, -50.0), false).is_empty());
    assert_eq!(sk.lines.in_box(P2(-10.0, -200.0), P2(410.0, -50.0), true).len(), 2, "the two lines that meet at the corner");
    assert_eq!(sk.lines.in_box(P2(-10.0, -200.0), P2(410.0, 310.0), false).len(), 4);
    // Delete takes the picked lines; Ctrl+Z, the sketch's own, brings them back.
    sk.track();
    sk.lines.picked.insert(0);
    sk.lines.delete_picked();
    sk.track();
    assert_eq!(sk.lines.lines.len(), 3);
    assert!(sk.undo());
    assert_eq!(sk.lines.lines.len(), 4);
}

#[test]
fn the_pointer_lands_on_a_reference_plane_near_it() {
    let mut doc = start(FormKind::Extrusion, false);
    s(&mut doc).set_tool(Some(Shape::Line), false);
    // Back stands at x -500: a click 6 mm off it lands on it.
    let key = (doc.model().clone(), doc.preview_type());
    s(&mut doc).targets = Some((
        key.0,
        key.1,
        Targets { traces: vec![(P2(-500.0, -2000.0), P2(-500.0, 2000.0))], segments: Vec::new(), curves: Vec::new(), anchors: Vec::new() },
    ));
    let sk = s(&mut doc);
    assert!(sk.snapping());
    let found = sk.land(P2(-506.0, -300.0), 8.0, &Snaps::default(), false);
    assert_ne!(found.kind, Kind::Free, "a marker where it snaps");
    assert!((found.at.0 + 500.0).abs() < 1e-6, "exactly on Back: {:?}", found.at);
}

#[test]
fn a_rectangle_is_one_form_and_one_step_of_the_history() {
    let mut doc = start(FormKind::Extrusion, false);
    assert_eq!(s(&mut doc).title(), "Modify | Create Extrusion");
    rectangle(&mut doc, (-1000.0, -800.0), (-600.0, -500.0));
    // Its Depth, typed in the Options Bar.
    s(&mut doc).set_depth(450.0).expect("a depth");
    assert_eq!(s(&mut doc).depth_text(), "450");
    finish(&mut doc).expect("the rectangle closes");
    assert!(!doc.sketching());
    assert_eq!(forms(&doc), 2);
    assert_eq!(doc.family().map(|f| f.forms[1].sketch.len()), Some(4));
    let (lo, hi) = bounds(&doc, 1);
    assert!(near(lo, [-1000.0, -800.0, 0.0], 1.0) && near(hi, [-600.0, -500.0, 450.0], 1.0), "{lo:?} {hi:?}");
    assert_eq!(doc.selection.items().to_vec(), vec![Picked::Form(1)], "the form made is selected");
    assert!(doc.unsaved());
    // One Ctrl+Z takes the whole sketch back.
    assert!(doc.undo());
    assert_eq!(forms(&doc), 1);
}

#[test]
fn finish_refuses_an_open_loop_and_crossing_lines_saying_what_to_fix_and_leaves_the_draft() {
    let mut doc = start(FormKind::Extrusion, false);
    let before = doc.family().cloned();
    s(&mut doc).set_tool(Some(Shape::Line), false);
    for (x, y) in [(-1000.0, -800.0), (-600.0, -800.0), (-600.0, -500.0)] {
        click(&mut doc, x, y);
    }
    let why = finish(&mut doc).expect_err("the loop is open");
    assert!(why.contains("open"), "{why}");
    assert!(doc.sketching(), "still sketching");
    assert!(!s(&mut doc).lines.wrong.is_empty(), "the open lines in red");
    assert_eq!(doc.family().cloned(), before, "the draft as it was");
    // Two lines crossing.
    s(&mut doc).lines = Lines::default();
    s(&mut doc).escape();
    s(&mut doc).set_tool(Some(Shape::Line), false);
    for (x, y) in [(-1000.0, -800.0), (-600.0, -500.0), (-600.0, -800.0), (-1000.0, -500.0), (-1000.0, -800.0)] {
        click(&mut doc, x, y);
    }
    let why = finish(&mut doc).expect_err("the lines cross");
    assert!(why.contains("intersect"), "{why}");
    assert_eq!(doc.family().cloned(), before);
    assert!(!doc.unsaved());
}

#[test]
fn a_revolve_needs_its_axis_and_a_profile_on_one_side_of_it() {
    let mut doc = blank();
    doc.start_sketch(FormKind::Revolve, false, PlaneRef::Plane(CENTER_FRONT_BACK)).expect("a revolve");
    assert_eq!(s(&mut doc).title(), "Modify | Create Revolve");
    rectangle(&mut doc, (200.0, 0.0), (400.0, 500.0));
    let why = finish(&mut doc).expect_err("no axis");
    assert!(why.contains("axis"), "{why}");
    // The axis drawn across the profile, then to one side of it.
    s(&mut doc).set_tool(Some(Shape::Line), true);
    click(&mut doc, 300.0, 0.0);
    click(&mut doc, 300.0, 600.0);
    let why = finish(&mut doc).expect_err("the profile crosses the axis");
    assert!(why.contains("crosses the axis"), "{why}");
    s(&mut doc).set_tool(Some(Shape::Line), true);
    click(&mut doc, 100.0, 0.0);
    click(&mut doc, 100.0, 700.0);
    assert_eq!(s(&mut doc).lines.lines.iter().filter(|l| is_axis(l)).count(), 1, "the axis drawn again is the one axis");
    finish(&mut doc).expect("the revolve closes");
    let f = doc.family().expect("a family");
    assert!(f.forms[1].revolves() && f.forms[1].sketch.iter().filter(|l| l.axis).count() == 1);
}

#[test]
fn cancel_leaves_the_draft_and_its_unsaved_mark_as_they_were() {
    let mut doc = start(FormKind::Extrusion, false);
    let before = doc.family().cloned();
    rectangle(&mut doc, (-1000.0, -800.0), (-600.0, -500.0));
    doc.cancel_sketch();
    assert!(!doc.sketching() && doc.selection.is_empty());
    assert_eq!(doc.family().cloned(), before);
    assert!(!doc.unsaved(), "nothing to save");
    // Edit cancelled: the form as it was, and selected.
    doc.edit_sketch(0).expect("edit the box");
    s(&mut doc).lines.lines.clear();
    doc.cancel_sketch();
    assert_eq!(doc.family().cloned(), before);
    assert_eq!(doc.selection.items().to_vec(), vec![Picked::Form(0)]);
    assert!(!doc.unsaved());
}

#[test]
fn edit_keeps_the_forms_guid_and_its_lines_ids_guids_and_formulas() {
    let mut doc = blank();
    let before = doc.family().cloned().expect("a family");
    let (guid, lines) = (before.forms[0].guid, before.forms[0].sketch.clone());
    assert!(lines.iter().all(|l| l.id != 0));
    doc.edit_sketch(0).expect("edit the box");
    assert_eq!(s(&mut doc).title(), "Modify | Edit Extrusion");
    assert_eq!(s(&mut doc).lines.lines.len(), 4);
    // The far side moved out 100: the line along it and the two that meet it are drawn again; the near side is as it was.
    s(&mut doc).lines.move_end(P2(500.0, 300.0), P2(500.0, 400.0));
    s(&mut doc).lines.move_end(P2(-500.0, 300.0), P2(-500.0, 400.0));
    finish(&mut doc).expect("the box closes");
    let f = doc.family().expect("a family");
    assert_eq!(f.forms[0].guid, guid);
    let now = &f.forms[0].sketch;
    assert_eq!(now.iter().map(|l| l.guid).collect::<Vec<_>>(), lines.iter().map(|l| l.guid).collect::<Vec<_>>());
    assert_eq!(now[0], lines[0], "the near side unmoved, its formulas kept");
    assert!(now[0].exprs().contains(&&Expr::Formula("-Width / 2".into())));
    let (lo, hi) = bounds(&doc, 0);
    assert!(near(lo, [-500.0, -300.0, 0.0], 1e-6) && near(hi, [500.0, 400.0, 750.0], 1e-6), "{lo:?} {hi:?}");
}

#[test]
fn a_blend_is_sketched_base_then_top_and_made_in_one_step() {
    let mut doc = start(FormKind::Blend, false);
    assert_eq!(s(&mut doc).title(), "Modify | Create Blend Base Boundary");
    rectangle(&mut doc, (-500.0, -500.0), (500.0, 500.0));
    // Finish with no top: refused, the top put on screen to be drawn.
    let why = finish(&mut doc).expect_err("no top");
    assert!(why.contains("top"), "{why}");
    assert_eq!(s(&mut doc).part, Part::Top);
    assert_eq!(s(&mut doc).title(), "Modify | Create Blend Top Boundary");
    rectangle(&mut doc, (-200.0, -200.0), (200.0, 200.0));
    s(&mut doc).set_depth(800.0).expect("a depth");
    finish(&mut doc).expect("both close");
    let f = doc.family().expect("a family");
    assert_eq!(f.forms.len(), 2);
    assert_eq!(f.forms[1].kind(), FormKind::Blend);
    assert_eq!((f.forms[1].sketch.len(), f.forms[1].top.len()), (4, 4));
    let (lo, hi) = bounds(&doc, 1);
    assert!(near(lo, [-500.0, -500.0, 0.0], 15.0) && near(hi, [500.0, 500.0, 800.0], 15.0), "{lo:?} {hi:?}");
    // Edit Blend: both parts back, Edit Top on the top; Twist Left kept; one Ctrl+Z takes the edit back.
    doc.edit_sketch(1).expect("edit the blend");
    assert_eq!(s(&mut doc).lines.lines.len(), 4);
    s(&mut doc).set_part(Part::Top);
    assert_eq!(s(&mut doc).lines.lines.len(), 4);
    s(&mut doc).twist = 1;
    finish(&mut doc).expect("both still close");
    assert_eq!(doc.family().map(|f| f.forms[1].twist), Some(1));
    assert!(doc.undo());
    assert_eq!(doc.family().map(|f| (f.forms.len(), f.forms[1].twist)), Some((2, 0)));
}

#[test]
fn a_sweep_is_a_path_and_a_profile_square_to_it() {
    let mut doc = start(FormKind::Sweep, false);
    assert_eq!(s(&mut doc).title(), "Modify | Sweep > Sketch Path");
    // Edit Profile before a path: there is no plane for it yet.
    assert!(s(&mut doc).path().is_err());
    // An L: east 1000, then north 800, chained.
    s(&mut doc).set_tool(Some(Shape::Line), false);
    for (x, y) in [(0.0, 0.0), (1000.0, 0.0), (1000.0, 800.0)] {
        click(&mut doc, x, y);
    }
    s(&mut doc).escape();
    assert_eq!(s(&mut doc).lines.lines.len(), 2);
    s(&mut doc).set_part(Part::Profile);
    assert_eq!(s(&mut doc).title(), "Modify | Sweep > Edit Profile");
    rectangle(&mut doc, (-100.0, 0.0), (100.0, 200.0));
    finish(&mut doc).expect("the path chains and the profile closes");
    let f = doc.family().expect("a family");
    assert_eq!(f.forms[1].kind(), FormKind::Sweep);
    let (lo, hi) = bounds(&doc, 1);
    assert!(near(lo, [0.0, -100.0, 0.0], 15.0) && near(hi, [1100.0, 800.0, 200.0], 15.0), "{lo:?} {hi:?}");
}

#[test]
fn a_swept_blend_takes_an_open_path_and_two_profiles() {
    let mut doc = start(FormKind::SweptBlend, false);
    s(&mut doc).set_tool(Some(Shape::Line), false);
    for (x, y) in [(0.0, 0.0), (0.0, 1000.0), (500.0, 1000.0), (0.0, 0.0)] {
        click(&mut doc, x, y);
    }
    s(&mut doc).escape();
    s(&mut doc).set_part(Part::Profile);
    rectangle(&mut doc, (-100.0, 0.0), (100.0, 200.0));
    // Closed, so with no ends for the two profiles: refused, the path put back on screen.
    let why = finish(&mut doc).expect_err("a closed path");
    assert!(why.contains("closes"), "{why}");
    assert_eq!(s(&mut doc).part, Part::Main);
    assert_eq!(s(&mut doc).title(), "Modify | Swept Blend > Sketch Path");
    s(&mut doc).lines.lines.truncate(2);
    s(&mut doc).set_part(Part::End);
    assert_eq!(s(&mut doc).title(), "Modify | Swept Blend > Edit Profile 2");
    rectangle(&mut doc, (-50.0, 0.0), (50.0, 100.0));
    finish(&mut doc).expect("two lines that meet and two profiles");
    let f = doc.family().expect("a family");
    assert_eq!(f.forms[1].kind(), FormKind::SweptBlend);
    let (lo, hi) = bounds(&doc, 1);
    // Mitred at the bend, two thirds of the way from 100 a side to 50: 66.7 past it.
    assert!(near(lo, [-100.0, 0.0, 0.0], 1.0) && near(hi, [500.0, 1066.7, 200.0], 1.0), "{lo:?} {hi:?}");
}

#[test]
fn a_dimension_made_while_sketching_is_written_at_finish_and_undone_with_the_form() {
    let mut doc = start(FormKind::Extrusion, false);
    rectangle(&mut doc, (-1000.0, -800.0), (-600.0, -500.0));
    s(&mut doc).dimensioning = Some(Dimensioning { kind: DimKind::Aligned, first: None });
    // The west line, then the east one.
    let first = s(&mut doc).dimension_click(P2(-1000.0, -650.0), 5.0, &Frame::LEVEL, Which::Plan).expect("a line");
    assert!(first.is_none(), "the first line waits for the second");
    let made = s(&mut doc).dimension_click(P2(-600.0, -650.0), 5.0, &Frame::LEVEL, Which::Plan).expect("a line").expect("a dimension");
    doc.add_sketch_dimension(made).expect("the constraints hold");
    assert_eq!(s(&mut doc).dims.len(), 1);
    finish(&mut doc).expect("the rectangle closes");
    let f = doc.family().expect("a family");
    assert_eq!(f.dimensions.len(), 1);
    let form = f.forms[1].guid;
    assert!(f.dimensions[0].refs.iter().all(|r| matches!(r, DimRef::Sketch(g, _) if *g == form)), "{:?}", f.dimensions[0].refs);
    // One Ctrl+Z takes the form and its dimension back together.
    assert!(doc.undo());
    assert_eq!(doc.family().map(|f| (f.forms.len(), f.dimensions.len())), Some((1, 0)));
}

#[test]
fn an_aligned_dimension_between_lines_that_are_not_parallel_is_refused_and_the_first_line_waits() {
    let mut doc = start(FormKind::Extrusion, false);
    rectangle(&mut doc, (0.0, 0.0), (400.0, 300.0));
    s(&mut doc).dimensioning = Some(Dimensioning { kind: DimKind::Aligned, first: None });
    // The west line, then the south one: the words are the core's, which Finish would say with the sketch left open.
    let first = s(&mut doc).dimension_click(P2(0.0, 150.0), 5.0, &Frame::LEVEL, Which::Plan).expect("a line");
    assert!(first.is_none());
    let why = s(&mut doc).dimension_click(P2(200.0, 0.0), 5.0, &Frame::LEVEL, Which::Plan).expect_err("not parallel");
    assert!(why.contains("aren't parallel; a dimension measures between parallel ones"), "{why}");
    assert!(s(&mut doc).dimensioning.is_some_and(|d| d.first.is_some()), "the west line still waits");
    // The east line is parallel to it.
    let made = s(&mut doc).dimension_click(P2(400.0, 150.0), 5.0, &Frame::LEVEL, Which::Plan).expect("a line");
    assert!(made.is_some());
}

#[test]
fn a_sketch_line_deleted_takes_its_dimension_with_it_and_a_circle_is_measured_by_a_radius() {
    let mut doc = start(FormKind::Extrusion, false);
    rectangle(&mut doc, (0.0, 0.0), (400.0, 300.0));
    s(&mut doc).dimensioning = Some(Dimensioning { kind: DimKind::Aligned, first: None });
    let _ = s(&mut doc).dimension_click(P2(0.0, 150.0), 5.0, &Frame::LEVEL, Which::Plan).expect("a line");
    let made = s(&mut doc).dimension_click(P2(400.0, 150.0), 5.0, &Frame::LEVEL, Which::Plan).expect("a line").expect("a dimension");
    // A straight line has no radius.
    s(&mut doc).dimensioning = Some(Dimensioning { kind: DimKind::Radial, first: None });
    assert!(s(&mut doc).dimension_click(P2(0.0, 150.0), 5.0, &Frame::LEVEL, Which::Plan).is_err());
    doc.add_sketch_dimension(made).expect("the constraints hold");
    let sk = s(&mut doc);
    assert_eq!(sk.dimensions(&[]).len(), 1);
    let west = sk.lines.line_at(P2(0.0, 150.0), 5.0).expect("the west line");
    sk.lines.picked.insert(west);
    sk.lines.delete_picked();
    assert!(sk.dimensions(&[]).is_empty(), "one left with one reference goes");
    // A circle: one click, a radius.
    sk.set_tool(Some(Shape::Circle), false);
    sk.dimensioning = None;
    sk.click(P2(1000.0, 0.0), 5.0, false, &|| Err(String::new()));
    sk.click(P2(1100.0, 0.0), 5.0, false, &|| Err(String::new()));
    sk.dimensioning = Some(Dimensioning { kind: DimKind::Radial, first: None });
    let radius = sk.dimension_click(P2(1100.0, 0.0), 5.0, &Frame::LEVEL, Which::Plan).expect("a circle").expect("a dimension");
    assert_eq!((radius.kind, radius.refs.len()), (DimKind::Radial, 1));
}

#[test]
fn a_part_not_on_screen_waits_and_comes_back_with_its_lines() {
    let mut doc = start(FormKind::Blend, false);
    rectangle(&mut doc, (-500.0, -500.0), (500.0, 500.0));
    s(&mut doc).set_part(Part::Top);
    assert!(s(&mut doc).lines.lines.is_empty());
    assert_eq!(s(&mut doc).parts[Part::Main as usize].len(), 4);
    let (family, values) = (doc.family().cloned().expect("a family"), doc.sketch_values());
    let sk = s(&mut doc);
    assert_eq!(sk.other_parts(&family, &values).len(), 1, "the base is drawn grey under the top");
    let top = sk.frame(&family, &values).expect("the top's plane");
    assert!((top.origin[2] - 1000.0).abs() < 1e-9, "at the Second End: {:?}", top.origin);
    sk.set_part(Part::Main);
    assert_eq!(sk.lines.lines.len(), 4);
}
