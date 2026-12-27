//! Cells written through `schedule_edit`: where each value goes, what is refused and why, and that it is one undo step.

use serde_json::{Value, json};

use super::cells::{choices, editable, shared_with};
use super::{fields, standard, table};
use crate::engine::Session;
use crate::model::{Element, Id};
use crate::units::Units;

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn of(s: &Session, cat: &str) -> Vec<Id> {
    s.model.elements.iter().filter(|(_, e)| e.category() == cat).map(|(id, _)| *id).collect()
}

/// Field `name` of element `id`, as a schedule of its category has it.
fn cell(s: &Session, id: Id, name: &str) -> Value {
    super::field_value_with(&s.model, id, name, &crate::rooms::Rooms::new(&s.model)).map_or(Value::Null, |(_, v)| v)
}

/// A box 8 m by 6 m with three doors of one type, a window and a room.
fn house() -> Session {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "height": 3000}));
    for x in [1000, 3500, 6000] {
        run(&mut s, "door", json!({"at": [x, 0]}));
    }
    run(&mut s, "window", json!({"at": [4000, 6000]}));
    run(&mut s, "room", json!({"point": [4000, 3000], "name": "Hall"}));
    s
}

#[test]
fn a_mark_typed_is_the_doors_in_one_undo_step() {
    let mut s = house();
    let doors = of(&s, "door");
    let set = json!([{"id": doors[0], "field": "Mark", "value": "A-1"}, {"id": doors[1], "field": "Mark", "value": "A-2"}]);
    let out = run(&mut s, "schedule_edit", json!({"schedule": "door", "set": set}));
    assert_eq!(out["changed"].as_array().unwrap().len(), 2);
    assert_eq!((cell(&s, doors[0], "Mark"), cell(&s, doors[1], "Mark")), (json!("A-1"), json!("A-2")));
    run(&mut s, "undo", json!({}));
    assert_ne!(cell(&s, doors[0], "Mark"), json!("A-1"));
    assert_ne!(cell(&s, doors[1], "Mark"), json!("A-2"), "both went back with one undo");
}

#[test]
fn a_width_typed_is_the_types_and_says_how_many_it_reaches() {
    let mut s = house();
    let doors = of(&s, "door");
    assert_eq!(shared_with(&s.model, doors[0], "Width").map(|(_, n)| n), Some(3));
    assert_eq!(shared_with(&s.model, doors[0], "Mark"), None);
    let out = run(&mut s, "schedule_edit", json!({"schedule": "door", "set": [{"id": doors[0], "field": "Width", "value": "0.95 m"}]}));
    assert_eq!(out["types"][0]["elements"], json!(3), "{out}");
    for d in &doors {
        assert_eq!(cell(&s, *d, "Width"), json!(950.0));
    }
}

#[test]
fn two_cells_of_one_type_that_disagree_refuse_the_second() {
    let mut s = house();
    let doors = of(&s, "door");
    let set = json!([{"id": doors[0], "field": "Width", "value": 950}, {"id": doors[1], "field": "Width", "value": 1000}]);
    let out = run(&mut s, "schedule_edit", json!({"schedule": "door", "set": set}));
    assert_eq!((out["changed"].as_array().unwrap().len(), out["refused"][0]["id"].clone()), (1, json!(doors[1])), "{out}");
    assert_eq!(cell(&s, doors[1], "Width"), json!(950.0));
}

#[test]
fn cells_of_one_type_that_agree_are_refused_together() {
    let mut s = house();
    let doors = of(&s, "door");
    let set = json!([
        {"id": doors[0], "field": "Width", "value": 200_000}, {"id": doors[1], "field": "Width", "value": 200_000},
        {"id": doors[0], "field": "Mark", "value": "D-9"}
    ]);
    let out = run(&mut s, "schedule_edit", json!({"schedule": "door", "set": set}));
    let refused: Vec<(&Value, &Value)> = out["refused"].as_array().unwrap().iter().map(|r| (&r["set"], &r["id"])).collect();
    assert_eq!(refused, [(&json!(0), &json!(doors[0])), (&json!(1), &json!(doors[1]))], "{out}");
    assert_eq!(out["refused"][0]["reason"], out["refused"][1]["reason"]);
    assert_eq!(out["changed"].as_array().unwrap().len(), 1, "{out}");
}

