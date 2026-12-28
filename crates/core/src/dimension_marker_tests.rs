//! `marker` on dimensions: a script's own mark, kept in the file and returned by `dimension` and `elements`.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, FORMAT, Id};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().unwrap()
}

/// Two walls 2000 mm apart; the ids of both.
fn walls(s: &mut Session) -> (u64, u64) {
    let a = run(s, "wall", json!({"points": [[0, 0], [0, 4000]]}))["ids"][0].as_u64().unwrap();
    let b = run(s, "wall", json!({"points": [[2000, 0], [2000, 4000]]}))["ids"][0].as_u64().unwrap();
    (a, b)
}

fn marker_of(s: &Session, d: Id) -> Option<String> {
    match s.model.elements.get(d) {
        Some(Element::Dimension(dim)) => dim.marker.clone(),
        other => panic!("{d} is {other:?}"),
    }
}

fn listed(s: &mut Session, id: u64) -> Value {
    let all = run(s, "elements", json!({"category": "dimension"}));
    all["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).cloned().unwrap_or_else(|| panic!("no dimension {id} in {all}"))
}

#[test]
fn a_dimension_marker_is_saved_returned_and_seen_in_elements() {
    let mut s = Session::new();
    let (a, b) = walls(&mut s);
    let made = run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [1000, -1000], "marker": "  bimcraft-scripts:09  "}));
    let d = id(&made);
    assert_eq!(made["marker"], json!("bimcraft-scripts:09"), "trimmed and echoed");
    assert_eq!(made["values"], json!([2000.0]));
    let plain = run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [1000, 1000]}));
    let p = id(&plain);
    assert_eq!(plain["marker"], Value::Null, "no marker is reported as null");
    assert_eq!(listed(&mut s, d)["marker"], json!("bimcraft-scripts:09"));
    assert!(listed(&mut s, p).get("marker").is_none(), "a plain dimension has no marker key");
    assert_eq!(marker_of(&s, d), Some("bimcraft-scripts:09".to_string()));
    assert_eq!(marker_of(&s, p), None);
}

#[test]
fn a_marker_is_at_most_64_characters() {
    let mut s = Session::new();
    let (a, b) = walls(&mut s);
    let refs = json!([{"id": a}, {"id": b}]);
    let long = "x".repeat(65);
    let e = err(&mut s, "dimension", json!({"refs": refs, "at": [1000, -1000], "marker": long}));
    assert!(e.contains("`marker` is at most 64 characters"), "{e}");
    let exact = "x".repeat(64);
    let made = run(&mut s, "dimension", json!({"refs": refs, "at": [1000, -1000], "marker": format!("  {exact}  ")}));
    assert_eq!(made["marker"], json!(exact), "trimmed before counting");
    let e = err(&mut s, "dimension", json!({"refs": refs, "at": [1000, -1000], "marker": 5}));
    assert!(e.contains("`marker`"), "{e}");
}

#[test]
fn editing_a_dimension_keeps_replaces_and_clears_its_marker() {
    let mut s = Session::new();
    let (a, b) = walls(&mut s);
    let d = id(&run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [1000, -1000]})));
    // Setting a marker.
    let out = run(&mut s, "dimension", json!({"id": d, "marker": "bimcraft-scripts:09"}));
    assert_eq!(out["marker"], json!("bimcraft-scripts:09"));
    assert!(out.get("refs").is_some(), "{out}");
    // Another field leaves the marker alone.
    let out = run(&mut s, "dimension", json!({"id": d, "at": [1000, -2000]}));
    assert_eq!(out["marker"], json!("bimcraft-scripts:09"));
    assert_eq!(marker_of(&s, d), Some("bimcraft-scripts:09".to_string()));
    // A new text replaces it.
    let out = run(&mut s, "dimension", json!({"id": d, "marker": " other "}));
    assert_eq!(out["marker"], json!("other"));
    // null clears it: the reply says null and `elements` leaves the key out.
    let out = run(&mut s, "dimension", json!({"id": d, "marker": null}));
    assert_eq!(out["marker"], Value::Null);
    assert!(listed(&mut s, d).get("marker").is_none());
    // An empty text clears it too; an absent one keeps what is there.
    run(&mut s, "dimension", json!({"id": d, "marker": "keep"}));
    let out = run(&mut s, "dimension", json!({"id": d, "marker": "   "}));
    assert_eq!(out["marker"], Value::Null);
    run(&mut s, "dimension", json!({"id": d, "marker": "keep"}));
    let out = run(&mut s, "dimension", json!({"id": d, "at": [1000, -1500]}));
    assert_eq!(out["marker"], json!("keep"));
    // Too long on edit is refused and leaves the marker as it was.
    let e = err(&mut s, "dimension", json!({"id": d, "marker": "y".repeat(65)}));
    assert!(e.contains("`marker` is at most 64 characters"), "{e}");
    assert_eq!(marker_of(&s, d), Some("keep".to_string()));
}

#[test]
fn a_copied_dimension_carries_its_marker() {
    let mut s = Session::new();
    let (a, b) = walls(&mut s);
    let d = id(&run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [1000, -1000], "marker": "bimcraft-scripts:09"})));
    let copies = run(&mut s, "copy", json!({"ids": [d], "by": [0, 1000]}));
    let copy = copies["ids"][0].as_u64().unwrap();
    assert_ne!(copy, d);
    assert_eq!(marker_of(&s, copy), Some("bimcraft-scripts:09".to_string()));
    assert_eq!(marker_of(&s, d), Some("bimcraft-scripts:09".to_string()));
}

#[test]
fn a_dimension_marker_survives_save_and_open_in_format_22() {
    assert!(FORMAT >= 22);
    let mut s = Session::new();
    let (a, b) = walls(&mut s);
    let d = id(&run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [1000, -1000], "marker": "bimcraft-scripts:09"})));
    let path = std::env::temp_dir().join(format!("bimcraft-test-{}-dimension-marker.bimcraft", std::process::id()));
    run(&mut s, "save", json!({"path": path}));
    let text = std::fs::read_to_string(&path).unwrap();
    let file: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(file["format"], json!(FORMAT));
    assert!(text.contains("bimcraft-scripts:09"), "the marker is written to the file");
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    let all = run(&mut t, "elements", json!({"category": "dimension"}));
    let found = all["elements"].as_array().unwrap().iter().find(|e| e["id"] == d).cloned().unwrap_or_else(|| panic!("no dimension {d}"));
    assert_eq!(found["marker"], json!("bimcraft-scripts:09"));
    let _ = std::fs::remove_file(path);
}
