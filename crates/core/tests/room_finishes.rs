//! How much of each finish a room takes: Wall, Floor and Ceiling Finish Area and Base Length, and the ready-made schedules of
//! them. A 200 mm wall all round 4 x 3 m of room, 2.5 m high unless a test says otherwise.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use serde_json::{Value, json};

    const FIELDS: [&str; 4] = ["Floor Finish Area", "Ceiling Finish Area", "Wall Finish Area", "Base Length"];

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
    }

    /// Two rooms, 4 x 3 m and 5 x 3 m at their faces, a 200 mm wall between them (its middle at x 4100) and round them.
    fn house() -> Session {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "wall", "name": "W", "thickness": 200}));
        run(
            &mut s,
            "wall",
            json!({"type": "W", "height": 3000, "points": [[-100, -100], [9300, -100], [9300, 3100], [-100, 3100]], "closed": true}),
        );
        run(&mut s, "wall", json!({"type": "W", "height": 3000, "points": [[4100, -100], [4100, 3100]]}));
        run(&mut s, "room", json!({"point": [2000, 1500], "name": "Office", "number": "1", "limit_offset": 2500}));
        run(&mut s, "room", json!({"point": [6000, 1500], "name": "Hall", "number": "2", "limit_offset": 2500}));
        s
    }

    fn id_of(s: &mut Session, category: &str, key: &str, value: &str) -> Value {
        let list = run(s, "elements", json!({"category": category}));
        list["elements"].as_array().unwrap().iter().find(|e| e[key] == value).unwrap_or_else(|| panic!("{list}"))["id"].clone()
    }

    /// Floor, ceiling and wall areas, m², and base length, mm, of every room by its number.
    fn quantities(s: &mut Session) -> Vec<Vec<Value>> {
        let t = run(s, "schedule", json!({"name": "Q", "category": "rooms", "fields": FIELDS, "sort": ["Number"], "calculate": "exact"}));
        t["rows"].as_array().unwrap().iter().map(|r| r.as_array().unwrap().clone()).collect()
    }

    #[track_caller]
    fn close(row: &[Value], want: [f64; 4]) {
        for ((got, want), field) in row.iter().zip(want).zip(FIELDS) {
            let got = got.as_f64().unwrap_or_else(|| panic!("{field}: {got}"));
            assert!((got - want).abs() < if want > 100.0 { 0.5 } else { 0.006 }, "{field}: {got}, not {want}");
        }
    }

    #[test]
    fn a_room_takes_its_faces_whatever_the_project_measures_at() {
        let mut s = house();
        for at in ["centre", "finish", "wall"] {
            run(&mut s, "room_area", json!({"at": at}));
            let q = quantities(&mut s);
            close(&q[0], [12.0, 12.0, 14.0 * 2.5, 14000.0]);
            close(&q[1], [15.0, 15.0, 16.0 * 2.5, 16000.0]);
        }
    }

    #[test]
    fn an_opening_two_rooms_share_counts_in_both() {
        let mut s = house();
        run(&mut s, "type", json!({"category": "door", "name": "D", "width": 900, "height": 2100}));
        run(&mut s, "type", json!({"category": "window", "name": "V", "width": 1000, "height": 1200}));
        run(&mut s, "door", json!({"at": [4100, 1500], "type": "D"}));
        run(&mut s, "window", json!({"at": [2000, 3100], "type": "V", "sill": 900}));
        let q = quantities(&mut s);
        close(&q[0], [12.0, 12.0, 35.0 - 1.89 - 1.2, 13100.0]);
        close(&q[1], [15.0, 15.0, 40.0 - 1.89, 15100.0]);
        // A window's top over the room's, only what is under it is taken off; down to the floor, the base stops at it.
        run(&mut s, "window", json!({"at": [2000, -100], "type": "V", "sill": 2000}));
        close(&quantities(&mut s)[0], [12.0, 12.0, 35.0 - 1.89 - 1.2 - 0.5, 13100.0]);
        run(&mut s, "window", json!({"at": [7000, -100], "type": "V", "sill": 0}));
        close(&quantities(&mut s)[1], [15.0, 15.0, 40.0 - 1.89 - 1.2, 14100.0]);
        // Moved, the door is off both rooms' numbers in its old place and on them in its new one.
        let door = run(&mut s, "elements", json!({"category": "door"}))["elements"][0]["id"].clone();
        run(&mut s, "delete", json!({"ids": [door]}));
        close(&quantities(&mut s)[0], [12.0, 12.0, 35.0 - 1.2 - 0.5, 14000.0]);
    }

    #[test]
    fn the_height_is_the_rooms_up_to_the_walls_top() {
        let mut s = house();
        let office = id_of(&mut s, "room", "number", "1");
        // Over the walls, 3 m high, there is nothing to finish.
        run(&mut s, "modify", json!({"id": office, "limit_offset": 5000}));
        close(&quantities(&mut s)[0], [12.0, 12.0, 14.0 * 3.0, 14000.0]);
        // From its base offset up.
        run(&mut s, "modify", json!({"id": office, "limit_offset": 2500, "base_offset": 500}));
        close(&quantities(&mut s)[0], [12.0, 12.0, 14.0 * 2.0, 14000.0]);
    }

    #[test]
    fn a_door_on_the_storey_over_it_leaves_a_room_alone() {
        let mut s = house();
        run(&mut s, "level", json!({"name": "Up", "elevation": 1700}));
        run(&mut s, "type", json!({"category": "door", "name": "D", "width": 900, "height": 500}));
        run(&mut s, "door", json!({"at": [2000, -100], "type": "D", "level": "Up"}));
        // It is off the wall, and the base runs on under it.
        close(&quantities(&mut s)[0], [12.0, 12.0, 35.0 - 0.45, 14000.0]);
    }

    #[test]
    fn a_separation_line_and_a_curtain_wall_take_none_and_a_column_does() {
        let mut s = house();
        run(&mut s, "room_separator", json!({"points": [[2000, 0], [2000, 3000]]}));
        let office = id_of(&mut s, "room", "number", "1");
        run(&mut s, "modify", json!({"id": office, "point": [1000, 1500]}));
        // 2 x 3 m, open on one side.
        close(&quantities(&mut s)[0], [6.0, 6.0, 7.0 * 2.5, 7000.0]);
        let mut s = house();
        run(&mut s, "type", json!({"category": "column", "name": "C", "width": 400, "depth": 400}));
        run(&mut s, "column", json!({"at": [3000, 1500], "type": "C", "height": 3000}));
        close(&quantities(&mut s)[0], [12.0 - 0.16, 12.0 - 0.16, 15.6 * 2.5, 15600.0]);
        let mut s = house();
        let walls = run(&mut s, "elements", json!({"category": "wall"}));
        let glass = walls["elements"].as_array().unwrap().iter().find(|w| w["start"] == json!([-100.0, 3100.0])).unwrap()["id"].clone();
        run(
            &mut s,
            "type",
            json!({"category": "wall", "name": "Glass", "curtain": {"columns": {"segments": [1500]}, "rows": {"segments": [3000]}}}),
        );
        run(&mut s, "modify", json!({"id": glass, "type": "Glass", "location": "exterior-finish"}));
        // The glass has no thickness, so the room is 100 mm wider: 4.1 x 3 m, less the 3 m of glass.
        close(&quantities(&mut s)[0], [12.3, 12.3, 11.2 * 2.5, 11200.0]);
    }

    #[test]
    fn a_wall_with_an_edited_outline_takes_what_stands() {
        let mut s = house();
        let walls = run(&mut s, "elements", json!({"category": "wall"}));
        let front = walls["elements"].as_array().unwrap().iter().find(|w| w["start"] == json!([-100.0, -100.0])).unwrap()["id"].clone();
        // Its left end slopes up from 1500 to 2500 over 2 m (from the room's corner on), and an archway stands open from 3100.
        let outline = json!([
            [0, 0],
            [3100, 0],
            [3100, 2000],
            [3600, 2000],
            [3600, 0],
            [9400, 0],
            [9400, 3000],
            [2100, 3000],
            [2100, 2500],
            [100, 1500],
            [0, 1500]
        ]);
        run(&mut s, "modify", json!({"id": front, "profile": [outline]}));
        close(&quantities(&mut s)[0], [12.0, 12.0, 35.0 - 1.0 - 0.5 * 2.0, 13500.0]);
    }

    #[test]
    fn walls_under_a_roof_take_their_gables() {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "wall", "name": "W", "thickness": 200}));
        let square = json!([[-100, -100], [4100, -100], [4100, 3100], [-100, 3100]]);
        let walls = run(&mut s, "wall", json!({"type": "W", "height": 2000, "points": square, "closed": true}))["ids"].clone();
        run(&mut s, "room", json!({"point": [2000, 1500], "limit_offset": 6000}));
        close(&quantities(&mut s)[0], [12.0, 12.0, 28.0, 14000.0]);
        // A ridge along x, over the two walls that run along y.
        let roof = run(&mut s, "roof", json!({"level": "Level 1", "boundary": square, "slope": 45, "gables": [1, 3], "offset": 2000}));
        for i in [1, 3] {
            run(&mut s, "modify", json!({"id": walls[i], "attach_top": roof["id"]}));
        }
        let m = &s.model;
        let mut want = 2.0 * 4.0 * 2.0;
        for i in [1, 3] {
            let w = m.wall(walls[i].as_u64().unwrap() as bimcraft_core::model::Id).unwrap();
            want += (0..3000).map(|k| bimcraft_core::walls::top_at(m, w, 100.5 + f64::from(k)) / 1e6).sum::<f64>();
        }
        assert!(want > 32.0 && want < 40.0, "the walls reach the roof: {want}");
        close(&quantities(&mut s)[0], [12.0, 12.0, want, 14000.0]);
        // Under the ridge, the room's top cuts it straight.
        let room = run(&mut s, "elements", json!({"category": "room"}))["elements"][0]["id"].clone();
        run(&mut s, "modify", json!({"id": room, "limit_offset": 2500}));
        let m = &s.model;
        let mut want = 16.0;
        for i in [1, 3] {
            let w = m.wall(walls[i].as_u64().unwrap() as bimcraft_core::model::Id).unwrap();
            want += (0..3000).map(|k| bimcraft_core::walls::top_at(m, w, 100.5 + f64::from(k)).min(2500.0) / 1e6).sum::<f64>();
        }
        close(&quantities(&mut s)[0], [12.0, 12.0, want, 14000.0]);
    }

    /// A 4 x 3 m room of 200 mm walls, one ring of them for each `(from, height)`.
    fn stacked(rings: &[(f64, f64)], top: f64) -> (Session, Vec<Vec<Value>>) {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "wall", "name": "W", "thickness": 200}));
        let square = json!([[-100, -100], [4100, -100], [4100, 3100], [-100, 3100]]);
        let mut ids = Vec::new();
        for (from, height) in rings {
            let made = run(&mut s, "wall", json!({"type": "W", "height": height, "base_offset": from, "points": square, "closed": true}));
            ids.push(made["ids"].as_array().unwrap().clone());
        }
        run(&mut s, "room", json!({"point": [2000, 1500], "limit_offset": top}));
        (s, ids)
    }

    #[test]
    fn walls_over_one_another_count_through_the_rooms_height() {
        // Drawn in two rings, whichever of them stands where rooms are found.
        for low in [900.0, 1500.0] {
            let (mut s, _) = stacked(&[(0.0, low), (low, 3000.0 - low)], 2700.0);
            close(&quantities(&mut s)[0], [12.0, 12.0, 14.0 * 2.7, 14000.0]);
        }
        // They overlap: what is there twice is painted once.
        let (mut s, _) = stacked(&[(0.0, 3000.0), (2500.0, 3000.0)], 5000.0);
        close(&quantities(&mut s)[0], [12.0, 12.0, 14.0 * 5.0, 14000.0]);
        // Two storeys, a door in each wall: the lower one's stops the base, the upper one's does not.
        let (mut s, ids) = stacked(&[(0.0, 3000.0), (3000.0, 3000.0)], 5700.0);
        close(&quantities(&mut s)[0], [12.0, 12.0, 14.0 * 5.7, 14000.0]);
        run(&mut s, "type", json!({"category": "door", "name": "D", "width": 900, "height": 2100}));
        for ring in [1, 0] {
            run(&mut s, "door", json!({"wall": ids[ring][0], "at": [2000, -100], "type": "D"}));
            let doors = f64::from(2 - ring as u8);
            close(&quantities(&mut s)[0], [12.0, 12.0, 14.0 * 5.7 - 1.89 * doors, if ring == 0 { 13100.0 } else { 14000.0 }]);
        }
    }

    #[test]
    fn a_thinner_wall_over_one_counts_and_one_set_back_from_it_does_not() {
        let (mut s, ids) = stacked(&[(0.0, 3000.0), (3000.0, 3000.0)], 5000.0);
        run(&mut s, "type", json!({"category": "wall", "name": "Thin", "thickness": 100}));
        run(&mut s, "modify", json!({"id": ids[1][0], "type": "Thin"}));
        // 50 mm further from the room, the walls beside it are as much longer over it.
        let q = quantities(&mut s)[0][2].as_f64().unwrap();
        assert!((q - 70.0).abs() < 0.3, "{q}");
        // Moved a metre out, it is over another room's ceiling and not on this one's wall.
        run(&mut s, "move", json!({"ids": [ids[1][0]], "by": [0, -1000]}));
        let q = quantities(&mut s)[0][2].as_f64().unwrap();
        assert!((q - 62.0).abs() < 0.3, "{q}");
    }

    #[test]
    fn a_wall_over_glass_or_over_an_open_side_counts_with_no_base() {
        let (mut s, ids) = stacked(&[(0.0, 3000.0), (3000.0, 3000.0)], 5000.0);
        run(
            &mut s,
            "type",
            json!({"category": "wall", "name": "Glass", "curtain": {"columns": {"segments": [1500]}, "rows": {"segments": [3000]}}}),
        );
        run(&mut s, "modify", json!({"id": ids[0][0], "type": "Glass", "location": "exterior-finish"}));
        let q = quantities(&mut s)[0].clone();
        let (wall, base) = (q[2].as_f64().unwrap(), q[3].as_f64().unwrap());
        assert!((wall - (70.0 - 12.0)).abs() < 0.7 && (base - 10000.0).abs() < 250.0, "{q:?}");
        // The wall taken out, a separation line closing the room in its place: the one over it is still there.
        let (mut s, ids) = stacked(&[(0.0, 3000.0), (3000.0, 3000.0)], 5000.0);
        run(&mut s, "delete", json!({"ids": [ids[0][0]]}));
        run(&mut s, "room_separator", json!({"points": [[0, 0], [4000, 0]]}));
        close(&quantities(&mut s)[0], [12.0, 12.0, 70.0 - 12.0, 10000.0]);
    }

    #[test]
    fn curved_walls_over_one_another_count_once_each() {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "wall", "name": "W", "thickness": 200}));
        for from in [0, 3000] {
            run(&mut s, "wall", json!({"type": "W", "height": 3000, "base_offset": from, "points": [[0, 0], [4000, 0]]}));
            let arc = run(&mut s, "wall", json!({"type": "W", "height": 3000, "base_offset": from, "points": [[4000, 0], [0, 0]]}))["ids"]
                [0]
            .clone();
            run(&mut s, "modify", json!({"id": arc, "arc": 180}));
        }
        run(&mut s, "room", json!({"point": [2000, 800], "limit_offset": 5000}));
        let q = quantities(&mut s)[0].clone();
        assert!((q[2].as_f64().unwrap() - q[3].as_f64().unwrap() * 5.0 / 1e3).abs() < 0.01, "{q:?}");
    }

    #[test]
    fn curved_and_leaning_walls_take_their_faces() {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "wall", "name": "W", "thickness": 200}));
        run(&mut s, "wall", json!({"type": "W", "height": 3000, "points": [[0, 0], [4000, 0]]}));
        let arc = run(&mut s, "wall", json!({"type": "W", "height": 3000, "points": [[4000, 0], [0, 0]]}))["ids"][0].clone();
        run(&mut s, "modify", json!({"id": arc, "arc": 180}));
        run(&mut s, "room", json!({"point": [2000, 800], "limit_offset": 2500}));
        let q = quantities(&mut s);
        let (wall, base) = (q[0][2].as_f64().unwrap(), q[0][3].as_f64().unwrap());
        // Half a circle of 1900 mm and its chord 100 mm off its middle.
        let want = 2.0 * 1900.0 * (std::f64::consts::FRAC_PI_2 - (100.0_f64 / 1900.0).asin())
            + 2.0 * (1900.0_f64.powi(2) - 100.0_f64.powi(2)).sqrt();
        assert!((base - want).abs() < 20.0, "{base}, not {want}");
        assert!((wall - base * 2.5 / 1e3).abs() < 1e-6, "{wall}");
        run(&mut s, "type", json!({"category": "window", "name": "V", "width": 1000, "height": 1000}));
        run(&mut s, "window", json!({"at": [2000, 2000], "type": "V", "sill": 900}));
        // As wide on the inner face as its width is of the wall's middle.
        let less = wall - quantities(&mut s)[0][2].as_f64().unwrap();
        assert!((less - 0.95).abs() < 0.01, "{less}");
        // Leaning 30 degrees, a wall is as much longer up its face.
        let mut s = house();
        let walls = run(&mut s, "elements", json!({"category": "wall"}));
        let front = walls["elements"].as_array().unwrap().iter().find(|w| w["start"] == json!([-100.0, -100.0])).unwrap()["id"].clone();
        run(&mut s, "modify", json!({"id": front, "slant": 30}));
        let q = quantities(&mut s)[0].clone();
        let more = q[2].as_f64().unwrap() - q[3].as_f64().unwrap() * 2.5 / 1e3;
        assert!((more - 10.0 * (1.0 / 30f64.to_radians().cos() - 1.0)).abs() < 0.2, "{more}");
    }

    #[test]
    fn a_frozen_room_keeps_its_walls_when_they_move() {
        let mut s = house();
        let office = id_of(&mut s, "room", "number", "1");
        run(&mut s, "modify", json!({"id": office, "frozen": true}));
        let walls = run(&mut s, "elements", json!({"category": "wall"}));
        let between = walls["elements"].as_array().unwrap().iter().find(|w| w["start"] == json!([4100.0, -100.0])).unwrap()["id"].clone();
        run(&mut s, "move", json!({"ids": [between], "by": [1000, 0]}));
        close(&quantities(&mut s)[0], [12.0, 12.0, 35.0, 14000.0]);
    }

    #[test]
    fn a_room_with_no_place_or_not_enclosed_has_none() {
        let mut s = house();
        run(&mut s, "room_add", json!({"rooms": [{"number": "3", "name": "Later"}]}));
        run(&mut s, "room", json!({"point": [20000, 0], "name": "Out", "number": "4"}));
        let q = quantities(&mut s);
        assert_eq!(q[2..], [vec![Value::Null; 4], vec![Value::Null; 4]]);
        let t = run(&mut s, "schedule", json!({"template": "room_finish_quantities"}));
        assert_eq!(t["rows"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn an_edit_of_a_wall_or_an_opening_is_in_the_table_and_an_undo_takes_it_out() {
        let mut s = house();
        let before = quantities(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, -100]}))["id"].clone();
        let with = quantities(&mut s);
        assert!(with[0][2].as_f64() < before[0][2].as_f64() && with[1] == before[1], "{with:?}");
        run(&mut s, "delete", json!({"ids": [door]}));
        assert_eq!(quantities(&mut s), before);
        let walls = run(&mut s, "elements", json!({"category": "wall"}));
        let between = walls["elements"].as_array().unwrap().iter().find(|w| w["start"] == json!([4100.0, -100.0])).unwrap()["id"].clone();
        run(&mut s, "move", json!({"ids": [between], "by": [1000, 0]}));
        close(&quantities(&mut s)[0], [15.0, 15.0, 40.0, 16000.0]);
    }

    #[test]
    fn a_projects_own_parameter_of_the_name_is_what_the_field_reads() {
        let mut s = house();
        run(&mut s, "parameter", json!({"name": "Wall Finish Area", "kind": "text", "categories": ["room"]}));
        let office = id_of(&mut s, "room", "number", "1");
        run(&mut s, "modify", json!({"id": office, "params": {"Wall Finish Area": "by others"}}));
        assert_eq!(quantities(&mut s)[0][2], "by others");
        // Text has no total, and the ready-made schedule is made all the same.
        run(&mut s, "schedule", json!({"template": "room_finish_quantities"}));
        s.model.check().unwrap();
    }

    #[test]
    fn finishes_add_up_over_the_building() {
        let mut s = house();
        run(&mut s, "room_separator", json!({"points": [[6300, 0], [6300, 3000]]}));
        run(&mut s, "room", json!({"point": [8000, 1500], "name": "Bath", "number": "3", "limit_offset": 2500}));
        let t = run(&mut s, "schedule", json!({"template": "room_finish_quantities"}));
        let columns = [
            "Number",
            "Name",
            "Floor Finish",
            "Floor Finish Area (m²)",
            "Base Finish",
            "Base Length (mm)",
            "Wall Finish",
            "Wall Finish Area (m²)",
            "Ceiling Finish",
            "Ceiling Finish Area (m²)",
            "Height (mm)",
        ];
        let plain = |v: &Value| v.as_str().unwrap().split(" (").next().unwrap().to_string();
        assert_eq!(t["columns"].as_array().unwrap().iter().map(plain).collect::<Vec<_>>(), columns.map(|c| plain(&json!(c))));
        for (number, finish) in [("1", "Paint"), ("2", "Paint"), ("3", "Tile")] {
            let id = id_of(&mut s, "room", "number", number);
            run(&mut s, "modify", json!({"id": id, "params": {"Wall Finish": finish}}));
        }
        let t = run(&mut s, "schedule", json!({"template": "wall_finish_totals"}));
        // Paint: 14 m round the office and 7.2 m of the hall; tile, the bath's 8.8 m.
        assert_eq!(t["rows"], json!([["Paint", 2.0, 53.0], ["Tile", 1.0, 22.0]]), "{t}");
        assert_eq!(t["totals"][2], 75.0);
        for template in ["floor_finish_totals", "base_finish_totals", "ceiling_finish_totals"] {
            assert_eq!(run(&mut s, "schedule", json!({"template": template}))["rows"].as_array().unwrap().len(), 1, "{template}");
        }
    }

    #[test]
    fn in_another_language_they_add_up_by_its_name_of_the_finish() {
        let mut s = house();
        run(&mut s, "language", json!({"code": "pt"}));
        run(&mut s, "schedule", json!({"template": "wall_finish_totals"}));
        for (number, finish) in [("1", "Azulejo"), ("2", "Pintura")] {
            let id = id_of(&mut s, "room", "number", number);
            run(&mut s, "modify", json!({"id": id, "params": {"Acabamento da parede": finish}}));
        }
        let t = run(&mut s, "schedule", json!({"name": "Totais de acabamento da parede"}));
        assert_eq!(t["rows"], json!([["Azulejo", 1.0, 35.0], ["Pintura", 1.0, 40.0]]), "{t}");
    }
}
