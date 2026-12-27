//! Keynotes: a number on a drawing, and the office's list that says what it means.

#[cfg(test)]
mod tests {
    use bimcraft_core::classification::keynotes::tags;
    use bimcraft_core::engine::Session;
    use bimcraft_core::library::Kind;
    use bimcraft_core::materials;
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

    /// A row of the list as the command takes it.
    fn row(code: &str, title: &str) -> Value {
        json!({"code": code, "title": title})
    }

    /// `rows` written in the project's list.
    fn write(s: &mut Session, rows: Value) -> Value {
        run(s, "classification_table", json!({"system": "keynote", "rows": rows}))
    }

    /// A made-up list written in the project, and what holds its numbers: the material Brick W-01, the interior wall type P-01.
    fn listed() -> Session {
        let mut s = Session::new();
        write(&mut s, json!([row("W-01", "FACE BRICK"), row("W-02", "SHEATHING"), row("P-01", "STUD PARTITION")]));
        number(&mut s, "Brick", "W-01");
        type_number(&mut s, "Interior - 100mm", "P-01");
        s
    }

    fn guid(s: &Session, kind: &Kind, name: &str) -> String {
        s.model.library.guid(kind, name).unwrap().to_string()
    }

    fn number(s: &mut Session, material: &str, code: &str) {
        let target = guid(s, &Kind::Material, material);
        run(s, "classify", json!({"assign": [{"target": target, "table": "Keynote", "code": code}]}));
    }

    fn type_number(s: &mut Session, wall_type: &str, code: &str) {
        let target = guid(s, &Kind::Type("wall".into()), wall_type);
        run(s, "classify", json!({"assign": [{"target": target, "table": "Keynote", "code": code}]}));
    }

    /// The rows of the project's list: code, title and parent.
    fn rows(m: &Model) -> Vec<(&str, &str, Option<&str>)> {
        let (_, t) = tags::list(m).unwrap();
        t.items.iter().map(|i| (i.code.as_str(), i.title.as_str(), i.parent.as_deref())).collect()
    }

    fn of(m: &Model, material: &str) -> Value {
        materials::value(m, material, tags::NUMBER).cloned().unwrap_or(Value::Null)
    }

    fn words(m: &Model, material: &str) -> Value {
        materials::value(m, material, tags::TITLE).cloned().unwrap_or(Value::Null)
    }

    #[test]
    fn a_list_written_here_makes_the_parameters_that_hold_its_numbers_for_materials_too() {
        let s = listed();
        for n in [tags::NUMBER, tags::TITLE] {
            let p = &s.model.parameters[n];
            assert!(["wall", "door", "material"].iter().all(|c| p.categories.iter().any(|k| k == c)), "{n}: {:?}", p.categories);
        }
        assert_eq!(s.model.classification.bindings.len(), 1);
        assert_eq!(tags::parameter(&s.model).map(|(n, _)| n), Some(tags::NUMBER));
        // Another table of the project's own makes nothing.
        let mut other = Session::new();
        run(&mut other, "classification_table", json!({"name": "Use", "rows": [row("B", "Business")]}));
        assert!(other.model.parameters.is_empty() && tags::list(&other.model).is_none());
        // Any other parameter of types is still not for materials, which have none.
        let e = fails(&mut other, "parameter", json!({"name": "By type", "categories": ["material"], "scope": "type"}));
        assert!(e.contains("material"), "{e}");
    }