#[test]
fn a_cell_worked_out_is_refused_with_its_reason_and_the_rest_are_written() {
    let mut s = house();
    let room = of(&s, "room")[0];
    let set = json!([{"id": room, "field": "Area", "value": 12}, {"id": room, "field": "Name", "value": "Lobby"}]);
    let out = run(&mut s, "schedule_edit", json!({"schedule": "room", "set": set}));
    assert_eq!(cell(&s, room, "Name"), json!("Lobby"));
    assert_eq!((out["refused"][0]["field"].clone(), out["refused"][0]["set"].clone()), (json!("Area"), json!(0)));
    assert!(out["refused"][0]["reason"].as_str().unwrap().starts_with("Worked out"), "{out}");
    let before = std::sync::Arc::clone(&s.model);
    let e = s.execute("schedule_edit", &json!({"schedule": "room", "set": [{"id": room, "field": "Area", "value": 12}]})).unwrap_err();
    assert!(e.contains("no cell was changed"), "{e}");
    assert!(std::sync::Arc::ptr_eq(&before, &s.model), "and nothing is");
}

#[test]
fn a_value_that_leaves_the_project_wrong_is_left_out_alone() {
    let mut s = house();
    let window = of(&s, "window")[0];
    let set = json!([{"id": window, "field": "Sill", "value": 1.0e12}, {"id": window, "field": "Mark", "value": "W-1"}]);
    let out = run(&mut s, "schedule_edit", json!({"schedule": "window", "set": set}));
    assert_eq!(cell(&s, window, "Mark"), json!("W-1"), "{out}");
    assert_eq!(out["refused"].as_array().unwrap().len(), 1, "{out}");
}

#[test]
fn project_parameters_go_to_the_element_or_its_type() {
    let mut s = house();
    let doors = of(&s, "door");
    run(&mut s, "parameter", json!({"name": "Fire Rating", "kind": "text", "categories": ["door"], "scope": "type"}));
    run(&mut s, "parameter", json!({"name": "Clearance", "kind": "length", "categories": ["door"]}));
    run(&mut s, "parameter", json!({"name": "Checked", "kind": "yesno", "categories": ["door"]}));
    let set = json!([
        {"id": doors[0], "field": "Fire Rating", "value": "EI 30"}, {"id": doors[0], "field": "Clearance", "value": "1.2 m"},
        {"id": doors[0], "field": "Checked", "value": "Yes"}
    ]);
    run(&mut s, "schedule_edit", json!({"schedule": "door", "set": set}));
    assert_eq!(cell(&s, doors[2], "Fire Rating"), json!("EI 30"), "the type's is every door's");
    assert_eq!((cell(&s, doors[0], "Clearance"), cell(&s, doors[1], "Clearance")), (json!(1200.0), Value::Null));
    assert_eq!(cell(&s, doors[0], "Checked"), json!(true));
    // Let go of, it has none.
    run(&mut s, "schedule_edit", json!({"schedule": "door", "set": [{"id": doors[0], "field": "Clearance", "value": ""}]}));
    assert_eq!(cell(&s, doors[0], "Clearance"), Value::Null);
}

#[test]
fn a_type_a_level_and_a_name_are_chosen_from_what_there_is() {
    let mut s = house();
    run(&mut s, "level", json!({"name": "Upper", "elevation": 4000}));
    run(&mut s, "type", json!({"category": "door", "name": "Wide", "width": 1100, "height": 2100}));
    let (door, wall) = (of(&s, "door")[0], of(&s, "wall")[0]);
    assert!(choices(&s.model, door, "Type").contains(&"Wide".to_string()));
    assert!(choices(&s.model, wall, "Level").contains(&"Upper".to_string()));
    run(&mut s, "schedule_edit", json!({"schedule": "door", "set": [{"id": door, "field": "Type", "value": "Wide"}]}));
    assert_eq!(cell(&s, door, "Width"), json!(1100.0));
    let level = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(l) if l.name == "Upper")).map(|(id, _)| *id).unwrap();
    run(&mut s, "schedule_edit", json!({"schedule": "level", "set": [{"id": level, "field": "Name", "value": "First"}]}));
    assert_eq!(cell(&s, level, "Name"), json!("First"));
}

