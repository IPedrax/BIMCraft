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
            json!({"category": "wall", "name": "Brick Wall", "layers": [{"function": "finish", "material": "Brick", "thickness": 90},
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
            json!({"category": "wall", "name": "Brick Wall", "layers": [{"function": "finish", "material": "Brick", "thickness": 90},
            {"function": "structure", "material": "Concrete", "thickness": 100}]}),
        );
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Brick Wall"}));
        let id = wall["ids"][0].as_u64().or(wall["id"].as_u64()).unwrap();
        let layers = s.model.types.wall["Brick Wall"].layers.iter().map(|l| l.id).collect();
        (s, id, layers)
    }

    fn says(s: &Session, id: &Value) -> String {
        match s.model.elements.get(id.as_u64().unwrap()) {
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

    /// The note tag `id` is, as its file has it: its number and its place.
    fn note(s: &Session, id: &Value) -> (String, f64, f64) {
        match s.model.elements.get(id.as_u64().unwrap()) {
            Some(bimcraft_core::model::Element::Tag(t)) => t.note.as_ref().map(|n| (n.key.clone(), n.at.0, n.at.1)).unwrap(),
            _ => panic!("no tag {id}"),
        }
    }

    /// The first view of `kind` a command makes of a section line across the wall.
    fn section(s: &mut Session) -> u64 {
        let v = run(s, "section", json!({"start": [2500, -1500], "end": [2500, 1500], "depth": 2000}));
        v["id"].as_u64().or(v["ids"][0].as_u64()).unwrap()
    }

    #[test]
    fn a_note_on_a_place_says_a_number_of_the_list_and_draws_in_its_view_alone() {
        let (mut s, _, _) = tagged();
        let level = s.model.levels()[0].0;
        let view = bimcraft_core::render::View { cx: 2000.0, cy: 1500.0, scale: 0.1, width: 800, height: 800, angle: 0.0 };
        let drawn = |s: &Session| {
            let d = bimcraft_core::render::draw(&s.model, level, view);
            let ids: std::collections::BTreeSet<u64> = d.owners.iter().flatten().copied().collect();
            ids
        };
        let t = run(&mut s, "tag", json!({"note": "W-02", "at": [2000, 1500], "offset": [500, 500]}));
        let id = t["ids"][0].clone();
        assert_eq!((says(&s, &id), note(&s, &id)), ("W-02".into(), ("W-02".into(), 2000.0, 1500.0)));
        assert!(drawn(&s).contains(&id.as_u64().unwrap()));
        let told = run(&mut s, "elements", json!({"category": "tag"}));
        let told = told["elements"].as_array().or(told.as_array()).unwrap()[0].clone();
        assert_eq!(
            (&told["keynote"], &told["keynote_from"], &told["level"]),
            (&json!("W-02"), &json!("place"), &json!(s.model.elements.guid(level).unwrap())),
            "{told}"
        );
        // In a section, in its plane.
        let v = section(&mut s);
        let t = run(&mut s, "tag", json!({"note": "W-01", "at": [1000, 1200], "view": v}));
        assert_eq!(says(&s, &t["ids"][0]), "W-01");
        assert!(!drawn(&s).contains(&t["ids"][0].as_u64().unwrap()));
        // Two notes that say the same are no mistake, and neither points off anything.
        run(&mut s, "tag", json!({"note": "W-02", "at": [3000, 2500]}));
        let c = run(&mut s, "tag_check", json!({"view": level}));
        assert_eq!((&c["count"], &c["views"][0]["maybe_twice"]), (&json!(0), &json!([])), "{c}");
        // Deleting the view takes its notes.
        run(&mut s, "delete", json!({"ids": [v]}));
        assert!(!s.model.elements.contains_key(t["ids"][0].as_u64().unwrap()));
    }

    #[test]
    fn a_note_on_a_place_follows_its_row_and_goes_with_it() {
        let (mut s, _, _) = tagged();
        let t = run(&mut s, "tag", json!({"note": "W-02", "at": [2000, 1500]}));
        let id = t["ids"][0].clone();
        run(&mut s, "key_table", json!({"name": "Keynotes", "rename_rows": {"W-02": "S-01"}}));
        assert_eq!(says(&s, &id), "S-01");
        let e = fails(&mut s, "key_table", json!({"name": "Keynotes", "remove_rows": ["S-01"]}));
        assert!(e.contains("1 tag"), "{e}");
        // Through a file and back, and with the list renamed.
        run(&mut s, "key_table", json!({"name": "Keynotes", "rename": "Notes"}));
        let mut again = Session::new();
        again.model = Model::from_json(&s.model.to_json().unwrap()).unwrap().into();
        let mut s = again;
        assert_eq!(says(&s, &id), "S-01");
        run(&mut s, "modify", json!({"id": id, "note": {"key": "P-01"}}));
        assert_eq!(note(&s, &id), ("P-01".into(), 2000.0, 1500.0));
        run(&mut s, "key_table", json!({"name": "Notes", "remove_rows": ["P-01"], "replace": "W-01"}));
        assert_eq!(says(&s, &id), "W-01");
        run(&mut s, "material", json!({"name": "Brick", "parameters": {"Keynote": null}}));
        let gone = run(&mut s, "key_table", json!({"name": "Notes", "remove_rows": ["W-01"], "replace": null}));
        assert_eq!(gone["notes_deleted"], json!([id]));
        assert!(!s.model.elements.contains_key(id.as_u64().unwrap()));
        run(&mut s, "undo", json!({}));
        assert_eq!(says(&s, &id), "W-01");
    }

    #[test]
    fn a_note_on_a_place_moves_and_is_copied_as_what_is_drawn_there() {
        let (mut s, wall, _) = tagged();
        let level = s.model.levels()[0].0;
        let t = run(&mut s, "tag", json!({"note": "W-02", "at": [2000, 1500], "offset": [500, 500]}));
        let id = t["ids"][0].clone();
        // By itself its words go and it stays on its place; with the wall by it, both go.
        run(&mut s, "move", json!({"ids": [id], "by": [100, 0]}));
        assert_eq!(note(&s, &id), ("W-02".into(), 2000.0, 1500.0));
        run(&mut s, "move", json!({"ids": [id, wall], "by": [0, 1000]}));
        assert_eq!(note(&s, &id), ("W-02".into(), 2000.0, 2500.0));
        let copy = run(&mut s, "copy", json!({"ids": [id], "by": [1000, 0]}));
        assert_eq!(note(&s, &copy["ids"][0]), ("W-02".into(), 3000.0, 2500.0));
        // A copy of the view with its detailing has notes of its own, which go with it.
        let before = s.model.elements.len();
        let v = run(&mut s, "duplicate_view", json!({"view": level, "mode": "detailing"}));
        assert_eq!(s.model.elements.len(), before + 3, "{v}");
        run(&mut s, "delete", json!({"ids": [v["id"]]}));
        assert_eq!(s.model.elements.len(), before);
    }

    #[test]
    fn a_note_on_a_place_brings_its_row_to_another_project() {
        let (mut s, _, _) = tagged();
        let t = run(&mut s, "tag", json!({"note": "W-02", "at": [2000, 1500]}));
        let id = t["ids"][0].as_u64().unwrap();
        for listless in [true, false] {
            let mut to = Session::new();
            if !listless {
                run(&mut to, "key_table", json!({"name": "Keynotes", "rows": [{"key": "X-01", "values": {"Text": "OTHER"}}]}));
            }
            let made = bimcraft_core::insert::insert(std::sync::Arc::make_mut(&mut to.model), &s.model, &[id]).unwrap();
            let new = made.ids[&id];
            assert_eq!(says(&to, &json!(new)), "W-02", "{:?}", made.left_out);
            let (_, list) = bimcraft_core::keynotes::list(&to.model).unwrap();
            assert_eq!(list.rows["W-02"].values["Text"], json!("SHEATHING"));
            assert!(!list.rows.contains_key("P-01") || listless);
            to.model.check().unwrap();
        }
    }

    #[test]
    fn a_note_on_a_place_is_refused_what_it_cannot_be() {
        let (mut s, wall, _) = tagged();
        let e = fails(&mut s, "tag", json!({"note": "W-99", "at": [0, 0]}));
        assert!(e.contains("W-99") && e.contains("W-01"), "{e}");
        assert!(fails(&mut s, "tag", json!({"note": "W-01"})).contains("`at`"));
        assert!(fails(&mut s, "tag", json!({"note": "W-01", "at": [0, 0], "ids": [wall]})).contains("without elements"));
        fails(&mut s, "tag", json!({"note": "W-01", "at": [1e30, 0]}));
        fails(&mut s, "tag", json!({"note": "W-01", "at": [0, 0], "type": "Material Tag"}));
        let t = run(&mut s, "tag", json!({"note": "W-01", "at": [0, 0]}));
        let id = &t["ids"][0];
        for bad in [json!({"host": wall}), json!({"type": null}), json!({"note": {"key": "W-99"}}), json!({"note": {"at": [1e30, 0]}})] {
            let mut p = bad.clone();
            p["id"] = id.clone();
            fails(&mut s, "modify", p);
        }
        let e = fails(&mut s, "modify", json!({"id": id, "note": null}));
        assert!(e.contains("can't go without its `note`"), "{e}");
        assert!(fails(&mut s, "tag", json!({"note": "W-01", "at": [0, 0], "type": null})).contains("leave `type` out"));
        // Its words stand up and right of the spot, its leader in sight.
        let (spot, words) = match s.model.elements.get(id.as_u64().unwrap()) {
            Some(bimcraft_core::model::Element::Tag(t)) => s.model.tag_head(t).unwrap(),
            _ => panic!("no tag"),
        };
        assert!(words.0 > spot.0 + 100.0 && words.1 > spot.1 + 100.0, "{spot:?} {words:?}");
        // Without a list there is nothing to say.
        let mut s = Session::new();
        run(&mut s, "tag_type", json!({"starters": true}));
        assert!(fails(&mut s, "tag", json!({"note": "W-01", "at": [0, 0]})).contains("no list"));
    }

    #[test]
    fn a_number_changed_on_one_tag_is_changed_for_all_of_what_it_names_or_here_alone() {
        let (mut s, wall, layers) = tagged();
        let mut tag = |p: Value| run(&mut s, "tag", p)["ids"][0].clone();
        let brick = tag(json!({"id": wall, "keynote": true, "layer": layers[0]}));
        let other = tag(json!({"id": wall, "keynote": true, "layer": layers[0], "offset": [900, 900]}));
        // One of nothing yet is given its number as it is placed.
        let concrete = tag(json!({"id": wall, "keynote": true, "layer": layers[1], "key": "W-02"}));
        assert_eq!(says(&s, &concrete), "W-02");
        let r = run(&mut s, "keynote", json!({"id": brick, "key": "P-01"}));
        assert_eq!((&r["of"], &r["name"], &r["tags"]), (&json!("material"), &json!("Brick"), &json!(2)), "{r}");
        assert_eq!((says(&s, &brick), says(&s, &other), says(&s, &concrete)), ("P-01".into(), "P-01".into(), "W-02".into()));
        // Here alone: a note on the place its leader ends at, its words where they were.
        let head = |s: &Session, id: &Value| match s.model.elements.get(id.as_u64().unwrap()) {
            Some(bimcraft_core::model::Element::Tag(t)) => s.model.tag_head(t).unwrap().1,
            _ => panic!("no tag"),
        };
        let was = head(&s, &other);
        let r = run(&mut s, "keynote", json!({"id": other, "key": "W-01", "here": true}));
        assert_eq!(r["of"], "place");
        assert_eq!((says(&s, &brick), says(&s, &other)), ("P-01".into(), "W-01".into()));
        assert!(head(&s, &other).dist(was) < 0.01, "{:?} {was:?}", head(&s, &other));
        // Then it is its own.
        run(&mut s, "keynote", json!({"id": other, "key": "W-02"}));
        assert_eq!((says(&s, &brick), note(&s, &other).0), ("P-01".into(), "W-02".into()));
        assert!(fails(&mut s, "keynote", json!({"id": brick, "key": "W-99"})).contains("W-99"));
        assert!(fails(&mut s, "keynote", json!({"id": wall, "key": "W-01"})).contains("keynote tag"));
        // The whole wall's is its type's, once it has no material's to say.
        let mut plain = |p: Value| run(&mut s, "wall", p);
        let bare = plain(json!({"points": [[0, 5000], [5000, 5000]], "type": "Interior - 100mm"}));
        let bare = bare["ids"][0].as_u64().or(bare["id"].as_u64()).unwrap();
        let t = run(&mut s, "tag", json!({"id": bare, "keynote": true}))["ids"][0].clone();
        let r = run(&mut s, "keynote", json!({"id": t, "key": "W-01"}));
        assert_eq!((&r["of"], &r["name"]), (&json!("type"), &json!("Interior - 100mm")), "{r}");
        assert_eq!(says(&s, &t), "W-01");
    }

    #[test]
    fn a_project_whose_pick_from_the_list_is_gone_has_it_back_with_the_next_number() {
        let (mut s, wall, layers) = tagged();
        run(&mut s, "parameter", json!({"name": "Keynote", "delete": true}));
        assert!(bimcraft_core::keynotes::parameter(&s.model).is_none());
        let t = run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[0], "key": "W-02"}))["ids"][0].clone();
        assert_eq!(says(&s, &t), "W-02");
        assert_eq!(bimcraft_core::keynotes::parameter(&s.model).map(|(n, _)| n), Some("Keynote"));
        s.model.check().unwrap();
        // One of another kind by that name is in the way, and the reason says so.
        let mut s = Session::new();
        run(&mut s, "parameter", json!({"name": "Keynote", "categories": ["wall"]}));
        let r = run(&mut s, "key_table", json!({"name": "Keynotes", "rows": [{"key": "W-01", "values": {"Text": "FACE BRICK"}}]}));
        assert!(r["warning"].as_str().unwrap().contains("rename it"), "{r}");
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]}));
        let wall = wall["ids"][0].as_u64().or(wall["id"].as_u64()).unwrap();
        let e = fails(&mut s, "tag", json!({"id": wall, "keynote": true, "key": "W-01"}));
        assert!(e.contains("`Keynote`") && e.contains("rename it"), "{e}");
        run(&mut s, "parameter", json!({"name": "Keynote", "rename": "Old Note"}));
        let t = run(&mut s, "tag", json!({"id": wall, "keynote": true, "key": "W-01"}))["ids"][0].clone();
        assert_eq!(says(&s, &t), "W-01");
    }

    #[test]
    fn a_whole_elements_number_is_changed_on_its_type_not_on_the_material_it_was_read_from() {
        let (mut s, wall, layers) = tagged();
        let whole = run(&mut s, "tag", json!({"id": wall, "keynote": true}))["ids"][0].clone();
        let brick = run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[0]}))["ids"][0].clone();
        assert_eq!((says(&s, &whole), says(&s, &brick)), ("W-01".into(), "W-01".into()));
        let r = run(&mut s, "keynote", json!({"id": whole, "key": "P-01"}));
        assert_eq!((&r["of"], &r["name"]), (&json!("type"), &json!("Brick Wall")), "{r}");
        assert_eq!((says(&s, &whole), says(&s, &brick)), ("P-01".into(), "W-01".into()));
    }

    #[test]
    fn what_can_keep_no_number_is_refused_a_keynote_tag() {
        let (mut s, _, _) = tagged();
        let stair = run(&mut s, "stair", json!({"start": [0, 8000], "end": [4000, 8000]}));
        let e = fails(&mut s, "tag", json!({"id": stair["id"], "keynote": true}));
        assert!(e.contains("note on its place"), "{e}");
    }

    #[test]
    fn an_offices_list_comes_from_a_tab_separated_text_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notes.txt");
        std::fs::write(
            &path,
            "# our notes\r\n04\tMASONRY\r\n04-1\tFACE BRICK, \"RUNNING\"\t04\r\n\r\n04-2\tSILL; CAST STONE\t04\r\n04-2\tAGAIN\r\n",
        )
        .unwrap();
        let mut s = Session::new();
        let r = run(&mut s, "key_table_import", json!({"name": "Keynotes", "path": path}));
        assert_eq!((&r["added"], &r["refused"][0]["row"]), (&json!(3), &json!(6)), "{r}");
        let rows = &s.model.key_tables["Keynotes"].rows;
        assert_eq!(rows["04-1"].values["Text"], json!("FACE BRICK, \"RUNNING\""));
        assert_eq!((&rows["04-2"].values["Text"], &rows["04-2"].values["Parent"]), (&json!("SILL; CAST STONE"), &json!("04")));
        assert!(bimcraft_core::keynotes::parameter(&s.model).is_some());
        // Read again it changes nothing, and one with the columns' names over them is read by those.
        assert_eq!(run(&mut s, "key_table_import", json!({"name": "Keynotes", "path": path}))["unchanged"], json!(3));
        std::fs::write(&path, "Number\tParent\tText\n04-3\t04\tLINTEL\n").unwrap();
        run(&mut s, "key_table_import", json!({"name": "Keynotes", "path": path}));
        assert_eq!(s.model.key_tables["Keynotes"].rows["04-3"].values["Text"], json!("LINTEL"));
        std::fs::write(&path, "").unwrap();
        assert!(fails(&mut s, "key_table_import", json!({"name": "Keynotes", "path": path})).contains("empty"));
    }

    #[test]
    fn hostile_keynotes_never_panic_or_break_the_model() {
        let (mut s, wall, layers) = tagged();
        let t = run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[0]}))["ids"][0].clone();
        let n = run(&mut s, "tag", json!({"note": "W-01", "at": [0, 0]}))["ids"][0].clone();
        let long = "x".repeat(100_000);
        let odd =
            [json!(null), json!(""), json!(" "), json!(5), json!(true), json!([]), json!({}), json!(-1), json!(u64::MAX), json!(long)];
        let odd: Vec<Value> =
            odd.into_iter().chain([json!([1e308, -1e308]), json!([1]), json!("W-01"), json!({"key": 5, "at": "x"})]).collect();
        let mut asked: Vec<(&str, Value)> = Vec::new();
        for v in &odd {
            for id in [&t, &n, &json!(wall), v] {
                asked.push(("keynote", json!({"id": id, "key": v})));
                asked.push(("keynote", json!({"id": id, "key": "W-01", "here": v})));
                asked.push(("modify", json!({"id": id, "note": v})));
                asked.push(("modify", json!({"id": id, "note": {"key": v}})));
                asked.push(("modify", json!({"id": id, "note": {"at": v}})));
            }
            asked.push(("tag", json!({"note": v, "at": [0, 0]})));
            asked.push(("tag", json!({"note": "W-01", "at": v})));
            asked.push(("tag", json!({"note": "W-01", "at": [0, 0], "view": v})));
            asked.push(("tag", json!({"id": wall, "keynote": true, "key": v})));
            asked.push(("tag", json!({"id": wall, "keynote": v, "at": v, "layer": v})));
            asked.push(("tag_type", json!({"name": "Keynote", "width": v, "align": v})));
            asked.push(("key_table", json!({"name": "Keynotes", "rows": v})));
            asked.push(("key_table", json!({"name": "Keynotes", "rows": [{"key": v, "values": {"Text": v}}]})));
        }
        for (command, p) in asked {
            if let Err(e) = s.execute(command, &p) {
                assert!(!e.contains("internal error"), "{command}: {}", e.chars().take(300).collect::<String>());
            }
            s.model.check().unwrap_or_else(|e| panic!("{command}: {e}"));
        }
        run(&mut s, "render", json!({"width": 200, "height": 150}));
    }

    #[test]
    fn only_a_pick_is_a_materials_and_its_types_at_once_and_in_another_projects_file_the_types_keep_it() {
        let mut s = listed();
        assert!(s.model.parameters["Keynote"].categories.iter().any(|c| c == "material"));
        // Anything else said of types is not for materials, which have none.
        let e = s.execute("parameter", &json!({"name": "By type", "categories": ["material"], "scope": "type"})).unwrap_err();
        assert!(e.contains("material"), "{e}");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("office.bimparams").to_string_lossy().into_owned();
        run(&mut s, "parameter_export", json!({"path": path}));
        // Read back here, it is as it was; in a project without the list, it is words its types hold.
        run(&mut s, "parameter_import", json!({"path": path}));
        assert!(s.model.parameters["Keynote"].categories.iter().any(|c| c == "material"));
        let mut other = Session::new();
        run(&mut other, "parameter_import", json!({"path": path}));
        let p = &other.model.parameters["Keynote"];
        assert!(p.categories.iter().any(|c| c == "wall") && p.categories.iter().all(|c| c != "material"), "{:?}", p.categories);
    }
}
