//! Filters joined by and and by or: which rows are kept, what narrows them, and what the commands take.

use serde_json::{Value, json};

use super::matching::{Match, tidy};
use super::{Filter, Op};
use crate::engine::Session;

/// Filters each named by a letter, with the group it is in.
fn filters(of: &[(&str, u8)]) -> Vec<Filter> {
    of.iter()
        .map(|(n, group)| Filter { field: (*n).into(), op: Op::HasValue, value: Value::Null, group: *group, ..Filter::default() })
        .collect()
}

/// Whether a row that matches the filters in `held` is kept.
fn kept(how: Match, of: &[(&str, u8)], held: &str) -> bool {
    how.keeps(&filters(of), |f| held.contains(&f.field))
}

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// Four doors marked A to D on two levels' walls: A and B on Level 1, C and D on Level 2; A and C are 900 wide, B and D 800.
fn doors() -> Session {
    let mut s = Session::new();
    for (level, y) in [("Level 1", 0), ("Level 2", 5000)] {
        run(&mut s, "wall", json!({"points": [[0, y], [8000, y]], "level": level}));
    }
    run(&mut s, "type", json!({"category": "door", "name": "Wide", "width": 900, "height": 2100}));
    run(&mut s, "type", json!({"category": "door", "name": "Narrow", "width": 800, "height": 2100}));
    for (mark, x, y, level, ty) in [
        ("A", 2000, 0, "Level 1", "Wide"),
        ("B", 5000, 0, "Level 1", "Narrow"),
        ("C", 2000, 5000, "Level 2", "Wide"),
        ("D", 5000, 5000, "Level 2", "Narrow"),
    ] {
        run(&mut s, "door", json!({"at": [x, y], "level": level, "type": ty, "mark": mark}));
    }
    s
}

fn marks(out: &Value) -> String {
    out["rows"].as_array().unwrap().iter().map(|r| r[0].as_str().unwrap()).collect()
}

fn made(s: &mut Session, filters: Value, how: Value) -> String {
    marks(&run(s, "schedule", json!({"name": "Doors", "category": "door", "fields": ["Mark"], "filters": filters, "match": how})))
}

#[test]
fn a_group_joins_the_other_way_round() {
    // (A or B) and C.
    let of = [("A", 1), ("B", 1), ("C", 0)];
    let all = ["AC", "BC", "ABC"];
    for held in ["", "A", "B", "C", "AB", "AC", "BC", "ABC"] {
        assert_eq!(kept(Match::All, &of, held), all.contains(&held), "{held}");
    }
    // (A and B) or C, however its filters are ordered.
    for of in [[("A", 1), ("B", 1), ("C", 0)], [("A", 7), ("C", 0), ("B", 7)]] {
        for held in ["", "A", "B", "C", "AB", "AC", "BC", "ABC"] {
            assert_eq!(kept(Match::Any, &of, held), held.contains('C') || held == "AB", "{held}");
        }
    }
    // Without filters every row is kept, either way.
    assert!(kept(Match::All, &[], "") && kept(Match::Any, &[], ""));
}

#[test]
fn narrowing_goes_with_every_choice() {
    // A or (B and C), and X of whichever.
    let f = filters(&[("X", 0)]).remove(0);
    let of = Match::Any.narrowed(&filters(&[("A", 0), ("B", 1), ("C", 1)]), &f);
    for held in ["A", "BC", "ABC", "X", "BX", "CX"] {
        assert!(!Match::Any.keeps(&of, |f| held.contains(&f.field)), "{held}");
    }
    for held in ["AX", "BCX", "ABX"] {
        assert!(Match::Any.keeps(&of, |f| held.contains(&f.field)), "{held}");
    }
    assert_eq!(Match::Any.narrowed(&of, &f), of, "it is there already");
    assert_eq!(Match::Any.narrowed(&[], &f), filters(&[("X", 0)]));
    assert_eq!(Match::All.narrowed(&filters(&[("A", 0)]), &f), filters(&[("A", 0), ("X", 0)]));
}

#[test]
fn a_group_is_kept_together_and_one_alone_leaves_it() {
    let mut of = filters(&[("A", 2), ("B", 0), ("C", 2), ("D", 5)]);
    tidy(&mut of);
    assert_eq!(of, filters(&[("A", 2), ("C", 2), ("B", 0), ("D", 0)]));
}

