//! `delete_type`'s refusal names who holds the entry: an element with its family, type, level and position, a type heading, a
//! standard; the list is in order, capped at five, and adds up to what `library_uses` counts.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::library::Kind;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(r) => panic!("{id} {p} was taken: {r}"),
        Err(e) => e,
    }
}

/// A family `Chair` of two types, `Small` and `Large`, with a box form.
fn chair(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Chair", "category": "furniture", "types": {"Small": {}, "Large": {}},
            "forms": [{"plane": "xy", "profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "to": 450}]}),
    );
}

/// An annotation family `name` of one type, `A`, whose symbol is a small filled square.
fn tag(s: &mut Session, name: &str) {
    run(
        s,
        "family",
        json!({"name": name, "category": "annotation", "types": {"A": {}},
            "symbols": [{"fill": {"rings": [[[-2, -2], [2, -2], [2, 2], [-2, 2]]]}, "color": [255, 210, 0]}]}),
    );
}

/// Its name of `kind` and `name` as `library_uses` counts it.
fn used(s: &Session, kind: Kind, name: &str) -> usize {
    s.model.library_uses().get(&(kind, name.to_string())).copied().unwrap_or(0)
}

#[test]
fn delete_type_of_a_used_family_names_the_component_that_uses_it() {
    let mut s = Session::new();
    chair(&mut s);
    let id = run(&mut s, "component", json!({"family": "Chair", "type": "Small", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let steps = s.history().len();
    let e = refused(&mut s, "delete_type", json!({"family": "Chair"}));
    assert!(e.starts_with("delete_type: "), "{e}");
    assert!(e.contains("family `Chair` is used by component ") && e.ends_with(": change or delete what uses it first"), "{e}");
    assert!(e.contains(&format!("component {id} (Chair: Small, level Level 1, at [1000, 1000] mm)")), "{e}");
    // Nothing changed: the family and its component are there, and no step was made.
    assert!(s.model.families.contains_key("Chair"));
    assert!(s.model.elements.get(id).is_some());
    assert_eq!(s.history().len(), steps);
    // The id is the element's, and Select by ID finds it.
    let found = run(&mut s, "select_by_id", json!({"text": id.to_string()}));
    assert!(found["ids"].as_array().unwrap().iter().any(|v| v.as_u64() == Some(id)), "{found}");
}

#[test]
fn delete_type_of_a_used_family_lists_every_user_in_order_and_caps_the_list() {
    let mut s = Session::new();
    chair(&mut s);
    let ids: Vec<u64> = (0..7)
        .map(|i| {
            run(&mut s, "component", json!({"family": "Chair", "type": "Small", "at": [1000 + 500 * i, 1000]}))["id"].as_u64().unwrap()
        })
        .collect();
    let e = refused(&mut s, "delete_type", json!({"family": "Chair"}));
    for id in &ids[..5] {
        assert!(e.contains(&format!("component {id}")), "{id}: {e}");
    }
    assert!(e.contains(" and 2 more"), "{e}");
    for id in &ids[5..] {
        assert!(!e.contains(&format!("component {id}")), "{id} is past the cap: {e}");
    }
    assert_eq!(e.matches("component ").count(), 5, "{e}");
}

#[test]
fn delete_type_of_a_used_family_names_a_used_type_heading_and_a_standard() {
    let mut s = Session::new();
    tag(&mut s, "Head");
    run(&mut s, "section_type", json!({"name": "Section 1", "heading": {"family": {"family": "Head"}}}));
    let e = refused(&mut s, "delete_type", json!({"family": "Head"}));
    assert!(e.contains("section type Section 1 (heading family)"), "{e}");
    // A standard that draws its annotation with a family of the project's.
    let mut s = Session::new();
    tag(&mut s, "Std Head");
    run(&mut s, "custom_standard", json!({"name": "Test Standard", "from_project": true}));
    let family = s.model.families.get("Std Head").cloned().unwrap();
    s.model_mut().standards.get_mut("Test Standard").unwrap().annotation_families.insert("Std Head".to_string(), family);
    let e = refused(&mut s, "delete_type", json!({"family": "Std Head"}));
    assert!(e.contains("standard Test Standard (annotation family)"), "{e}");
}

#[test]
fn delete_type_of_a_family_names_an_annotation_a_door_a_planting_mix_and_a_wall_sweep() {
    let mut s = Session::new();
    tag(&mut s, "Tag");
    let annotation = run(&mut s, "annotation", json!({"family": "Tag", "view": "Level 1", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let wall = run(&mut s, "wall", json!({"points": [[0, 2000], [6000, 2000]]}))["ids"][0].as_u64().unwrap();
    let door = run(&mut s, "door", json!({"at": [3000, 2000], "family": "Single Door"}))["id"].as_u64().unwrap();
    run(
        &mut s,
        "family",
        json!({"name": "Tree", "category": "planting", "types": {"Maple": {}, "Oak": {}},
            "forms": [{"profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "to": 3000}]}),
    );
    let planting = run(
        &mut s,
        "planting_area",
        json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]],
            "mix": [{"family": "Tree", "type": "Maple"}, {"family": "Tree", "type": "Oak"}], "density": 1}),
    )["id"]
        .as_u64()
        .unwrap();
    run(
        &mut s,
        "family",
        json!({"name": "Band", "category": "profile", "types": {"Small": {}},
            "profile": [{"start": [0, 0], "end": [100, 0]}, {"start": [100, 0], "end": [100, 200]},
                        {"start": [100, 200], "end": [0, 200]}, {"start": [0, 200], "end": [0, 0]}]}),
    );
    run(&mut s, "wall_sweep", json!({"walls": [wall], "profile": "Band", "type": "Small", "height": 1000}));

    let e = refused(&mut s, "delete_type", json!({"family": "Tag"}));
    assert!(e.contains(&format!("annotation {annotation} (Tag: A")), "{e}");
    let e = refused(&mut s, "delete_type", json!({"family": "Single Door"}));
    assert!(e.contains(&format!("door {door} (Single Door:")), "{e}");
    let e = refused(&mut s, "delete_type", json!({"family": "Tree"}));
    assert!(e.contains(&format!("planting {planting} (Tree: Maple")), "{e}");
    assert!(e.contains("(2 uses)"), "one owner, two references: {e}");
    let e = refused(&mut s, "delete_type", json!({"family": "Band"}));
    assert!(e.contains(&format!("wall {wall} (Band: Small")), "{e}");
}

#[test]
fn delete_type_of_a_family_type_names_only_instances_of_that_type() {
    let mut s = Session::new();
    chair(&mut s);
    let small = run(&mut s, "component", json!({"family": "Chair", "type": "Small", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let large = run(&mut s, "component", json!({"family": "Chair", "type": "Large", "at": [2000, 1000]}))["id"].as_u64().unwrap();
    let e = refused(&mut s, "delete_type", json!({"family": "Chair", "type": "Small"}));
    assert!(e.contains(&format!("component {small}")), "{e}");
    assert!(!e.contains(&format!("component {large}")), "{e}");
    // The family's refusal names both.
    let e = refused(&mut s, "delete_type", json!({"family": "Chair"}));
    assert!(e.contains(&format!("component {small}")) && e.contains(&format!("component {large}")), "{e}");
    // A type no instance is of goes as before.
    run(&mut s, "delete", json!({"ids": [large]}));
    run(&mut s, "delete_type", json!({"family": "Chair", "type": "Large"}));
    assert!(!s.model.families["Chair"].types.contains_key("Large"));
}

#[test]
fn delete_type_of_an_ordinary_type_names_the_elements_that_use_it() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "wall", "name": "Spare 100", "thickness": 100}));
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": "Spare 100"}))["ids"][0].as_u64().unwrap();
    let e = refused(&mut s, "delete_type", json!({"category": "wall", "type": "Spare 100"}));
    assert!(e.contains("wall type `Spare 100` is used by wall "), "{e}");
    assert!(e.contains(&format!("wall {wall}")), "{e}");
    // A grid's type names its grids.
    let grid = run(&mut s, "grid", json!({"start": [0, 0], "end": [10000, 0], "name": "1"}))["id"].as_u64().unwrap();
    let e = refused(&mut s, "delete_type", json!({"category": "grid", "type": "Grid - ISO 128"}));
    assert!(e.contains(&format!("grid {grid}")), "{e}");
}

#[test]
fn delete_type_without_users_and_last_type_messages_are_unchanged() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Solo", "category": "furniture", "types": {"A": {}},
        "forms": [{"plane": "xy", "profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "to": 100}]}),
    );
    let r = run(&mut s, "delete_type", json!({"family": "Solo"}));
    assert_eq!(r["deleted"], json!({"kind": "family", "name": "Solo"}));
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Solo", "category": "furniture", "types": {"A": {}},
        "forms": [{"plane": "xy", "profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "to": 100}]}),
    );
    let e = refused(&mut s, "delete_type", json!({"family": "Solo", "type": "A"}));
    assert!(e.contains("`Solo: A` is its family's last type: delete the family"), "{e}");
    assert!(!e.contains("change or delete"), "{e}");
    let e = refused(&mut s, "delete_type", json!({"family": "No Such"}));
    assert!(e.contains("there is no family `No Such`"), "{e}");
    assert!(!e.contains("change or delete"), "{e}");
}

#[test]
fn the_used_by_list_and_library_uses_agree_for_a_family() {
    let mut s = Session::new();
    chair(&mut s);
    run(&mut s, "component", json!({"family": "Chair", "type": "Small", "at": [1000, 1000]}));
    run(&mut s, "component", json!({"family": "Chair", "type": "Large", "at": [2000, 1000]}));
    run(
        &mut s,
        "family",
        json!({"name": "Tree", "category": "planting", "types": {"Maple": {}, "Oak": {}},
            "forms": [{"profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "to": 3000}]}),
    );
    run(
        &mut s,
        "planting_area",
        json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]],
            "mix": [{"family": "Tree", "type": "Maple"}, {"family": "Tree", "type": "Oak"}], "density": 1}),
    );
    tag(&mut s, "Head");
    run(&mut s, "section_type", json!({"name": "Section 1", "heading": {"family": {"family": "Head"}}}));
    for family in ["Chair", "Tree", "Head"] {
        let used = used(&s, Kind::Family, family);
        assert!(used > 0, "{family} is used");
        let list = crate::used_by::used_by(&s.model, &Kind::Family, family);
        assert!(!list.is_empty(), "{family}: a list for every use");
        assert_eq!(list.iter().map(|u| u.uses).sum::<usize>(), used, "{family}: {list:?}");
    }
}

/// A type's own command with `delete`, refused as `{command}: {label} `{name}` is used by {who}…`, the project as it was.
fn kept(s: &mut Session, command: &str, name: &str, who: &str) {
    let was = s.model.clone();
    let e = refused(s, command, json!({"name": name, "delete": true}));
    assert!(e.starts_with(&format!("{command}: ")) && e.contains(&format!("`{name}` is used by ")) && e.contains(who), "{e}");
    assert!(e.ends_with(": change or delete what uses it first"), "{e}");
    assert!(s.model == was, "{command} changed the project");
}

#[test]
fn a_fill_type_or_line_style_a_familys_symbol_is_drawn_in_is_kept_by_its_own_command() {
    let mut s = Session::new();
    run(&mut s, "filled_region_type", json!({"name": "My Fill", "foreground_color": "#ff0000"}));
    run(&mut s, "line_style", json!({"name": "My Line", "pen": 5}));
    run(&mut s, "text_type", json!({"name": "My Text", "size": 3}));
    run(
        &mut s,
        "family",
        json!({"name": "Mark", "category": "annotation", "types": {"A": {}}, "symbols": [
            {"fill": {"rings": [[[-2, -2], [2, -2], [2, 2], [-2, 2]]], "type": "My Fill"}},
            {"line": [[0, 0], [10, 0]], "style": "My Line"}]}),
    );
    kept(&mut s, "filled_region_type", "My Fill", "family Mark");
    kept(&mut s, "line_style", "My Line", "family Mark");
    // Once nothing is drawn in them they go.
    run(&mut s, "family", json!({"name": "Mark", "delete": true}));
    run(&mut s, "filled_region_type", json!({"name": "My Fill", "delete": true}));
    run(&mut s, "line_style", json!({"name": "My Line", "delete": true}));
    run(&mut s, "text_type", json!({"name": "My Text", "delete": true}));
}

#[test]
fn a_type_a_3d_dimension_or_a_views_graphics_name_is_kept_and_the_refusal_says_who() {
    let mut s = Session::new();
    run(&mut s, "dimension_type", json!({"name": "Site"}));
    let d =
        run(&mut s, "dimension_3d", json!({"refs": [{"at": [0, 0, 0]}, {"at": [1000, 0, 0]}], "at": [0, -500, 0], "type": "Site"}))["id"]
            .as_u64()
            .unwrap();
    kept(&mut s, "dimension_type", "Site", &d.to_string());
    run(&mut s, "fill_pattern", json!({"name": "Mine", "lines": [{"angle": 45, "spacing": 2}]}));
    run(&mut s, "graphics", json!({"view": 100000, "categories": {"wall": {"cut": {"foreground": {"pattern": "Mine"}}}}}));
    kept(&mut s, "fill_pattern", "Mine", "100000");
}

#[test]
fn a_standards_own_copy_of_a_type_doesnt_keep_it() {
    let mut s = Session::new();
    run(&mut s, "custom_standard", json!({"name": "Office", "from_project": true, "set": true}));
    run(&mut s, "text_type", json!({"name": "Ours", "size": 3}));
    assert!(s.model.standards["Office"].text_types.contains_key("Ours"));
    run(&mut s, "text_type", json!({"name": "Ours", "delete": true}));
    assert!(!s.model.text_types.contains_key("Ours") && !s.model.standards["Office"].text_types.contains_key("Ours"));
}
