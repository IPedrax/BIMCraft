//! Handles with no window: egui's `family_shape_handles`, `family_handle_params`, `family_handles_3d` and `family_pivots` replayed on a
//! document. Which handles an L-shaped form has and how each drags (`drive`), an edge offset and refused (`edge_to`), an End dragged in {3D}
//! through `hold`, `move_held` and `finish_held` as one step, and a pivot pinned, tied to a parameter and swung by its grip.

use std::collections::BTreeMap;

use bimcraft_core::engine::Session;
use bimcraft_core::family::sketch::FormCurve;
use bimcraft_core::family::{Expr, Family, PivotAt, PivotPoint};
use bimcraft_core::geom::P2;
use serde_json::{Value, json};

use super::params::{Drive, Target, drive};
use super::pivot::GripMove;
use super::*;
use crate::family::select::How;
use crate::family::{DocId, FamilyDoc};

const L: &str = "55555555-5555-4555-8555-000000000001";
const WEST: &str = "55555555-5555-4555-8555-000000000002";
const LINE: &str = "55555555-5555-4555-8555-0000000000";
const HINGE: &str = "88888888-8888-4888-8888-000000000001";
const LEAF: &str = "88888888-8888-4888-8888-000000000002";
/// Center (Front/Back).
const CFB: &str = "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2";

fn g(s: &str) -> Guid {
    serde_json::from_value(json!(s)).expect("a guid")
}

fn document(name: &str, definition: &Value) -> FamilyDoc {
    let mut base = Session::new();
    let made = base.execute("family", definition);
    assert!(made.is_ok(), "{made:?}");
    FamilyDoc::from_project(DocId(1), &base.model, name).expect("a document")
}

/// The L: 1000 by 1000 less its top right quarter, 300 high, its lines `<LINE>10` to `15` counter-clockwise from the origin; a void box
/// beside it; a plane West on its west side (x 0), the west line Align-locked to it and the east line's distance from it labelled `Len`.
fn ell() -> FamilyDoc {
    let pts = [(0, 0), (1000, 0), (1000, 500), (500, 500), (500, 1000), (0, 1000)];
    let lines: Vec<Value> = (0..6)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % 6]);
            json!({"guid": format!("{LINE}1{i}"), "start": [a.0, a.1], "end": [b.0, b.1]})
        })
        .collect();
    document(
        "Ell",
        &json!({"name": "Ell", "category": "generic", "parameters": [{"name": "Len", "value": 1000}], "types": {"T": {}},
            "ref_planes": [{"guid": WEST, "name": "West", "start": [0, -2000, 0], "end": [0, 2000, 0], "up": [0, 0, 1]}],
            "forms": [{"guid": L, "sketch": lines, "from": 0, "to": 300},
                {"profile": [[1500, 0], [1900, 0], [1900, 400], [1500, 400]], "from": 0, "to": 200, "void": true}],
            "dimensions": [
                {"refs": [{"plane": WEST}, {"form": L, "line": format!("{LINE}15")}], "at": [0, -300, 0],
                 "locked": [{"segment": 0, "length": 0}], "alignment": true},
                {"refs": [{"plane": WEST}, {"form": L, "line": format!("{LINE}11")}], "at": [500, -400, 0], "label": "Len"}]}),
    )
}

fn family(doc: &FamilyDoc) -> &Family {
    doc.family().expect("the family")
}

/// Form `i`'s lines' ends as numbers (a formula infinite).
fn ends(f: &Family, i: usize) -> Vec<[f64; 4]> {
    let n = |e: &Expr| match e {
        Expr::Number(x) => *x,
        Expr::Formula(_) => f64::INFINITY,
    };
    f.forms[i]
        .sketch
        .iter()
        .map(|l| match &l.curve {
            FormCurve::Line { start, end, .. } => [n(&start[0]), n(&start[1]), n(&end[0]), n(&end[1])],
            FormCurve::Circle { centre, radius } => [n(&centre[0]), n(&centre[1]), n(radius), 0.0],
            _ => panic!("lines, arcs and circles"),
        })
        .collect()
}

fn near(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-6)
}

#[test]
fn a_locked_edge_has_no_handle_a_labelled_one_drags_its_label_and_a_free_one_moves_alone() {
    let doc = ell();
    let f = family(&doc);
    assert_eq!(drive(f, "T", 0, Target::Edge(5.into(), P2(-1.0, 0.0))), Drive::Hidden, "the west side is locked to West");
    assert_eq!(
        drive(f, "T", 0, Target::Edge(1.into(), P2(1.0, 0.0))),
        Drive::Param(vec!["Len".to_string()]),
        "the east side's place is Len's"
    );
    assert_eq!(drive(f, "T", 0, Target::Edge(2.into(), P2(0.0, 1.0))), Drive::Free);
    // An End that is a number is free; the family has no type to set a parameter of, where it has none.
    assert_eq!(drive(f, "T", 0, Target::End(true)), Drive::Free);
    assert!(matches!(drive(f, "Nowhere", 0, Target::Edge(1.into(), P2(1.0, 0.0))), Drive::Refused(_)));
}