#[test]
fn a_length_is_read_in_the_projects_units_and_an_area_back_from_them() {
    let mut s = house();
    run(&mut s, "parameter", json!({"name": "Share", "kind": "area", "categories": ["room"]}));
    s.model_mut().units = Units::Feet;
    let window = of(&s, "window")[0];
    run(&mut s, "schedule_edit", json!({"schedule": "window", "set": [{"id": window, "field": "Sill", "value": "3'"}]}));
    assert!((cell(&s, window, "Sill").as_f64().unwrap() - 914.4).abs() < 1e-6);
    let room = of(&s, "room")[0];
    run(&mut s, "schedule_edit", json!({"schedule": "room", "set": [{"id": room, "field": "Share", "value": "100 ft²"}]}));
    assert!((cell(&s, room, "Share").as_f64().unwrap() - 9.290304).abs() < 1e-6);
}

#[test]
fn a_pick_is_a_row_of_its_table_and_what_the_row_says_is_the_tables() {
    let mut s = house();
    let door = of(&s, "door")[0];
    let rows = json!([{"key": "HW2", "values": {"Lock": "Latch"}}, {"key": "HW1", "values": {"Lock": "Mortise"}}]);
    run(&mut s, "key_table", json!({"name": "Hardware", "columns": [{"name": "Lock"}], "rows": rows}));
    run(&mut s, "parameter", json!({"name": "Hardware", "kind": "key", "table": "Hardware", "categories": ["door"]}));
    let mut offered = choices(&s.model, door, "Hardware");
    offered.sort();
    assert_eq!(offered, ["HW1", "HW2"], "every row, picked before or not");
    let edit = |s: &mut Session, field: &str, value: &str| {
        s.execute("schedule_edit", &json!({"schedule": "door", "set": [{"id": door, "field": field, "value": value}]}))
    };
    edit(&mut s, "Hardware", "HW1").unwrap();
    assert_eq!(cell(&s, door, "Lock"), json!("Mortise"));
    let e = edit(&mut s, "Hardware", "HW9").unwrap_err();
    assert!(e.contains("HW9") && e.contains("HW1"), "it says the rows there are: {e}");
    let e = edit(&mut s, "Lock", "Bolt").unwrap_err();
    assert!(e.contains("key table"), "{e}");
    edit(&mut s, "Hardware", "").unwrap();
    assert_eq!(cell(&s, door, "Lock"), Value::Null);
}

#[test]
fn comments_are_typed_in_every_category_and_in_a_schedule_of_several() {
    let mut s = house();
    let (door, wall) = (of(&s, "door")[0], of(&s, "wall")[0]);
    run(&mut s, "schedule_edit", json!({"schedule": "wall", "set": [{"id": wall, "field": "Comments", "value": "North"}]}));
    assert_eq!(cell(&s, wall, "Comments"), json!("North"));
    let several =
        json!({"name": "All", "category": "multicategory", "categories": ["door", "wall"], "fields": ["Category", "Mark", "Comments"]});
    run(&mut s, "schedule", several);
    let set = json!([{"id": door, "field": "Comments", "value": "a"}, {"id": wall, "field": "Mark", "value": "W1"}]);
    let out = run(&mut s, "schedule_edit", json!({"schedule": "All", "set": set}));
    assert_eq!(out["refused"], json!([]), "{out}");
    assert_eq!((cell(&s, door, "Comments"), cell(&s, wall, "Mark")), (json!("a"), json!("W1")));
}

#[test]
fn a_first_mark_comments_or_type_mark_typed_makes_its_parameter() {
    let mut s = house();
    let (wall, room, door, window) = (of(&s, "wall")[0], of(&s, "room")[0], of(&s, "door")[0], of(&s, "window")[0]);
    assert!(s.model.parameters.is_empty());
    let said = [
        ("wall", wall, "Mark", "W-1"),
        ("wall", wall, "Type Mark", "A"),
        ("room", room, "Comments", "Quiet"),
        ("door", door, "Comments", "Rehang"),
        ("door", door, "Type Mark", "D1"),
        ("window", window, "Comments", "Obscured"),
    ];
    for (of, id, field, value) in said {
        // Emptying what nothing has yet changes nothing.
        let empty = run(&mut s, "schedule_edit", json!({"schedule": of, "set": [{"id": id, "field": field, "value": null}]}));
        assert!(empty.get("refused").is_none_or(|r| r.as_array().is_some_and(Vec::is_empty)), "{field}: {empty}");
        let out = run(&mut s, "schedule_edit", json!({"schedule": of, "set": [{"id": id, "field": field, "value": value}]}));
        assert_eq!(out["changed"].as_array().map(Vec::len), Some(1), "{field}: {out}");
        assert_eq!(cell(&s, id, field), json!(value), "{field}");
    }
    let other = of(&s, "door")[1];
    assert_eq!(
        (cell(&s, other, "Type Mark"), cell(&s, other, "Comments")),
        (json!("D1"), Value::Null),
        "the type's, and the element's own"
    );
}

