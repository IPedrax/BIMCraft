//! Rooms of the programme: added with no place, scheduled, placed as the same element, and taken off their plans again.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id, Model};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// Four walls round 4 by 3 m, and two rooms of the programme.
fn programme() -> (Session, Vec<Id>) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000], [0, 0]]}));
    run(&mut s, "parameter", json!({"name": "Department", "kind": "text", "categories": ["rooms"]}));
    let r = run(
        &mut s,
        "room_add",
        json!({"rooms": [{"number": "101", "name": "Office", "params": {"Department": "Sales"}}, {"name": "Store"}]}),
    );
    (s, serde_json::from_value(r["ids"].clone()).unwrap())
}

fn listed(s: &mut Session) -> Value {
    let fields = json!(["Number", "Name", "Level", "Area", "Placed", "Department"]);
    run(s, "schedule", json!({"category": "rooms", "fields": fields, "sort": ["Number"]}))["rows"].clone()
}

#[test]
fn a_room_is_scheduled_before_it_is_placed_and_has_no_size_until_then() {
    let (mut s, ids) = programme();
    assert_eq!(listed(&mut s), json!([["101", "Office", null, null, false, "Sales"], ["102", "Store", null, null, false, null]]));
    // Its cells are typed in as a placed one's are.
    let name = crate::schedule::standard(&s.model, "room").1.name;
    run(&mut s, "schedule_edit", json!({"schedule": name, "set": [{"ids": [ids[1]], "field": "Name", "value": "Archive"}]}));
    assert_eq!(listed(&mut s)[1][1], "Archive");
    // It is on no plan, and Tag All passes it over.
    assert!(s.model.level_of(s.model.elements.get(ids[0]).unwrap()).is_none());
    assert!(s.execute("tag", &json!({"category": "rooms"})).is_err());
}

#[test]
fn a_room_placed_is_the_same_element_with_what_it_had() {
    let (mut s, ids) = programme();
    let guid = s.model.guid(ids[0]);
    let r = run(&mut s, "room", json!({"point": [2000, 1500], "place": "101"}));
    assert_eq!((r["id"].as_u64(), r["number"].as_str()), (Some(ids[0]), Some("101")));
    assert_eq!(s.model.guid(ids[0]), guid);
    let row = listed(&mut s)[0].clone();
    assert_eq!((&row[0], &row[1], &row[4], &row[5]), (&json!("101"), &json!("Office"), &json!(true), &json!("Sales")));
    assert!(row[3].as_f64().unwrap() > 9.0, "{row}");
    // Once only, and not under another name.
    let e = s.execute("room", &json!({"point": [2000, 1500], "place": ids[0]})).unwrap_err();
    assert!(e.contains("placed already"), "{e}");
    let e = s.execute("room", &json!({"point": [9000, 9000], "place": ids[1], "name": "Other"})).unwrap_err();
    assert!(e.contains("its own `name`"), "{e}");
    // A new room counts on from both.
    assert_eq!(run(&mut s, "room", json!({"point": [9000, 9000]}))["number"], "103");
}

#[test]
fn a_room_taken_off_its_plan_loses_its_tag_and_keeps_its_row() {
    let (mut s, ids) = programme();
    run(&mut s, "room", json!({"point": [2000, 1500], "place": ids[0]}));
    let tag = run(&mut s, "tag", json!({"ids": [ids[0]]}))["ids"][0].as_u64().unwrap();
    let before = listed(&mut s);
    let r = run(&mut s, "room_unplace", json!({"ids": [ids[0]]}));
    assert_eq!(r["deleted"], json!([tag]));
    assert_eq!(listed(&mut s)[0], json!(["101", "Office", null, null, false, "Sales"]));
    assert!(s.execute("room_unplace", &json!({"ids": [ids[0]]})).is_err());
    // One undo (after that of the listing) brings back the room, its place and its tag.
    run(&mut s, "undo", json!({}));
    assert_eq!(run(&mut s, "undo", json!({}))["undone"], "Unplace Room");
    assert_eq!(listed(&mut s), before);
    assert!(s.model.elements.contains_key(tag));
}

#[test]
fn unplaced_rooms_are_kept_in_the_file_and_hostile_ones_refused() {
    let (mut s, ids) = programme();
    let again = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(again.elements.get(ids[0]), s.model.elements.get(ids[0]));
    assert!(matches!(again.elements.get(ids[0]), Some(Element::UnplacedRoom(_))));
    for rooms in [json!([]), json!("x"), json!([{"type": "None such"}]), json!([{"name": "x".repeat(9_000)}]), json!([{"nme": "x"}])] {
        assert!(s.execute("room_add", &json!({"rooms": rooms})).is_err());
    }
    let many: Vec<Value> = (0..2_001).map(|_| json!({})).collect();
    assert!(s.execute("room_add", &json!({"rooms": many})).unwrap_err().contains("1 to 2000"));
    run(&mut s, "delete", json!({"ids": ids}));
    assert_eq!(listed(&mut s), json!([]));
}
