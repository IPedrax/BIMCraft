//! A family's own line styles, line patterns, fill patterns and filled region types (`family/styles.rs`), as Revit's family
//! carries its own: kept in it, the ones its symbols use brought into the project when it is loaded, and a name the project
//! has already kept the project's, with a warning where the family's differs.

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// An annotation family `Tag` drawn in its own `Red Dash` (on its pattern `Tick`) and filled with its own `Hatched` (its
/// pattern `Stripes`); carrying `Spare`, which nothing of it uses.
fn tag() -> Value {
    json!({
        "name": "Tag", "category": "annotation", "types": {"A": {}},
        "symbols": [
            {"line": [[0, 0], [10, 0]], "style": "Red Dash"},
            {"fill": {"rings": [[[0, 0], [5, 0], [5, 5]]], "type": "Hatched"}},
        ],
        "line_patterns": {"Tick": [{"dash": 2}, {"space": 1}]},
        "line_styles": {"Red Dash": {"pen": 3, "color": [200, 0, 0], "pattern": "Tick"}, "Spare": {"pen": 1}},
        "fill_patterns": {"Stripes": {"target": "drafting", "lines": [{"angle": 45, "spacing": 2}]}},
        "region_types": {"Hatched": {"foreground": "Stripes", "foreground_color": [0, 0, 200]}},
    })
}

#[test]
fn the_object_styles_picker_only_restricts_patterns_used_by_subcategories() {
    let long = "x".repeat(crate::subcategory::MAX_NAME + 1);
    let mut s = Session::new();
    let mut lamp = json!({
        "name": "Lamp", "category": "lighting", "types": {"A": {}},
        "line_patterns": {long.clone(): [{"dash": 2}, {"space": 1}]},
        "subcategories": [{"name": "Lens"}]
    });
    run(&mut s, "family", lamp.clone());
    lamp["subcategories"][0]["pattern"] = json!(long);
    assert!(s.execute("family", &lamp).unwrap_err().contains("one line"));
    let mut paper = tag();
    paper["subcategories"] = json!([{"name": "Lens"}]);
    assert!(s.execute("family", &paper).unwrap_err().contains("does not support custom subcategories"));
}

#[test]
fn a_line_style_and_a_subcategory_use_the_same_family_pattern_table() {
    let mut s = Session::new();
    let stroke = json!([{"dash": 2}, {"space": 1}]);
    let lamp = json!({
        "name": "Lamp", "category": "lighting", "types": {"A": {}},
        "line_styles": {"Red Dash": {"pen": 3, "pattern": "Tick"}},
        "subcategories": [{"name": "Lens", "pattern": "Lens Dash"}],
        "symbols": [{"line": [[0, 0], [10, 0]], "style": "Red Dash", "subcategory": "Lens"}],
        "line_patterns": {"Tick": stroke, "Lens Dash": stroke, "Spare": stroke}
    });
    run(&mut s, "family", lamp);
    let back = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
    assert_eq!(back.line_styles["Red Dash"].pattern.as_deref(), Some("Tick"));
    assert_eq!(back.object_style("lighting:lens").pattern.as_deref(), Some("Lens Dash"));
    for name in ["Tick", "Lens Dash"] {
        assert_eq!(back.line_patterns[name], back.families["Lamp"].line_patterns[name]);
    }
    assert!(back.families["Lamp"].line_patterns.contains_key("Spare"));
    assert!(!back.line_patterns.contains_key("Spare"));
}

#[test]
fn a_family_carries_its_own_styles_and_loading_it_brings_the_ones_it_uses_into_the_project() {
    let mut s = Session::new();
    let r = run(&mut s, "family", tag());
    let m = &s.model;
    let f = &m.families["Tag"];
    assert_eq!(f.line_styles["Red Dash"].color, [200, 0, 0], "kept in the family");
    assert_eq!(m.line_styles["Red Dash"].pattern.as_deref(), Some("Tick"), "its line style came in");
    assert!(m.line_patterns.contains_key("Tick"), "and the pattern it names");
    assert_eq!(m.region_types["Hatched"].foreground.as_deref(), Some("Stripes"), "its region type came in");
    assert!(m.fill_patterns.contains_key("Stripes"), "and the pattern that names");
    assert!(!m.line_styles.contains_key("Spare"), "what nothing of it uses stays in the family");
    assert_eq!(r["warnings"], json!([]), "nothing the project had: nothing to say");
    // It is kept in a file.
    let back = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
    assert_eq!(back.families["Tag"], s.model.families["Tag"]);
}

