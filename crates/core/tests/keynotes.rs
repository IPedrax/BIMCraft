//! Keynotes: a number on a drawing, and the office's list that says what it means.

#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::Model;
    use serde_json::{Value, json};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    fn fails(s: &mut Session, id: &str, p: Value) -> String {
        let before = s.model.clone();
        let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
        assert!(s.model == before, "a refused command changed the project");
        e
    }

    /// A made-up list, and what picks from it: the brick material W-01, the interior wall type P-01.
    fn listed() -> Session {
        let mut s = Session::new();
        let rows = json!([{"key": "W-01", "values": {"Text": "FACE BRICK"}}, {"key": "W-02", "values": {"Text": "SHEATHING"}},
            {"key": "P-01", "values": {"Text": "STUD PARTITION"}}]);
        run(&mut s, "key_table", json!({"name": "Keynotes", "rows": []}));
        run(&mut s, "key_table", json!({"name": "Keynotes", "rows": rows}));
        run(&mut s, "material", json!({"name": "Brick", "parameters": {"Keynote": "W-01"}}));
        run(&mut s, "type_parameter", json!({"category": "wall", "type": "Interior - 100mm", "values": {"Keynote": "P-01"}}));
        s
    }

    fn of(m: &Model, material: &str) -> Value {
        m.materials[material].parameters.get("Keynote").cloned().unwrap_or(Value::Null)
    }

    #[test]
    fn the_first_list_of_keynotes_makes_its_column_and_the_parameter_that_picks_from_it() {
        let s = listed();
        let p = &s.model.parameters["Keynote"];
        assert_eq!(p.table.as_deref(), Some("Keynotes"));
        assert!(["wall", "door", "material"].iter().all(|c| p.categories.iter().any(|k| k == c)));
        assert_eq!(s.model.library.by_guid(bimcraft_core::keynotes::GUID).map(|(_, e)| e.name.as_str()), Some("Keynote"));
        assert_eq!(bimcraft_core::keynotes::parameter(&s.model).map(|(n, _)| n), Some("Keynote"));
        // Another table makes nothing.
        let mut other = Session::new();
        run(&mut other, "key_table", json!({"name": "Use", "rows": [{"key": "B"}]}));
        assert!(other.model.parameters.is_empty());
    }

    #[test]
    fn a_project_with_a_keynote_of_its_own_keeps_it() {
        let mut s = Session::new();
        run(&mut s, "parameter", json!({"name": "Keynote", "categories": ["wall"]}));
        run(&mut s, "key_table", json!({"name": "Keynotes", "rows": [{"key": "W-01", "values": {"Text": "FACE BRICK"}}]}));
        assert_eq!(s.model.parameters["Keynote"].categories, ["wall"]);
        assert!(bimcraft_core::keynotes::parameter(&s.model).is_none());
        // Nor is one made where its field would take another parameter's name.
        let mut s = Session::new();
        run(&mut s, "parameter", json!({"name": "Keynote Text", "categories": ["wall"]}));
        run(&mut s, "key_table", json!({"name": "Keynotes"}));
        assert!(!s.model.parameters.contains_key("Keynote"));
    }

    #[test]
    fn a_wall_reads_its_types_note_and_a_material_its_own() {
        let mut s = listed();
        run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Interior - 100mm"}));
        let t = run(&mut s, "schedule", json!({"category": "wall", "fields": ["Keynote", "Keynote Text"]}));
        assert_eq!(t["rows"][0], json!(["P-01", "STUD PARTITION"]), "{t}");
        assert_eq!(s.model.material_field("Brick", "Keynote").as_deref(), Some("W-01"));
        assert_eq!(s.model.material_field("Brick", "Keynote Text").as_deref(), Some("FACE BRICK"));
        assert_eq!(s.model.material_field("Concrete", "Keynote Text"), None);
        let e = fails(&mut s, "material", json!({"name": "Concrete", "parameters": {"Keynote": "W-99"}}));
        assert!(e.contains("W-99") && e.contains("Keynotes"), "{e}");
    }

    #[test]
    fn a_materials_pick_follows_its_row_and_keeps_it_from_being_taken_out() {
        let mut s = listed();
        run(&mut s, "key_table", json!({"name": "Keynotes", "rename_rows": {"W-01": "04.01"}}));
        assert_eq!(of(&s.model, "Brick"), "04.01");
        let e = fails(&mut s, "key_table", json!({"name": "Keynotes", "remove_rows": ["04.01"]}));
        assert!(e.contains("1 material"), "{e}");
        run(&mut s, "key_table", json!({"name": "Keynotes", "remove_rows": ["04.01"], "replace": "W-02"}));
        assert_eq!(of(&s.model, "Brick"), "W-02");
        run(&mut s, "key_table", json!({"name": "Keynotes", "remove_rows": ["W-02"], "replace": null}));
        assert_eq!(of(&s.model, "Brick"), Value::Null);
    }

    #[test]
    fn a_file_keeps_a_materials_pick_and_the_list_brings_it_to_another_project() {
        let mut s = listed();
        let dir = std::env::temp_dir().join(format!("bimcraft-keynotes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.bimc").to_string_lossy().into_owned();
        run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Interior - 100mm"}));
        run(
            &mut s,
            "type",
            json!({"category": "wall", "name": "Brick Wall", "layers": [{"function": "finish1", "material": "Brick", "thickness": 90},
            {"function": "structure", "material": "Concrete", "thickness": 100}]}),
        );
        run(&mut s, "wall", json!({"points": [[0, 4000], [5000, 4000]], "type": "Brick Wall"}));
        run(&mut s, "save", json!({"path": path}));
        let mut again = Session::new();
        run(&mut again, "open", json!({"path": path}));
        assert_eq!(of(&again.model, "Brick"), "W-01");
        // Into a project that has no list: the walls bring the rows they pick, their material's too.
        let mut to = Session::new();
        run(&mut to, "insert", json!({"path": path}));
        assert_eq!(to.model.key_tables["Keynotes"].rows["W-01"].values["Text"], "FACE BRICK");
        assert_eq!(bimcraft_core::keynotes::parameter(&to.model).map(|(n, _)| n), Some("Keynote"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// [`listed`] with the starter tag types and a wall of two layers, brick outside, drawn in plan: its id and its layers' ids.
    fn tagged() -> (Session, u64, Vec<u64>) {
        let mut s = listed();
        run(&mut s, "tag_type", json!({"starters": true}));
        run(
            &mut s,
            "type",
            json!({"category": "wall", "name": "Brick Wall", "layers": [{"function": "finish1", "material": "Brick", "thickness": 90},
            {"function": "structure", "material": "Concrete", "thickness": 100}]}),
        );
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Brick Wall"}));
        let id = wall["ids"][0].as_u64().or(wall["id"].as_u64()).unwrap();
        let layers = s.model.types.wall["Brick Wall"].layers.iter().map(|l| l.id as u64).collect();
        (s, id, layers)
    }

    fn says(s: &Session, id: &Value) -> String {
        match s.model.elements.get(id.as_u64().unwrap() as u32) {
            Some(bimcraft_core::model::Element::Tag(t)) => s.model.tag_text(t),
            _ => panic!("no tag {id}"),
        }
    }

    #[test]
    fn a_keynote_tag_says_a_layers_number_or_its_elements_types() {
        let (mut s, wall, layers) = tagged();
        // The brick's layer has a number, the concrete's none yet, and the wall's type none.
        let t = run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[0]}));
        assert_eq!(t["keynotes"], json!(["W-01"]), "{t}");
        assert_eq!(says(&s, &t["ids"][0]), "W-01");
        let bare = run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[1]}));
        assert_eq!(bare["keynotes"], json!([null]));
        assert_eq!(says(&s, &bare["ids"][0]), "?");
        // The element takes its outside face's until its type has its own.
        let whole = run(&mut s, "tag", json!({"id": wall, "keynote": true}));
        assert_eq!(whole["keynotes"], json!(["W-01"]));
        run(&mut s, "type_parameter", json!({"category": "wall", "type": "Brick Wall", "values": {"Keynote": "P-01"}}));
        assert_eq!(says(&s, &whole["ids"][0]), "P-01");
        assert_eq!(says(&s, &t["ids"][0]), "W-01");
        run(&mut s, "material", json!({"name": "Concrete", "parameters": {"Keynote": "W-02"}}));
        assert_eq!(says(&s, &bare["ids"][0]), "W-02");
    }

    #[test]
    fn a_tag_with_the_note_says_it_in_short_lines_and_follows_the_list() {
        let (mut s, wall, layers) = tagged();
        let long = "FACE BRICK ON GALVANIZED TIES IN MORTAR JOINTS TOOLED CONCAVE";
        run(&mut s, "key_table", json!({"name": "Keynotes", "rows": [{"key": "W-01", "values": {"Text": long}}]}));
        let t = run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[0], "type": "Keynote with Text"}));
        let text = says(&s, &t["ids"][0]);
        assert!(text.starts_with("W-01 FACE BRICK") && text.contains('\n'), "{text}");
        assert_eq!(text.replace('\n', " "), format!("W-01 {long}"));
        run(&mut s, "tag_type", json!({"name": "Keynote with Text", "width": null}));
        assert_eq!(says(&s, &t["ids"][0]), format!("W-01 {long}"));
        let e = fails(&mut s, "tag_type", json!({"name": "Keynote with Text", "width": 1}));
        assert!(e.contains("width"), "{e}");
        // Its column renamed, the type says it by its new name; a column a type says isn't taken out.
        run(&mut s, "key_table", json!({"name": "Keynotes", "rename_columns": {"Text": "Note"}}));
        assert_eq!(s.model.tag_types["Keynote with Text"].parts[1].parameter, "Note");
        assert_eq!(says(&s, &t["ids"][0]), format!("W-01 {long}"));
        let e = fails(&mut s, "key_table", json!({"name": "Keynotes", "remove_columns": ["Note"]}));
        assert!(e.contains("Keynote with Text"), "{e}");
    }

    #[test]
    fn a_keynote_is_no_tag_of_the_wall_and_an_empty_one_is_found_by_check_tags() {
        let (mut s, wall, layers) = tagged();
        let bare = run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[1]}));
        let found = run(&mut s, "tag_check", json!({"view": "Level 1"}));
        assert_eq!(found["views"][0]["empty"], bare["ids"], "{found}");
        // Tag All still tags the wall.
        let all = run(&mut s, "tag", json!({"category": "wall"}));
        assert_eq!(all["ids"].as_array().map(Vec::len), Some(1), "{all}");
    }

    #[test]
    fn a_keynote_tag_needs_a_type_for_keynotes() {
        let mut s = listed();
        run(&mut s, "tag_type", json!({"starters": true}));
        let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]}));
        let id = w["ids"][0].as_u64().or(w["id"].as_u64()).unwrap();
        let e = fails(&mut s, "tag", json!({"id": id, "keynote": true, "type": "Wall Tag"}));
        assert!(e.contains("keynote"), "{e}");
        let e = fails(&mut s, "tag", json!({"id": id, "keynote": true, "label": "Mark"}));
        assert!(e.contains("keynote"), "{e}");
        run(&mut s, "tag_type", json!({"name": "Keynote", "delete": true}));
        let e = fails(&mut s, "tag", json!({"id": id, "keynote": true}));
        assert!(e.contains("starters"), "{e}");
    }
}
