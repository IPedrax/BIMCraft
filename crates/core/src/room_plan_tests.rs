//! `room_dimension_plan`: script 09's two internal room dimensions planned natively, read-only and deterministic.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{P2, Region};
use crate::model::{Element, Kept};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn placements(plan: &Value) -> &Vec<Value> {
    plan["placements"].as_array().unwrap_or_else(|| panic!("no placements in {plan}"))
}

fn placement<'a>(plan: &'a Value, axis: &str) -> &'a Value {
    placements(plan).iter().find(|p| p["axis"] == axis).unwrap_or_else(|| panic!("no {axis} placement in {plan}"))
}

/// A 4000 x 3000 room in 300 mm walls; the room's id.
fn boxed(s: &mut Session) -> u64 {
    run(s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true, "type": "Exterior - 300mm"}));
    run(s, "room", json!({"point": [2000, 1500], "name": "Living"}))["id"].as_u64().unwrap()
}

#[test]
fn room_dimension_plan_places_both_dimensions_and_the_references_make_them() {
    let mut s = Session::new();
    let room = boxed(&mut s);
    let before = Arc::clone(&s.model);
    let history = s.history().len();
    let plan = run(&mut s, "room_dimension_plan", json!({"room": room}));
    assert_eq!(plan["room"], json!(room));
    assert_eq!(plan["room_area"], json!("finish"));
    let list = placements(&plan);
    assert_eq!(list.len(), 2, "{plan}");
    assert_eq!(list[0]["axis"], json!("length"));
    assert_eq!(list[1]["axis"], json!("width"));
    for axis in ["length", "width"] {
        let p = placement(&plan, axis);
        assert_eq!(p["ok"], json!(true), "{p}");
        assert_eq!(p["reason"], json!(""));
        assert_eq!(p["heuristic"], json!(""));
        let refs = p["refs"].as_array().unwrap();
        assert_eq!(refs.len(), 2, "{p}");
        for r in refs {
            assert!(r.get("id").is_some(), "a planned reference names its element: {r}");
        }
        assert_eq!(p["at"].as_array().unwrap().len(), 2, "{p}");
        assert_eq!(p["values"].as_array().unwrap().len(), 1, "{p}");
    }
    for (axis, want) in [("length", 3700.0), ("width", 2700.0)] {
        let got = placement(&plan, axis)["values"][0].as_f64().unwrap();
        assert!((got - want).abs() <= 1.0, "{axis}: {got} vs {want}");
    }
    // The measure is per call, finish by default; centre measures between the wall axes.
    let centre = run(&mut s, "room_dimension_plan", json!({"room": room, "room_area": "centre"}));
    assert_eq!(centre["room_area"], json!("centre"));
    assert_eq!(placement(&centre, "length")["values"][0].as_f64().unwrap().round(), 4000.0);
    assert_eq!(placement(&centre, "width")["values"][0].as_f64().unwrap().round(), 3000.0);
    // A GUID names the same room and gives the same plan as its id.
    let rooms = run(&mut s, "elements", json!({"category": "room"}));
    let guid = rooms["elements"][0]["guid"].clone();
    assert_eq!(run(&mut s, "room_dimension_plan", json!({"room": guid})), plan);
    // Planning changes nothing in the model or its history.
    assert!(Arc::ptr_eq(&before, &s.model), "planning must not replace the model");
    assert_eq!(s.history().len(), history, "planning starts no undo step");
    assert_eq!(run(&mut s, "room_dimension_plan", json!({"room": room})), plan, "the plan is deterministic");
    // Read-only sessions plan too.
    s.read_only = Some("the test lets it edit");
    assert_eq!(run(&mut s, "room_dimension_plan", json!({"room": room})), plan);
    s.read_only = None;
    // The planned references are accepted by `dimension` and read the planned values.
    for axis in ["length", "width"] {
        let p = placement(&plan, axis);
        let made = run(&mut s, "dimension", json!({"refs": p["refs"], "at": p["at"], "marker": "test:plan"}));
        assert_eq!(made["values"], p["values"], "{axis}: {made}");
        assert_eq!(made["marker"], json!("test:plan"));
    }
    let dims = run(&mut s, "elements", json!({"category": "dimension", "limit": 500}));
    assert_eq!(dims["count"], json!(2));
}

