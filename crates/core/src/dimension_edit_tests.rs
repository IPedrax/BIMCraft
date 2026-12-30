//! Typing values into dimensions: which reference stays, resizing one wall, equal chains, editing a dimension's
//! references, and the text that beats an equal chain's numbers.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{DimKind, Element, Id, Model};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn wall(s: &mut Session, points: Value) -> Id {
    run(s, "wall", json!({"points": points}))["ids"][0].as_u64().unwrap_or_default()
}

fn dimension(s: &mut Session, refs: Value, at: Value) -> Id {
    run(s, "dimension", json!({"refs": refs, "at": at}))["id"].as_u64().unwrap_or_default()
}

fn dim_of(s: &Session, id: Id) -> crate::model::Dimension {
    match s.model.elements.get(id) {
        Some(Element::Dimension(d)) => d.clone(),
        other => panic!("{id} is {other:?}"),
    }
}

fn values(s: &Session, id: Id) -> Vec<f64> {
    s.model.dimension_values(&dim_of(s, id))
}

fn wall_start(s: &Session, id: Id) -> f64 {
    s.model.wall(id).map_or(f64::NAN, |w| w.start.0)
}

fn wall_end(s: &Session, id: Id) -> f64 {
    s.model.wall(id).map_or(f64::NAN, |w| w.end.0)
}

/// Four walls running north, apart: their centre lines at the `xs`, and a dimension across them below.
fn chain(s: &mut Session, xs: &[f64]) -> (Vec<Id>, Id) {
    let walls: Vec<Id> = xs.iter().map(|&x| wall(s, json!([[x, 0], [x, 4000]]))).collect();
    let refs: Vec<Value> = walls.iter().map(|&w| json!({"id": w})).collect();
    let d = dimension(s, json!(refs), json!([(xs[0] + xs[xs.len() - 1]) / 2.0, -1000]));
    (walls, d)
}

#[test]
fn dimension_value_moves_the_first_reference_with_hold_end() {
    let mut s = Session::new();
    let a = wall(&mut s, json!([[0, 0], [0, 4000]]));
    let b = wall(&mut s, json!([[2000, 0], [2000, 4000]]));
    let d = dimension(&mut s, json!([{"id": a}, {"id": b}]), json!([1000, -1000]));
    let out = run(&mut s, "dimension_value", json!({"id": d, "value": 3000, "hold": "end"}));
    assert_eq!((wall_start(&s, a), wall_start(&s, b)), (-1000.0, 2000.0), "the first wall moved");
    assert_eq!(out["moved"], json!(a));
    assert_eq!(out["values"], json!([3000.0]));
    assert_eq!(values(&s, d), vec![3000.0]);
}

#[test]
fn dimension_value_moves_the_reference_named_by_hold() {
    let mut s = Session::new();
    let a = wall(&mut s, json!([[0, 0], [0, 4000]]));
    let b = wall(&mut s, json!([[2000, 0], [2000, 4000]]));
    let d = dimension(&mut s, json!([{"id": a}, {"id": b}]), json!([1000, -1000]));
    let out = run(&mut s, "dimension_value", json!({"id": d, "value": 3000, "hold": {"id": a}}));
    assert_eq!((wall_start(&s, a), wall_start(&s, b)), (0.0, 3000.0), "the second wall moved");
    assert_eq!(out["moved"], json!(b));
    assert_eq!(values(&s, d), vec![3000.0]);
}

#[test]
fn dimension_value_refuses_a_hold_that_isnt_an_end_of_the_segment() {
    let mut s = Session::new();
    let a = wall(&mut s, json!([[0, 0], [0, 4000]]));
    let b = wall(&mut s, json!([[2000, 0], [2000, 4000]]));
    let other = wall(&mut s, json!([[5000, 0], [5000, 4000]]));
    let d = dimension(&mut s, json!([{"id": a}, {"id": b}]), json!([1000, -1000]));
    let e = err(&mut s, "dimension_value", json!({"id": d, "value": 3000, "hold": {"id": other}}));
    assert!(e.contains("hold"), "{e}");
    assert_eq!((wall_start(&s, a), wall_start(&s, b), wall_start(&s, other)), (0.0, 2000.0, 5000.0), "as it was");
}

