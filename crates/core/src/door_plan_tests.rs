//! `door_dimension_plan`: internal doors by wall function or rooms, nearest adjacent wall, references
//! `dimension` accepts, free placement clear of annotations and solids, and refusal reasons.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Element;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn element(s: &mut Session, id: u64) -> Value {
    run(s, "elements", json!({}))["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .cloned()
        .unwrap_or_else(|| panic!("no element {id}"))
}

/// An 8000 x 6000 box of `outer` walls, a partition x = 4000 of `partition`, optional rooms on both sides,
/// and the door at `at`; the outer wall ids (bottom first), the partition's id and the door's id.
fn boxed(s: &mut Session, outer: &str, partition: &str, at: [f64; 2], rooms: bool) -> (Vec<u64>, u64, u64) {
    let walls = run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "type": outer}))["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    let part = run(s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": partition}))["ids"][0].as_u64().unwrap();
    if rooms {
        run(s, "room", json!({"point": [2000, 3000], "name": "West"}));
        run(s, "room", json!({"point": [6000, 3000], "name": "East"}));
    }
    let door = run(s, "door", json!({"at": at}))["id"].as_u64().unwrap();
    (walls, part, door)
}

fn plan(s: &mut Session, door: u64, internal_only: Option<bool>) -> Value {
    let mut p = json!({"door": door});
    if let Some(v) = internal_only {
        p["internal_only"] = json!(v);
    }
    run(s, "door_dimension_plan", p)
}

#[test]
fn an_internal_door_plans_to_the_nearest_adjacent_wall_with_references_dimension_accepts() {
    let mut s = Session::new();
    let (walls, part, door) = boxed(&mut s, "Exterior - 300mm", "Interior - 100mm", [4000.0, 3000.0], true);
    let before = Arc::clone(&s.model);
    let history = s.history().len();
    let p = plan(&mut s, door, None);
    let door_e = element(&mut s, door);
    assert_eq!(p["door"], door_e["guid"], "{p}");
    assert_eq!(p["level"], door_e["level"], "{p}");
    assert_eq!(p["wall"], element(&mut s, part)["guid"], "the host wall: {p}");
    assert_eq!(p["internal"], json!(true));
    assert_eq!(p["ok"], json!(true), "{p}");
    assert_eq!(p["reason"], json!(""));
    assert_eq!(p["heuristic"], json!(""));
    assert_eq!((p["side"].clone(), p["jamb"].clone()), (json!("start"), json!("start")), "{p}");
    assert_eq!(p["values"], json!([2400.0]), "{p}");
    let refs = p["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 2, "{p}");
    assert_eq!((refs[0]["id"].clone(), refs[0]["face"].clone()), (door_e["guid"].clone(), json!("start")), "{p}");
    assert_eq!(
        (refs[1]["id"].clone(), refs[1]["face"].clone()),
        (element(&mut s, walls[0])["guid"].clone(), json!("left")),
        "the bottom wall's left face: {p}"
    );
    let at = p["at"].as_array().unwrap();
    assert!((at[0].as_f64().unwrap() - 3350.0).abs() <= 1.0, "{p}");
    assert!((at[1].as_f64().unwrap() - 1350.0).abs() <= 1.0, "{p}");
    // Planning changes nothing, is deterministic and works read-only.
    assert!(Arc::ptr_eq(&before, &s.model), "planning must not replace the model");
    assert_eq!(s.history().len(), history);
    assert_eq!(plan(&mut s, door, None), p);
    s.read_only = Some("test");
    assert_eq!(plan(&mut s, door, None), p);
    s.read_only = None;
    // The references make an associative dimension with the planned value, and follow the door.
    let made = run(&mut s, "dimension", json!({"refs": p["refs"], "at": p["at"], "marker": "test:door"}));
    assert_eq!(made["values"], p["values"], "{made}");
    let id = made["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": door, "offset": 3100}));
    let listed = element(&mut s, id);
    assert_eq!(listed["values"], json!([2500.0]), "the jamb moved 100 mm away from the same wall face: {listed}");
}

