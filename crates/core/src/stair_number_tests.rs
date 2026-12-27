//! Stairs numbered by `stair_numbers`, and the schedule of their storeys, through commands.

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, name: &str, p: Value) -> Value {
    s.execute(name, &p).unwrap_or_else(|e| panic!("{name} {p}: {e}"))
}

fn stair(s: &mut Session, x: f64, y: f64) -> u64 {
    run(s, "stair", json!({"start": [x, y], "angle": 0, "height": 3000}))["id"].as_u64().unwrap()
}

fn mark(s: &Session, id: u64) -> Value {
    match s.model.elements.get(id) {
        Some(crate::model::Element::Stair(st)) => st.params.get("Mark").cloned().unwrap_or(Value::Null),
        _ => panic!("a stair"),
    }
}

/// The cells of column `heading` of schedule `t`.
fn column(t: &Value, heading: &str) -> Vec<Value> {
    let at = t["columns"].as_array().unwrap().iter().position(|c| c.as_str().unwrap().starts_with(heading)).unwrap();
    t["rows"].as_array().unwrap().iter().map(|r| r[at].clone()).collect()
}

#[test]
fn stairs_are_numbered_in_reading_order_and_new_ones_go_on() {
    let mut s = Session::new();
    let (south, north) = (stair(&mut s, 0.0, 0.0), stair(&mut s, 0.0, 9000.0));
    assert_eq!(mark(&s, south), Value::Null, "nothing is numbered until it is asked");
    let r = run(&mut s, "stair_numbers", json!({}));
    assert_eq!(r["numbered"], json!([{"id": north, "mark": "Stair 1"}, {"id": south, "mark": "Stair 2"}]));
    assert_eq!((mark(&s, north), mark(&s, south)), (json!("Stair 1"), json!("Stair 2")));
    // Every stair has one: nothing to do. A new one is numbered as it is placed.
    assert_eq!(run(&mut s, "stair_numbers", json!({}))["numbered"], json!([]));
    let r = run(&mut s, "stair", json!({"start": [0, 20000], "angle": 0, "height": 3000}));
    assert_eq!(r["mark"], "Stair 3");
    // From 1 again, in order, with a prefix of the project's own.
    let r = run(&mut s, "stair_numbers", json!({"again": true, "prefix": "ST-"}));
    assert_eq!(r["numbered"].as_array().unwrap().len(), 3);
    assert_eq!((mark(&s, north), mark(&s, south)), (json!("ST-2"), json!("ST-3")));
    let next = stair(&mut s, 0.0, -9000.0);
    assert_eq!(mark(&s, next), "ST-4", "the prefix the stairs have");
    // One step each.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(mark(&s, north), "Stair 1");
}

#[test]
fn a_number_given_by_hand_stays_and_one_repeated_is_given_the_next() {
    let mut s = Session::new();
    let (a, b, c) = (stair(&mut s, 0.0, 9000.0), stair(&mut s, 0.0, 5000.0), stair(&mut s, 0.0, 0.0));
    run(&mut s, "modify", json!({"ids": [a, b], "params": {"Mark": "Stair 7"}}));
    run(&mut s, "stair_numbers", json!({}));
    assert_eq!((mark(&s, a), mark(&s, b), mark(&s, c)), (json!("Stair 7"), json!("Stair 8"), json!("Stair 9")));
    for bad in [json!({"prefix": "Stair 1"}), json!({"prefix": "a\nb"}), json!({"prefix": 3}), json!({"colour": 1})] {
        assert!(s.execute("stair_numbers", &bad).is_err(), "{bad}");
    }
}

#[test]
fn a_stair_schedule_has_a_row_for_each_storey_of_each_stair() {
    let mut s = Session::new();
    // The storey over the ground is the new project's own.
    let second = s.model.levels()[1].0;
    run(&mut s, "modify", json!({"id": second, "name": "Second", "elevation": 3000}));
    for (n, z) in [("Third", 6600), ("Roof deck", 9600)] {
        run(&mut s, "level", json!({"name": n, "elevation": z}));
    }
    let up = json!({"start": [0, 9000], "angle": 0, "top_level": "Roof deck", "multistorey": true, "width": 1200});
    let tower = run(&mut s, "stair", up)["id"].as_u64().unwrap();
    let small = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "top_level": "Second", "width": 900}))["id"].as_u64().unwrap();
    run(&mut s, "stair_numbers", json!({}));
    let t = run(&mut s, "schedule", json!({"template": "stair_schedule"}));
    assert_eq!(column(&t, "Stair"), [json!("Stair 1"), json!("Stair 1"), json!("Stair 1"), json!("Stair 2")]);
    let ground = s.model.levels()[0].1.name.clone();
    assert_eq!(column(&t, "Level"), [json!(ground), json!("Second"), json!("Third"), json!(ground)]);
    assert_eq!(column(&t, "Top Level"), [json!("Second"), json!("Third"), json!("Roof deck"), json!("Second")]);
    // A storey higher than the others has the risers it asks, and each a tread fewer.
    let (risers, treads) = (column(&t, "Risers"), column(&t, "Treads"));
    let n = |v: &Value| v.as_f64().unwrap();
    assert!(n(&risers[1]) > n(&risers[0]) && risers[0] == risers[2], "{risers:?}");
    assert!(risers.iter().zip(&treads).all(|(r, t)| n(r) - n(t) == 1.0), "{risers:?} {treads:?}");
    assert_eq!(n(&column(&t, "Height")[1]), 3600.0);
    assert_eq!(t["elements"].as_array().map(Vec::len), Some(4), "{t}");
    assert!([tower, small].iter().all(|id| t["elements"].to_string().contains(&id.to_string())), "each row picks its stair");
}