#[test]
fn dimension_value_resizes_a_free_wall_symmetrically() {
    let mut s = Session::new();
    let w = wall(&mut s, json!([[0, 0], [4000, 0]]));
    let d = dimension(&mut s, json!([{"id": w, "point": "start"}, {"id": w, "point": "end"}]), json!([2000, -1000]));
    let out = run(&mut s, "dimension_value", json!({"id": d, "value": 6000}));
    assert_eq!((wall_start(&s, w), wall_end(&s, w)), (-1000.0, 5000.0), "each end moved 1000");
    assert_eq!(out["values"], json!([6000.0]));
}

#[test]
fn dimension_value_resizes_a_wall_joined_at_one_end() {
    let mut s = Session::new();
    let w = wall(&mut s, json!([[0, 0], [4000, 0]]));
    let _other = wall(&mut s, json!([[0, 0], [0, 3000]]));
    let d = dimension(&mut s, json!([{"id": w, "point": "start"}, {"id": w, "point": "end"}]), json!([2000, -1000]));
    run(&mut s, "dimension_value", json!({"id": d, "value": 6000}));
    assert_eq!((wall_start(&s, w), wall_end(&s, w)), (0.0, 6000.0), "the free end moved alone");
}

#[test]
fn dimension_value_resizes_a_wall_joined_at_both_ends() {
    let mut s = Session::new();
    let w = wall(&mut s, json!([[0, 0], [4000, 0]]));
    wall(&mut s, json!([[0, 0], [0, 3000]]));
    wall(&mut s, json!([[4000, 0], [4000, 3000]]));
    let d = dimension(&mut s, json!([{"id": w, "point": "start"}, {"id": w, "point": "end"}]), json!([2000, -1000]));
    run(&mut s, "dimension_value", json!({"id": d, "value": 6000}));
    assert_eq!((wall_start(&s, w), wall_end(&s, w)), (-1000.0, 5000.0), "both ends moved half");
    assert_eq!(values(&s, d), vec![6000.0]);
}

#[test]
fn dimension_value_refuses_the_two_faces_of_one_wall() {
    let mut s = Session::new();
    let w = wall(&mut s, json!([[0, 0], [4000, 0]]));
    let d = dimension(&mut s, json!([{"id": w, "face": "left"}, {"id": w, "face": "right"}]), json!([2000, -1000]));
    let before = s.model.wall(w).cloned();
    let e = err(&mut s, "dimension_value", json!({"id": d, "value": 6000}));
    assert!(e.contains("thickness") && e.contains("Wall Type"), "{e}");
    assert_eq!(s.model.wall(w).cloned(), before, "the wall is as it was");
}

#[test]
fn dimension_value_refuses_a_door_width() {
    let mut s = Session::new();
    wall(&mut s, json!([[0, 0], [6000, 0]]));
    let door = run(&mut s, "door", json!({"at": [3000, 0]}))["id"].as_u64().unwrap_or_default();
    let d = dimension(&mut s, json!([{"id": door, "face": "start"}, {"id": door, "face": "end"}]), json!([3000, -1000]));
    let e = err(&mut s, "dimension_value", json!({"id": d, "value": 1200}));
    assert!(e.contains("type"), "{e}");
}

#[test]
fn pressing_equal_keeps_the_ends_and_spreads_inner_references_evenly() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 2000.0, 5000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    assert_eq!((wall_start(&s, w[0]), wall_start(&s, w[1]), wall_start(&s, w[2])), (0.0, 2500.0, 5000.0));
    assert_eq!(values(&s, d), vec![2500.0, 2500.0]);
    // Already even: nothing moves.
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    assert_eq!(wall_start(&s, w[1]), 2500.0);
}

#[test]
fn dimension_value_with_equal_sets_every_segment_and_anchors_the_first_end() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 2000.0, 5000.0, 9000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    let out = run(&mut s, "dimension_value", json!({"id": d, "value": 4000, "hold": "start"}));
    assert_eq!(values(&s, d), vec![4000.0, 4000.0, 4000.0]);
    assert_eq!((wall_start(&s, w[0]), wall_start(&s, w[3])), (0.0, 12000.0), "the first end stayed, the last moved");
    assert_eq!(out["by"], json!(3000.0));
}