#[test]
fn nearest_side_follows_the_door_and_ties_pick_the_smaller_wall_id() {
    let mut s = Session::new();
    let (_, _, door) = boxed(&mut s, "Exterior - 300mm", "Interior - 100mm", [4000.0, 3000.0], true);
    // Moving the door 100 mm up makes the top wall nearer than the bottom one.
    run(&mut s, "modify", json!({"id": door, "offset": 3100}));
    let p = plan(&mut s, door, None);
    assert_eq!((p["ok"].clone(), p["side"].clone(), p["jamb"].clone()), (json!(true), json!("end"), json!("end")), "{p}");
    assert_eq!(p["values"], json!([2300.0]), "{p}");
    // Tie: in a 6000 x 4000 box with a partition in the middle, both walls are 1400 away; the bottom wall has the smaller id.
    let mut s = Session::new();
    let walls = run(
        &mut s,
        "wall",
        json!({"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true, "type": "Exterior - 300mm"}),
    )["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect::<Vec<_>>();
    run(&mut s, "wall", json!({"points": [[3000, 0], [3000, 4000]], "type": "Interior - 100mm"}));
    run(&mut s, "room", json!({"point": [1500, 2000], "name": "West"}));
    run(&mut s, "room", json!({"point": [4500, 2000], "name": "East"}));
    let door = run(&mut s, "door", json!({"at": [3000, 2000]}))["id"].as_u64().unwrap();
    let p = plan(&mut s, door, None);
    assert_eq!(p["values"], json!([1400.0]), "{p}");
    assert_eq!(p["refs"][1]["id"], element(&mut s, walls[0])["guid"], "the bottom wall wins the tie: {p}");
    assert_eq!((p["side"].clone(), p["jamb"].clone()), (json!("start"), json!("start")), "{p}");
}

#[test]
fn internal_doors_follow_the_wall_function_or_rooms_on_both_sides() {
    // An exterior wall's door is not internal, whatever rooms surround it.
    let mut s = Session::new();
    let (walls, _, door) = boxed(&mut s, "Exterior - 300mm", "Interior - 100mm", [2000.0, 0.0], true);
    let p = plan(&mut s, door, None);
    assert_eq!((p["internal"].clone(), p["ok"].clone()), (json!(false), json!(false)), "{p}");
    assert_eq!(p["reason"], json!("not internal door"));
    assert_eq!(p["refs"], json!([]));
    assert_eq!(p["at"], Value::Null);
    let any = plan(&mut s, door, Some(false));
    assert_eq!((any["internal"].clone(), any["ok"].clone()), (json!(false), json!(true)), "{any}");
    assert_eq!(any["values"], json!([1400.0]), "{any}");
    assert_eq!(any["refs"][1]["id"], element(&mut s, walls[3])["guid"], "left outer wall: {any}");
    // A generic wall's door is internal only when rooms lie on both sides.
    let mut s = Session::new();
    let (_, _, door) = boxed(&mut s, "Generic - 200mm", "Generic - 200mm", [4000.0, 3000.0], true);
    let p = plan(&mut s, door, None);
    assert_eq!((p["internal"].clone(), p["ok"].clone()), (json!(true), json!(true)), "{p}");
    let mut s = Session::new();
    let (_, _, door) = boxed(&mut s, "Generic - 200mm", "Generic - 200mm", [4000.0, 3000.0], false);
    let p = plan(&mut s, door, None);
    assert_eq!(
        (p["internal"].clone(), p["ok"].clone(), p["reason"].clone()),
        (json!(false), json!(false), json!("not internal door")),
        "{p}"
    );
    let any = plan(&mut s, door, Some(false));
    assert_eq!((any["internal"].clone(), any["ok"].clone()), (json!(false), json!(true)), "{any}");
}

#[test]
fn a_rotated_room_plans_with_valid_references() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 4000], [2500, 5500], [-1500, 1500]], "closed": true, "type": "Exterior - 300mm"}));
    let door = run(&mut s, "door", json!({"at": [2000, 2000]}))["id"].as_u64().unwrap();
    let p = plan(&mut s, door, Some(false));
    assert_eq!((p["internal"].clone(), p["ok"].clone()), (json!(false), json!(true)), "{p}");
    assert!(p["values"][0].as_f64().unwrap() > 0.0, "{p}");
    assert_eq!(plan(&mut s, door, Some(false)), p, "deterministic");
    let made = run(&mut s, "dimension", json!({"refs": p["refs"], "at": p["at"]}));
    assert_eq!(made["values"], p["values"], "{made}");
}

#[test]
fn a_wall_on_another_level_is_not_an_adjacent_wall() {
    let mut s = Session::new();
    let (_, _, door) = boxed(&mut s, "Exterior - 300mm", "Interior - 100mm", [4000.0, 3000.0], true);
    let before = plan(&mut s, door, None);
    // A wall on Level 2 much nearer the door must not be taken for an adjacent wall of Level 1.
    let _ = s.execute("wall", &json!({"points": [[4200, 2800], [4200, 3200]], "type": "Interior - 100mm", "level": "Level 2"}));
    assert_eq!(plan(&mut s, door, None), before);
}

