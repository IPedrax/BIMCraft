//! Ready-made schedules: `schedule {template}` makes a door, window, room finish or room areas schedule whole.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
    }

    /// Two rooms side by side in feet and inches, a door into each, and two windows of one size and one of another.
    fn house() -> Session {
        let mut s = Session::new();
        run(&mut s, "units", json!({"length": "ft-in"}));
        run(&mut s, "wall", json!({"points": [[0, 0], [12192, 0], [12192, 9144], [0, 9144]], "closed": true}));
        run(&mut s, "wall", json!({"points": [[6096, 0], [6096, 9144]]}));
        run(&mut s, "room", json!({"point": [3000, 3000], "name": "Office", "number": "102"}));
        run(&mut s, "room", json!({"point": [9000, 3000], "name": "Study", "number": "101"}));
        run(&mut s, "door", json!({"at": [3000, 0], "mark": "D2"}));
        run(&mut s, "door", json!({"at": [9000, 0], "mark": "D1"}));
        for (x, size) in [(1500, "Fixed 600 x 900"), (4500, "Fixed 600 x 900"), (9500, "Fixed 1200 x 1500")] {
            run(&mut s, "window", json!({"at": [x, 9144], "type": size}));
        }
        s
    }

    fn make(s: &mut Session, template: &str) -> Value {
        run(s, "schedule", json!({"template": template}))
    }

    fn parameters(s: &Session) -> Vec<&str> {
        s.model.parameters.keys().map(String::as_str).collect()
    }

    /// The cells of column `heading` of `t`.
    fn column(t: &Value, heading: &str) -> Vec<Value> {
        let at = t["columns"].as_array().unwrap().iter().position(|c| c.as_str().unwrap().starts_with(heading)).unwrap();
        t["rows"].as_array().unwrap().iter().map(|r| r[at].clone()).collect()
    }

    #[test]
    fn a_door_schedule_has_its_columns_and_the_parameters_they_need() {
        let mut s = house();
        let t = make(&mut s, "door_schedule");
        let columns = ["Mark", "Width", "Height", "Type", "Operation", "Fire Rating", "Hardware Set", "Comments"];
        assert_eq!(t["columns"], json!(columns));
        assert_eq!(column(&t, "Mark"), [json!("D1"), json!("D2")]);
        assert_eq!(t["parameters_added"], json!(["Fire Rating", "Hardware Set"]));
        assert!(t.get("notes").is_none(), "{t}");
        // The one every project has, which it had not changed; no second in the browser.
        assert_eq!((&t["name"], &t["filled"]), (&json!("Door Schedule"), &json!("Door Schedule")));
        assert_eq!(run(&mut s, "schedule", json!({"category": "doors"}))["columns"], json!(columns));
        // One step back, and nothing of it is left.
        run(&mut s, "undo", json!({}));
        assert!(parameters(&s).is_empty());
        assert_eq!(
            run(&mut s, "schedule", json!({"category": "doors"}))["columns"],
            json!(["Mark", "Type", "Width", "Height", "Level", "Wall"])
        );
    }

    #[test]
    fn a_schedule_the_project_made_its_own_is_left_alone() {
        let mut s = house();
        run(&mut s, "schedule", json!({"category": "doors", "fields": ["Mark", "Level"]}));
        let second = make(&mut s, "door_schedule");
        assert_eq!((&second["name"], &second["made"]), (&json!("Door Schedule 2"), &json!("Door Schedule 2")));
        assert_eq!(make(&mut s, "door_schedule")["name"], "Door Schedule 3");
        assert_eq!(run(&mut s, "schedule", json!({"category": "doors"}))["columns"], json!(["Mark", "Level"]));
        assert_eq!(make(&mut s, "room_finish_schedule")["name"], "Room Finish Schedule");
        assert_eq!(make(&mut s, "room_finish_schedule")["name"], "Room Finish Schedule 2");
        // Named, it is that one, made or filled.
        assert_eq!(run(&mut s, "schedule", json!({"template": "door_schedule", "name": "Doors, Ground"}))["name"], "Doors, Ground");
        let filled = run(&mut s, "schedule", json!({"template": "door_schedule", "name": "Door Schedule"}));
        assert_eq!((&filled["columns"][5], &filled["filled"]), (&json!("Fire Rating"), &json!("Door Schedule")));
        // Placed and no more, it is filled where it stands.
        let mut s = house();
        let sheet = run(&mut s, "sheet", json!({"number": "A601", "name": "Schedules"}))["id"].clone();
        run(&mut s, "place", json!({"sheet": sheet, "view": "Door Schedule", "at": [200, 200]}));
        assert_eq!(make(&mut s, "door_schedule")["filled"], "Door Schedule");
        assert_eq!(make(&mut s, "door_schedule")["made"], "Door Schedule 2");
    }

    #[test]
    fn windows_are_counted_by_size() {
        let mut s = house();
        let t = make(&mut s, "window_schedule");
        assert_eq!(t["columns"], json!(["Type Mark", "Count", "Width", "Height", "Head Height", "Operation", "Type", "Comments"]));
        // By the numbers in their types: Fixed 600 x 900, then Fixed 1200 x 1500.
        assert_eq!(column(&t, "Count"), [json!(2.0), json!(1.0)]);
        assert_eq!(column(&t, "Width"), [json!(600.0), json!(1200.0)]);
        assert_eq!(t["totals"][1], 3.0);
        // It needs nothing of the project's.
        assert!(parameters(&s).is_empty());
        assert!(t.get("parameters_added").is_none(), "{t}");
    }

    #[test]
    fn a_room_finish_schedule_is_filled_by_the_rooms() {
        let mut s = house();
        make(&mut s, "room_finish_schedule");
        assert_eq!(parameters(&s), ["Base Finish", "Ceiling Finish", "Floor Finish", "Wall Finish"]);
        let office = run(&mut s, "elements", json!({"category": "room"}))["elements"][0]["id"].clone();
        run(&mut s, "modify", json!({"id": office, "params": {"Floor Finish": "Oak", "Comments": "Rug by owner"}}));
        let t = run(&mut s, "schedule", json!({"name": "Room Finish Schedule"}));
        let columns = ["Number", "Name", "Floor Finish", "Base Finish", "Wall Finish", "Ceiling Finish", "Comments"];
        assert_eq!(t["columns"], json!(columns));
        assert_eq!(column(&t, "Number"), [json!("101"), json!("102")]);
        assert_eq!(column(&t, "Floor Finish")[1], "Oak");
        assert_eq!(column(&t, "Comments")[1], "Rug by owner");
    }

    #[test]
    fn room_areas_add_up_in_the_projects_units() {
        let mut s = house();
        let t = make(&mut s, "room_areas");
        assert_eq!(t["columns"], json!(["Level", "Number", "Name", "Area (m²)"]));
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("areas.csv");
        run(&mut s, "schedule", json!({"name": "Room Areas", "path": path}));
        let file = std::fs::read_to_string(path).unwrap();
        assert!(file.starts_with("Level,Number,Name,Area (ft²)\nLevel 1,101,Study,"), "{file}");
        let numbers: Vec<f64> = file.lines().skip(1).map(|l| l.rsplit(',').next().unwrap().parse().unwrap()).collect();
        assert_eq!(numbers.len(), 3, "{file}");
        assert!((numbers[0] + numbers[1] - numbers[2]).abs() < 1e-6, "{file}");
    }

    #[test]
    fn a_parameter_the_project_has_is_the_one_used() {
        // Text, on walls: doors join it, and the walls keep their values.
        let mut s = house();
        run(&mut s, "parameter", json!({"name": "Fire Rating", "kind": "text", "categories": ["wall"]}));
        let wall = run(&mut s, "elements", json!({"category": "wall"}))["elements"][0]["id"].clone();
        run(&mut s, "modify", json!({"id": wall, "params": {"Fire Rating": "1 hr"}}));
        let t = make(&mut s, "door_schedule");
        let walls = run(&mut s, "schedule", json!({"category": "walls", "fields": ["Fire Rating"]}));
        assert!(walls["rows"].as_array().unwrap().contains(&json!(["1 hr"])), "{walls}");
        assert_eq!(s.model.parameters["Fire Rating"].categories, ["door", "wall"]);
        assert_eq!(t["parameters_added"], json!(["Hardware Set"]));
        assert_eq!(t["parameters_widened"], json!(["Fire Rating"]));
        // The doors' own number stays one.
        let mut s = house();
        run(&mut s, "parameter", json!({"name": "Fire Rating", "kind": "number", "categories": ["door"]}));
        let t = make(&mut s, "door_schedule");
        assert_eq!(t["columns"][5], "Fire Rating");
        assert!(t.get("notes").is_none(), "{t}");
        // The walls' number can't be the doors' text, and is left as it is.
        let mut s = house();
        run(&mut s, "parameter", json!({"name": "Fire Rating", "kind": "number", "categories": ["wall"]}));
        let t = make(&mut s, "door_schedule");
        assert!(!t["columns"].as_array().unwrap().contains(&json!("Fire Rating")), "{t}");
        let why = "Fire Rating is left out. The project's Fire Rating is a number parameter of walls. \
                   To get the column, add doors to it in Project Parameters.";
        assert_eq!(t["notes"], json!([why]));
        assert_eq!(s.model.parameters["Fire Rating"].categories, ["wall"]);
        // Renamed, it is still the one.
        let mut s = house();
        make(&mut s, "door_schedule");
        run(&mut s, "parameter", json!({"name": "Fire Rating", "rename": "Rating"}));
        let t = make(&mut s, "door_schedule");
        assert_eq!(t["columns"][5], "Rating");
        assert!(t.get("parameters_added").is_none(), "{t}");
    }

    #[test]
    fn a_door_family_with_a_rating_of_its_own_leaves_the_others_the_projects() {
        let mut s = house();
        let own = json!([{"name": "Fire Rating", "kind": "text", "value": "20 MIN"}]);
        run(&mut s, "family_parameter_add", json!({"families": ["Single Door"], "parameters": own}));
        run(&mut s, "door", json!({"at": [4500, 0], "mark": "D3", "family": "Single Door"}));
        let t = make(&mut s, "door_schedule");
        assert_eq!(t["parameters_added"], json!(["Fire Rating", "Hardware Set"]));
        // The two others are of one type, whose rating it is.
        let plain = column(&t, "Type")[0].clone();
        run(&mut s, "type_parameter", json!({"category": "door", "type": plain, "values": {"Fire Rating": "45 MIN"}}));
        let t = run(&mut s, "schedule", json!({"category": "doors"}));
        assert_eq!(column(&t, "Fire Rating"), [json!("45 MIN"), json!("45 MIN"), json!("20 MIN")]);
    }

    #[test]
    fn what_is_given_with_it_replaces_its_own() {
        let mut s = house();
        let t = run(
            &mut s,
            "schedule",
            json!({"template": "door_schedule", "fields": ["Mark", "Level"], "sort": [{"field": "Mark", "descending": true}]}),
        );
        assert_eq!(t["rows"], json!([["D2", "Level 1"], ["D1", "Level 1"]]));
        // Its own columns gone, so is what they needed.
        assert!(parameters(&s).is_empty());
        let e = s.execute("schedule", &json!({"template": "door_schedule", "category": "windows"})).unwrap_err();
        assert!(e.contains("door"), "{e}");
    }

    #[test]
    fn an_empty_project_in_another_language_makes_them_all() {
        for language in ["en", "pt", "uk"] {
            let mut s = Session::new();
            run(&mut s, "language", json!({"code": language}));
            let list = run(&mut s, "schedule", json!({"templates": true}))["templates"].clone();
            let list = list.as_array().unwrap();
            assert!(list.len() >= 8, "{list:?}");
            for t in list {
                assert!(!t["says"].as_str().unwrap().is_empty());
                let made = make(&mut s, t["template"].as_str().unwrap());
                assert_eq!(made["name"], t["name"], "{language}");
                assert!(made.get("notes").is_none(), "{made}");
            }
            assert!(s.model.check().is_ok());
        }
    }

    #[test]
    fn two_projects_of_two_languages_agree_on_the_parameters() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("casa.bimc");
        let mut pt = Session::new();
        run(&mut pt, "language", json!({"code": "pt"}));
        run(&mut pt, "wall", json!({"points": [[0, 0], [6000, 0]]}));
        let door = run(&mut pt, "door", json!({"at": [3000, 0]}))["id"].clone();
        make(&mut pt, "door_schedule");
        let theirs = parameters(&pt).iter().map(ToString::to_string).collect::<Vec<_>>();
        // The rating is the type's, the hardware each door's.
        let ty = bimcraft_core::schedule::field_text(&pt.model, door.as_u64().unwrap(), "Type").unwrap();
        let of_type = |n: &&String| pt.model.parameters[*n].scope == bimcraft_core::model::Scope::Type;
        let (rating, hardware) = (theirs.iter().find(of_type).unwrap(), theirs.iter().find(|n| !of_type(n)).unwrap());
        let (rating, hardware) = (rating.clone(), hardware.clone());
        run(&mut pt, "type_parameter", json!({"category": "door", "type": ty, "values": {rating: "a"}}));
        run(&mut pt, "modify", json!({"id": door, "params": {hardware: "b"}}));
        run(&mut pt, "save", json!({"path": path}));
        let mut en = Session::new();
        make(&mut en, "door_schedule");
        run(&mut en, "insert", json!({"path": path}));
        assert_eq!(parameters(&en), ["Fire Rating", "Hardware Set"]);
        let row = run(&mut en, "schedule", json!({"category": "doors"}))["rows"][0].clone();
        let mut held = [row[5].as_str().unwrap(), row[6].as_str().unwrap()];
        held.sort_unstable();
        assert_eq!(held, ["a", "b"]);
        // Its schedule comes in beside this project's own.
        let names = |s: &Session| {
            let m = &s.model;
            m.views().into_iter().filter_map(|id| m.view_name(id)).filter(|n| n.contains("portas")).map(String::from).collect::<Vec<_>>()
        };
        assert_eq!(names(&en), ["Tabela de portas 2"]);
    }

    #[test]
    fn one_goes_on_a_sheet_and_is_kept_in_the_file() {
        let mut s = house();
        let id = make(&mut s, "window_schedule")["id"].clone();
        let sheet = run(&mut s, "sheet", json!({"number": "A601", "name": "Schedules"}))["id"].clone();
        run(&mut s, "place", json!({"sheet": sheet, "view": id, "at": [200, 200]}));
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("house.bimc");
        run(&mut s, "save", json!({"path": path}));
        let mut again = Session::new();
        run(&mut again, "open", json!({"path": path}));
        let read = |s: &mut Session| run(s, "schedule", json!({"category": "windows"}))["rows"].clone();
        assert_eq!(read(&mut again), read(&mut s));
    }

    #[test]
    fn columns_given_bring_the_parameters_they_need_and_leave_the_rest_as_it_is() {
        let mut s = house();
        run(&mut s, "schedule", json!({"template": "door_schedule", "fields": ["Mark", "Fire Rating"], "calculate": "exact"}));
        assert_eq!(parameters(&s), ["Fire Rating"]);
        let t = run(
            &mut s,
            "schedule",
            json!({"template": "door_schedule", "name": "Door Schedule", "fields": ["Mark", "Fire Rating", {"name": "Hardware Set"}]}),
        );
        assert_eq!((&t["filled"], &t["parameters_added"]), (&json!("Door Schedule"), &json!(["Hardware Set"])));
        let (_, sc) = bimcraft_core::schedule::standard(&s.model, "door");
        assert_ne!(serde_json::to_value(&sc).unwrap().get("calculate"), Some(&json!("shown")));
    }

    #[test]
    fn no_columns_given_are_its_own_and_one_that_cannot_be_is_refused_with_its_reason() {
        let mut s = house();
        assert_eq!(run(&mut s, "schedule", json!({"template": "door_schedule", "fields": []}))["columns"].as_array().unwrap().len(), 8);
        let mut s = house();
        run(&mut s, "parameter", json!({"name": "Fire Rating", "kind": "number", "categories": ["wall"]}));
        let e = s.execute("schedule", &json!({"template": "door_schedule", "fields": ["Mark", "Fire Rating"]})).unwrap_err();
        assert!(e.to_string().contains("number parameter of walls"), "{e}");
        assert_eq!(parameters(&s), ["Fire Rating"]);
    }
}