#[test]
fn a_style_the_project_has_already_stays_the_projects_and_a_different_one_is_warned_of() {
    let mut s = Session::new();
    run(&mut s, "line_style", json!({"name": "Red Dash", "pen": 5, "color": [0, 150, 0]}));
    let r = run(&mut s, "family", tag());
    assert_eq!(s.model.line_styles["Red Dash"].color, [0, 150, 0], "the project's is used");
    let warnings = r["warnings"].to_string();
    assert!(warnings.contains("Red Dash") && warnings.contains("project"), "said: {warnings}");
    // One of that name and the same: nothing to say.
    let mut s = Session::new();
    run(&mut s, "line_pattern", json!({"name": "Tick", "segments": [{"dash": 2}, {"space": 1}]}));
    run(&mut s, "line_style", json!({"name": "Red Dash", "pen": 3, "color": [200, 0, 0], "pattern": "Tick"}));
    let r = run(&mut s, "family", tag());
    assert!(!r["warnings"].to_string().contains("Red Dash"), "{}", r["warnings"]);
}

#[test]
fn what_a_family_carries_is_checked_as_a_projects_is() {
    let mut s = Session::new();
    let refused = |s: &mut Session, patch: Value| {
        let mut p = tag();
        if let (Some(o), Value::Object(patch)) = (p.as_object_mut(), patch) {
            o.extend(patch);
        }
        s.execute("family", &p).unwrap_err()
    };
    let e = refused(&mut s, json!({"line_styles": {"Red Dash": {"pen": 99}}}));
    assert!(e.contains("line_styles") && e.contains("pen"), "{e}");
    let e = refused(&mut s, json!({"line_patterns": {"Tick": []}}));
    assert!(e.contains("Tick"), "{e}");
    let e = refused(&mut s, json!({"line_styles": {" ": {"pen": 1}}}));
    assert!(e.contains("name"), "{e}");
    // A style naming a pattern neither the family nor the project has: the project's check says so.
    let e = refused(&mut s, json!({"line_patterns": {}}));
    assert!(e.contains("Tick"), "{e}");
    assert!(!s.model.families.contains_key("Tag"));
}

#[test]
fn a_family_keeps_a_copy_of_the_projects_styles_it_uses_and_its_own_are_drawn_over_the_projects() {
    let mut s = Session::new();
    run(&mut s, "line_style", json!({"name": "Blue", "pen": 2, "color": [0, 0, 255], "pattern": "Dash"}));
    let mut f: crate::family::Family = serde_json::from_value(json!({
        "category": "annotation", "types": {"A": {}},
        "symbols": [{"line": [[0, 0], [10, 0]], "style": "Blue"}, {"line": [[0, 1], [10, 1]], "style": "Wide Lines"}],
    }))
    .unwrap();
    assert!(crate::family::styles::keep_used(&mut f, &s.model));
    assert_eq!(f.line_styles["Blue"].color, [0, 0, 255]);
    assert!(f.line_styles.contains_key("Wide Lines"));
    assert!(f.line_patterns.contains_key("Dash"), "the pattern it is drawn in too");
    assert!(!crate::family::styles::keep_used(&mut f, &s.model), "nothing more the second time");
    // Its own drawn over the project's of the same name.
    f.line_styles.get_mut("Blue").unwrap().color = [9, 9, 9];
    let mut m = (*s.model).clone();
    crate::family::styles::lay_over(&mut m, &f);
    assert_eq!(m.line_styles["Blue"].color, [9, 9, 9]);
}

#[test]
fn a_family_keeps_a_copy_of_the_projects_patterns_its_own_styles_name_even_unused() {
    let mut s = Session::new();
    run(&mut s, "line_pattern", json!({"name": "Long", "segments": [{"dash": 6}, {"space": 2}]}));
    run(&mut s, "fill_pattern", json!({"name": "Grid", "target": "drafting", "lines": [{"angle": 0, "spacing": 3}]}));
    // It carries a style and a region type that nothing of it draws in, on the project's patterns.
    let mut f: crate::family::Family = serde_json::from_value(json!({
        "category": "annotation", "types": {"A": {}},
        "line_styles": {"Spare": {"pen": 1, "pattern": "Long"}},
        "region_types": {"Squares": {"foreground": "Grid"}},
    }))
    .unwrap();
    assert!(crate::family::styles::keep_used(&mut f, &s.model));
    assert!(f.line_patterns.contains_key("Long"), "the pattern its own style names");
    assert!(f.fill_patterns.contains_key("Grid"), "the pattern its own region type names");
    f.check_styles().unwrap();
}
