//! Type marks: there in every project, made a parameter by the first type given one, read by tags and schedules.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::library::Kind;
use crate::model::Model;
use crate::schedule;
use crate::type_mark::{GUID, TYPE_MARK};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

/// Two walls of two types, and a door.
fn house() -> (Session, u64, u64, u64) {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "wall", "name": "Party", "thickness": 250}));
    run(&mut s, "type", json!({"category": "wall", "name": "Partition", "thickness": 100}));
    let a = id(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Party"})));
    let b = id(&run(&mut s, "wall", json!({"points": [[0, 4000], [8000, 4000]], "type": "Partition"})));
    let door = id(&run(&mut s, "door", json!({"wall": a, "offset": 5000})));
    (s, a, b, door)
}

fn mark(s: &mut Session, name: &str, to: Value) {
    run(s, "type_parameter", json!({"category": "wall", "type": name, "values": {"Type Mark": to}}));
}

fn read(s: &Session, id: u64, field: &str) -> Option<String> {
    schedule::field_text(&s.model, id, field)
}

#[test]
fn every_wall_of_a_type_reads_its_mark_and_a_project_without_marks_holds_nothing_for_them() {
    let (mut s, a, b, door) = house();
    assert!(schedule::fields(&s.model, "wall").iter().any(|(n, _)| n == TYPE_MARK), "a field before any type has one");
    assert!(!schedule::fields(&s.model, "room").iter().any(|(n, _)| n == TYPE_MARK), "only of what has types");
    mark(&mut s, "Party", Value::Null);
    assert!(s.model.parameters.is_empty(), "none taken away makes none");
    let tag = id(&run(&mut s, "tag", json!({"ids": [a], "label": "Type Mark"})));
    mark(&mut s, "Party", json!("W1"));
    assert_eq!((read(&s, a, TYPE_MARK).as_deref(), read(&s, b, TYPE_MARK)), (Some("W1"), None));
    let all = run(&mut s, "elements", json!({"category": "tag"}));
    assert_eq!(all["elements"].as_array().unwrap().iter().find(|e| e["id"] == tag).unwrap()["text"], "W1");
    // One parameter, once, for every category with types.
    assert_eq!(s.model.library.guid(&Kind::Parameter, TYPE_MARK), Some(GUID));
    assert_eq!(schedule::fields(&s.model, "wall").iter().filter(|(n, _)| n == TYPE_MARK).count(), 1);
    assert_eq!(read(&s, door, TYPE_MARK), None);
    // It goes through a file, and undo takes it away again.
    let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(schedule::field_text(&back, a, TYPE_MARK).as_deref(), Some("W1"));
    assert_eq!(back.library.guid(&Kind::Parameter, TYPE_MARK), Some(GUID));
    run(&mut s, "undo", json!({}));
    assert!(s.model.parameters.is_empty());
}

#[test]
fn a_type_mark_renamed_or_deleted_is_not_made_twice() {
    let (mut s, a, ..) = house();
    mark(&mut s, "Party", json!("W1"));
    run(&mut s, "parameter", json!({"name": "Type Mark", "rename": "Wall Code"}));
    assert_eq!(read(&s, a, "Wall Code").as_deref(), Some("W1"));
    assert!(!schedule::fields(&s.model, "wall").iter().any(|(n, _)| n == TYPE_MARK), "it has another name now");
    run(&mut s, "parameter", json!({"name": "Wall Code", "delete": true}));
    assert!(schedule::fields(&s.model, "wall").iter().any(|(n, _)| n == TYPE_MARK), "back as it was before any mark");
    mark(&mut s, "Party", json!("W2"));
    assert_eq!(read(&s, a, TYPE_MARK).as_deref(), Some("W2"));
}

