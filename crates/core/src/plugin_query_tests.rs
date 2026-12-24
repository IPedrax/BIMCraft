//! Compact plugin queries in the host: optional `elements` parameters (`count_only`, `only`, `categories`) and the
//! batched `box_hits` command.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn ids(v: &Value) -> Vec<u64> {
    v["elements"].as_array().unwrap().iter().map(|e| e["id"].as_u64().unwrap()).collect()
}

fn keys(v: &Value) -> Vec<String> {
    let mut keys: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    keys
}

/// A house 8000 x 6000 with four walls, a door and a room; the wall ids.
fn house(s: &mut Session) -> Vec<u64> {
    let walls = run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let walls: Vec<u64> = walls["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    run(s, "door", json!({"at": [2000, 0]}));
    run(s, "room", json!({"point": [4000, 3000], "name": "Living"}));
    walls
}

#[test]
fn elements_count_only_returns_count_without_a_page_and_ignores_paging() {
    let mut s = Session::new();
    house(&mut s);
    let all = run(&mut s, "elements", json!({}));
    let count = all["count"].clone();
    assert!(count.as_u64().unwrap() >= 5, "{all}");
    let c = run(&mut s, "elements", json!({"count_only": true}));
    assert_eq!(c, json!({"count": count}), "count_only has only count: {c}");
    let paged = run(&mut s, "elements", json!({"count_only": true, "limit": 1, "offset": 2}));
    assert_eq!(paged, c, "limit and offset don't affect count_only");
    let walls = run(&mut s, "elements", json!({"category": "wall", "count_only": true}));
    assert_eq!(walls, json!({"count": 4}));
    let filtered = run(&mut s, "elements", json!({"categories": ["wall", "door"], "count_only": true}));
    assert_eq!(filtered, json!({"count": 5}), "categories combine with count_only");
    // With bounds it keeps `without_3d_bounds` and no page, exactly as the paged query reports them.
    let box_ = json!([[-1000, -1000, -1000], [9000, 7000, 5000]]);
    let full = run(&mut s, "elements", json!({"bounds": box_}));
    let compact = run(&mut s, "elements", json!({"bounds": box_, "count_only": true}));
    assert_eq!(compact["count"], full["count"]);
    assert_eq!(compact["without_3d_bounds"], full["without_3d_bounds"]);
    assert!(compact.get("elements").is_none() && compact.get("returned").is_none(), "{compact}");
    assert_eq!(compact.as_object().unwrap().len(), 2, "{compact}");
    // A type error and the incompatible combination are refused.
    let e = err(&mut s, "elements", json!({"count_only": "yes"}));
    assert!(e.contains("count_only"), "{e}");
    let e = err(&mut s, "elements", json!({"count_only": true, "only": ["id"]}));
    assert!(e.contains("count_only") && e.contains("only"), "{e}");
}

#[test]
fn elements_only_keeps_the_requested_fields_and_always_the_id() {
    let mut s = Session::new();
    house(&mut s);
    let all = run(&mut s, "elements", json!({}));
    let limited = run(&mut s, "elements", json!({"category": "wall", "only": ["thickness"], "limit": 1}));
    assert_eq!((limited["count"].clone(), limited["returned"].clone()), (json!(4), json!(1)), "{limited}");
    let e = &limited["elements"][0];
    assert_eq!(keys(e), ["id", "thickness"], "{e}");
    assert!(e.get("guid").is_none() && e.get("length").is_none(), "{e}");
    assert!(e["thickness"].is_number(), "{e}");
    // Missing keys are left out, and `id` stays when it isn't listed.
    let missing = run(&mut s, "elements", json!({"category": "wall", "only": ["length", "not_a_field"], "limit": 1}));
    let e = &missing["elements"][0];
    assert_eq!(keys(e), ["id", "length"], "{e}");
    assert_eq!(all["count"], json!(run(&mut s, "elements", json!({"only": ["id"]}))["count"]), "only changes no count");
    for (p, why) in [
        (json!({"only": []}), "empty"),
        (json!({"only": "id"}), "string"),
        (json!({"only": ["id", "id"]}), "duplicate"),
        (json!({"only": [5]}), "number"),
        (json!({"only": ["x".repeat(65)]}), "long"),
    ] {
        let e = err(&mut s, "elements", p);
        assert!(e.contains("`only`"), "{why}: {e}");
    }
    let many: Vec<String> = (0..33).map(|i| format!("field_{i}")).collect();
    let e = err(&mut s, "elements", json!({"only": many}));
    assert!(e.contains("`only`"), "{e}");
}

#[test]
fn elements_categories_lists_them_together_with_filters_and_paging() {
    let mut s = Session::new();
    let walls = house(&mut s);
    let all = run(&mut s, "elements", json!({"categories": ["wall", "door"]}));
    let mut want: Vec<u64> = ids(&run(&mut s, "elements", json!({"category": "wall"})));
    want.extend(ids(&run(&mut s, "elements", json!({"category": "door"}))));
    want.sort_unstable();
    assert_eq!(ids(&all), want, "union in model order");
    assert_eq!((all["count"].clone(), all["returned"].clone()), (json!(5), json!(5)));
    let page = run(&mut s, "elements", json!({"categories": ["wall", "door"], "limit": 2, "offset": 1}));
    assert_eq!((page["count"].clone(), page["returned"].clone()), (json!(5), json!(2)));
    assert_eq!(ids(&page), want[1..3].to_vec());
    // The other filters still apply to the listed categories.
    let hosted = run(&mut s, "elements", json!({"categories": ["wall", "door"], "host": walls[0]}));
    assert_eq!(ids(&hosted), ids(&run(&mut s, "elements", json!({"category": "door"}))));
    // A field of only some listed categories (the project parameter) still matches those that have it.
    run(&mut s, "parameter", json!({"name": "Fire Rating", "categories": ["wall"], "kind": "text"}));
    run(&mut s, "modify", json!({"ids": [walls[0]], "params": {"Fire Rating": "2 h"}}));
    let rated = run(&mut s, "elements", json!({"categories": ["wall", "door"], "field": "Fire Rating", "value": "2 h"}));
    assert_eq!(ids(&rated), [walls[0]]);
    let present = run(&mut s, "elements", json!({"categories": ["wall", "door"], "field": "Fire Rating"}));
    assert_eq!(ids(&present), [walls[0]]);
    let e = err(&mut s, "elements", json!({"categories": ["door"], "field": "Fire Rating"}));
    assert!(e.contains("Fire Rating"), "{e}");
    // Category validation.
    for (p, why) in [
        (json!({"category": "wall", "categories": ["wall"]}), "both"),
        (json!({"categories": []}), "empty"),
        (json!({"categories": "wall"}), "not an array"),
        (json!({"categories": ["wall", "wall"]}), "duplicate"),
        (json!({"categories": ["Wall", "wall"]}), "duplicate after normalising"),
        (json!({"categories": [5]}), "not text"),
        (json!({"categories": ["x".repeat(65)]}), "long"),
    ] {
        let e = err(&mut s, "elements", p);
        assert!(e.contains("categories") || e.contains("category"), "{why}: {e}");
    }
    let many: Vec<String> = (0..33).map(|i| format!("cat_{i}")).collect();
    let e = err(&mut s, "elements", json!({"categories": many}));
    assert!(e.contains("`categories`"), "{e}");
}

#[test]
fn box_hits_agrees_with_elements_bounds_and_reports_ids_in_model_order() {
    let mut s = Session::new();
    house(&mut s);
    let boxes = json!([
        [[-1000, -1000, -1000], [9000, 7000, 5000]],
        [[100000, 100000, 0], [100100, 100100, 100]],
        [[-100, -100, -1], [8100, 6100, 0]],
        [[1000, 0, 0], [3000, 100, 2500]]
    ]);
    let answer = run(&mut s, "box_hits", json!({"boxes": boxes, "ids": true, "limit": 2}));
    let hits = answer["hits"].as_array().unwrap();
    assert_eq!(hits.len(), boxes.as_array().unwrap().len());
    for (index, hit) in hits.iter().enumerate() {
        let box_ = boxes[index].clone();
        let want = run(&mut s, "elements", json!({"bounds": box_, "count_only": true}));
        assert_eq!(hit["index"], json!(index));
        assert_eq!(hit["count"], want["count"], "box {index}");
        assert_eq!(hit["hit"], json!(want["count"].as_u64().unwrap() > 0), "box {index}");
        assert_eq!(answer["without_3d_bounds"], want["without_3d_bounds"]);
        let page = run(&mut s, "elements", json!({"bounds": box_, "limit": 2}));
        let first: Vec<u64> = page["elements"].as_array().unwrap().iter().map(|e| e["id"].as_u64().unwrap()).collect();
        assert_eq!(hit["ids"], json!(first), "ids are the first two in model order: box {index}");
        assert!(first.len() <= 2);
        let mut sorted = hit["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect::<Vec<_>>();
        let given = sorted.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, given, "ids come in model order");
    }
    // Whole-house box and touches on its lower plane hold the walls; a far box holds none.
    assert!(hits[0]["count"].as_u64().unwrap() >= 4, "{answer}");
    assert_eq!(hits[1]["count"], json!(0));
    assert_eq!(hits[1]["hit"], json!(false));
    assert!(hits[2]["count"].as_u64().unwrap() > 0, "edges count: {answer}");
    assert!(hits[3]["count"].as_u64().unwrap() > 0, "the door and walls meet: {answer}");
    // Without ids the key is left out; limit defaults to 1.
    let plain = run(&mut s, "box_hits", json!({"boxes": [boxes[0].clone()]}));
    assert!(plain["hits"][0].get("ids").is_none(), "{plain}");
    let one = run(&mut s, "box_hits", json!({"boxes": [boxes[0].clone()], "ids": true}));
    assert_eq!(one["hits"][0]["ids"].as_array().unwrap().len(), 1);
    // An empty list is refused.
    let e = err(&mut s, "box_hits", json!({"boxes": []}));
    assert!(e.contains("`boxes`"), "{e}");
}

#[test]
fn box_hits_validates_its_parameters() {
    let mut s = Session::new();
    house(&mut s);
    for (p, needle) in [
        (json!({}), "boxes"),
        (json!({"boxes": "x"}), "boxes"),
        (json!({"boxes": []}), "boxes"),
        (json!({"boxes": [[[0, 0, 0], [1, 1, 1]], [[0, 0, 0]]]}), "boxes[1]"),
        (json!({"boxes": [[[0, 0, 0], [1, 1]]]}), "boxes[0]"),
        (json!({"boxes": [[["x", 0, 0], [1, 1, 1]]]}), "boxes[0]"),
        (json!({"boxes": [[[2, 0, 0], [1, 1, 1]]]}), "boxes[0]"),
        (json!({"boxes": [[[0, 0, 0], [1, 1, 1e300]]]}), "boxes[0]"),
        (json!({"boxes": [[[0, 0, -1], [1, 1, 1]]], "limit": 0}), "limit"),
        (json!({"boxes": [[[0, 0, -1], [1, 1, 1]]], "limit": 17}), "limit"),
        (json!({"boxes": [[[0, 0, -1], [1, 1, 1]]], "limit": 1.5}), "limit"),
        (json!({"boxes": [[[0, 0, -1], [1, 1, 1]]], "ids": "yes"}), "ids"),
    ] {
        let e = err(&mut s, "box_hits", p);
        assert!(e.contains(needle), "expected `{needle}` in: {e}");
    }
    let many: Vec<Value> = (0..257).map(|_| json!([[0, 0, 0], [1, 1, 1]])).collect();
    let e = err(&mut s, "box_hits", json!({"boxes": many}));
    assert!(e.contains("256"), "{e}");
}

#[test]
fn compact_queries_are_read_only_and_start_no_undo_step() {
    let mut s = Session::new();
    house(&mut s);
    let before = Arc::clone(&s.model);
    let history = s.history().len();
    let steps = s.steps(true).len();
    s.read_only = Some("the test lets it edit");
    let compact = run(&mut s, "elements", json!({"categories": ["wall", "door"], "only": ["id", "length"], "limit": 2}));
    assert_eq!(compact["returned"], json!(2));
    assert_eq!(run(&mut s, "elements", json!({"count_only": true, "category": "wall"})), json!({"count": 4}));
    let hits = run(&mut s, "box_hits", json!({"boxes": [[[-100, -100, -100], [8100, 6100, 3100]]], "ids": true}));
    assert!(hits["hits"][0]["count"].as_u64().unwrap() > 0);
    assert!(Arc::ptr_eq(&before, &s.model), "a read-only query must not replace the model");
    assert_eq!((s.history().len(), s.steps(true).len()), (history, steps), "no undo step was started");
}