#[test]
fn an_edge_offset_moves_its_neighbours_with_it_and_a_drag_that_leaves_no_profile_is_refused() {
    let doc = ell();
    let f = family(&doc);
    let values = f.values("T", &BTreeMap::new()).expect("values");
    let shown = f.flexed(&values).expect("flexed").into_owned();
    // The notch's floor (y 500) up 200: the east side runs to 700, the notch's wall starts there.
    let after = shape::edge_to(f, &shown, "T", 0, 2.into(), P2(0.0, 1.0), 200.0).expect("offset");
    let e = ends(&after, 0);
    assert!(near(e[2], [1000.0, 700.0, 500.0, 700.0]), "{e:?}");
    assert!(near(e[1], [1000.0, 0.0, 1000.0, 700.0]) && near(e[3], [500.0, 700.0, 500.0, 1000.0]), "{e:?}");
    let before = ends(f, 0);
    assert_eq!([e[0], e[4], e[5]], [before[0], before[4], before[5]], "the others stay");
    // The notch's wall (x 500) right past the east side: the floor would turn back on itself.
    let refused = shape::edge_to(f, &shown, "T", 0, 3.into(), P2(1.0, 0.0), 800.0).expect_err("no profile");
    assert!(refused.contains("can't take"), "{refused}");
}

#[test]
fn a_form_selected_has_handles_in_3d_on_its_free_sides_and_both_ends_and_an_end_drags_as_one_step() {
    let mut doc = ell();
    let values = family(&doc).values("T", &BTreeMap::new()).expect("values");
    let all = h3d::handles_3d(family(&doc), "T", &values, 0);
    assert_eq!(all.len(), 7, "five sides (the west is locked) and the two ends");
    let end = all.iter().find(|h| h.grab == h3d::Grab::End(true)).expect("the End");
    let start = all.iter().find(|h| h.grab == h3d::Grab::End(false)).expect("the Start");
    assert_eq!((end.way, start.way), ([0.0, 0.0, 1.0], [0.0, 0.0, -1.0]));
    assert!((end.at[2] - 300.0).abs() < 1e-9 && start.at[2].abs() < 1e-9);
    assert!(h3d::handles_3d(family(&doc), "T", &values, 7).is_empty(), "no such form");
    // The End held, taken 100 mm up its arrow, written once it is let go: one step.
    doc.selection.apply(&[Picked::Form(0)], How::Replace);
    let held = Held::new(What::End(true), [0.0, 0.0, 1.0], 0, v(0.0, 0.0), None, v(1.0, 0.0));
    doc.hold(held, None, None, 10.0).expect("held");
    assert!(doc.move_held(100.0).is_none());
    assert_eq!(doc.handles.held.as_ref().map(|h| h.d), Some(100.0));
    assert_eq!(family(&doc).forms[0].to, Expr::Number(300.0), "nothing is written while the hand moves");
    assert_eq!(doc.finish_held(None).expect("let go"), None);
    assert_eq!(family(&doc).forms[0].to, Expr::Number(400.0));
    assert!(doc.handles.held.is_none());
    assert!(doc.undo());
    assert_eq!(family(&doc).forms[0].to, Expr::Number(300.0));
    // A refused handle is held doing nothing, saying why, and writes nothing.
    let held = Held::new(What::End(true), [0.0, 0.0, 1.0], 0, v(0.0, 0.0), None, v(1.0, 0.0));
    assert_eq!(doc.hold(held, None, Some("locked"), 10.0), Err("locked".to_string()));
    assert!(doc.move_held(50.0).is_none());
    assert_eq!(doc.finish_held(None), Ok(None));
    assert_eq!(family(&doc).forms[0].to, Expr::Number(300.0));
    // Given up, it is gone and nothing was written.
    let held = Held::new(What::End(false), [0.0, 0.0, -1.0], 0, v(0.0, 0.0), None, v(1.0, 0.0));
    doc.hold(held, None, None, 10.0).expect("held");
    assert!(doc.cancel_held() && !doc.cancel_held());
}

#[test]
fn a_parameter_drag_let_go_after_a_refused_frame_writes_nothing_not_a_plain_edit_of_the_frame_before() {
    let mut doc = ell();
    let before = ends(family(&doc), 0);
    doc.selection.apply(&[Picked::Form(0)], How::Replace);
    // The east side, whose place is Len's, held to drag the label.
    let edge = shape::ShapeHandle {
        at: P2(1000.0, 250.0),
        way: [1.0, 0.0, 0.0],
        side: 1.into(),
        out: P2(1.0, 0.0),
        blocked: None,
        param: Some(vec!["Len".to_string()]),
    };
    let held = Held::new(What::Edge(edge), [1.0, 0.0, 0.0], 0, v(0.0, 0.0), None, v(1.0, 0.0));
    let names = ["Len".to_string()];
    doc.hold(held, Some(&names[..]), None, 10.0).expect("held");
    // The last frame that worked took it 100 mm; the one after was refused, which leaves no value found (`pending`) and `d` as it was.
    if let Some(h) = doc.handles.held.as_mut() {
        h.d = 100.0;
    }
    assert_eq!(doc.finish_held(None), Ok(None), "no plain edit of 100 mm in its place");
    assert!(doc.handles.held.is_none());
    assert_eq!(ends(family(&doc), 0), before, "the draft is as it was");
}