#[test]
fn a_schedule_lists_what_its_joined_filters_keep() {
    let mut s = doors();
    let mark = |m: &str, group: u8| json!({"field": "Mark", "op": "equals", "value": m, "group": group});
    let upper = json!({"field": "Level", "op": "equals", "value": "Level 2"});
    let wide = json!({"field": "Width", "op": "equals", "value": 900});
    assert_eq!(made(&mut s, json!([mark("A", 0), mark("D", 0)]), json!("any")), "AD");
    assert_eq!(made(&mut s, json!([mark("A", 1), mark("C", 1), upper]), json!("all")), "C", "(A or C) and Level 2");
    let (mut u, mut w) = (upper.clone(), wide.clone());
    (u["group"], w["group"]) = (json!(1), json!(1));
    assert_eq!(made(&mut s, json!([mark("B", 0), u, w]), json!("any")), "BC", "B or (Level 2 and 900 wide)");
    // Each given alone: the rules under another match, and the match kept under other rules.
    assert_eq!(marks(&run(&mut s, "schedule", json!({"name": "Doors", "match": "all"}))), "");
    assert_eq!(marks(&run(&mut s, "schedule", json!({"name": "Doors", "match": "any", "filters": [upper]}))), "CD");
    assert_eq!(marks(&run(&mut s, "schedule", json!({"name": "Doors", "filters": [mark("A", 0), wide]}))), "AC", "still any");
    // Cleared, it starts again as a new schedule does.
    run(&mut s, "schedule", json!({"name": "Doors", "filters": []}));
    assert_eq!(marks(&run(&mut s, "schedule", json!({"name": "Doors", "filters": [mark("A", 0), upper]}))), "");
}

#[test]
fn the_rows_kept_follow_an_edit_and_the_file_keeps_the_match() {
    let mut s = doors();
    let of = json!([{"field": "Mark", "op": "equals", "value": "A"}, {"field": "Width", "op": "equals", "value": 800}]);
    assert_eq!(made(&mut s, of, json!("any")), "ABD");
    let third =
        json!({"name": "Third", "category": "door", "fields": ["Mark"], "filters": [{"field": "Mark", "op": "equals", "value": "C"}]});
    let c = run(&mut s, "schedule", third)["elements"][0][0].clone();
    run(&mut s, "modify", json!({"id": c, "type": "Narrow"}));
    assert_eq!(marks(&run(&mut s, "schedule", json!({"name": "Doors"}))), "ABCD");
    let text = s.model.to_json().unwrap();
    let back = crate::model::Model::from_json(&text).unwrap();
    assert_eq!(back.elements, s.model.elements);
    // One that joins as before is written as before.
    assert_eq!(made(&mut s, json!([{"field": "Mark", "op": "equals", "value": "A"}]), json!("all")), "A");
    // (Area types have a `group` of their own.)
    let written = s.model.elements.values().filter(|e| matches!(e, crate::model::Element::Schedule(_)));
    let text: String = written.map(|e| serde_json::to_string(e).unwrap()).collect();
    assert!(text.contains("\"filters\"") && !text.contains("\"match\"") && !text.contains("\"group\""));
}

#[test]
fn filters_that_go_leave_no_group_of_one_and_no_match_behind() {
    let mut s = doors();
    run(&mut s, "parameter", json!({"name": "Zone", "categories": ["door"]}));
    let zone = |group: u8| json!({"field": "Zone", "op": "equals", "value": "N", "group": group});
    let mark = |m: &str, group: u8| json!({"field": "Mark", "op": "equals", "value": m, "group": group});
    let of = |s: &Session, name: &str| {
        let sc = s.model.elements.values().find_map(|e| match e {
            crate::model::Element::Schedule(sc) if sc.name == name => Some(sc.clone()),
            _ => None,
        });
        sc.map(|sc| (sc.matching, sc.filters.iter().map(|f| f.group).collect::<Vec<_>>())).unwrap()
    };
    made(&mut s, json!([zone(1), mark("A", 1), mark("D", 0)]), json!("any"));
    let all = json!({"name": "Zoned", "category": "door", "fields": ["Mark"], "filters": [zone(0)], "match": "any"});
    run(&mut s, "schedule", all);
    run(&mut s, "parameter", json!({"name": "Zone", "delete": true}));
    assert_eq!(of(&s, "Doors"), (Match::Any, vec![0, 0]));
    assert_eq!(of(&s, "Zoned"), (Match::All, vec![]));
    // The window sends the match with the last filter's going.
    run(&mut s, "schedule", json!({"name": "Doors", "filters": [], "match": "any"}));
    assert_eq!(of(&s, "Doors"), (Match::All, vec![]));
}

#[test]
fn what_cannot_be_joined_is_refused() {
    let mut s = doors();
    let rule = |group: Value| json!([{"field": "Mark", "op": "has-value", "group": group}]);
    for p in [json!({"match": "some"}), json!({"match": 1}), json!({"filters": rule(json!(65))}), json!({"filters": rule(json!(-1))})] {
        let mut p = p;
        (p["name"], p["category"]) = (json!("Doors"), json!("door"));
        assert!(s.execute("schedule", &p).is_err(), "{p} was taken");
    }
    // A view's filter holds every one of its rules, so it has no groups.
    let e = s.execute("filter", &json!({"name": "Marked", "categories": ["door"], "rules": rule(json!(1))})).unwrap_err();
    assert!(e.contains("group"), "{e}");
    let e = s.execute("filter", &json!({"name": "Marked", "categories": ["door"], "match": "any"})).unwrap_err();
    assert!(e.contains("holds every rule"), "{e}");
    let e = s.execute("schedule", &json!({"name": "Doors", "category": "door", "filters": rule(json!(-1))})).unwrap_err();
    assert!(e.contains("1 to 64"), "{e}");
}
