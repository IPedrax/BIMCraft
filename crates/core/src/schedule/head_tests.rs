//! Head Height, a door's or a window's: how high its head stands over its level. Read by schedules and tags, and set by
//! `modify`, its sill following.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::schedule;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

/// A wall whose base is `drop` under its level, with a window 900 over the level and a door on it.
fn house(drop: f64) -> (Session, u64, u64) {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "window", "name": "W", "width": 900, "height": 1500, "sill": 900}));
    run(&mut s, "type", json!({"category": "door", "name": "D", "width": 900, "height": 2100}));
    let wall = id(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "base_offset": -drop, "height": 3000})));
    let window = id(&run(&mut s, "window", json!({"wall": wall, "offset": 2000, "type": "W", "sill": 900.0 + drop})));
    let door = id(&run(&mut s, "door", json!({"wall": wall, "offset": 5000, "type": "D", "sill": drop})));
    (s, window, door)
}

fn read(s: &Session, id: u64) -> Option<String> {
    schedule::field_text(&s.model, id, "Head Height")
}

/// Element `id` of category `cat` as `elements` tells it.
fn element(s: &mut Session, cat: &str, id: u64) -> Value {
    let all = run(s, "elements", json!({"category": cat}));
    all["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).unwrap().clone()
}

/// The rows of a new window schedule showing `fields`.
fn rows(s: &mut Session, fields: Value) -> Vec<Vec<Value>> {
    let made = run(s, "schedule", json!({"category": "window", "name": "Openings", "fields": fields}));
    let at = s.model.elements.id(id(&made)).unwrap();
    let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(at).cloned() else { panic!("no schedule") };
    schedule::table(&s.model, &sc).unwrap().rows
}

#[test]
fn a_door_and_a_window_report_their_head_over_their_level_even_where_the_wall_starts_below_it() {
    for drop in [0.0, 300.0] {
        let (mut s, window, door) = house(drop);
        assert_eq!((read(&s, window).as_deref(), read(&s, door).as_deref()), (Some("2400"), Some("2100")), "a base {drop} down");
        assert_eq!(element(&mut s, "window", window)["head_height"], json!(2400.0));
        assert_eq!(rows(&mut s, json!(["Head Height"])), vec![vec![json!(2400.0)]]);
        for (of, text) in [(window, "2400"), (door, "2100")] {
            let tag = id(&run(&mut s, "tag", json!({"id": of, "label": "Head Height"})));
            assert_eq!(element(&mut s, "tag", tag)["text"], text);
        }
        // Only a door's or a window's.
        assert!(!schedule::fields(&s.model, "wall").iter().any(|(n, _)| n == "Head Height"));
    }
}

#[test]
fn setting_the_head_height_moves_the_sill() {
    let (mut s, window, door) = house(300.0);
    let changed = run(&mut s, "modify", json!({"id": window, "head_height": 2100}));
    assert_eq!(changed["head_height"], json!(2100.0), "it answers with the element, as `modify` does");
    assert_eq!((element(&mut s, "window", window)["sill"].clone(), read(&s, window)), (json!(900.0), Some("2100".into())));
    // Several at once, each by its own height; with a type, the new type's.
    run(&mut s, "type", json!({"category": "window", "name": "Short", "width": 900, "height": 600}));
    run(&mut s, "modify", json!({"id": window, "type": "Short", "head_height": 2200}));
    assert_eq!(element(&mut s, "window", window)["sill"], json!(1900.0));
    run(&mut s, "modify", json!({"ids": [window, door], "head_height": 2300}));
    assert_eq!((read(&s, window).as_deref(), read(&s, door).as_deref()), (Some("2300"), Some("2300")));
    // One undo step, and nothing changed by what is refused.
    run(&mut s, "undo", json!({}));
    assert_eq!((read(&s, window).as_deref(), read(&s, door).as_deref()), (Some("2200"), Some("2100")));
    let wall = element(&mut s, "door", door)["host"].clone();
    for (p, says) in [
        (json!({"id": window, "head_height": 2000, "sill": 100}), "not both"),
        (json!({"id": wall, "head_height": 2000}), "a door's or a window's"),
        (json!({"id": window, "head_height": 100}), "base"),
        (json!({"id": window, "head_height": "high"}), "head_height"),
    ] {
        let e = s.execute("modify", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    assert_eq!(read(&s, window).as_deref(), Some("2200"));
}

#[test]
fn a_head_height_a_project_already_has_stays_its_own() {
    // A project parameter of the name, in a file made before doors and windows had their own.
    let (s, window, _) = house(0.0);
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    file["parameters"] = json!({"Head Height": {"kind": "text", "categories": ["window"]}});
    let (model, left_out) = crate::model::Model::read(&file.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let mut s = Session::new();
    s.reset(model, None);
    run(&mut s, "modify", json!({"id": window, "params": {"Head Height": "8'-0\" AFF"}}));
    assert_eq!(read(&s, window).as_deref(), Some("8'-0\" AFF"));
    let e = s.execute("schedule", &json!({"category": "window", "name": "Two", "fields": [{"name": "Head Height", "formula": "Sill"}]}));
    assert!(e.unwrap_err().contains("have a field of that name"));
    // It can still be changed, though not taken to the doors, which have none of the name.
    run(&mut s, "parameter", json!({"name": "Head Height", "description": "Over the finished floor", "rename": "Head Height"}));
    let e = s.execute("parameter", &json!({"name": "Head Height", "categories": ["window", "door"]})).unwrap_err();
    assert!(e.contains("doors have a `Head Height` of their own"), "{e}");
    // A schedule's calculated field, as one was made before this was a field.
    let (mut s, ..) = house(0.0);
    let fields = json!([{"name": "Head Height", "formula": "Sill + Height + 10", "kind": "length"}]);
    assert_eq!(rows(&mut s, fields), vec![vec![json!(2410.0)]]);
    // A window family's.
    let (mut s, window, _) = house(0.0);
    run(
        &mut s,
        "family",
        json!({"name": "Own Head", "category": "window",
            "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 1200}, {"name": "Head Height", "value": 2134}],
            "types": {"A": {}},
            "forms": [{"profile": [[-400, -40], [400, -40], [400, 40], [-400, 40]], "from": 0, "to": 40, "material": ""}]}),
    );
    let wall = element(&mut s, "window", window)["host"].clone();
    let own = id(&run(&mut s, "window", json!({"wall": wall, "offset": 6500, "family": "Own Head"})));
    assert_eq!((read(&s, own).as_deref(), read(&s, window).as_deref()), (Some("2134"), Some("2400")));
}

#[test]
fn no_new_project_parameter_takes_the_name_for_doors_or_windows() {
    let (mut s, window, _) = house(0.0);
    for cat in ["door", "window"] {
        let e = s.execute("parameter", &json!({"name": "Head Height", "kind": "length", "categories": ["wall", cat]})).unwrap_err();
        assert!(e.contains("of their own"), "{cat}: {e}");
    }
    run(&mut s, "parameter", json!({"name": "Head", "kind": "length", "categories": ["window"]}));
    let e = s.execute("parameter", &json!({"name": "Head", "rename": "Head Height"})).unwrap_err();
    assert!(e.contains("windows have a `Head Height` of their own"), "{e}");
    assert_eq!(read(&s, window).as_deref(), Some("2400"));
    // Nor is one brought in from a shared parameter file.
    let path = tempfile::tempdir().unwrap().keep().join("office.txt");
    let text = "*GROUP\tID\tNAME\r\nGROUP\t1\tOpenings\r\n\
        *PARAM\tGUID\tNAME\tDATATYPE\tDATACATEGORY\tGROUP\tVISIBLE\tDESCRIPTION\tUSERMODIFIABLE\tHIDEWHENNOVALUE\r\n\
        PARAM\t1f2e3d4c-5b6a-4789-8abc-def012345678\tHead Height\tLENGTH\t\t1\t1\t\t1\t0\r\n";
    std::fs::write(&path, text).unwrap();
    let r = run(&mut s, "parameter_import", json!({"path": path, "categories": ["door"], "dry_run": true}));
    assert_eq!(r["conflict"], 1, "{r}");
    assert!(r.to_string().contains("doors already have their own `Head Height`"), "{r}");
    // Other categories may have one.
    run(&mut s, "parameter", json!({"name": "Head Height", "kind": "length", "categories": ["wall"]}));
    assert_eq!(read(&s, window).as_deref(), Some("2400"));
}