#[test]
fn a_type_mark_a_project_made_itself_stays_the_one_there_is() {
    let (mut s, a, _, door) = house();
    run(&mut s, "parameter", json!({"name": "Type Mark", "kind": "text", "scope": "type", "categories": ["wall"]}));
    let own = s.model.library.guid(&Kind::Parameter, TYPE_MARK);
    mark(&mut s, "Party", json!("W1"));
    assert_eq!(read(&s, a, TYPE_MARK).as_deref(), Some("W1"));
    // For doors too, once one of their types has a mark.
    let door_type = read(&s, door, "Type").unwrap();
    run(&mut s, "type_parameter", json!({"category": "door", "type": door_type, "values": {"Type Mark": "D1"}}));
    assert_eq!(read(&s, door, TYPE_MARK).as_deref(), Some("D1"));
    assert_eq!((s.model.parameters.len(), s.model.library.guid(&Kind::Parameter, TYPE_MARK)), (1, own));
    // One of another sort is said to be in the way.
    let (mut s, ..) = house();
    run(&mut s, "parameter", json!({"name": "Type Mark", "kind": "text", "categories": ["door"]}));
    let e = s.execute("type_parameter", &json!({"category": "wall", "type": "Party", "values": {"Type Mark": "W1"}})).unwrap_err();
    assert!(e.contains("rename it first"), "{e}");
    // And a schedule's calculated field of the name stays the schedule's.
    let (mut s, ..) = house();
    run(&mut s, "schedule", json!({"category": "wall", "name": "Mine", "fields": [{"name": "Type Mark", "formula": "Length / 2"}]}));
}