    #[test]
    fn a_wall_reads_its_types_note_and_a_material_its_own() {
        let mut s = listed();
        run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Interior - 100mm"}));
        let t = run(&mut s, "schedule", json!({"category": "wall", "fields": [tags::NUMBER, tags::TITLE]}));
        assert_eq!(t["rows"][0], json!(["P-01", "STUD PARTITION"]), "{t}");
        assert_eq!(s.model.material_field("Brick", tags::NUMBER).as_deref(), Some("W-01"));
        assert_eq!(s.model.material_field("Brick", tags::TITLE).as_deref(), Some("FACE BRICK"));
        assert_eq!(s.model.material_field("Concrete", tags::TITLE), None);
        let concrete = guid(&s, &Kind::Material, "Concrete");
        let e = fails(&mut s, "classify", json!({"assign": [{"target": concrete, "table": "Keynote", "code": "W-99"}]}));
        assert!(e.contains("W-99") && e.contains("Keynote"), "{e}");
        // Said with the material's other parameters, a copy has them, and nothing takes them away.
        let r = run(&mut s, "material", json!({"name": "Concrete", "parameters": {"Keynote Number": "W-02", "Mark": "C"}}));
        let own = json!({"Keynote Number": "W-02", "Keynote Title": "SHEATHING", "Mark": "C"});
        assert_eq!(r["material"]["parameters"], own, "a number comes with its words: {r}");
        run(&mut s, "material", json!({"name": "Brick", "duplicate": "Brick 2"}));
        assert_eq!((of(&s.model, "Brick 2"), words(&s.model, "Brick 2")), (json!("W-01"), json!("FACE BRICK")));
        run(&mut s, "material", json!({"name": "Brick 2", "rename": "Red Brick"}));
        assert_eq!(of(&s.model, "Red Brick"), "W-01");
        run(&mut s, "material", json!({"name": "Red Brick", "parameters": {"Keynote Number": null}}));
        assert_eq!(of(&s.model, "Red Brick"), Value::Null);
        run(&mut s, "material", json!({"name": "Red Brick", "delete": true}));
        let p = &s.model.parameters[tags::TITLE];
        assert_eq!(p.type_values.len(), 3, "a material deleted takes its words: {:?}", p.type_values);
    }

    #[test]
    fn a_materials_number_stays_when_its_parameter_is_for_one_category_more() {
        let mut s = listed();
        let mut categories = s.model.parameters[tags::NUMBER].categories.clone();
        categories.push("toposolid".into());
        run(&mut s, "parameter", json!({"name": tags::NUMBER, "categories": categories}));
        assert_eq!(of(&s.model, "Brick"), "W-01");
    }

    #[test]
    fn what_holds_a_number_follows_its_row_renumbered_and_reworded_and_keeps_its_words_without_it() {
        let mut s = listed();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Interior - 100mm"}));
        let wall = wall["ids"][0].as_u64().or(wall["id"].as_u64()).unwrap();
        // Two change places at once, one with new words.
        let r = write(&mut s, json!([{"code": "P-01", "was": "W-01"}, {"code": "W-01", "was": "P-01", "title": "STUD WALL"}]));
        assert_eq!(r["renamed"], json!({"W-01": "P-01", "P-01": "W-01"}), "{r}");
        assert_eq!((of(&s.model, "Brick"), words(&s.model, "Brick")), (json!("P-01"), json!("FACE BRICK")));
        let shown =
            |s: &mut Session| run(s, "schedule", json!({"category": "wall", "fields": [tags::NUMBER, tags::TITLE]}))["rows"][0].clone();
        assert_eq!(shown(&mut s), json!(["W-01", "STUD WALL"]));
        // Taken out, what holds it keeps it, and the check names it.
        let r = run(&mut s, "classification_table", json!({"system": "keynote", "remove_rows": ["P-01"]}));
        assert_eq!(r["still_used"], json!({"P-01": 1}), "{r}");
        assert_eq!((of(&s.model, "Brick"), words(&s.model, "Brick")), (json!("P-01"), json!("FACE BRICK")));
        let c = run(&mut s, "classification_check", json!({}));
        assert_eq!(c["bindings"][0]["not_in_table"], json!([{"owner": {"material": "Brick"}, "code": "P-01", "elements": 0}]), "{c}");
        // Words typed over by hand differ from the row, and the check says so.
        run(&mut s, "type_parameter", json!({"category": "wall", "type": "Interior - 100mm", "values": {"Keynote Title": "MINE"}}));
        let c = run(&mut s, "classification_check", json!({}));
        assert_eq!(c["bindings"][0]["title_differs"][0]["table_title"], "STUD WALL", "{c}");
        while of(&s.model, "Brick") != "W-01" {
            run(&mut s, "undo", json!({}));
        }
        assert_eq!((of(&s.model, "Brick"), shown(&mut s)), (json!("W-01"), json!(["P-01", "STUD PARTITION"])));
        assert!(s.model.elements.contains_key(wall));
    }