#[test]
fn dimension_value_with_equal_anchors_the_last_end() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 2000.0, 5000.0, 9000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    run(&mut s, "dimension_value", json!({"id": d, "value": 4000, "hold": "end"}));
    assert_eq!(values(&s, d), vec![4000.0, 4000.0, 4000.0]);
    assert_eq!((wall_start(&s, w[0]), wall_start(&s, w[3])), (-3000.0, 9000.0), "the last end stayed, the first moved");
}

#[test]
fn dimension_value_with_equal_both_ends() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 2000.0, 5000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    run(&mut s, "dimension_value", json!({"id": d, "value": 2500, "hold": "both"}));
    assert_eq!((wall_start(&s, w[0]), wall_start(&s, w[1]), wall_start(&s, w[2])), (0.0, 2500.0, 5000.0));
    assert_eq!(values(&s, d), vec![2500.0, 2500.0]);
    // A value that would move both ends is refused, and the model is as it was.
    let e = err(&mut s, "dimension_value", json!({"id": d, "value": 3000, "hold": "both"}));
    assert!(e.contains("both ends"), "{e}");
    assert_eq!(values(&s, d), vec![2500.0, 2500.0]);
}

#[test]
fn dimension_value_with_equal_and_locks_updates_every_lock() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 2000.0, 5000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": [0, 1]}));
    run(&mut s, "dimension_value", json!({"id": d, "value": 4000, "hold": "start"}));
    assert_eq!(values(&s, d), vec![4000.0, 4000.0]);
    assert!(dim_of(&s, d).locked.iter().all(|l| (l.length - 4000.0).abs() < 0.01));
    assert_eq!((wall_start(&s, w[0]), wall_start(&s, w[2])), (0.0, 8000.0));
}

#[test]
fn dimension_value_with_equal_refuses_an_inner_hold() {
    let mut s = Session::new();
    let (_, d) = chain(&mut s, &[0.0, 2000.0, 5000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    let inner = dim_of(&s, d).refs[1];
    let e = err(&mut s, "dimension_value", json!({"id": d, "value": 4000, "hold": inner}));
    assert!(e.contains("ends"), "{e}");
}

#[test]
fn editing_refs_remaps_locks_and_texts() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 2000.0, 5000.0, 9000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": [1]}));
    run(&mut s, "dimension_text", json!({"id": d, "segment": 2, "replace": "A"}));
    // Drop the first reference: the old segment 1 (walls 2 and 3) is the new segment 0, and the old text's (3 and 4), 1.
    let out = run(&mut s, "dimension", json!({"id": d, "refs": [{"id": w[1]}, {"id": w[2]}, {"id": w[3]}]}));
    assert_eq!(out["values"], json!([3000.0, 4000.0]));
    let edited = dim_of(&s, d);
    assert_eq!(edited.locked.iter().map(|l| l.segment).collect::<Vec<_>>(), vec![0]);
    assert_eq!(edited.texts.iter().map(|t| t.segment).collect::<Vec<_>>(), vec![1]);
    assert_eq!(edited.refs.len(), 3);
}

#[test]
fn editing_refs_drops_locks_of_a_removed_pair() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 2000.0, 5000.0, 9000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": [0, 1]}));
    run(&mut s, "dimension", json!({"id": d, "refs": [{"id": w[1]}, {"id": w[2]}, {"id": w[3]}]}));
    let edited = dim_of(&s, d);
    assert_eq!(edited.locked.iter().map(|l| l.segment).collect::<Vec<_>>(), vec![0], "the removed pair's lock is gone");
}

#[test]
fn editing_refs_refuses_an_alignment_lock() {
    let mut s = Session::new();
    let a = wall(&mut s, json!([[0, 0], [0, 4000]]));
    let b = wall(&mut s, json!([[500, 6000], [500, 9000]]));
    let out = run(&mut s, "align", json!({"id": b, "reference": [[0, 0], [0, 4000]], "line": [[500, 6000], [500, 9000]], "lock": true}));
    let lock = out["lock"].as_u64().unwrap_or_default();
    let e = err(&mut s, "dimension", json!({"id": lock, "refs": [{"id": a}, {"id": b}]}));
    assert!(e.contains("alignment"), "{e}");
    assert!(matches!(s.model.elements.get(lock), Some(Element::Dimension(d)) if d.kind == DimKind::Aligned));
}

