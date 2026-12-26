//! Key tables: an element holds which row it picks, and reads what the row says as fields of its own.

#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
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

    /// Two rooms of a metric project, 10 m by 6 m and 10 m by 60 m less their walls, and a table of uses.
    fn uses() -> (Session, Vec<u64>) {
        let mut s = Session::new();
        run(
            &mut s,
            "wall",
            json!({"points": [[0, 0], [10000, 0], [10000, 66000], [0, 66000]], "closed": true, "type": "Interior - 100mm"}),
        );
        run(&mut s, "wall", json!({"points": [[0, 6000], [10000, 6000]], "type": "Interior - 100mm"}));
        let rooms: Vec<u64> =
            [[5000, 3000], [5000, 30000]].iter().map(|at| run(&mut s, "room", json!({"point": at}))["id"].as_u64().unwrap()).collect();
        run(
            &mut s,
            "key_table",
            json!({"name": "Use", "columns": [{"name": "SM per Person", "kind": "number"}, {"name": "Code"}],
               "rows": [{"key": "Business", "values": {"SM per Person": 15, "Code": "B"}}, {"key": "Assembly", "values": {"SM per Person": 1.5}}]}),
        );
        run(&mut s, "parameter", json!({"name": "Use", "kind": "key", "table": "Use", "categories": ["room"]}));
        (s, rooms)
    }

    fn pick(s: &mut Session, id: u64, key: &str) {
        run(s, "modify", json!({"id": id, "params": {"Use": key}}));
    }

    fn load(s: &mut Session) -> Value {
        let fields = json!([{"name": "Use"}, {"name": "SM per Person"}, {"name": "People", "formula": "roundup(Area / SM per Person)", "total": true}]);
        run(s, "schedule", json!({"name": "Load", "category": "room", "fields": fields, "sort": ["Area"]}))
    }

    fn column(t: &Value, i: usize) -> Vec<Value> {
        t["rows"].as_array().unwrap().iter().map(|r| r[i].clone()).collect()
    }

    #[test]
    fn a_formula_reads_what_each_rooms_row_says_and_a_change_to_the_table_reaches_every_room() {
        let (mut s, rooms) = uses();
        rooms.iter().for_each(|r| pick(&mut s, *r, "Business"));
        let t = load(&mut s);
        assert_eq!(column(&t, 2), [json!(4.0), json!(40.0)], "{t}");
        assert_eq!(t["totals"][2], json!(44.0));
        let held = s.model.elements.clone();
        run(&mut s, "key_table", json!({"name": "Use", "rows": [{"key": "Business", "values": {"SM per Person": 10}}]}));
        assert!(rooms.iter().all(|r| held.get(*r) == s.model.elements.get(*r)), "no room is touched");
        assert_eq!(column(&load(&mut s), 2), [json!(6.0), json!(60.0)]);
        // The rest of the row stays.
        let row = &run(&mut s, "key_table", json!({}))["tables"][0]["rows"][0];
        assert_eq!(row, &json!({"key": "Business", "values": {"Code": "B", "SM per Person": 10}}));
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
        assert_eq!(column(&load(&mut s), 2), [json!(4.0), json!(40.0)]);
    }

    #[test]
    fn a_room_that_picks_nothing_is_blank_and_not_counted() {
        let (mut s, rooms) = uses();
        pick(&mut s, rooms[1], "Business");
        let t = load(&mut s);
        assert_eq!(t["rows"][0], json!([null, null, null]));
        assert_eq!(t["totals"][2], json!(40.0));
    }

    #[test]
    fn a_key_a_column_and_a_table_renamed_are_followed() {
        let (mut s, rooms) = uses();
        rooms.iter().for_each(|r| pick(&mut s, *r, "Business"));
        load(&mut s);
        let tag = run(&mut s, "tag", json!({"id": rooms[0], "label": "Code"}))["ids"][0].clone();
        run(
            &mut s,
            "key_table",
            json!({"name": "Use", "rename_rows": {"Business": "Office"}, "rename_columns": {"SM per Person": "Area Each", "Code": "Letter"}}),
        );
        let t = run(&mut s, "schedule", json!({"name": "Load"}));
        assert_eq!((t["columns"].clone(), column(&t, 0)), (json!(["Use", "Area Each", "People"]), vec![json!("Office"), json!("Office")]));
        assert_eq!(column(&t, 2), [json!(4.0), json!(40.0)]);
        let label = |s: &Session| {
            let id = tag.as_u64().unwrap();
            let Some(bimcraft_core::model::Element::Tag(t)) = s.model.elements.get(id) else { panic!() };
            t.label.clone()
        };
        assert_eq!(label(&s).as_deref(), Some("Letter"));
        // A pick of another name says whose the fields are; named as its table, they are the columns' names.
        run(&mut s, "parameter", json!({"name": "Use", "rename": "Group"}));
        let t = run(&mut s, "schedule", json!({"name": "Load"}));
        assert_eq!((t["columns"][1].clone(), column(&t, 2)), (json!("Group Area Each"), vec![json!(4.0), json!(40.0)]));
        assert_eq!(label(&s).as_deref(), Some("Group Letter"));
        run(&mut s, "parameter", json!({"name": "Group", "rename": "Use"}));
        // One named as its table goes with it, so no heading changes.
        let r = run(&mut s, "key_table", json!({"name": "Use", "rename": "Occupancy"}));
        assert_eq!((r["picks"].clone(), r["renamed"].clone()), (json!(["Occupancy"]), json!({"pick": "Use", "to": "Occupancy"})));
        assert_eq!(label(&s).as_deref(), Some("Letter"));
        let t = run(&mut s, "schedule", json!({"name": "Load"}));
        assert_eq!((t["columns"].clone(), column(&t, 2)), (json!(["Occupancy", "Area Each", "People"]), vec![json!(4.0), json!(40.0)]));
        // Two that change places do.
        run(&mut s, "key_table", json!({"name": "Occupancy", "rename_rows": {"Office": "Assembly", "Assembly": "Office"}}));
        assert_eq!(column(&run(&mut s, "schedule", json!({"name": "Load"})), 0), [json!("Assembly"), json!("Assembly")]);
    }

    #[test]
    fn a_row_that_is_picked_goes_only_with_another_in_its_place() {
        let (mut s, rooms) = uses();
        rooms.iter().for_each(|r| pick(&mut s, *r, "Business"));
        let e = fails(&mut s, "key_table", json!({"name": "Use", "remove_rows": ["Business"]}));
        assert!(e.contains("2 rooms are `Business`") && e.contains("replace"), "{e}");
        assert!(
            fails(&mut s, "key_table", json!({"name": "Use", "remove_rows": ["Business"], "replace": "Shop"})).contains("no key `Shop`")
        );
        run(&mut s, "key_table", json!({"name": "Use", "remove_rows": ["Business"], "replace": "Assembly"}));
        assert_eq!(column(&load(&mut s), 0), [json!("Assembly"), json!("Assembly")]);
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
        run(&mut s, "key_table", json!({"name": "Use", "remove_rows": ["Business"], "replace": null}));
        assert_eq!(column(&load(&mut s), 0), [Value::Null, Value::Null]);
    }

    #[test]
    fn what_is_read_is_not_taken_away_under_its_readers() {
        let (mut s, rooms) = uses();
        pick(&mut s, rooms[0], "Business");
        load(&mut s);
        let e = fails(&mut s, "key_table", json!({"name": "Use", "remove_columns": ["SM per Person"]}));
        assert!(e.contains("schedule `Load`"), "{e}");
        run(&mut s, "key_table", json!({"name": "Use", "remove_columns": ["Code"]}));
        assert!(fails(&mut s, "key_table", json!({"name": "Use", "delete": true})).contains("`Use`"));
        let e = fails(&mut s, "key_table", json!({"name": "Use", "columns": [{"name": "SM per Person", "kind": "yesno"}]}));
        assert!(e.contains("Assembly") || e.contains("Business"), "{e}");
        let e = fails(&mut s, "modify", json!({"id": rooms[0], "params": {"Use": "Shop"}}));
        assert!(e.contains("Shop") && e.contains("Business, Assembly"), "{e}");
    }

    #[test]
    fn four_picks_of_one_table_are_four_fields_and_a_name_is_one_field() {
        let mut s = Session::new();
        run(
            &mut s,
            "key_table",
            json!({"name": "Finishes", "columns": [{"name": "Description"}], "rows": [{"key": "PT1", "values": {"Description": "Paint"}}]}),
        );
        let picks = ["Floor Finish", "Base", "Wall Finish", "Ceiling Finish"];
        for n in picks {
            run(&mut s, "parameter", json!({"name": n, "kind": "key", "table": "Finishes", "categories": ["room"]}));
        }
        let fields: Vec<String> = bimcraft_core::schedule::fields(&s.model, "room").into_iter().map(|(n, _)| n).collect();
        for n in picks {
            assert_eq!(fields.iter().filter(|f| **f == format!("{n} Description")).count(), 1, "{fields:?}");
        }
        // A name a room has already can't be a table's too.
        let e = fails(&mut s, "parameter", json!({"name": "Base Description", "categories": ["room"]}));
        assert!(e.contains("Base Description") && e.contains("Finishes"), "{e}");
        let e = fails(&mut s, "key_table", json!({"name": "Finishes", "columns": [{"name": "Key"}]}));
        assert!(e.contains("Key"), "{e}");
        let e = fails(&mut s, "parameter", json!({"name": "Finish", "kind": "key", "categories": ["room"]}));
        assert!(e.contains("table"), "{e}");
    }

    #[test]
    fn a_door_type_picks_for_every_door_of_it() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [9000, 0]]}));
        for x in [2000, 5000] {
            run(&mut s, "door", json!({"at": [x, 0], "type": "Single 900 x 2100"}));
        }
        run(
            &mut s,
            "key_table",
            json!({"name": "Hardware", "columns": [{"name": "Lock"}], "rows": [{"key": "HW1", "values": {"Lock": "Mortise"}}]}),
        );
        run(&mut s, "parameter", json!({"name": "Hardware", "kind": "key", "table": "Hardware", "categories": ["door"], "scope": "type"}));
        run(&mut s, "type_parameter", json!({"category": "door", "type": "Single 900 x 2100", "values": {"Hardware": "HW1"}}));
        assert!(
            s.execute("type_parameter", &json!({"category": "door", "type": "Single 900 x 2100", "values": {"Hardware": "HW9"}})).is_err()
        );
        let doors =
            |s: &mut Session| column(&run(s, "schedule", json!({"name": "D", "category": "door", "fields": ["Hardware", "Lock"]})), 0);
        assert_eq!(doors(&mut s), [json!("HW1"), json!("HW1")]);
        run(&mut s, "key_table", json!({"name": "Hardware", "rename_rows": {"HW1": "HW2"}}));
        assert_eq!(doors(&mut s), [json!("HW2"), json!("HW2")]);
    }

    #[test]
    fn a_table_goes_out_to_a_spreadsheet_and_back() {
        for ext in ["csv", "xlsx"] {
            let (mut s, rooms) = uses();
            run(&mut s, "units", json!({"length": "ft-in"}));
            run(
                &mut s,
                "key_table",
                json!({"name": "Use", "columns": [{"name": "Width", "kind": "length"}, {"name": "Least", "kind": "area"}],
            "rows": [{"key": "Business", "values": {"Width": 1117.6, "Least": 9.290304}}]}),
            );
            pick(&mut s, rooms[0], "Business");
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join(format!("use.{ext}")).to_string_lossy().into_owned();
            let out = run(&mut s, "key_table_export", json!({"name": "Use", "path": path}));
            assert_eq!(out["columns"], json!(["Key", "SM per Person", "Code", "Width (ft)", "Least (ft²)"]));
            let back = run(&mut s, "key_table_import", json!({"name": "Use", "path": path}));
            assert_eq!(
                (back["added"].clone(), back["changed"].clone(), back["unchanged"].clone(), back["refused"].clone()),
                (json!(0), json!(0), json!(2), json!([])),
                "{back}"
            );
        }
        let (mut s, rooms) = uses();
        pick(&mut s, rooms[0], "Business");
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("use.csv").to_string_lossy().into_owned();
        std::fs::write(&path, "Key,SM per Person,Sprinklers\nAssembly,\"1,000.5\",yes\nShop,5.5,no\nBar,lots,no\nShop,6,no\n").unwrap();
        let back = run(&mut s, "key_table_import", json!({"name": "Use", "path": path}));
        assert_eq!((back["added"].clone(), back["changed"].clone()), (json!(1), json!(1)), "{back}");
        assert_eq!(back["columns_added"], json!(["Sprinklers"]));
        let why = back["refused"].to_string();
        assert!(back["refused"][0]["row"] == 4 && why.contains("lots") && why.contains("twice"), "{why}");
        let rows = run(&mut s, "key_table", json!({}))["tables"][0]["rows"].clone();
        assert_eq!(rows[1]["values"]["SM per Person"], json!(1000.5));
        assert_eq!(rows.as_array().unwrap().len(), 3, "a row the file hasn't stays: {rows}");
        assert!(fails(&mut s, "key_table_import", json!({"name": "Use", "path": path, "replace": true})).contains("Business"));
        // Semicolons between, commas for the point.
        std::fs::write(&path, "Key;SM per Person\nShop;5,75\n").unwrap();
        run(&mut s, "key_table_import", json!({"name": "Use", "path": path}));
        assert_eq!(run(&mut s, "key_table", json!({}))["tables"][0]["rows"][2]["values"]["SM per Person"], json!(5.75));
    }

    #[test]
    fn a_file_keeps_the_table_and_its_picks_and_insert_brings_them() {
        let (mut s, rooms) = uses();
        rooms.iter().for_each(|r| pick(&mut s, *r, "Business"));
        load(&mut s);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("uses.bimc").to_string_lossy().into_owned();
        run(&mut s, "save", json!({"path": path}));
        let text = s.model.to_json().unwrap();
        let row = s.model.library.guid(&bimcraft_core::library::Kind::KeyRow, "Use: Business").unwrap().to_string();
        assert_eq!(text.matches(&row).count(), 3, "the row itself, and each room's pick by its GUID");
        let mut there = Session::new();
        run(&mut there, "open", json!({"path": path}));
        assert!(there.model.key_tables == s.model.key_tables);
        assert_eq!(column(&run(&mut there, "schedule", json!({"name": "Load"})), 2), [json!(4.0), json!(40.0)]);
        // Into a project of its own, and into one that has a table of the name with other rows.
        let mut other = Session::new();
        let r = run(&mut other, "insert", json!({"path": path}));
        assert!(r["library"].as_array().unwrap().contains(&json!("key table: Use (2 rows)")), "{r}");
        assert_eq!(other.model.library.guid(&bimcraft_core::library::Kind::KeyRow, "Use: Business").unwrap().to_string(), row);
        assert!(other.model.key_tables == s.model.key_tables);
        let mut third = Session::new();
        run(
            &mut third,
            "key_table",
            json!({"name": "Use", "columns": [{"name": "SM per Person", "kind": "number"}], "rows": [{"key": "Shop"}]}),
        );
        let r = run(&mut third, "insert", json!({"path": path}));
        assert!(r["library"].to_string().contains("key table: Use (column Code added; row"), "{r}");
        let t = run(&mut third, "schedule", json!({"category": "room", "name": "R", "fields": ["Use", "SM per Person"]}));
        assert_eq!(t["rows"], json!([["Business", 15.0], ["Business", 15.0]]));
        assert!(third.model.key_tables["Use"].rows.contains_key("Shop"));
        // A row there already stays as it is, and the reply says which says something else now.
        let mut fourth = Session::new();
        let table = json!({"name": "Use", "columns": [{"name": "SM per Person", "kind": "number"}],
            "rows": [{"key": "Business", "values": {"SM per Person": 10}}]});
        run(&mut fourth, "key_table", table);
        let r = run(&mut fourth, "insert", json!({"path": path}));
        assert!(r["library"].to_string().contains("row Business kept as it is here"), "{r}");
        let e = fails(&mut fourth, "key_table", json!({"name": "Use", "rows": [{"key": "A"}, {"key": " A "}]}));
        assert!(e.contains("row `A` is given twice"), "{e}");
    }

    #[test]
    fn insert_brings_the_columns_a_table_here_lacks() {
        let (mut s, rooms) = uses();
        run(
            &mut s,
            "key_table",
            json!({"name": "Use", "columns": [{"name": "Group", "kind": "text"}, {"name": "Notes", "kind": "number"}],
                "rows": [{"key": "Business", "values": {"Group": "B", "Notes": 1}}]}),
        );
        rooms.iter().for_each(|r| pick(&mut s, *r, "Business"));
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("uses.bimc").to_string_lossy().into_owned();
        run(&mut s, "save", json!({"path": path}));
        let there = s.model.key_tables["Use"].rows["Business"].values["SM per Person"].clone();
        let mut other = Session::new();
        run(
            &mut other,
            "key_table",
            json!({"name": "Use", "columns": [{"name": "SM per Person", "kind": "number"}, {"name": "Notes", "kind": "text"}],
                "rows": [{"key": "Business", "values": {"SM per Person": there}}]}),
        );
        let r = run(&mut other, "insert", json!({"path": path}));
        let said = r["library"].to_string();
        assert!(said.contains("Group") && said.contains("added") && !said.contains("kept"), "the values agree: {said}");
        assert!(said.contains("column Notes left out"), "it holds text here: {said}");
        let t = run(&mut other, "schedule", json!({"category": "room", "name": "R", "fields": ["Use", "Group", "Notes"]}));
        assert_eq!(t["rows"][0], json!(["Business", "B", null]));
        // The same again has nothing to say.
        let r = run(&mut other, "insert", json!({"path": path}));
        assert!(!r["library"].to_string().contains("added") && !r["library"].to_string().contains("kept"), "{r}");
        assert_eq!(bimcraft_core::key_tables::picking(&other.model, "Use", "Business").len(), 4);
        assert!(bimcraft_core::key_tables::picking(&other.model, "Use", "Nobody").is_empty());
    }

    #[test]
    fn a_column_rooms_here_have_a_parameter_of_stays_out_and_the_rest_comes() {
        let (mut s, rooms) = uses();
        rooms.iter().for_each(|r| pick(&mut s, *r, "Business"));
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("uses.bimc").to_string_lossy().into_owned();
        run(&mut s, "save", json!({"path": path}));
        // With no table here, with the table and no pick, some elements and the whole file.
        for (table, some) in [(false, true), (false, false), (true, true), (true, false)] {
            let mut other = Session::new();
            run(&mut other, "parameter", json!({"name": "Code", "kind": "text", "categories": ["room"]}));
            if table {
                run(&mut other, "key_table", json!({"name": "Use", "rows": [{"key": "Shop"}]}));
            }
            let mut p = json!({"path": path});
            if some {
                p["ids"] = json!(rooms);
            }
            let said = run(&mut other, "insert", p)["library"].to_string();
            assert!(said.contains("column Code left out"), "{table} {some}: {said}");
            assert_eq!(said.matches("key table: Use").count(), 1, "{said}");
            let t = run(&mut other, "schedule", json!({"category": "room", "name": "R", "fields": ["Use", "SM per Person", "Code"]}));
            assert_eq!(t["rows"][0], json!(["Business", 15.0, null]), "{table} {some}");
        }
    }

    #[test]
    fn a_pick_made_by_hand_in_both_projects_is_one_pick() {
        let (mut s, rooms) = uses();
        rooms.iter().for_each(|r| pick(&mut s, *r, "Business"));
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("uses.bimc").to_string_lossy().into_owned();
        run(&mut s, "save", json!({"path": path}));
        let (mut other, _) = uses();
        let r = run(&mut other, "insert", json!({"path": path, "ids": rooms}));
        assert_eq!(other.model.parameters.len(), 1, "{r}");
        let t = run(&mut other, "schedule", json!({"category": "room", "name": "R", "fields": ["Use", "SM per Person"], "sort": ["Use"]}));
        assert_eq!(t["rows"].as_array().unwrap().iter().filter(|r| **r == json!(["Business", 15.0])).count(), 2, "{t}");
        // A pick of the name from another table is another pick.
        let mut third = Session::new();
        run(&mut third, "key_table", json!({"name": "Else", "rows": [{"key": "Shop"}]}));
        run(&mut third, "parameter", json!({"name": "Use", "kind": "key", "table": "Else", "categories": ["wall"]}));
        run(&mut third, "insert", json!({"path": path}));
        assert_eq!(third.model.parameters.keys().collect::<Vec<_>>(), ["Use", "Use 2"]);
    }

    #[test]
    fn a_function_fills_three_rates_whatever_the_projects_units_become() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [5100, 0], [5100, 4100], [0, 4100]], "closed": true, "type": "Interior - 100mm"}));
        let room = run(&mut s, "room", json!({"point": [2000, 2000]}))["id"].as_u64().unwrap();
        run(&mut s, "room_area", json!({"at": "finish"}));
        let columns: Vec<Value> = ["Ventilation", "Purge", "Daylight"].iter().map(|n| json!({"name": n, "kind": "number"})).collect();
        run(
            &mut s,
            "key_table",
            json!({"name": "Room Function", "columns": columns, "rows": [
        {"key": "Living", "values": {"Ventilation": 0.9, "Purge": 6, "Daylight": 0.1}},
        {"key": "Store", "values": {"Ventilation": 0.3, "Purge": 0, "Daylight": 0}}]}),
        );
        run(&mut s, "parameter", json!({"name": "Room Function", "kind": "key", "table": "Room Function", "categories": ["room"]}));
        run(&mut s, "modify", json!({"id": room, "params": {"Room Function": "Living"}}));
        let fields: Vec<Value> = ["Ventilation", "Purge", "Daylight"]
            .iter()
            .map(|n| json!({"name": format!("{n} Needed"), "formula": format!("Area * {n}")}))
            .collect();
        let t = run(&mut s, "schedule", json!({"name": "Rates", "category": "room", "fields": fields}));
        assert_eq!(t["rows"][0], json!([18.0, 120.0, 2.0]), "{t}");
        run(&mut s, "units", json!({"length": "ft-in"}));
        let shown = |s: &mut Session| -> Vec<f64> {
            run(s, "schedule", json!({"name": "Rates"}))["rows"][0].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
        };
        for (a, b) in shown(&mut s).iter().zip([18.0, 120.0, 2.0]) {
            assert!((a - b).abs() < 0.01, "{a} {b}");
        }
        run(&mut s, "modify", json!({"id": room, "params": {"Room Function": "Store"}}));
        assert!((shown(&mut s)[0] - 6.0).abs() < 0.01);
    }

    #[test]
    fn many_rooms_pick_at_once_and_one_bad_one_stops_them_all() {
        let (mut s, rooms) = uses();
        let bad = fails(&mut s, "modify", json!({"ids": rooms, "params": {"Use": "Shop"}}));
        assert!(bad.contains("Shop"), "{bad}");
        run(&mut s, "modify", json!({"ids": rooms, "params": {"Use": "Business"}}));
        assert_eq!(column(&load(&mut s), 0), [json!("Business"), json!("Business")]);
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
        assert_eq!(column(&load(&mut s), 0), [Value::Null, Value::Null]);
    }

    #[test]
    fn a_kept_answer_is_the_fresh_one() {
        let (mut s, rooms) = uses();
        rooms.iter().for_each(|r| pick(&mut s, *r, "Business"));
        load(&mut s);
        run(&mut s, "tag", json!({"id": rooms[0], "label": "Code"}));
        let level = s.model.levels()[0].0;
        let plan = |s: &Session| bimcraft_core::render::svg(&bimcraft_core::render::plan(&s.model, level, 800, 600));
        let _warm = plan(&s);
        run(&mut s, "key_table", json!({"name": "Use", "rows": [{"key": "Business", "values": {"Code": "ZZZ"}}]}));
        let mut fresh = Session::new();
        fresh.model = std::sync::Arc::new(bimcraft_core::model::Model::from_json(&s.model.to_json().unwrap()).unwrap());
        assert_eq!(plan(&s), plan(&fresh));
    }

    #[test]
    fn hostile_tables_are_refused() {
        let (mut s, _) = uses();
        let many: Vec<Value> = (0..65).map(|i| json!({"name": format!("C{i}")})).collect();
        for p in [
            json!({"name": "A: B"}),
            json!({"name": "Use", "columns": many}),
            json!({"name": "Use", "rows": [{"key": " "}]}),
            json!({"name": "Use", "rows": [{"key": "x", "values": {"SM per Person": 1e300}}]}),
            json!({"name": "Use", "rows": [{"key": "x", "values": {"Nothing": 1}}]}),
            json!({"name": "Use", "rows": (0..5001).map(|i| json!({"key": format!("k{i}")})).collect::<Vec<_>>()}),
            json!({"name": "Use", "rename_rows": {"Business": "Assembly"}}),
            json!({"name": "Use", "rename_columns": {"Code": "SM per Person"}}),
            json!({"name": "Use", "columns": [{"name": "Area", "kind": "area"}]}),
        ] {
            fails(&mut s, "key_table", p);
        }
    }

    #[test]
    fn rows_and_columns_go_where_they_are_put() {
        let (mut s, rooms) = uses();
        let keys =
            |t: &Value| -> Vec<String> { t["rows"].as_array().unwrap().iter().map(|r| r["key"].as_str().unwrap().to_string()).collect() };
        let t = run(&mut s, "key_table", json!({"name": "Use", "rows": [{"key": "Storage", "before": "Assembly"}, {"key": "Retail"}]}));
        assert_eq!(keys(&t), ["Business", "Storage", "Assembly", "Retail"]);
        let t = run(&mut s, "key_table", json!({"name": "Use", "rows": [{"key": "Retail", "before": "Business"}]}));
        assert_eq!(keys(&t), ["Retail", "Business", "Storage", "Assembly"]);
        assert_eq!(t["rows"][1]["values"]["Code"], "B", "a row moved keeps what it says");
        let t = run(&mut s, "key_table", json!({"name": "Use", "column_order": ["Code"]}));
        assert_eq!((t["columns"][0]["name"].as_str(), t["columns"][1]["name"].as_str()), (Some("Code"), Some("SM per Person")));
        let e = fails(&mut s, "key_table", json!({"name": "Use", "rows": [{"key": "New", "before": "Nope"}]}));
        assert!(e.contains("no row `Nope`"), "{e}");
        let e = fails(&mut s, "key_table", json!({"name": "Use", "column_order": ["Nope"]}));
        assert!(e.contains("no column `Nope`"), "{e}");
        // Who uses what, for a window to show.
        rooms.iter().for_each(|r| pick(&mut s, *r, "Business"));
        assert_eq!(bimcraft_core::key_tables::used(&s.model, "Use").into_iter().collect::<Vec<_>>(), [("Business".to_string(), 2)]);
    }

    #[test]
    fn an_import_checked_says_what_it_would_do_and_does_nothing() {
        let (mut s, _) = uses();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("uses.csv");
        std::fs::write(&path, "Key,SM per Person\nBusiness,10\nStorage,30\nBad,many\n").unwrap();
        let before = s.model.clone();
        let r = run(&mut s, "key_table_import", json!({"name": "Use", "path": path, "replace": true, "check": true}));
        assert_eq!((r["added"].clone(), r["changed"].clone(), r["removed"].clone()), (json!(1), json!(1), json!(["Assembly"])));
        assert_eq!(r["refused"].as_array().unwrap().len(), 1);
        assert!(s.model == before);
        run(&mut s, "key_table_import", json!({"name": "Use", "path": path}));
        assert_eq!(s.model.key_tables["Use"].rows.len(), 3);
    }
}