#[test]
fn room_dimension_plan_handles_a_rotated_room() {
    let mut s = Session::new();
    // A 6000 x 3000 room turned along a 3-4-5 direction.
    run(
        &mut s,
        "wall",
        json!({"points": [[1000, 1000], [5800, 4600], [4000, 7000], [-800, 3400]], "closed": true, "type": "Exterior - 300mm"}),
    );
    let room = run(&mut s, "room", json!({"point": [2500, 4000], "name": "Turned"}))["id"].as_u64().unwrap();
    let plan = run(&mut s, "room_dimension_plan", json!({"room": room}));
    for axis in ["length", "width"] {
        let p = placement(&plan, axis);
        assert_eq!(p["ok"], json!(true), "{axis}: {p}");
    }
    let length = placement(&plan, "length")["values"][0].as_f64().unwrap();
    let width = placement(&plan, "width")["values"][0].as_f64().unwrap();
    assert!((length - 5700.0).abs() <= 2.0, "length {length}");
    assert!((width - 2700.0).abs() <= 2.0, "width {width}");
    for axis in ["length", "width"] {
        let p = placement(&plan, axis);
        let made = run(&mut s, "dimension", json!({"refs": p["refs"], "at": p["at"]}));
        assert_eq!(made["values"], p["values"], "{axis}: {made}");
    }
}

#[test]
fn room_dimension_plan_works_in_an_l_shaped_room_and_one_with_an_island() {
    let mut s = Session::new();
    run(
        &mut s,
        "wall",
        json!({"points": [[0, 0], [6000, 0], [6000, 3000], [3000, 3000], [3000, 6000], [0, 6000]], "closed": true, "type": "Exterior - 300mm"}),
    );
    let room = run(&mut s, "room", json!({"point": [1500, 1500], "name": "L"}))["id"].as_u64().unwrap();
    let plan = run(&mut s, "room_dimension_plan", json!({"room": room}));
    assert_eq!(placements(&plan).len(), 2);
    assert!(placements(&plan).iter().any(|p| p["ok"] == true), "{plan}");
    for p in placements(&plan) {
        assert_eq!(p["ok"], json!(true), "the L-shaped room plans both: {p}");
        let made = run(&mut s, "dimension", json!({"refs": p["refs"], "at": p["at"]}));
        assert_eq!(made["values"], p["values"], "{p}");
    }
    // A 6000 x 4000 room with a closed 1000 x 1000 island of walls inside it.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true}));
    run(&mut s, "wall", json!({"points": [[2500, 1500], [3500, 1500], [3500, 2500], [2500, 2500]], "closed": true}));
    let room = run(&mut s, "room", json!({"point": [1000, 1000]}))["id"].as_u64().unwrap();
    let plan = run(&mut s, "room_dimension_plan", json!({"room": room}));
    assert_eq!(placements(&plan).len(), 2, "{plan}");
    for p in placements(&plan) {
        assert!(p["ok"].is_boolean() && p["reason"].is_string(), "{p}");
        if p["ok"] == true {
            let made = run(&mut s, "dimension", json!({"refs": p["refs"], "at": p["at"]}));
            assert_eq!(made["values"], p["values"], "{p}");
        }
    }
}

#[test]
fn room_dimension_plan_keeps_annotations_and_solids_in_mind() {
    let mut s = Session::new();
    // A 4000 x 1200 room: a note at its centre lies on every candidate line across the width.
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 1200], [0, 1200]], "closed": true, "type": "Exterior - 300mm"}));
    let room = run(&mut s, "room", json!({"point": [2000, 600], "name": "Study"}))["id"].as_u64().unwrap();
    // Notes at the seven candidate lines across the 3700 mm long room (150 .. 3850) block every width line.
    for x in [2000.0, 1445.0, 2555.0, 1075.0, 2925.0, 705.0, 3295.0] {
        run(&mut s, "text", json!({"text": "Note", "at": [x, 600.0]}));
    }
    run(&mut s, "component", json!({"family": "Outlet", "at": [2000, 600]}));
    let plan = run(&mut s, "room_dimension_plan", json!({"room": room}));
    for p in placements(&plan) {
        assert_eq!(p["ok"], json!(true), "an overlap heuristic still places the dimension: {p}");
        assert_eq!(p["heuristic"], json!("overlap"), "the notes block every candidate line: {p}");
        let made = run(&mut s, "dimension", json!({"refs": p["refs"], "at": p["at"]}));
        assert_eq!(made["values"], p["values"], "{p}");
    }
}