#[test]
fn a_component_family_with_a_type_mark_of_its_own_keeps_it() {
    let (mut s, a, ..) = house();
    mark(&mut s, "Party", json!("W1"));
    run(
        &mut s,
        "family",
        json!({"name": "Chair", "category": "furniture", "types": {"A": {"Type Mark": "C7"}},
            "parameters": [{"name": "Type Mark", "kind": "text", "value": ""}],
            "forms": [{"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "from": 0, "to": 400, "material": ""}]}),
    );
    let chair = id(&run(&mut s, "component", json!({"family": "Chair", "type": "A", "at": [2000, 2000]})));
    assert_eq!((read(&s, chair, TYPE_MARK).as_deref(), read(&s, a, TYPE_MARK).as_deref()), (Some("C7"), Some("W1")));
}

#[test]
fn a_tag_of_what_has_no_type_says_something_without_being_told_what() {
    let mut s = Session::new();
    let stair = id(&run(&mut s, "stair", json!({"start": [1000, 1000], "end": [1000, 2000]})));
    let tag = id(&run(&mut s, "tag", json!({"ids": [stair]})));
    let risers = read(&s, stair, "Risers").unwrap();
    let all = run(&mut s, "elements", json!({"category": "tag"}));
    assert_eq!(all["elements"].as_array().unwrap().iter().find(|e| e["id"] == tag).unwrap()["text"], risers);
    for cat in ["stair", "ramp", "toposolid", "propertyline", "room", "wall"] {
        let field = crate::model::Tag::usual(cat);
        assert!(schedule::own_field(cat, field), "a {cat} has no `{field}`");
    }
}

#[test]
fn a_renamed_type_mark_is_still_found_by_its_first_name() {
    let (mut s, a, ..) = house();
    mark(&mut s, "Party", json!("W1"));
    run(&mut s, "parameter", json!({"name": "Type Mark", "rename": "Build up"}));
    mark(&mut s, "Party", json!("W2"));
    assert_eq!(s.model.parameters.keys().collect::<Vec<_>>(), ["Build up"], "no second parameter");
    assert_eq!(read(&s, a, "Build up").as_deref(), Some("W2"));
    let tag = id(&run(&mut s, "tag", json!({"ids": [a], "label": "Type Mark"})));
    let text = |s: &mut Session| {
        let all = run(s, "elements", json!({"category": "tag"}));
        all["elements"].as_array().unwrap().iter().find(|e| e["id"] == tag).unwrap()["text"].clone()
    };
    assert_eq!(text(&mut s), "W2");
    run(&mut s, "modify", json!({"id": tag, "label": "Type"}));
    run(&mut s, "modify", json!({"id": tag, "label": "Type Mark"}));
    assert_eq!(text(&mut s), "W2");
    let sc = run(
        &mut s,
        "schedule",
        json!({"category": "wall", "name": "Walls", "fields": ["Type", {"name": "Type Mark"}], "filters": [{"field": "Type Mark", "op": "equals", "value": "W2"}],
            "sort": [{"field": "Type Mark"}]}),
    );
    assert!(sc.to_string().contains("W2"), "{sc}");
    // A parameter the project has under the very name is what the name means.
    run(&mut s, "parameter", json!({"name": "Type Mark", "kind": "text", "scope": "type", "categories": ["wall"]}));
    mark(&mut s, "Party", json!("P9"));
    assert_eq!((read(&s, a, "Type Mark").as_deref(), read(&s, a, "Build up").as_deref()), (Some("P9"), Some("W2")));
}

#[test]
fn a_ramps_slope_is_lettered_with_its_unit() {
    let mut s = Session::new();
    let ramp = id(&run(&mut s, "ramp", json!({"start": [0, 0], "width": 1200, "slope": 5, "path": [{"to": [6000, 0]}]})));
    assert_eq!(read(&s, ramp, "Slope").as_deref(), Some("5%"));
    std::sync::Arc::make_mut(&mut s.model).units = crate::units::Units::FeetInches;
    assert_eq!(read(&s, ramp, "Slope").as_deref(), Some("1 : 20"));
    std::sync::Arc::make_mut(&mut s.model).display.slope = Some(crate::units::SlopeUnit::Degrees);
    assert_eq!(read(&s, ramp, "Slope").as_deref(), Some("2.86°"));
    std::sync::Arc::make_mut(&mut s.model).display.slope = Some(crate::units::SlopeUnit::Percent);
    assert_eq!(read(&s, ramp, "Slope").as_deref(), Some("5%"));
}

#[test]
fn one_every_project_has_is_changed_before_anything_has_a_value_of_it() {
    let (mut s, a, _, door) = house();
    // Nothing of it yet to take away, and that is what it says.
    let why = s.execute("parameter", &json!({"name": "Type Mark", "delete": true})).unwrap_err();
    assert!(why.contains("nothing has a value"), "{why}");
    run(&mut s, "parameter", json!({"name": "Type Mark", "rename": "Build up"}));
    assert_eq!(s.model.library.guid(&Kind::Parameter, "Build up"), Some(GUID), "the same one, renamed");
    let fields: Vec<String> = schedule::fields(&s.model, "wall").iter().map(|(n, _)| n.to_string()).collect();
    assert!(fields.contains(&"Build up".to_string()) && !fields.contains(&TYPE_MARK.to_string()), "{fields:?}");
    // Its first name still means it.
    mark(&mut s, "Party", json!("W1"));
    assert_eq!(read(&s, a, "Build up").as_deref(), Some("W1"));
    // Made each element's own.
    run(&mut s, "parameter", json!({"name": "Fire Rating", "scope": "instance"}));
    run(&mut s, "modify", json!({"id": door, "params": {"Fire Rating": "EI 30"}}));
    assert_eq!(read(&s, door, "Fire Rating").as_deref(), Some("EI 30"));
    assert_eq!(s.model.check(), Ok(()));
    // Given categories, a name of theirs is a parameter of the project's own, as before.
    run(&mut s, "parameter", json!({"name": "Comments", "categories": ["wall"]}));
    assert_eq!(s.model.parameters["Comments"].categories, ["wall"]);
    assert_ne!(s.model.library.guid(&Kind::Parameter, "Comments"), Some(crate::type_mark::COMMENTS_GUID));
    // One nobody has is still asked for its categories.
    assert!(s.execute("parameter", &json!({"name": "Zone", "rename": "Area"})).unwrap_err().contains("category"));
}