    #[test]
    fn rows_are_written_under_one_another_and_refused_what_they_cannot_be() {
        let mut s = Session::new();
        let r = write(&mut s, json!([row("04", "MASONRY"), {"code": " 04-1 ", "title": "FACE BRICK", "parent": "04"}]));
        assert_eq!((&r["table"], &r["codes"]), (&json!("Keynote"), &json!(2)), "{r}");
        assert_eq!(rows(&s.model), [("04", "MASONRY", None), ("04-1", "FACE BRICK", Some("04"))]);
        // The parent called otherwise, what is under it follows; its parent taken off with null.
        write(&mut s, json!([{"code": "05", "was": "04"}]));
        assert_eq!(rows(&s.model)[1], ("04-1", "FACE BRICK", Some("05")));
        write(&mut s, json!([{"code": "04-1", "parent": null}]));
        assert_eq!(rows(&s.model)[1].2, None);
        for bad in [
            json!([{"code": "05", "parent": "04-1"}, {"code": "04-1", "parent": "05"}]),
            json!([{"code": "05", "parent": "05"}]),
            json!([{"code": "05", "parent": "nowhere"}]),
            json!([{"code": "05", "was": "04-1"}]),
            json!([{"code": "06", "was": "nowhere"}]),
            json!([{"code": "06", "was": "05"}, {"code": "07", "was": "05"}]),
            json!([row("", "NO CODE")]),
            json!([row("08", &"x".repeat(5000))]),
            json!([{"code": "08", "note": "misspelled"}]),
            json!("rows"),
        ] {
            fails(&mut s, "classification_table", json!({"system": "keynote", "rows": bad}));
        }
        fails(&mut s, "classification_table", json!({"system": "keynote", "remove_rows": ["nowhere"]}));
        fails(&mut s, "classification_table", json!({"system": "keynote", "rows": [], "path": "/nowhere.txt"}));
        let e =
            fails(&mut s, "classification_table", json!({"system": "uniclass", "name": "Uniclass Ss", "rows": [row("Ss_25", "Walls")]}));
        assert!(e.contains("publisher"), "{e}");
        // Tried first, it changes nothing.
        let before = s.model.clone();
        run(&mut s, "classification_table", json!({"system": "keynote", "rows": [row("09", "FINISHES")], "dry_run": true}));
        assert!(s.model == before);
    }