#[test]
fn room_dimension_plan_reports_the_reasons_it_cannot_place_a_dimension() {
    // Not enclosed.
    let mut s = Session::new();
    let open = run(&mut s, "room", json!({"point": [500, 500], "name": "Open"}))["id"].as_u64().unwrap();
    let plan = run(&mut s, "room_dimension_plan", json!({"room": open}));
    for p in placements(&plan) {
        assert_eq!(p["ok"], json!(false));
        assert_eq!(p["reason"], json!("not enclosed"));
        assert_eq!(p["refs"], json!([]));
        assert_eq!(p["at"], Value::Null);
    }
    // A narrow room: 100 mm walls 150 mm apart leave 50 mm between their finish faces.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 150], [0, 150]], "closed": true, "type": "Interior - 100mm"}));
    let narrow = run(&mut s, "room", json!({"point": [2000, 75]}))["id"].as_u64().unwrap();
    let plan = run(&mut s, "room_dimension_plan", json!({"room": narrow}));
    let width = placement(&plan, "width");
    assert_eq!((width["ok"].clone(), width["reason"].clone()), (json!(false), json!("room too narrow")), "{width}");
    // No parallel opposite edges: an irregular pentagon.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0], [6000, 4000], [3000, 5500], [500, 4500]], "closed": true}));
    let odd = run(&mut s, "room", json!({"point": [2900, 3100]}))["id"].as_u64().unwrap();
    let plan = run(&mut s, "room_dimension_plan", json!({"room": odd}));
    for p in placements(&plan) {
        assert_eq!((p["ok"].clone(), p["reason"].clone()), (json!(false), json!("no parallel opposite edges")), "{p}");
    }
    // Degenerate outline: a room whose kept boundary has fewer than three points.
    let mut s = Session::new();
    let room = boxed(&mut s);
    {
        let m = s.model_mut();
        let Some(Element::Room(r)) = m.elements.get_mut(room) else { panic!("the room is gone") };
        r.kept = Some(Kept {
            centre: None,
            finish: Some(Region { outer: vec![P2(0.0, 0.0), P2(100.0, 0.0)], holes: Vec::new() }),
            each_wall: None,
        });
        r.frozen = true;
    }
    let plan = run(&mut s, "room_dimension_plan", json!({"room": room}));
    for p in placements(&plan) {
        assert_eq!((p["ok"].clone(), p["reason"].clone()), (json!(false), json!("degenerate outline")), "{p}");
    }
}

#[test]
fn room_dimension_plan_validates_its_parameters() {
    let mut s = Session::new();
    let room = boxed(&mut s);
    let e = err(&mut s, "room_dimension_plan", json!({}));
    assert!(e.contains("`room`"), "{e}");
    let e = err(&mut s, "room_dimension_plan", json!({"room": "nonsense"}));
    assert!(e.contains("nonsense"), "{e}");
    let e = err(&mut s, "room_dimension_plan", json!({"room": 999999}));
    assert!(e.contains("999999"), "{e}");
    let walls = run(&mut s, "elements", json!({"category": "wall"}));
    let wall = walls["elements"][0]["id"].as_u64().unwrap();
    let e = err(&mut s, "room_dimension_plan", json!({"room": wall}));
    assert!(e.contains("must name a room"), "{e}");
    let e = err(&mut s, "room_dimension_plan", json!({"room": room, "room_area": "nope"}));
    assert!(e.contains("`room_area`"), "{e}");
    let e = err(&mut s, "room_dimension_plan", json!({"room": room, "room_area": "center"}));
    assert!(e.contains("`room_area`"), "{e}");
}
