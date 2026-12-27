//! Dimensions with no window: egui's `family_dimensions` replayed on a document (a dimension added, labelled and flexing every type, Create
//! Parameter and the over-constrained refusal, the padlocks and EQ, Align and its padlock, a labelled plane dragged, Remove Constraints) and
//! the screen geometry on a mark made by hand.

use std::collections::BTreeMap;

use bimcraft_core::engine::Session;
use bimcraft_core::family::constraints::{Edit, Unsat};
use bimcraft_core::family::{DimView, Expr, Extent, Family, FamilyDimension};
use bimcraft_core::geom::P2;
use bimcraft_core::model::Lock;
use serde_json::{Value, json};

use super::geom::{Clicked, V, clicked, crosses, degrees, lock_at, lock_rect, padlock_spot, v};
use super::*;
use crate::family::{DocId, FamilyDoc};

const LEFT: &str = "11111111-1111-4111-8111-000000000001";
const RIGHT: &str = "11111111-1111-4111-8111-000000000002";
const BAR: &str = "22222222-2222-4222-8222-000000000001";
/// Center (Left/Right), the plane the bar is drawn on.
const CENTER: &str = "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3";

fn g(s: &str) -> Guid {
    serde_json::from_value(json!(s)).expect("a guid")
}

/// A box family: Width 1000 (Large 1400, Small 600), Left and Right planes at 500 either side, and a bar along x on Center (Left/Right)
/// from -400 to 400, 200 deep; `dims`, its dimensions as JSON. Large is the type previewed (the types' order).
fn boxed(dims: Value) -> FamilyDoc {
    let mut base = Session::new();
    let made = base.execute(
        "family",
        &json!({"name": "Box", "category": "generic", "parameters": [{"name": "Width", "value": 1000}],
            "types": {"Small": {"Width": 600}, "Large": {"Width": 1400}},
            "ref_planes": [
                {"guid": LEFT, "name": "Left", "start": [-500, -2000, 0], "end": [-500, 2000, 0], "up": [0, 0, 1]},
                {"guid": RIGHT, "name": "Right", "start": [500, -2000, 0], "end": [500, 2000, 0], "up": [0, 0, 1]}],
            "forms": [{"guid": BAR, "host": {"plane": CENTER}, "profile": [[-100, 0], [100, 0], [100, 50], [-100, 50]], "from": -400, "to": 400}],
            "dimensions": dims}),
    );
    assert!(made.is_ok(), "{made:?}");
    FamilyDoc::from_project(DocId(1), &base.model, "Box").expect("a document")
}

fn width() -> Value {
    json!({"refs": [{"plane": LEFT}, {"plane": RIGHT}], "at": [0, -700, 0], "label": "Width"})
}

fn equal_string() -> Value {
    json!({"refs": [{"plane": LEFT}, {"plane": CENTER}, {"plane": RIGHT}], "at": [0, -1000, 0]})
}

/// A dimension between planes `a` and `b`, seen in the plan, its line through `at`.
fn between(a: &str, b: &str, at: [f64; 3]) -> FamilyDimension {
    FamilyDimension {
        id: 0,
        pinned: false,
        guid: Guid::new(),
        view: DimView::Plan,
        refs: vec![DimRef::Plane(g(a)), DimRef::Plane(g(b))],
        at,
        label: None,
        locked: Vec::new(),
        equal: false,
        alignment: false,
        kind: DimKind::Aligned,
    }
}

fn family(doc: &FamilyDoc) -> &Family {
    doc.family().expect("the family")
}

/// Where plane `guid` is along its normal, as the type `ty` flexes the draft.
fn offset(doc: &FamilyDoc, ty: &str, guid: &str) -> f64 {
    let f = family(doc);
    let values = f.values(ty, &BTreeMap::new()).expect("values");
    let flexed = f.flexed(&values).expect("flexed");
    let p = flexed.planes.iter().find(|p| p.guid == g(guid)).expect("the plane");
    let z = p.frame().z;
    p.start[0] * z[0] + p.start[1] * z[1] + p.start[2] * z[2]
}