/// A door's swing waiting for its pivot: Hinge, a plane square to x at -450; a reference line from (-450, 0) along x, 900 long; Swing Angle
/// (types Shut 0 and Half 45, Half the one previewed).
fn swing() -> FamilyDoc {
    document(
        "Swing",
        &json!({"name": "Swing", "category": "generic", "parameters": [{"name": "Swing Angle", "kind": "angle", "value": 0}],
            "types": {"Shut": {"Swing Angle": 0}, "Half": {"Swing Angle": 45}},
            "ref_planes": [{"guid": HINGE, "name": "Hinge", "start": [-450, -1500, 0], "end": [-450, 1500, 0], "up": [0, 0, 1]}],
            "ref_lines": [{"guid": LEAF, "start": [-450, 0, 0], "end": [450, 0, 0]}],
            "forms": [{"host": {"line": LEAF, "face": "vertical"}, "profile": [[0, 0], [900, 0], [900, 2000], [0, 2000]], "to": 40}]}),
    )
}

fn swing_angle(doc: &FamilyDoc) -> Option<f64> {
    family(doc).types["Half"]["Swing Angle"].as_f64()
}

#[test]
fn a_pivot_is_pinned_tied_to_a_parameter_and_swung_by_its_grip_within_its_limits() {
    let mut doc = swing();
    let leaf = g(LEAF);
    doc.selection.apply(&[Picked::Line(leaf)], How::Replace);
    assert_eq!(doc.pivot_candidate(), Some(leaf));
    doc.set_pivot(leaf, PivotPoint::Crossing(g(HINGE), g(CFB)), PivotAt::Start).expect("pinned");
    let p = doc.draft_pivot(leaf).cloned().expect("a pivot");
    assert!(matches!(p.to, PivotPoint::Crossing(..)) && p.at == PivotAt::Start);
    // Its Swing Angle tied to the parameter, limits 0 to 90.
    doc.change_pivot(leaf, |slot| {
        if let Some(p) = slot {
            p.parameter = Some("Swing Angle".to_string());
            p.min = Some(0.0);
            p.max = Some(90.0);
        }
    })
    .expect("tied");
    // A minimum past the maximum is refused, saying why, and the limits stay.
    let refused = doc
        .change_pivot(leaf, |slot| {
            if let Some(p) = slot {
                p.min = Some(120.0);
            }
        })
        .expect_err("past its maximum");
    assert!(refused.contains("past its maximum"), "{refused}");
    assert_eq!(doc.draft_pivot(leaf).and_then(|p| p.min), Some(0.0));
    // The rotate grip dragged to 30 degrees round the hinge: the parameter takes it, for the type previewed.
    let round = |deg: f64| [-450.0 + 900.0 * deg.to_radians().cos(), 900.0 * deg.to_radians().sin(), 0.0];
    doc.drag_grip(GripMove::Rotate(leaf, round(30.2))).expect("dragged");
    assert_eq!(swing_angle(&doc), Some(30.0));
    // Past its maximum it stops there, and below its minimum at that.
    doc.drag_grip(GripMove::Rotate(leaf, round(140.0))).expect("dragged");
    assert_eq!(swing_angle(&doc), Some(90.0));
    doc.drag_grip(GripMove::Rotate(leaf, round(-30.0))).expect("dragged");
    assert_eq!(swing_angle(&doc), Some(0.0));
    doc.remove_pivot(leaf).expect("removed");
    assert!(doc.draft_pivot(leaf).is_none());
}

#[test]
fn a_reference_lines_end_grip_moves_the_end_and_a_plane_is_a_pivot_candidate_but_a_datum_is_not() {
    let mut doc = swing();
    let leaf = g(LEAF);
    doc.drag_grip(GripMove::End(leaf, bimcraft_core::family::Spot::End, [100.0, 0.0, 0.0])).expect("moved");
    let line = family(&doc).lines.iter().find(|l| l.guid == leaf).expect("the line");
    assert!((line.end[0] - 550.0).abs() < 1e-6 && (line.start[0] + 450.0).abs() < 1e-6, "{:?} {:?}", line.start, line.end);
    doc.selection.apply(&[Picked::Plane(g(HINGE))], How::Replace);
    assert_eq!(doc.pivot_candidate(), Some(g(HINGE)));
    doc.selection.apply(&[Picked::Plane(g(CFB))], How::Replace);
    assert_eq!(doc.pivot_candidate(), None, "a datum is pinned");
}