    #[test]
    fn a_parameter_in_the_way_is_said_and_the_next_number_makes_the_ones_that_hold_it() {
        let mut s = Session::new();
        run(&mut s, "parameter", json!({"name": "Keynote Number", "categories": ["wall"]}));
        let r = write(&mut s, json!([row("W-01", "FACE BRICK")]));
        assert!(r["warning"].as_str().unwrap().contains("rename it"), "{r}");
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]}));
        let wall = wall["ids"][0].as_u64().or(wall["id"].as_u64()).unwrap();
        run(&mut s, "tag_type", json!({"starters": true}));
        let e = fails(&mut s, "tag", json!({"id": wall, "keynote": true, "key": "W-01"}));
        assert!(e.contains("`Keynote Number`") && e.contains("rename it"), "{e}");
        run(&mut s, "parameter", json!({"name": "Keynote Number", "rename": "Old Note"}));
        let t = run(&mut s, "tag", json!({"id": wall, "keynote": true, "key": "W-01"}))["ids"][0].clone();
        assert_eq!(says(&s, &t), "W-01");
        // The parameters deleted come back the same way.
        for n in [tags::NUMBER, tags::TITLE] {
            run(&mut s, "parameter", json!({"name": n, "delete": true}));
        }
        assert!(tags::parameter(&s.model).is_none());
        run(&mut s, "keynote", json!({"id": t, "key": "W-01"}));
        assert_eq!(says(&s, &t), "W-01");
        s.model.check().unwrap();
    }

    #[test]
    fn a_project_whose_keynotes_are_a_file_alone_numbers_a_material_as_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, "# our notes\r\n04\tMASONRY\r\n04-1\tFACE BRICK, \"RUNNING\"\t04\r\n").unwrap();
        let mut s = Session::new();
        run(&mut s, "classification_table", json!({"system": "keynote", "path": path}));
        run(&mut s, "classification_parameters", json!({"system": "keynote"}));
        // As a project from before materials held one has it.
        for n in [tags::NUMBER, tags::TITLE] {
            let mut categories = s.model.parameters[n].categories.clone();
            categories.retain(|c| c != "material");
            run(&mut s, "parameter", json!({"name": n, "categories": categories}));
        }
        let (mut s, wall, layers) = with_wall(s);
        let t = run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[0], "key": "04-1"}))["ids"][0].clone();
        assert_eq!(says(&s, &t), "04-1");
        assert_eq!(words(&s.model, "Brick"), "FACE BRICK, \"RUNNING\"");
        let place = run(&mut s, "tag", json!({"note": "04-1", "at": [0, 3000], "type": "Keynote with Text"}))["ids"][0].clone();
        // The file loaded again rewords the material and the note on a place; a number it lost keeps its words in both.
        std::fs::write(&path, "04-1\tBRICK VENEER\n").unwrap();
        run(&mut s, "classification_table", json!({"system": "keynote", "path": path}));
        assert_eq!((words(&s.model, "Brick"), says(&s, &place)), (json!("BRICK VENEER"), "04-1 BRICK VENEER".into()));
        std::fs::write(&path, "05\tMETALS\n").unwrap();
        run(&mut s, "classification_table", json!({"system": "keynote", "path": path}));
        assert_eq!((words(&s.model, "Brick"), says(&s, &place)), (json!("BRICK VENEER"), "04-1 BRICK VENEER".into()));
        let c = run(&mut s, "classification_check", json!({}));
        assert_eq!(c["bindings"][0]["not_in_table"].as_array().map(Vec::len), Some(2), "{c}");
        s.model.check().unwrap();
    }

    #[test]
    fn a_legend_lists_the_notes_of_layers_and_places_a_tag_says() {
        let (mut s, wall, layers) = tagged();
        let legend = |s: &mut Session| run(s, "schedule", json!({"name": "Notes", "category": "keynote"}))["rows"].clone();
        assert_eq!(legend(&mut s), json!([]), "a material's number is no drawing's until a tag says it");
        run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[0]}));
        let place = run(&mut s, "tag", json!({"note": "W-02", "at": [2000, 1500]}))["ids"][0].clone();
        run(&mut s, "tag", json!({"note": "W-02", "at": [3000, 1500]}));
        assert_eq!(legend(&mut s), json!([["W-01", "FACE BRICK"], ["W-02", "SHEATHING"]]));
        // The list without its row, the note on the drawing is listed with the words it says.
        run(&mut s, "classification_table", json!({"system": "keynote", "remove_rows": ["W-02"]}));
        assert_eq!(legend(&mut s)[1], json!(["W-02", "SHEATHING"]));
        run(&mut s, "delete", json!({"ids": [place]}));
        assert_eq!(legend(&mut s).as_array().map(Vec::len), Some(2));
        // A whole wall's tag marks its type's as tagged.
        type_number(&mut s, "Brick Wall", "P-01");
        let tagged = |s: &mut Session| {
            let filters = json!([{"field": "Tagged", "op": "equals", "value": true}]);
            run(s, "schedule", json!({"name": "Shown", "category": "keynote", "filters": filters}))["rows"].as_array().map(Vec::len)
        };
        assert_eq!(tagged(&mut s), Some(2));
        run(&mut s, "tag", json!({"id": wall, "keynote": true}));
        assert_eq!(tagged(&mut s), Some(3));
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
        assert_eq!((of(&to.model, "Brick"), words(&to.model, "Brick")), (json!("W-01"), json!("FACE BRICK")));
        assert_eq!(rows(&to.model)[0], ("W-01", "FACE BRICK", None));
        assert_eq!(tags::parameter(&to.model).map(|(n, _)| n), Some(tags::NUMBER));
        // Into one with a list of its own, which words its numbers its own way: only the rows it lacks.
        let mut to = Session::new();
        write(&mut to, json!([row("W-01", "BRICK VENEER")]));
        run(&mut to, "insert", json!({"path": path}));
        assert_eq!(rows(&to.model), [("W-01", "BRICK VENEER", None), ("P-01", "STUD PARTITION", None)]);
        assert_eq!(words(&to.model, "Brick"), "BRICK VENEER");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// [`listed`] with a wall of two layers, brick outside, drawn in plan: its id and its layers' ids.
    fn tagged() -> (Session, u64, Vec<u64>) {
        with_wall(listed())
    }

    /// `s` with the starter tag types and such a wall.
    fn with_wall(mut s: Session) -> (Session, u64, Vec<u64>) {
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
        type_number(&mut s, "Brick Wall", "P-01");
        assert_eq!(says(&s, &whole["ids"][0]), "P-01");
        assert_eq!(says(&s, &t["ids"][0]), "W-01");
        number(&mut s, "Concrete", "W-02");
        assert_eq!(says(&s, &bare["ids"][0]), "W-02");
    }

    #[test]
    fn a_tag_with_the_note_says_it_in_short_lines_and_follows_the_list() {
        let (mut s, wall, layers) = tagged();
        let long = "FACE BRICK ON GALVANIZED TIES IN MORTAR JOINTS TOOLED CONCAVE";
        write(&mut s, json!([row("W-01", long)]));
        let t = run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[0], "type": "Keynote with Text"}));
        let text = says(&s, &t["ids"][0]);
        assert!(text.starts_with("W-01 FACE BRICK") && text.contains('\n'), "{text}");
        assert_eq!(text.replace('\n', " "), format!("W-01 {long}"));
        run(&mut s, "tag_type", json!({"name": "Keynote with Text", "width": null}));
        assert_eq!(says(&s, &t["ids"][0]), format!("W-01 {long}"));
        let e = fails(&mut s, "tag_type", json!({"name": "Keynote with Text", "width": 1}));
        assert!(e.contains("width"), "{e}");
        // Its parameters called otherwise, the tag says them all the same.
        run(&mut s, "parameter", json!({"name": tags::TITLE, "rename": "Spec Note"}));
        assert_eq!(says(&s, &t["ids"][0]), format!("W-01 {long}"));
        let e = fails(&mut s, "tag_type", json!({"name": "Keynote", "parts": [{"parameter": "Text"}]}));
        assert!(e.contains(tags::NUMBER) && e.contains(tags::TITLE), "{e}");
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

    /// Legend `Notes` as sheet `sheet` has it: its numbers.
    fn legend(s: &mut Session, sheet: &Value) -> Vec<String> {
        let t = run(s, "schedule", json!({"name": "Notes", "sheet": sheet}));
        t["rows"].as_array().unwrap().iter().map(|r| r[0].as_str().unwrap().to_string()).collect()
    }

    /// A wall whose type has P-01, its brick W-01; its plan on sheet A1 and a section of it on A2; and a legend on both that lists the
    /// notes on its sheet.
    fn on_two_sheets() -> (Session, u64, Vec<u64>, [u64; 2]) {
        let (mut s, wall, layers) = tagged();
        type_number(&mut s, "Brick Wall", "P-01");
        let plan = s.model.levels()[0].0;
        let section = section(&mut s);
        run(&mut s, "schedule", json!({"name": "Notes", "category": "keynote", "visible_in": "sheet"}));
        for (number, view) in [("A1", json!(plan)), ("A2", json!(section))] {
            run(&mut s, "sheet", json!({"number": number}));
            run(&mut s, "place", json!({"sheet": number, "view": view, "at": [200, 200]}));
            run(&mut s, "place", json!({"sheet": number, "view": "Notes", "at": [500, 200]}));
        }
        (s, wall, layers, [plan, section])
    }

    #[test]
    fn a_legend_on_each_sheet_lists_the_notes_tagged_in_that_sheets_views() {
        let (mut s, wall, layers, [plan, section]) = on_two_sheets();
        let (a, b) = (json!("A1"), json!("A2"));
        assert!(legend(&mut s, &a).is_empty() && legend(&mut s, &b).is_empty(), "the wall shows in both, and nothing says its note");
        let empty = run(&mut s, "schedule", json!({"name": "Notes", "sheet": "A1"}));
        assert!(empty["warnings"].to_string().contains("no keynote is tagged in the views on this sheet"), "{empty}");
        run(&mut s, "tag", json!({"id": wall, "keynote": true, "level": plan}));
        run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[0], "view": section}));
        assert_eq!((legend(&mut s, &a), legend(&mut s, &b)), (vec!["P-01".to_string()], vec!["W-01".to_string()]));
        assert_eq!(legend(&mut s, &Value::Null).len(), 2, "by itself it lists every note in use");
        // A note on a place, in the section alone.
        let place = run(&mut s, "tag", json!({"note": "W-02", "at": [1000, 1200], "view": section}))["ids"][0].clone();
        assert_eq!((legend(&mut s, &a).len(), legend(&mut s, &b)), (1, vec!["W-01".to_string(), "W-02".to_string()]));
        run(&mut s, "delete", json!({"ids": [place]}));
        assert_eq!(legend(&mut s, &b).len(), 1);
    }

    #[test]
    fn a_note_the_view_does_not_letter_is_not_on_its_sheet() {
        let (mut s, wall, _, [plan, _]) = on_two_sheets();
        let a = json!("A1");
        let tag = run(&mut s, "tag", json!({"id": wall, "keynote": true, "level": plan}))["ids"][0].clone();
        run(&mut s, "tag", json!({"note": "W-02", "at": [9000, 9000], "level": plan}));
        assert_eq!(legend(&mut s, &a), ["P-01", "W-02"]);
        // Out of the crop, then the tag hidden, then what it names.
        run(&mut s, "crop", json!({"view": plan, "region": [[-1000, -3000], [6000, 3000]]}));
        assert_eq!(legend(&mut s, &a), ["P-01"]);
        for hidden in [tag, json!(wall)] {
            run(&mut s, "graphics", json!({"view": plan, "hide_elements": [hidden]}));
            assert!(legend(&mut s, &a).is_empty(), "{hidden} hidden");
            run(&mut s, "graphics", json!({"view": plan, "show_elements": [hidden]}));
            assert_eq!(legend(&mut s, &a), ["P-01"]);
        }
    }

    #[test]
    fn a_plain_label_and_a_tag_with_the_number_among_its_words_count_and_say_tagged() {
        let (mut s, wall, _, [plan, _]) = on_two_sheets();
        let a = json!("A1");
        run(&mut s, "tag", json!({"id": wall, "label": "Type", "level": plan}));
        assert!(legend(&mut s, &a).is_empty());
        let label = run(&mut s, "tag", json!({"id": wall, "label": "Keynote Title", "level": plan}))["ids"][0].clone();
        assert_eq!(legend(&mut s, &a), ["P-01"]);
        run(&mut s, "delete", json!({"ids": [label]}));
        assert!(legend(&mut s, &a).is_empty());
        run(
            &mut s,
            "tag_type",
            json!({"name": "Wall and Note", "of": "wall", "parts": [{"parameter": "Type"}, {"parameter": "Keynote Number"}]}),
        );
        run(&mut s, "tag", json!({"id": wall, "type": "Wall and Note", "level": plan}));
        assert_eq!(legend(&mut s, &a), ["P-01"]);
        let filters = json!([{"field": "Tagged", "op": "equals", "value": true}]);
        let all = run(&mut s, "schedule", json!({"name": "Shown", "category": "keynote", "filters": filters}));
        assert_eq!(all["rows"].as_array().map(Vec::len), Some(1), "what a sheet lists is tagged: {all}");
    }

    #[test]
    fn a_legend_names_sections_and_a_schedule_of_doors_does_not() {
        let (mut s, wall, layers, [plan, section]) = on_two_sheets();
        run(&mut s, "tag", json!({"id": wall, "keynote": true, "level": plan}));
        run(&mut s, "tag", json!({"id": wall, "keynote": true, "layer": layers[0], "view": section}));
        run(&mut s, "schedule", json!({"name": "Notes", "visible_in": [section]}));
        assert_eq!(legend(&mut s, &Value::Null), ["W-01"]);
        assert_eq!(legend(&mut s, &json!("A1")), ["W-01"], "wherever it stands");
        run(&mut s, "schedule", json!({"name": "Notes", "visible_in": [section, plan]}));
        assert_eq!(legend(&mut s, &Value::Null).len(), 2);
        let e = fails(&mut s, "schedule", json!({"name": "Doors", "category": "door", "visible_in": [section]}));
        assert!(e.contains("sees through the building"), "{e}");
        let e = fails(&mut s, "schedule", json!({"name": "Notes", "visible_in": [wall]}));
        assert!(e.contains("isn't a view with tags"), "{e}");
        // The views deleted, it lists nothing and says so, never everything.
        run(&mut s, "delete", json!({"ids": [section]}));
        run(&mut s, "schedule", json!({"name": "Notes", "visible_in": "sheet"}));
        s.model.check().unwrap();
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
    fn a_note_on_a_place_follows_its_row_and_keeps_its_words_without_it() {
        let (mut s, _, _) = tagged();
        let t = run(&mut s, "tag", json!({"note": "W-02", "at": [2000, 1500], "type": "Keynote with Text"}));
        let id = t["ids"][0].clone();
        assert_eq!(says(&s, &id), "W-02 SHEATHING");
        write(&mut s, json!([{"code": "S-01", "was": "W-02", "title": "PLYWOOD SHEATHING"}]));
        assert_eq!(says(&s, &id), "S-01 PLYWOOD SHEATHING");
        // Through a file and back, and with no list at all.
        let r = run(&mut s, "classification_table", json!({"system": "keynote", "remove_rows": ["S-01"]}));
        assert_eq!(r["still_used"], json!({"S-01": 1}), "{r}");
        run(&mut s, "classification_table", json!({"name": "Keynote", "remove": true}));
        let mut again = Session::new();
        again.model = Model::from_json(&s.model.to_json().unwrap()).unwrap().into();
        assert_eq!(says(&again, &id), "S-01 PLYWOOD SHEATHING");
        assert!(tags::parameter(&again.model).is_some(), "the parameters are known without the list");
        run(&mut s, "undo", json!({}));
        // Moved it is still itself; another number is one of the list's.
        run(&mut s, "modify", json!({"id": id, "note": {"at": [2100, 1500]}}));
        assert_eq!(says(&s, &id), "S-01 PLYWOOD SHEATHING");
        run(&mut s, "modify", json!({"id": id, "note": {"key": "P-01"}}));
        assert_eq!((note(&s, &id), says(&s, &id)), (("P-01".into(), 2100.0, 1500.0), "P-01 STUD PARTITION".into()));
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
                write(&mut to, json!([row("X-01", "OTHER")]));
            }
            let made = bimcraft_core::insert::insert(std::sync::Arc::make_mut(&mut to.model), &s.model, &[id]).unwrap();
            let new = made.ids[&id];
            assert_eq!(says(&to, &json!(new)), "W-02", "{:?}", made.left_out);
            let rows = rows(&to.model);
            assert!(rows.contains(&("W-02", "SHEATHING", None)));
            assert_eq!(rows.iter().filter(|r| r.0 == "W-02").count(), 1);
            assert!(listless || rows[0] == ("X-01", "OTHER", None));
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
            for key in ["rows", "remove_rows", "system", "name", "edition"] {
                let mut p = json!({"system": "keynote", "rows": [row("X", "Y")]});
                p[key] = v.clone();
                asked.push(("classification_table", p));
            }
            for key in ["code", "title", "parent", "was"] {
                let mut r = row("X-1", "Y");
                r[key] = v.clone();
                asked.push(("classification_table", json!({"system": "keynote", "rows": [r]})));
            }
            asked.push(("material", json!({"name": "Brick", "parameters": {"Keynote Number": v}})));
        }
        for (command, p) in asked {
            if let Err(e) = s.execute(command, &p) {
                assert!(!e.contains("internal error"), "{command}: {}", e.chars().take(300).collect::<String>());
            }
            s.model.check().unwrap_or_else(|e| panic!("{command}: {e}"));
        }
        run(&mut s, "render", json!({"width": 200, "height": 150}));
    }
}
