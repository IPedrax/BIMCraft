//! A schedule of a phase, of design options, of linked models, and one within another.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

/// Four walls round a room, the last wall new, the first demolished; two doors, one in each of the walls along x; a box in the room.
fn project() -> (Session, Vec<Id>) {
    let mut s = Session::new();
    let mut walls = Vec::new();
    for [a, b] in [[[0, 0], [6000, 0]], [[6000, 0], [6000, 4000]], [[6000, 4000], [0, 4000]], [[0, 4000], [0, 0]]] {
        let r = run(&mut s, "wall", json!({"points": [a, b]}));
        walls.push(r["ids"][0].as_u64().unwrap());
    }
    run(&mut s, "door", json!({"at": [3000, 0], "mark": "A"}));
    run(&mut s, "door", json!({"at": [3000, 4000], "mark": "B"}));
    run(&mut s, "room", json!({"point": [3000, 2000], "name": "Hall", "number": "1"}));
    (s, walls)
}

fn rows(r: &Value) -> Vec<Value> {
    r["rows"].as_array().unwrap().clone()
}

#[test]
fn a_schedule_lists_a_phase_through_its_filter() {
    let (mut s, walls) = project();
    run(&mut s, "modify", json!({"id": walls[3], "params": {"Phase Created": "New Construction"}}));
    run(&mut s, "modify", json!({"id": walls[1], "params": {"Phase Demolished": "New Construction"}}));
    let mut ids = |p: Value| {
        let mut q = json!({"name": "Walls", "category": "wall", "fields": ["Type"], "sort": ["Type"], "phase": null, "phase_filter": null});
        q.as_object_mut().unwrap().extend(p.as_object().unwrap().clone());
        let r = run(&mut s, "schedule", q);
        r["elements"].as_array().unwrap().iter().map(|e| e[0].as_u64().unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(ids(json!({})).len(), 4);
    assert_eq!(ids(json!({"phase": "Existing"})), walls[..3]);
    assert_eq!(ids(json!({"phase": "New Construction", "phase_filter": "Show New"})), walls[3..]);
    assert_eq!(ids(json!({"phase": "New Construction", "phase_filter": "Show Complete"})), [walls[0], walls[2], walls[3]]);
    run(&mut s, "phase", json!({"name": "New Construction", "rename": "Phase B"}));
    let sc = |s: &Session| {
        s.model.elements.values().find_map(|e| if let crate::model::Element::Schedule(x) = e { Some(x.clone()) } else { None })
    };
    assert_eq!(sc(&s).unwrap().phase.as_deref(), Some("Phase B"), "it follows the phase's name");
    let read = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
    assert_eq!(read.elements, s.model.elements);
    assert!(s.execute("schedule", &json!({"name": "Walls", "phase": "None such"})).unwrap_err().contains("Existing"));
}

#[test]
fn a_schedule_lists_the_option_chosen_of_a_set() {
    let (mut s, walls) = project();
    run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
    run(&mut s, "modify", json!({"id": walls[0], "params": {"Design Option": "Facade: Brick"}}));
    run(&mut s, "modify", json!({"id": walls[1], "params": {"Design Option": "Facade: Glass"}}));
    let mut count = |options: Value| {
        rows(&run(&mut s, "schedule", json!({"name": "Walls", "category": "wall", "fields": ["Type"], "options": options}))).len()
    };
    assert_eq!((count(json!(null)), count(json!({"Facade": "Glass"}))), (4, 3));
    run(&mut s, "option", json!({"set": "Facade", "delete": true}));
    assert!(s.model.check().is_ok());
}

#[test]
fn a_linked_models_elements_are_listed_with_their_links_name() {
    let (mut other, _) = project();
    let path = std::env::temp_dir().join(format!("schedule-link-{}.bimc", std::process::id()));
    run(&mut other, "save", json!({"path": path.to_str().unwrap()}));
    let (mut s, walls) = project();
    run(&mut s, "link", json!({"path": path.to_str().unwrap(), "name": "Other", "at": [20000, 0]}));
    let p = json!({"name": "Walls", "category": "wall", "fields": ["Link: Name", "Type"], "linked": true, "sort": ["Link: Name"]});
    let r = run(&mut s, "schedule", p);
    let _ = std::fs::remove_file(&path);
    assert_eq!(rows(&r).iter().filter(|x| x[0] == "Other").count(), 4, "{r}");
    assert_eq!(rows(&r).len(), 8);
    let r = run(&mut s, "schedule", json!({"name": "Walls", "linked": false}));
    assert_eq!(
        r["elements"].as_array().unwrap().iter().flat_map(|e| e.as_array().unwrap()).filter_map(Value::as_u64).collect::<Vec<_>>(),
        walls
    );
}

/// The lines of the schedule within, their cells.
fn within(r: &Value) -> Vec<Value> {
    r["groups"].as_array().into_iter().flatten().filter(|g| !g["within"].is_null()).map(|g| g["cells"].clone()).collect()
}

#[test]
fn a_rooms_doors_stand_under_it() {
    let (mut s, _) = project();
    let p = json!({"name": "Rooms", "category": "room", "fields": ["Number", "Name", "Area"],
                   "embed": {"of": "doors", "fields": ["Mark", "Width"], "sort": ["Mark"]}});
    let r = run(&mut s, "schedule", p);
    assert_eq!(rows(&r).len(), 1, "the room's row alone is a row: {r}");
    let list = within(&r);
    assert_eq!((&list[0][1], &list[1][1], &list[2][1]), (&json!("Mark"), &json!("A"), &json!("B")), "{r}");
    assert_eq!(r["groups"][1]["elements"].as_array().unwrap().len(), 1, "a line within is its door's");
    // As many columns as it needs, and a category that says its room.
    let e = s.execute("schedule", &json!({"name": "Rooms", "embed": {"of": "doors", "fields": ["Mark", "Width", "Height"]}})).unwrap_err();
    assert!(e.contains("columns"), "{e}");
    assert!(s.execute("schedule", &json!({"name": "Rooms", "embed": {"of": "walls"}})).is_err());
    let r = run(&mut s, "schedule", json!({"name": "Rooms", "embed": null}));
    assert!(within(&r).is_empty());
}

#[test]
fn a_parameter_renamed_is_followed_in_the_schedule_within() {
    let (mut s, _) = project();
    run(&mut s, "parameter", json!({"name": "Rating", "kind": "text", "categories": ["door"]}));
    let p = json!({"name": "Rooms", "category": "room", "fields": ["Number", "Name", "Area"],
                   "embed": {"of": "doors", "fields": ["Mark", "Rating"], "sort": ["Rating"]}});
    run(&mut s, "schedule", p);
    run(&mut s, "parameter", json!({"name": "Rating", "rename": "Fire Class"}));
    let r = run(&mut s, "schedule", json!({"name": "Rooms"}));
    assert_eq!(within(&r)[0][2], "Fire Class", "{r}");
    run(&mut s, "parameter", json!({"name": "Fire Class", "delete": true}));
    assert!(s.model.check().is_ok());
}