#[test]
fn notes_and_furniture_make_the_plan_avoid_a_place_or_report_overlap() {
    let mut s = Session::new();
    let (_, _, door) = boxed(&mut s, "Exterior - 300mm", "Interior - 100mm", [4000.0, 3000.0], true);
    let first = plan(&mut s, door, None);
    let at = first["at"].as_array().unwrap();
    let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
    // A note on the first candidate moves the line to the other side at the same offset.
    let x_mid = x;
    run(&mut s, "text", json!({"text": "Note", "at": [x, y]}));
    let second = plan(&mut s, door, None);
    assert_eq!(second["heuristic"], json!(""), "{second}");
    assert_ne!(second["at"], first["at"], "{second}");
    assert!((second["at"][1].as_f64().unwrap() - y).abs() <= 1.0, "{second}");
    // A solid column on the next free place moves it again.
    let at2 = second["at"].as_array().unwrap();
    let y2 = at2[1].as_f64().unwrap();
    run(&mut s, "column", json!({"at": [at2[0], y2]}));
    let third = plan(&mut s, door, None);
    assert_eq!(third["heuristic"], json!(""), "{third}");
    assert_ne!(third["at"], second["at"], "{third}");
    // Notes on every candidate leave no free place: still ok, heuristic overlap.
    let mut s = Session::new();
    let (_, _, door) = boxed(&mut s, "Exterior - 300mm", "Interior - 100mm", [4000.0, 3000.0], true);
    let base = plan(&mut s, door, None);
    let y0 = base["at"][1].as_f64().unwrap();
    for offset in [600.0, 900.0, 1200.0, 400.0, 1500.0, 1800.0, 300.0, 2100.0, 2400.0] {
        for side in [-1.0, 1.0] {
            let across = 50.0 + offset;
            let x = 4000.0 + side * across;
            run(&mut s, "text", json!({"text": "Blocked", "at": [x, y0]}));
        }
    }
    let blocked = plan(&mut s, door, None);
    assert_eq!((blocked["ok"].clone(), blocked["heuristic"].clone()), (json!(true), json!("overlap")), "{blocked}");
    assert!(blocked["values"][0].as_f64().unwrap() > 0.0, "{blocked}");
    let _ = x_mid;
}

#[test]
fn refused_plans_give_their_reason_without_references() {
    // No adjacent wall: the door's own wall is alone on its level.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": "Interior - 100mm"}));
    let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    let p = plan(&mut s, door, None);
    assert_eq!((p["ok"].clone(), p["reason"].clone()), (json!(false), json!("no adjacent wall")), "{p}");
    assert_eq!((p["refs"].clone(), p["at"].clone(), p["values"].clone()), (json!([]), Value::Null, json!([])), "{p}");
    assert_eq!(p["heuristic"], json!(""));
    // Missing host wall and missing door type.
    let mut s = Session::new();
    let (_, _, door) = boxed(&mut s, "Exterior - 300mm", "Interior - 100mm", [4000.0, 3000.0], true);
    let room = run(&mut s, "elements", json!({"category": "room"}))["elements"][0]["id"].as_u64().unwrap();
    let room_guid = s.model.guid(room);
    if let Some(Element::Door(o)) = s.model_mut().elements.get_mut(door) {
        o.host = room_guid;
    }
    let p = plan(&mut s, door, Some(false));
    assert_eq!((p["ok"].clone(), p["reason"].clone(), p["wall"].clone()), (json!(false), json!("no host wall"), Value::Null), "{p}");
    assert_eq!((p["level"].clone(), p["internal"].clone()), (Value::Null, json!(false)), "{p}");
    let mut s = Session::new();
    let (_, _, door) = boxed(&mut s, "Exterior - 300mm", "Interior - 100mm", [4000.0, 3000.0], true);
    s.model_mut().types.door.remove("Single 900 x 2100");
    let p = plan(&mut s, door, None);
    assert_eq!((p["ok"].clone(), p["reason"].clone()), (json!(false), json!("no reference could be attached")), "{p}");
    // Zero width leaves the jambs in one place: degenerate door.
    let mut s = Session::new();
    let (_, _, door) = boxed(&mut s, "Exterior - 300mm", "Interior - 100mm", [4000.0, 3000.0], true);
    if let Some(t) = s.model_mut().types.door.get_mut("Single 900 x 2100") {
        t.width = 0.0;
    }
    let p = plan(&mut s, door, None);
    assert_eq!((p["ok"].clone(), p["reason"].clone()), (json!(false), json!("degenerate door")), "{p}");
    // Parameter errors.
    let e = err(&mut s, "door_dimension_plan", json!({}));
    assert!(e.contains("`door`"), "{e}");
    let e = err(&mut s, "door_dimension_plan", json!({"door": door, "internal_only": "yes"}));
    assert!(e.contains("`internal_only`"), "{e}");
    let wall = run(&mut s, "elements", json!({"category": "wall"}))["elements"][0]["id"].as_u64().unwrap();
    let e = err(&mut s, "door_dimension_plan", json!({"door": wall}));
    assert!(e.contains("`door` must name a door") && e.contains(&wall.to_string()), "{e}");
    let e = err(&mut s, "door_dimension_plan", json!({"door": 999999}));
    assert!(e.contains("999999"), "{e}");
}
