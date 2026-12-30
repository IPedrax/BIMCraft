//! Filters between two values, of a list and against another field; empty lines, values that come first, rows numbered, and a
//! schedule of chosen elements.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// Five walls, 1 to 5 m long, marked A, b, C, a and none.
fn walls() -> (Session, Vec<Id>) {
    let mut s = Session::new();
    for i in 0..5 {
        run(&mut s, "wall", json!({"points": [[0, i * 5000], [(i + 1) * 1000, i * 5000]]}));
    }
    let ids: Vec<Id> = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).collect();
    run(&mut s, "parameter", json!({"name": "Zone", "kind": "text", "categories": ["wall"]}));
    run(&mut s, "parameter", json!({"name": "Least", "kind": "length", "categories": ["wall"]}));
    for (id, zone) in ids.iter().zip(["A", "b", "C", "a"]) {
        run(&mut s, "modify", json!({"id": id, "params": {"Zone": zone, "Least": 2500}}));
    }
    (s, ids)
}

fn table(s: &mut Session, more: Value) -> Value {
    let mut q = json!({"name": "W", "category": "wall", "fields": ["Length", "Zone"], "sort": ["Length"], "filters": [], "match": "all"});
    q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    run(s, "schedule", q)
}

fn lengths(r: &Value) -> Vec<f64> {
    r["rows"].as_array().unwrap().iter().filter_map(|r| r[0].as_f64()).collect()
}

/// The kept table is the whole one, whatever the schedule asks for.
fn kept_as_whole(s: &Session) {
    let sc = s.model.elements.values().find_map(|e| if let Element::Schedule(sc) = e { Some(sc.clone()) } else { None }).unwrap();
    let (kept, whole) = (super::table_kept(&s.model, None, &sc).unwrap(), super::table(&s.model, &sc).unwrap());
    assert_eq!((&kept.rows, &kept.bands), (&whole.rows, &whole.bands));
}

#[test]
fn a_filter_is_between_two_values_one_of_a_list_or_against_another_field() {
    let (mut s, _) = walls();
    let mut of = |f: Value| lengths(&table(&mut s, json!({"filters": [f]})));
    assert_eq!(of(json!({"field": "Length", "op": "between", "value": [2000, 4000]})), [2000.0, 3000.0, 4000.0]);
    assert_eq!(of(json!({"field": "Length", "op": "not-between", "value": [2000, 4000]})), [1000.0, 5000.0]);
    assert_eq!(of(json!({"field": "Zone", "op": "one-of", "value": ["a", "c"]})), [1000.0, 3000.0, 4000.0]);
    assert_eq!(of(json!({"field": "Zone", "op": "one-of", "value": ["a", "c"], "match_case": true})), [4000.0]);
    assert_eq!(of(json!({"field": "Zone", "op": "not-one-of", "value": ["a", "c"]})), [2000.0, 5000.0]);
    assert_eq!(of(json!({"field": "Length", "op": "greater", "to": "Least"})), [3000.0, 4000.0], "the last has nothing to be held to");
    assert_eq!(of(json!({"field": "Length", "op": "not-equals", "to": "Least"})).len(), 5);
    kept_as_whole(&s);
}

#[test]
fn a_filter_that_asks_for_what_there_isnt_says_so() {
    let (mut s, _) = walls();
    for (f, says) in [
        (json!({"field": "Length", "op": "between", "value": 3}), "both its ends"),
        (json!({"field": "Length", "op": "between", "value": [1, "x"]}), "a length"),
        (json!({"field": "Length", "op": "one-of", "value": []}), "1 to"),
        (json!({"field": "Length", "op": "greater", "to": "Zone"}), "holds text"),
        (json!({"field": "Length", "op": "greater", "to": "Least", "value": 3}), "not both"),
        (json!({"field": "Length", "op": "between", "to": "Least"}), "with a field"),
        (json!({"field": "Row Number", "op": "greater", "value": 1}), "once the rows stand"),
    ] {
        let q = json!({"name": "W", "category": "wall", "fields": ["Length", "Zone", "Row Number"], "filters": [f]});
        let e = s.execute("schedule", &q).unwrap_err().to_string();
        assert!(e.contains(says), "{f}: {e}");
    }
    let rules = json!([{"field": "Length", "op": "greater", "to": "Least"}]);
    let e = s.execute("filter", &json!({"name": "F", "categories": ["wall"], "rules": rules})).unwrap_err().to_string();
    assert!(e.contains("another field"), "{e}");
}

#[test]
fn rows_are_numbered_as_they_stand_and_values_come_first() {
    let (mut s, _) = walls();
    let r = table(&mut s, json!({"fields": ["Length", "Zone", "Row Number"], "sort": [{"field": "Zone", "order": ["C", "b"]}, "Length"]}));
    assert_eq!(lengths(&r), [3000.0, 2000.0, 5000.0, 1000.0, 4000.0], "{r}");
    let numbers: Vec<f64> = r["rows"].as_array().unwrap().iter().filter_map(|r| r[2].as_f64()).collect();
    assert_eq!(numbers, [1.0, 2.0, 3.0, 4.0, 5.0]);
    let r = table(&mut s, json!({"sort": [{"field": "Zone", "order": ["C", "b"], "descending": true}, "Length"]}));
    assert_eq!(lengths(&r)[..2], [3000.0, 2000.0], "first whichever way it runs: {r}");
    kept_as_whole(&s);
}

#[test]
fn a_group_ends_in_an_empty_line_and_a_footer_may_have_no_title() {
    let (mut s, _) = walls();
    let sort = json!([{"field": "Zone", "footer": true, "untitled": true, "count": true, "blank": true}]);
    let r = table(&mut s, json!({"sort": sort, "fields": [{"name": "Length", "total": true}, "Zone"], "grand_count": true}));
    let says: Vec<&str> = r["groups"].as_array().unwrap().iter().filter_map(|g| g["says"].as_str()).collect();
    assert_eq!(says.iter().filter(|s| **s == "1").count(), 5, "A and a are two: {r}");
    assert_eq!(says.iter().filter(|s| s.is_empty()).count(), 4, "none after the last: {r}");
    let sc = s.model.elements.values().find_map(|e| if let Element::Schedule(sc) = e { Some(sc.clone()) } else { None }).unwrap();
    assert_eq!(super::total_label(&sc, 5, &|w| w.to_string()), "Total (5)");
    kept_as_whole(&s);
}

#[test]
fn a_schedule_of_chosen_elements_lists_them_alone_and_forgets_one_deleted() {
    let (mut s, ids) = walls();
    let r = table(&mut s, json!({"only": [ids[1], ids[3]]}));
    assert_eq!(lengths(&r), [2000.0, 4000.0]);
    run(&mut s, "delete", json!({"ids": [ids[1]]}));
    assert_eq!(lengths(&run(&mut s, "schedule", json!({"name": "W"}))), [4000.0]);
    kept_as_whole(&s);
    assert_eq!(lengths(&run(&mut s, "schedule", json!({"name": "W", "only": null}))).len(), 4);
}