#[test]
fn a_dimension_is_added_and_labelled_and_the_label_flexes_every_type_each_a_step_of_the_history() {
    let mut doc = boxed(json!([]));
    let d = between(LEFT, RIGHT, [0.0, -700.0, 0.0]);
    doc.add_dimension(d.clone()).expect("added");
    assert_eq!(family(&doc).dimensions.len(), 1);
    assert_eq!(family(&doc).dimensions[0].refs, d.refs);
    doc.set_label(d.guid, Some("Width".into())).expect("labelled");
    for (ty, width) in [("Large", 1400.0), ("Small", 600.0)] {
        assert!((offset(&doc, ty, RIGHT) - offset(&doc, ty, LEFT) - width).abs() < 1e-6, "{ty}");
    }
    // The label was a step of its own, and so was the dimension.
    assert!(doc.undo());
    assert!(family(&doc).dimensions[0].label.is_none());
    assert!(doc.undo());
    assert!(family(&doc).dimensions.is_empty());
    assert!(!doc.unsaved(), "back to what it was opened as");
}

#[test]
fn create_parameter_labels_a_dimension_and_a_label_that_adds_nothing_is_over_constrained() {
    let mut doc = boxed(json!([width()]));
    // Left to Right again: a label on it would say what Width says already.
    let second = between(LEFT, RIGHT, [0.0, -1200.0, 0.0]);
    doc.add_dimension(second.clone()).expect("added");
    let refused = doc.create_label(second.guid, "Span", false, false).expect_err("over-constrained");
    assert!(refused.contains("over-constrained"), "{refused}");
    assert!(family(&doc).dimensions[1].label.is_none() && !family(&doc).parameters.iter().any(|p| p.name == "Span"), "as it was");
    assert!(doc.create_label(second.guid, "  ", false, false).is_err(), "a parameter needs a name");
    assert!(doc.create_label(second.guid, "Width", false, false).is_err(), "the name is taken");
    // As a reporting parameter it measures and holds nothing: made, and given to the dimension, in one step.
    doc.create_label(second.guid, "Span", false, true).expect("a reporting parameter");
    assert_eq!(family(&doc).dimensions[1].label.as_deref(), Some("Span"));
    assert!(family(&doc).parameters.iter().any(|p| p.name == "Span" && p.reporting));
    assert!(doc.undo());
    assert!(family(&doc).dimensions[1].label.is_none() && !family(&doc).parameters.iter().any(|p| p.name == "Span"));
}

#[test]
fn a_strings_padlocks_and_eq_constrain_it_and_one_too_many_is_refused() {
    let mut doc = boxed(json!([equal_string()]));
    let d = family(&doc).dimensions[0].guid;
    // EQ, over the string: Left and Right go to 500 about the centre (they are already).
    doc.toggle_equal(d).expect("EQ on");
    assert!(family(&doc).dimensions[0].equal);
    // The first segment's padlock: locked at its length.
    doc.toggle_lock(d, 0, 500.0).expect("locked");
    assert_eq!(family(&doc).dimensions[0].locked, vec![Lock { segment: 0, length: 500.0 }]);
    // The second's too would say again what EQ and the first say: refused.
    let refused = doc.toggle_lock(d, 1, 500.0).expect_err("one too many");
    assert!(refused.contains("over-constrained"), "{refused}");
    assert_eq!(family(&doc).dimensions[0].locked.len(), 1);
    // Unlocked again, and EQ off.
    doc.toggle_lock(d, 0, 500.0).expect("unlocked");
    doc.toggle_equal(d).expect("EQ off");
    assert!(family(&doc).dimensions[0].locked.is_empty() && !family(&doc).dimensions[0].equal);
}