#[test]
fn editing_refs_refuses_fewer_than_two_refs_and_duplicates() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 2000.0, 5000.0]);
    let e = err(&mut s, "dimension", json!({"id": d, "refs": [{"id": w[0]}]}));
    assert!(e.contains("two"), "{e}");
    let e = err(&mut s, "dimension", json!({"id": d, "refs": [{"id": w[0]}, {"id": w[0]}]}));
    assert!(e.contains("duplicate"), "{e}");
    assert_eq!(dim_of(&s, d).refs.len(), 3, "as it was");
}

#[test]
fn editing_refs_keeps_equal_and_its_segments() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 2000.0, 5000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    let e = err(&mut s, "dimension", json!({"id": d, "refs": [{"id": w[0]}, {"id": w[1]}]}));
    assert!(e.contains("two segments"), "{e}");
    run(&mut s, "dimension", json!({"id": d, "refs": [{"id": w[0]}, {"id": w[1]}, {"id": w[2]}]}));
    assert!(dim_of(&s, d).equal);
    assert_eq!(values(&s, d), vec![2500.0, 2500.0]);
}

#[test]
fn a_segment_text_override_replaces_the_number() {
    let mut s = Session::new();
    let (_, d) = chain(&mut s, &[0.0, 2000.0, 5000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    let labels = crate::commands::element_json(&s.model, d)["labels"].clone();
    assert_eq!(labels, json!(["EQ", "EQ"]), "an equal chain prints its type's Equality Text");
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": false}));
    let out = run(&mut s, "dimension_text", json!({"id": d, "segment": 0, "replace": "X"}));
    assert_eq!(out["labels"], json!(["X", "2500"]), "the replacement beats the number");
    // Clearing it brings back the true number.
    let out = run(&mut s, "dimension_text", json!({"id": d, "segment": 0, "replace": ""}));
    assert_eq!(out["labels"], json!(["2500", "2500"]));
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": false}));
    let labels = crate::commands::element_json(&s.model, d)["labels"].clone();
    assert_eq!(labels, json!(["2500", "2500"]));
}

/// The model's own check finds nothing wrong after every command these tests ran.
#[test]
fn every_edit_leaves_a_model_that_checks() {
    let mut s = Session::new();
    let _: &Model = &s.model;
    let (_, d) = chain(&mut s, &[0.0, 2000.0, 5000.0, 9000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    run(&mut s, "dimension_value", json!({"id": d, "value": 3000, "hold": "start"}));
    run(&mut s, "dimension_text", json!({"id": d, "segment": 1, "prefix": "~"}));
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn wall_length_resizes_a_free_wall_evenly() {
    let mut s = Session::new();
    let w = wall(&mut s, json!([[0, 0], [4000, 0]]));
    let out = run(&mut s, "wall_length", json!({"id": w, "value": 6000}));
    assert_eq!((wall_start(&s, w), wall_end(&s, w)), (-1000.0, 5000.0));
    assert_eq!(out["length"], json!(6000.0));
}

#[test]
fn wall_length_moves_only_the_free_end_when_one_is_joined() {
    let mut s = Session::new();
    let w = wall(&mut s, json!([[0, 0], [4000, 0]]));
    wall(&mut s, json!([[0, 0], [0, 3000]]));
    run(&mut s, "wall_length", json!({"id": w, "value": 6000}));
    assert_eq!((wall_start(&s, w), wall_end(&s, w)), (0.0, 6000.0));
}

#[test]
fn wall_length_moves_both_joined_ends_evenly() {
    let mut s = Session::new();
    let w = wall(&mut s, json!([[0, 0], [4000, 0]]));
    wall(&mut s, json!([[0, 0], [0, 3000]]));
    wall(&mut s, json!([[4000, 0], [4000, 3000]]));
    run(&mut s, "wall_length", json!({"id": w, "value": 6000}));
    assert_eq!((wall_start(&s, w), wall_end(&s, w)), (-1000.0, 5000.0));
}

#[test]
fn deleting_a_segment_leaves_the_chains_either_side_measuring_their_own_references() {
    let mut s = Session::new();
    let (_, d) = chain(&mut s, &[0.0, 2000.0, 5000.0, 9000.0]);
    let out = run(&mut s, "dimension_segment", json!({"id": d, "segment": 1}));
    assert_eq!(out["values"], json!([2000.0]), "the left chain keeps its own references");
    let right = out["right"].as_u64().unwrap_or_default();
    assert_eq!(dim_of(&s, right).refs.len(), 2);
    assert_eq!(out["right_values"], json!([4000.0]), "the right chain keeps its own references");
    assert_eq!(dim_of(&s, d).refs.len(), 2);
}

#[test]
fn deleting_the_last_segment_of_a_chain_keeps_the_other_references() {
    let mut s = Session::new();
    let (_, d) = chain(&mut s, &[0.0, 2000.0, 5000.0, 9000.0]);
    let out = run(&mut s, "dimension_segment", json!({"id": d, "segment": 2}));
    assert_eq!(out["values"], json!([2000.0, 3000.0]));
    assert!(out.get("right").is_none());
    assert_eq!(dim_of(&s, d).refs.len(), 3);
}

#[test]
fn deleting_the_first_segment_of_a_chain_keeps_the_other_references() {
    let mut s = Session::new();
    let (_, d) = chain(&mut s, &[0.0, 2000.0, 5000.0, 9000.0]);
    let out = run(&mut s, "dimension_segment", json!({"id": d, "segment": 0}));
    assert_eq!(out["values"], json!([3000.0, 4000.0]));
    assert!(out.get("right").is_none());
    assert_eq!(dim_of(&s, d).refs.len(), 3);
}

#[test]
fn deleting_a_single_segment_dimension_takes_the_dimension_away() {
    let mut s = Session::new();
    let a = wall(&mut s, json!([[0, 0], [0, 4000]]));
    let b = wall(&mut s, json!([[2000, 0], [2000, 4000]]));
    let d = dimension(&mut s, json!([{"id": a}, {"id": b}]), json!([1000, -1000]));
    run(&mut s, "dimension_segment", json!({"id": d, "segment": 0}));
    assert!(s.model.elements.get(d).is_none());
}

#[test]
fn deleting_a_segment_of_an_equal_chain_turns_its_equality_off_when_one_is_left() {
    let mut s = Session::new();
    let (_, d) = chain(&mut s, &[0.0, 2000.0, 5000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    run(&mut s, "dimension_segment", json!({"id": d, "segment": 0}));
    let edited = dim_of(&s, d);
    assert_eq!(edited.refs.len(), 2);
    assert!(!edited.equal);
    assert_eq!(values(&s, d), vec![2500.0]);
}

#[test]
fn resizing_by_a_walls_face_corners_works_where_its_ends_are_joined() {
    let mut s = Session::new();
    let w = wall(&mut s, json!([[0, 0], [4000, 0]]));
    wall(&mut s, json!([[0, 0], [0, 3000]]));
    wall(&mut s, json!([[4000, 0], [4000, 3000]]));
    let d = dimension(
        &mut s,
        json!([{"id": w, "face": "left", "point": "start"}, {"id": w, "face": "left", "point": "end"}]),
        json!([2000, -1000]),
    );
    run(&mut s, "dimension_value", json!({"id": d, "value": 3500}));
    let v = values(&s, d)[0];
    assert!((v - 3500.0).abs() < 0.02, "{v}");
    assert!(wall_start(&s, w) > 0.0 && wall_end(&s, w) < 4000.0, "both joined ends moved in");
}

#[test]
fn a_dimension_between_a_walls_end_faces_resizes_it() {
    let mut s = Session::new();
    let w = wall(&mut s, json!([[0, 0], [4000, 0]]));
    wall(&mut s, json!([[0, 0], [0, 3000]]));
    wall(&mut s, json!([[4000, 0], [4000, 3000]]));
    let d = dimension(&mut s, json!([{"id": w, "face": "start"}, {"id": w, "face": "end"}]), json!([2000, -1000]));
    run(&mut s, "dimension_value", json!({"id": d, "value": 3500}));
    let v = values(&s, d)[0];
    assert!((v - 3500.0).abs() < 0.02, "{v}");
}

#[test]
fn a_dimension_from_an_end_face_to_the_other_end_resizes_it() {
    let mut s = Session::new();
    let w = wall(&mut s, json!([[0, 0], [4000, 0]]));
    wall(&mut s, json!([[0, 0], [0, 3000]]));
    wall(&mut s, json!([[4000, 0], [4000, 3000]]));
    let d = dimension(&mut s, json!([{"id": w, "face": "start"}, {"id": w, "point": "end"}]), json!([2000, -1000]));
    run(&mut s, "dimension_value", json!({"id": d, "value": 3500}));
    let v = values(&s, d)[0];
    assert!((v - 3500.0).abs() < 0.02, "{v}");
}

/// Which segments of dimension `id` are locked, and the word each of its segments has of its own.
fn own(s: &Session, id: Id) -> (Vec<usize>, Vec<(usize, String)>) {
    let d = dim_of(s, id);
    (d.locked.iter().map(|l| l.segment).collect(), d.texts.iter().map(|t| (t.segment, t.replace.clone())).collect())
}

/// Five walls and a string across them, the 1200 between the second and the third locked and lettered.
fn five(s: &mut Session) -> (Vec<Id>, Id) {
    let (w, d) = chain(s, &[0.0, 3000.0, 4200.0, 9000.0, 14000.0]);
    run(s, "dimension_constraint", json!({"id": d, "locked": [1]}));
    run(s, "dimension_text", json!({"id": d, "segment": 1, "replace": "CLEAR"}));
    (w, d)
}

fn starts(s: &Session, w: &[Id]) -> Vec<f64> {
    w.iter().map(|&w| wall_start(s, w)).collect()
}

fn on(segment: usize) -> (Vec<usize>, Vec<(usize, String)>) {
    (vec![segment], vec![(segment, "CLEAR".into())])
}

#[test]
fn a_door_deleted_leaves_the_locked_length_between_the_others_and_the_house_as_wide() {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true}));
    let east = w["ids"][1].as_u64().unwrap_or_default();
    let left = run(&mut s, "door", json!({"at": [1000, 0]}))["id"].as_u64().unwrap_or_default();
    run(&mut s, "door", json!({"at": [4000, 0]}));
    let d = dimension(&mut s, json!([[0, 2000], [1000, 0], [4000, 0], [6000, 2000]]), json!([3000, -1000]));
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": [1]}));
    run(&mut s, "delete", json!({"ids": [left]}));
    assert_eq!(wall_start(&s, east), 6000.0, "no wall moved");
    assert_eq!((values(&s, d), own(&s, d).0), (vec![4000.0, 2000.0], vec![]), "the lock went with the door it was to");
}

#[test]
fn a_wall_deleted_before_a_locked_segment_leaves_its_lock_and_its_text_on_it() {
    for command in ["delete", "cut_to_clipboard"] {
        let mut s = Session::new();
        let (w, d) = five(&mut s);
        let r = run(&mut s, command, json!({"ids": [w[0]]}));
        assert!(r["warning"].is_null() && r["dimensions_lost"].is_null(), "nothing of it went: {r}");
        assert_eq!(starts(&s, &w[1..]), [3000.0, 4200.0, 9000.0, 14000.0], "{command}: nothing moved");
        assert_eq!(own(&s, d), on(0), "{command}");
        // It still holds the two it was put between.
        run(&mut s, "move", json!({"ids": [w[1]], "by": [100, 0]}));
        assert_eq!(starts(&s, &w[1..]), [3100.0, 4300.0, 9000.0, 14000.0]);
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
        assert_eq!(own(&s, d), on(1), "{command} undone");
        // One of its own two deleted, both go.
        let r = run(&mut s, command, json!({"ids": [w[2]]}));
        assert_eq!((starts(&s, &[w[1], w[3]]), own(&s, d)), (vec![3000.0, 9000.0], (vec![], vec![])));
        // And the reply says it, the dimension maybe being in a view nobody looks at.
        let says = r["warning"].as_str().unwrap_or_default();
        assert!(says.contains(&format!("dimension {d}")) && says.contains("lost a lock") && says.contains("typed text"), "{command}: {r}");
        // The window's note goes to it by this.
        assert_eq!(r["dimensions_lost"], json!([{"id": d, "view": 100000, "on": [w[0], w[1], w[3], w[4]], "deleted": false}]), "{command}");
    }
}

#[test]
fn a_wall_moved_past_a_locked_segment_leaves_its_lock_and_its_text_on_it() {
    let mut s = Session::new();
    let (w, d) = five(&mut s);
    run(&mut s, "move", json!({"ids": [w[0]], "by": [6000, 0]}));
    assert_eq!((starts(&s, &w), own(&s, d)), (vec![6000.0, 3000.0, 4200.0, 9000.0, 14000.0], on(0)));
    run(&mut s, "move", json!({"ids": [w[0]], "by": [-6000, 0]}));
    assert_eq!((starts(&s, &w), own(&s, d)), (vec![0.0, 3000.0, 4200.0, 9000.0, 14000.0], on(1)));
    // Between the locked two there is no segment left to lock: refused, saying so, and nothing moves.
    let e = err(&mut s, "move", json!({"ids": [w[0]], "by": [3500, 0]}));
    assert!(e.contains("between") && e.contains("1200"), "{e}");
    assert_eq!((starts(&s, &w), own(&s, d)), (vec![0.0, 3000.0, 4200.0, 9000.0, 14000.0], on(1)));
    // Unlocked, it goes there, and the word goes with the number that isn't there any more.
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": []}));
    run(&mut s, "move", json!({"ids": [w[0]], "by": [3500, 0]}));
    assert_eq!(own(&s, d), (vec![], vec![]));
}

#[test]
fn a_lock_that_would_carry_a_wall_past_another_is_refused_and_moves_neither() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 1000.0, 1500.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": [0]}));
    let e = err(&mut s, "move", json!({"ids": [w[0]], "by": [700, 0]}));
    assert!(e.contains("between"), "{e}");
    assert_eq!(starts(&s, &w), [0.0, 1000.0, 1500.0]);
    run(&mut s, "move", json!({"ids": [w[0]], "by": [300, 0]}));
    assert_eq!(starts(&s, &w), [300.0, 1300.0, 1500.0]);
}

#[test]
fn a_reference_added_before_a_locked_segment_leaves_its_lock_and_its_text_on_it() {
    let mut s = Session::new();
    let (w, d) = five(&mut s);
    let new = wall(&mut s, json!([[1000, 0], [1000, 4000]]));
    let mut refs = json!(dim_of(&s, d).refs);
    let more = json!({"id": s.model.guid(new), "face": "centre"});
    refs.as_array_mut().unwrap_or_else(|| panic!("a list")).push(more);
    run(&mut s, "modify", json!({"id": d, "refs": refs}));
    assert_eq!((starts(&s, &w), own(&s, d)), (vec![0.0, 3000.0, 4200.0, 9000.0, 14000.0], on(2)));
}

#[test]
fn a_string_mirrored_or_turned_about_with_its_walls_keeps_its_lock_and_its_text() {
    for (command, p) in [("mirror", json!({"axis": [[20000, 0], [20000, 1000]]})), ("rotate", json!({"about": [20000, 0], "angle": 180}))] {
        for copy in [false, true] {
            let mut s = Session::new();
            let (w, d) = five(&mut s);
            let mut p = p.clone();
            p["ids"] = json!(w.iter().chain([&d]).collect::<Vec<_>>());
            p["copy"] = json!(copy);
            let out = run(&mut s, command, p);
            let made = if copy { out["ids"].as_array().and_then(|a| a.last()).and_then(Value::as_u64).unwrap_or_default() } else { d };
            assert_eq!(values(&s, made), [5000.0, 4800.0, 1200.0, 3000.0], "{command}, copy: {copy}");
            // A copy's locks are the original's alone, or its own on the same segment; its words are on it.
            let (locks, words) = own(&s, made);
            assert_eq!(words, on(2).1, "{command}, copy: {copy}");
            assert!(locks == [2] || copy && locks.is_empty(), "{command}, copy: {copy}: {locks:?}");
            assert_eq!(own(&s, d), if copy { on(1) } else { on(2) }, "{command}, copy: {copy}");
        }
    }
}

#[test]
fn an_equal_string_left_with_one_segment_is_no_longer_kept_equal() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 3000.0, 6000.0]);
    run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    run(&mut s, "delete", json!({"ids": [w[0]]}));
    assert_eq!((values(&s, d), dim_of(&s, d).equal), (vec![3000.0], false));
}

#[test]
fn an_ordinates_words_stay_on_their_own_witness_lines() {
    let mut s = Session::new();
    let (w, d) = chain(&mut s, &[0.0, 3000.0, 4200.0, 9000.0]);
    let name = dim_of(&s, d).type_name;
    run(&mut s, "dimension_type", json!({"name": name, "string": "ordinate"}));
    run(&mut s, "dimension_text", json!({"id": d, "segment": 3, "replace": "END"}));
    run(&mut s, "delete", json!({"ids": [w[1]]}));
    assert_eq!(own(&s, d).1, [(2, "END".to_string())]);
}