#[test]
fn a_ready_made_door_schedules_comments_are_typed() {
    let mut s = house();
    let made = run(&mut s, "schedule", json!({"template": "door_schedule"}));
    let door = of(&s, "door")[0];
    run(&mut s, "schedule_edit", json!({"schedule": made["id"], "set": [{"id": door, "field": "Comments", "value": "Rehang"}]}));
    assert_eq!(cell(&s, door, "Comments"), json!("Rehang"));
}

#[test]
fn a_windows_level_and_its_sill_over_it_are_typed() {
    let mut s = house();
    run(&mut s, "level", json!({"name": "Mezzanine", "elevation": 500}));
    let window = of(&s, "window")[0];
    let edit = |s: &mut Session, field: &str, value: Value| {
        run(s, "schedule_edit", json!({"schedule": "window", "set": [{"id": window, "field": field, "value": value}]}))
    };
    edit(&mut s, "Level", json!("Mezzanine"));
    assert_eq!(cell(&s, window, "Level"), json!("Mezzanine"));
    edit(&mut s, "Sill", json!(300));
    assert_eq!((cell(&s, window, "Sill"), cell(&s, window, "Level")), (json!(300.0), json!("Mezzanine")));
    let e =
        s.execute("schedule_edit", &json!({"schedule": "window", "set": [{"id": window, "field": "Elevation from Level", "value": 1}]}));
    assert!(e.unwrap_err().contains("Worked out"));
}

#[test]
fn a_dry_run_answers_and_changes_nothing() {
    let mut s = house();
    let door = of(&s, "door")[0];
    let before = std::sync::Arc::clone(&s.model);
    let set = json!([{"id": door, "field": "Mark", "value": "Z"}]);
    let out = run(&mut s, "schedule_edit", json!({"schedule": "door", "set": set, "dry_run": true}));
    assert_eq!(out["changed"][0]["value"], json!("Z"));
    assert!(std::sync::Arc::ptr_eq(&before, &s.model));
}

/// Every cell of every category said to take a value takes the one it has: typed back, it is not refused, and it stays.
#[test]
fn every_cell_that_can_be_typed_takes_its_own_value() {
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    let (mut wrote, mut wrong) = (0, Vec::new());
    for cat in super::categories() {
        let (_, sc) = standard(&s.model, cat);
        let Some(id) = of(&s, cat).first().copied() else { continue };
        for (name, _) in fields(&s.model, cat) {
            let v = cell(&s, id, &name);
            if v.is_null() || editable(&s.model, &sc, id, &name).is_err() {
                continue;
            }
            wrote += 1;
            let set = json!([{"id": id, "field": name, "value": v}]);
            match s.execute("schedule_edit", &json!({"schedule": cat, "set": set})) {
                Ok(_) if cell(&s, id, &name) == v => {}
                Ok(_) => wrong.push(format!("{cat} {name}: {v} became {}", cell(&s, id, &name))),
                Err(e) => wrong.push(format!("{cat} {name} {v}: {e}")),
            }
        }
        table(&s.model, &sc).unwrap();
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(wrote > 40, "{wrote} cells were tried");
}

#[test]
fn a_series_goes_on_and_what_is_none_repeats() {
    let on = |from: &[&str], n: usize| super::cells::series(&from.iter().map(|s| s.to_string()).collect::<Vec<_>>(), n);
    assert_eq!(on(&["D-01"], 2), ["D-02", "D-03"]);
    assert_eq!(on(&["D-09"], 1), ["D-10"]);
    assert_eq!(on(&["10", "20"], 2), ["30", "40"]);
    assert_eq!(on(&["900"], 2), ["900", "900"], "one number is copied");
    assert_eq!(on(&["a", "b"], 3), ["a", "b", "a"]);
    assert_eq!(on(&["2.10"], 1), ["2.10"], "a decimal is no counter");
    assert_eq!(on(&["A1", "B2"], 2), ["A1", "B2"]);
    assert_eq!(on(&["3", "2"], 5), ["3", "2", "3", "2", "3"], "never below zero");
    assert!(on(&[], 4).is_empty());
}