#[test]
fn align_moves_an_extrusions_end_onto_a_plane_its_padlock_locks_them_and_the_end_then_follows_the_plane() {
    let mut doc = boxed(json!([]));
    let lock = AlignLock {
        reference: DimRef::Plane(g(RIGHT)),
        target: DimRef::Form(g(BAR), Extent::End),
        at: [500.0, 0.0, 0.0],
        which: Which::Plan,
    };
    assert!(doc.align_or_ask(lock).is_none());
    assert_eq!(family(&doc).forms[0].to, Expr::Number(500.0), "the bar's end onto Right");
    assert_eq!(doc.dims.align_lock, Some(lock), "its padlock, open");
    doc.lock_alignment(lock).expect("locked");
    let last = family(&doc).dimensions.last().cloned().expect("the lock");
    assert!(last.alignment && last.refs == vec![DimRef::Plane(g(RIGHT)), DimRef::Form(g(BAR), Extent::End)]);
    // Locked, the bar's end follows Right when Width flexes it.
    let d = between(LEFT, RIGHT, [0.0, -700.0, 0.0]);
    doc.add_dimension(d.clone()).expect("added");
    doc.set_label(d.guid, Some("Width".into())).expect("labelled");
    let f = family(&doc);
    let values = f.values("Large", &BTreeMap::new()).expect("values");
    let flexed = f.flexed(&values).expect("flexed");
    let Expr::Number(to) = flexed.forms[0].to else { panic!("a number") };
    assert!((to - 700.0).abs() < 1e-6, "{to}");
}

#[test]
fn a_labelled_plane_dragged_changes_its_parameter_about_the_centre_and_a_refusal_asks() {
    let mut doc = boxed(json!([width(), equal_string_eq()]));
    // Large: Right at 700 (Left at -700: the least change from 500).
    assert!((offset(&doc, "Large", RIGHT) - 700.0).abs() < 1e-6);
    assert!(doc.drag_plane_or_ask(g(RIGHT), 900.0).is_none());
    let large = family(&doc).types["Large"]["Width"].as_f64().expect("a number");
    assert!((large - 1800.0).abs() < 1.0, "Width follows the drag, EQ about the centre: {large}");
    assert!((offset(&doc, "Large", LEFT) + 900.0).abs() < 1.0, "Left goes out as far, EQ");
    assert!(doc.undo(), "one step");
    assert!((offset(&doc, "Large", RIGHT) - 700.0).abs() < 1e-6);
}

fn equal_string_eq() -> Value {
    let mut d = equal_string();
    d["equal"] = json!(true);
    d
}

#[test]
fn remove_constraints_takes_a_dimensions_label_off_and_does_what_was_being_done_cancel_leaves_it() {
    let mut doc = boxed(json!([width()]));
    let ask = |doc: &mut FamilyDoc| {
        let why = Unsat { message: "Constraints are not satisfied".into(), dims: vec![0], over: false };
        doc.ask_unsatisfied(why, Retry::Patch(json!({})));
    };
    ask(&mut doc);
    let open = doc.dims.unsatisfied.clone().expect("asked");
    assert_eq!(open.dims, vec![family(&doc).dimensions[0].guid], "the dimension in it, by GUID");
    assert!(doc.answer_unsatisfied(false).is_none() && doc.dims.unsatisfied.is_none());
    assert!(family(&doc).dimensions[0].label.is_some(), "Cancel leaves it");
    ask(&mut doc);
    assert!(doc.answer_unsatisfied(true).is_none() && doc.dims.unsatisfied.is_none());
    assert!(family(&doc).dimensions[0].label.is_none(), "unlabelled");
}

