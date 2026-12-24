//! Groups and arrays in a family (`family/groups.rs`): an array repeats its group wherever the family is drawn, as many
//! times as its count, a number or a formula of the family's parameters, comes to for each type; a group of the same name
//! as another is made what that one is.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::{Family, Mark};
use crate::ids::Guid;

const A: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
const B: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3302";
const G: &str = "7c9e6679-7425-40de-944b-e07fc1f90ae1";
const H: &str = "7c9e6679-7425-40de-944b-e07fc1f90ae2";

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A generic family with a line in a group, arrayed `Number` times 100 mm apart; types of 3 and of 5.
fn shelves() -> Value {
    json!({
        "name": "Shelves", "category": "generic",
        "parameters": [{"name": "Number", "kind": "integer", "value": 3}],
        "types": {"Three": {}, "Five": {"Number": 5}},
        "symbols": [{"guid": A, "line": [[0, 0], [500, 0]]}],
        "groups": [{"guid": G, "name": "Shelf", "symbols": [A]}],
        "arrays": [{"group": G, "kind": "linear", "count": "Number", "to": [0, 100]}],
    })
}

fn lines(f: &Family, t: &str) -> Vec<Vec<crate::geom::P2>> {
    let v = f.values(t, &BTreeMap::new()).unwrap();
    f.marks(&v)
        .unwrap()
        .into_iter()
        .filter_map(|m| match m {
            Mark::Line { pts: pts, .. } => Some(pts),
            _ => None,
        })
        .collect()
}

#[test]
fn an_array_repeats_its_group_as_many_times_as_its_count_comes_to_for_each_type() {
    let mut s = Session::new();
    run(&mut s, "family", shelves());
    let f = &s.model.families["Shelves"];
    let three = lines(f, "Three");
    assert_eq!(three.len(), 3, "the group and two copies");
    let mut ys: Vec<f64> = three.iter().map(|l| l[0].1).collect();
    ys.sort_by(f64::total_cmp);
    assert_eq!(ys, [0.0, 100.0, 200.0], "100 mm apart");
    assert_eq!(lines(f, "Five").len(), 5, "a type of five draws five");
    // Distributed: the last at `to`, the others spread between.
    let mut p = shelves();
    p["arrays"][0]["fit"] = json!("last");
    p["arrays"][0]["to"] = json!([0, 400]);
    run(&mut s, "family", p);
    let mut ys: Vec<f64> = lines(&s.model.families["Shelves"], "Five").iter().map(|l| l[0].1).collect();
    ys.sort_by(f64::total_cmp);
    assert_eq!(ys, [0.0, 100.0, 200.0, 300.0, 400.0]);
}

#[test]
fn a_radial_array_turns_its_copies_round_its_centre() {
    let mut s = Session::new();
    let mut p = shelves();
    p["arrays"][0] = json!({"group": G, "kind": "radial", "count": 4, "centre": [0, 0], "angle": 90});
    run(&mut s, "family", p);
    let ends: Vec<(i64, i64)> =
        lines(&s.model.families["Shelves"], "Three").iter().map(|l| (l[1].0.round() as i64, l[1].1.round() as i64)).collect();
    for e in [(500, 0), (0, 500), (-500, 0), (0, -500)] {
        assert!(ends.contains(&e), "{e:?} in {ends:?}");
    }
}

#[test]
fn groups_and_arrays_that_dont_hold_are_refused_saying_why() {
    let mut s = Session::new();
    for (key, value, says) in [
        ("groups", json!([{"guid": G, "name": "Shelf", "symbols": [B]}]), "a symbol the family hasn't"),
        ("groups", json!([{"guid": G, "name": "", "symbols": [A]}]), "its name"),
        ("arrays", json!([{"group": H, "kind": "linear", "count": 2, "to": [0, 100]}]), "a group the family hasn't"),
        ("arrays", json!([{"group": G, "kind": "linear", "count": 0, "to": [0, 100]}]), "it takes 1 to"),
        ("arrays", json!([{"group": G, "kind": "linear", "count": 2}]), "needs `to`"),
        ("arrays", json!([{"group": G, "kind": "path", "count": 2}]), "follows no path"),
        ("arrays", json!([{"group": G, "kind": "linear", "count": 2, "to": [0, 1e12]}]), "not a usable number"),
    ] {
        let mut p = shelves();
        p[key] = value;
        let e = s.execute("family", &p).unwrap_err();
        assert!(e.contains(says), "{key}: {e}");
    }
}

#[test]
fn a_group_of_anothers_name_is_made_what_the_other_is_where_it_stands() {
    let mut f: Family = serde_json::from_value(json!({
        "category": "generic", "types": {"T": {}},
        "symbols": [{"guid": A, "line": [[0, 0], [100, 0]]}, {"guid": B, "line": [[1000, 0], [1000, 100]]}],
        "groups": [{"guid": G, "name": "Pair", "symbols": [A]}, {"guid": H, "name": "Pair", "symbols": [B]}],
    }))
    .unwrap();
    // The second stands as the first turned a quarter left about the origin, moved 1000 east. The first made longer, the
    // second is made what it is, turned as it stands.
    let before = vec![f.symbols[0].clone()];
    f.symbols[0].line[1] = [crate::family::Expr::Number(200.0), crate::family::Expr::Number(0.0)];
    f.regroup(Guid::parse(G).unwrap(), &before, &BTreeMap::new());
    let b = f.symbols.iter().find(|y| y.guid == Guid::parse(B).unwrap()).expect("its symbol keeps its GUID");
    let end = serde_json::to_value(&b.line[1]).unwrap();
    let xy: Vec<f64> = end.as_array().unwrap().iter().map(|v| v.as_f64().unwrap().round()).collect();
    assert_eq!(xy, [1000.0, 200.0]);
}

#[test]
fn an_annotation_familys_array_draws_its_copies_where_its_symbols_are_picked() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({
            "name": "Ticks", "category": "annotation", "types": {"A": {}},
            "symbols": [{"guid": A, "line": [[0, 0], [0, 5]]}],
            "groups": [{"guid": G, "name": "Tick", "symbols": [A]}],
            "arrays": [{"group": G, "kind": "linear", "count": 4, "to": [10, 0]}],
        }),
    );
    let f = &s.model.families["Ticks"];
    let v = f.values("A", &BTreeMap::new()).unwrap();
    let marks = crate::family::annotation::marks_indexed(f, &v).unwrap();
    assert_eq!(marks.len(), 4);
    assert!(marks.iter().all(|(i, _)| *i == 0), "each picks the group's symbol");
}

#[test]
fn a_copy_of_a_whole_group_is_another_group_of_its_name() {
    let mut s = Session::new();
    run(&mut s, "family", shelves());
    let f = &s.model.families["Shelves"];
    let copying = crate::family::constraints::Copying { symbols: vec![0], ..Default::default() };
    let c = f.copies(&copying).unwrap();
    assert_eq!(c.groups.len(), 1);
    assert_eq!(c.groups[0].name, "Shelf", "the same type");
    assert_eq!(c.groups[0].symbols, [c.symbols[0].guid], "of the copy");
    assert_ne!(c.groups[0].guid, Guid::parse(G).unwrap(), "a group of its own");
}
