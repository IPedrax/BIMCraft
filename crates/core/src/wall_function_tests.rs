//! Wall Function (`WallType.function`): built-in values, `type` edits, the `function` field of walls in
//! `elements`, and the additive format 22 field.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{FORMAT, Model, WallFunction};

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

#[test]
fn builtin_wall_types_have_their_wall_functions() {
    let s = Session::new();
    let function = |name: &str| s.model.types.wall.get(name).map(|t| t.function);
    assert_eq!(function("Exterior - 300mm"), Some(WallFunction::Exterior));
    assert_eq!(function("Timber Frame Exterior - 235mm"), Some(WallFunction::Exterior));
    assert_eq!(function("Interior - 100mm"), Some(WallFunction::Interior));
    assert_eq!(function("Generic - 200mm"), Some(WallFunction::Generic));
    assert_eq!(function("Timber Frame - 134mm"), Some(WallFunction::Generic));
    assert_eq!(function("Timber Frame - 205mm"), Some(WallFunction::Generic));
    for function in WallFunction::ALL {
        assert_eq!(WallFunction::parse(function.name()), Some(function), "{function:?}");
    }
    assert_eq!(WallFunction::parse("core-shaft"), None, "names are exact");
    assert_eq!(WallFunction::parse("Interior"), None, "names are lower case");
    assert_eq!(WallFunction::parse("nope"), None);
}

#[test]
fn type_sets_preserves_and_resets_wall_function() {
    let mut s = Session::new();
    // A new type without `function` is generic, and its JSON leaves the default out.
    let made = run(&mut s, "type", json!({"category": "wall", "name": "Plain", "thickness": 150}));
    assert!(made["type"].get("function").is_none(), "{made}");
    assert_eq!(s.model.types.wall["Plain"].function, WallFunction::Generic);
    // Set explicitly.
    let made = run(&mut s, "type", json!({"category": "wall", "name": "Plain", "function": "interior"}));
    assert_eq!(made["type"]["function"], json!("interior"));
    assert_eq!(s.model.types.wall["Plain"].function, WallFunction::Interior);
    // Left out or null, an existing type keeps it.
    let made = run(&mut s, "type", json!({"category": "wall", "name": "Plain", "thickness": 125}));
    assert_eq!(made["type"]["function"], json!("interior"));
    let made = run(&mut s, "type", json!({"category": "wall", "name": "Plain", "function": null}));
    assert_eq!(made["type"]["function"], json!("interior"));
    // `generic` resets it, and the serialized type omits the default again.
    let made = run(&mut s, "type", json!({"category": "wall", "name": "Plain", "function": "generic"}));
    assert!(made["type"].get("function").is_none(), "{made}");
    assert_eq!(s.model.types.wall["Plain"].function, WallFunction::Generic);
    // A new type with an explicit function gets it.
    let made = run(&mut s, "type", json!({"category": "wall", "name": "Shaft", "thickness": 200, "function": "core_shaft"}));
    assert_eq!(made["type"]["function"], json!("core_shaft"));
    // Bad values and other categories are refused.
    let e = err(&mut s, "type", json!({"category": "wall", "name": "Plain", "function": "nope"}));
    assert!(e.contains("`function`") && e.contains("core_shaft") && e.contains("nope"), "{e}");
    let e = err(&mut s, "type", json!({"category": "wall", "name": "Plain", "function": 5}));
    assert!(e.contains("`function`"), "{e}");
    let e = err(&mut s, "type", json!({"category": "floor", "name": "Generic - 200mm", "function": "interior"}));
    assert!(e.contains("`function` is for a wall type"), "{e}");
}

#[test]
fn walls_report_their_type_function_in_elements_and_only_projects_it() {
    let mut s = Session::new();
    let generic = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].as_u64().unwrap();
    assert_eq!(element(&mut s, generic)["function"], json!("generic"), "default Generic - 200mm");
    let interior =
        run(&mut s, "wall", json!({"points": [[0, 1000], [4000, 1000]], "type": "Interior - 100mm"}))["ids"][0].as_u64().unwrap();
    assert_eq!(element(&mut s, interior)["function"], json!("interior"));
    let exterior =
        run(&mut s, "wall", json!({"points": [[0, 2000], [4000, 2000]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
    assert_eq!(element(&mut s, exterior)["function"], json!("exterior"));
    // It works through `only` like any top-level field.
    let only = run(&mut s, "elements", json!({"category": "wall", "only": ["function"], "limit": 3}));
    for e in only["elements"].as_array().unwrap() {
        assert!(e.get("function").is_some(), "{e}");
        assert!(e.get("thickness").is_none(), "{e}");
        assert!(e.get("id").is_some(), "{e}");
    }
    // An unknown type falls back to generic.
    let before = s.model_mut().types.wall.remove("Exterior - 300mm");
    assert!(before.is_some());
    assert_eq!(element(&mut s, exterior)["function"], json!("generic"));
}

#[test]
fn wall_function_is_additive_in_format_22_and_survives_round_trip() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "wall", "name": "Exterior - 300mm", "function": "interior"}));
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.format, FORMAT);
    assert_eq!(FORMAT, 22);
    assert_eq!(back.types.wall["Exterior - 300mm"].function, WallFunction::Interior);
    // A file of 22 without the field opens as generic.
    let mut file: Value = serde_json::from_str(&text).unwrap();
    file["types"]["wall"]["Exterior - 300mm"].as_object_mut().unwrap().remove("function");
    let (older, left_out) = Model::read(&file.to_string()).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(older.types.wall["Exterior - 300mm"].function, WallFunction::Generic);
}