#[test]
fn what_a_solve_answers_with_is_written_to_a_copy_and_only_what_differs_is_sent() {
    let doc = boxed(json!([]));
    let before = family(&doc).clone();
    assert_eq!(patch_between(&before, &before), json!({}), "nothing differs, nothing is sent");
    let mut after = before.clone();
    let values = before.values("Large", &BTreeMap::new()).expect("values");
    apply_edits(
        &mut after,
        &values,
        "Large",
        vec![Edit::Plane(g(LEFT), -700.0), Edit::End(0, Extent::End, 300.0), Edit::Parameter("Width".into(), 1234.0)],
    );
    let p = after.planes.iter().find(|p| p.guid == g(LEFT)).expect("Left");
    assert!((p.start[0] * p.frame().z[0] + 700.0).abs() < 1e-9, "moved along its normal: {:?}", p.start);
    assert_eq!(after.forms[0].to, Expr::Number(300.0));
    assert_eq!(after.types["Large"]["Width"], json!(1234.0));
    let patch = patch_between(&before, &after);
    let mut keys: Vec<&str> = patch.as_object().expect("an object").keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["forms", "ref_planes", "types"], "only the lists that differ");
    // A parameter that is no number is not written.
    let mut same = before.clone();
    apply_edits(&mut same, &values, "Large", vec![Edit::Parameter("Width".into(), f64::NAN)]);
    assert!(same == before);
}

fn mark(points: [P2; 2]) -> bimcraft_core::family::constraints::DimMark {
    bimcraft_core::family::constraints::DimMark {
        index: 0,
        points: points.to_vec(),
        along: P2(1.0, 0.0),
        across: P2(0.0, 1.0),
        lengths: vec![100.0],
        label: None,
        locked: vec![false],
        equal: false,
        alignment: false,
        kind: DimKind::Aligned,
    }
}

fn flat(p: P2) -> V {
    v(p.0 as f32, p.1 as f32)
}

#[test]
fn a_click_on_a_dimension_its_padlock_or_aligns_padlock_is_told_apart() {
    let m = mark([P2(0.0, 0.0), P2(100.0, 0.0)]);
    let mut dim = between(LEFT, RIGHT, [0.0, 0.0, 0.0]);
    dim.guid = g("33333333-3333-4333-8333-000000000001");
    let dims = [dim.clone()];
    let hit = |selected: Option<Guid>, align: Option<V>, p: V| clicked(std::slice::from_ref(&m), &dims, selected, align, &[], p, &flat);
    assert_eq!(hit(None, None, v(50.0, 1.0)), Some(Clicked::Select(dim.guid)), "its line");
    assert_eq!(hit(None, None, v(50.0, 40.0)), None, "nothing there");
    // Selected, the padlock under the segment is its own.
    let at = lock_at(&m, 0, &flat).expect("a padlock");
    assert_eq!(at, v(50.0, 16.0), "under the middle, toward the bottom of the page");
    assert_eq!(hit(Some(dim.guid), None, at), Some(Clicked::Lock(dim.guid, 0)));
    assert_eq!(hit(None, None, at), None, "unselected, it has none");
    // Align's padlock waiting is taken before anything.
    assert_eq!(hit(None, Some(v(10.0, 10.0)), v(11.0, 11.0)), Some(Clicked::AlignLock));
    assert!(lock_rect(at).contains(at));
}

#[test]
fn a_padlock_stands_clear_of_every_line_and_of_the_padlocks_taken_and_angles_read_to_two_places() {
    let line = [v(-50.0, 0.0), v(50.0, 0.0)];
    let first = padlock_spot(v(0.0, 0.0), v(1.0, 0.0), &|_| false, &[line], &[]);
    assert!(!crosses(line[0], line[1], lock_rect(first)), "{first:?}");
    let second = padlock_spot(v(0.0, 0.0), v(1.0, 0.0), &|_| false, &[line], &[first]);
    assert!(!lock_rect(first).intersects(lock_rect(second)) && !crosses(line[0], line[1], lock_rect(second)), "{second:?}");
    // A line through a rectangle's padlock: nothing hides the spot where a segment runs through it.
    assert!(crosses(v(0.0, 0.0), v(10.0, 10.0), lock_rect(v(5.0, 5.0))));
    assert_eq!((degrees(90.0), degrees(45.5), degrees(30.001)), ("90°".to_string(), "45.5°".to_string(), "30°".to_string()));
}
