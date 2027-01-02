//! Merge Dimension Strings, driven through the command.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Dimension, Element, Id};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

/// Walls running north at the `xs`, from y 0 to 3000.
fn walls(s: &mut Session, xs: &[f64]) -> Vec<Id> {
    xs.iter().map(|x| run(s, "wall", json!({"points": [[x, 0], [x, 3000]]}))["ids"][0].as_u64().unwrap()).collect()
}

fn dim(s: &mut Session, walls: &[Id], y: f64) -> Id {
    let refs: Vec<Value> = walls.iter().map(|w| json!({"id": w})).collect();
    run(s, "dimension", json!({"refs": refs, "at": [500, y]}))["id"].as_u64().unwrap()
}

fn of(s: &Session, id: Id) -> Dimension {
    match s.model.elements.get(id) {
        Some(Element::Dimension(d)) => d.clone(),
        e => panic!("{id} is {e:?}"),
    }
}

fn values(s: &Session, id: Id) -> Vec<f64> {
    s.model.dimension_values(&of(s, id)).iter().map(|v| v.round()).collect()
}

#[test]
fn strings_become_one_on_the_line_nearest_the_walls_with_the_gap_measured() {
    let mut s = Session::new();
    let w = walls(&mut s, &[0.0, 1000.0, 2500.0, 6000.0, 7000.0]);
    // Two that share a wall, and one apart from them: the second is the nearest to the walls.
    let far = dim(&mut s, &w[0..2], -2000.0);
    let near = dim(&mut s, &w[1..3], -600.0);
    let other = dim(&mut s, &w[3..5], -1200.0);
    let r = run(&mut s, "merge_dimensions", json!({"ids": [far, near, other]}));
    assert_eq!(r["id"], near, "{r}");
    assert_eq!(values(&s, near), [1000.0, 1500.0, 3500.0, 1000.0], "2500 to 6000 was measured by none");
    assert_eq!((of(&s, near).refs.len(), of(&s, near).at.1), (5, -600.0), "the wall two of them measured to is there once");
    assert!(s.model.elements.get(far).is_none() && s.model.elements.get(other).is_none());
    run(&mut s, "undo", json!({}));
    assert_eq!((values(&s, far), values(&s, near)), (vec![1000.0], vec![1500.0]), "one step");
}

#[test]
fn nearest_counts_from_either_side_and_an_overall_string_gives_its_ends() {
    let mut s = Session::new();
    let w = walls(&mut s, &[0.0, 1000.0, 2500.0]);
    let overall = dim(&mut s, &[w[0], w[2]], 3500.0);
    let parts = dim(&mut s, &w, 5000.0);
    run(&mut s, "merge_dimensions", json!({"ids": [parts, overall]}));
    assert_eq!(values(&s, overall), [1000.0, 1500.0]);
}

#[test]
fn locks_and_texts_follow_their_segments_and_what_is_divided_is_let_go() {
    let mut s = Session::new();
    let w = walls(&mut s, &[0.0, 1000.0, 2500.0]);
    let a = dim(&mut s, &w[0..2], -600.0);
    let b = dim(&mut s, &w[1..3], -900.0);
    let whole = dim(&mut s, &[w[0], w[2]], -1500.0);
    run(&mut s, "dimension_text", json!({"id": b, "suffix": " clear"}));
    for id in [b, whole] {
        run(&mut s, "dimension_constraint", json!({"id": id, "locked": [0]}));
    }
    let r = run(&mut s, "merge_dimensions", json!({"ids": [a, b, whole]}));
    assert_eq!(r["released"], 1, "the overall length is two segments now: {r}");
    let d = of(&s, a);
    assert_eq!(d.locked.iter().map(|l| (l.segment, l.length)).collect::<Vec<_>>(), [(1, 1500.0)]);
    assert_eq!((d.text(0, "suffix"), d.text(1, "suffix")), ("", " clear"));
}

#[test]
fn what_makes_no_one_string_is_refused() {
    let mut s = Session::new();
    let w = walls(&mut s, &[0.0, 1000.0, 2500.0]);
    let across: Vec<Id> =
        [5000.0, 6000.0].map(|y| run(&mut s, "wall", json!({"points": [[0, y], [3000, y]]}))["ids"][0].as_u64().unwrap()).to_vec();
    let a = dim(&mut s, &w[0..2], -600.0);
    let north = dim(&mut s, &across, 0.0);
    let refs = json!([{"id": w[1]}, {"id": w[2]}]);
    let upstairs = run(&mut s, "dimension", json!({"refs": refs, "at": [500, -600], "view": 100001}));
    let mut refused = vec![
        (json!({"ids": [a, north]}), "only parallel ones merge"),
        (json!({"ids": [a]}), "two dimensions or more"),
        (json!({"ids": [a, a]}), "two dimensions or more"),
        (json!({"ids": [a, w[0]]}), "isn't a dimension"),
        (json!({"ids": []}), "two dimensions or more"),
    ];
    if let Some(id) = upstairs["id"].as_u64() {
        refused.push((json!({"ids": [a, id]}), "different views"));
    }
    for (p, says) in refused {
        let e = s.execute("merge_dimensions", &p).err().unwrap_or_else(|| panic!("{p} was accepted"));
        assert!(e.contains(says), "{p}: {e}");
    }
    run(&mut s, "pin", json!({"ids": [a]}));
    let b = dim(&mut s, &w[1..3], -900.0);
    assert!(s.execute("merge_dimensions", &json!({"ids": [a, b]})).unwrap_err().contains("pinned"));
}
