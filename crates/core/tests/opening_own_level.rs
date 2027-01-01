//! A door or a window placed on an upper level in a wall that runs past it is on that level: in schedules, tags, IFC and what
//! follows a change of the levels. One on its wall's level is as it was.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::Element;
    use bimcraft_core::step::{self, V};
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
    }

    /// Levels at 0, 3000 and 6000, and a wall from the first up past the second.
    fn house() -> (Session, Value) {
        let mut s = Session::new();
        run(&mut s, "level", json!({"name": "Level 3", "elevation": 6000}));
        let wall = run(&mut s, "wall", json!({"level": "Level 1", "points": [[0, 0], [8000, 0]], "height": 5900}))["ids"][0].clone();
        (s, wall)
    }

    fn upper_window(s: &mut Session) -> Value {
        run(s, "window", json!({"at": [4000, 0], "level": "Level 2", "sill": 900}))["id"].clone()
    }

    fn row(s: &mut Session, category: &str, fields: Value) -> Value {
        let rows = run(s, "schedule", json!({"name": "Probe", "category": category, "fields": fields}))["rows"].clone();
        // The schedule is only a way to look: it leaves no step of its own.
        run(s, "undo", json!({}));
        rows
    }

    fn get(s: &mut Session, id: &Value) -> Value {
        let all = run(s, "elements", json!({}));
        all["elements"].as_array().unwrap().iter().find(|e| e["id"] == *id).unwrap_or_else(|| panic!("no {id}")).clone()
    }

    /// How high its bottom is over its wall's base, as the model keeps it.
    fn stored(s: &Session, id: &Value) -> f64 {
        match s.model.elements.get(id.as_u64().unwrap()) {
            Some(Element::Door(o) | Element::Window(o)) => o.sill,
            e => panic!("{e:?}"),
        }
    }

    fn level(s: &mut Session, name: &str) -> Value {
        let all = run(s, "elements", json!({"category": "levels"}));
        all["elements"].as_array().unwrap().iter().find(|l| l["name"] == name).unwrap_or_else(|| panic!("no {name}"))["guid"].clone()
    }

    #[test]
    fn an_upper_floors_opening_schedules_on_its_floor_with_its_sill_from_it() {
        let (mut s, _) = house();
        upper_window(&mut s);
        run(&mut s, "door", json!({"at": [2000, 0], "level": "Level 2"}));
        run(&mut s, "door", json!({"at": [6000, 0], "level": "Level 1"}));
        assert_eq!(row(&mut s, "window", json!(["Level", "Sill"])), json!([["Level 2", 900.0]]));
        let mut doors = row(&mut s, "door", json!(["Mark", "Level"])).as_array().unwrap().clone();
        doors.sort_by_key(|r| r[0].to_string());
        assert_eq!(json!(doors), json!([["1", "Level 2"], ["2", "Level 1"]]));
    }

    #[test]
    fn a_sill_out_of_the_wall_is_told_in_the_numbers_typed() {
        let (mut s, _) = house();
        let up = upper_window(&mut s);
        let low = run(&mut s, "window", json!({"at": [1000, 0], "level": "Level 1", "sill": 900}))["id"].clone();
        for (id, sill, says) in [
            (&up, 2900, ["sill 2900 above Level 2 is at or over the top", "lower its sill to 2899"]),
            (&up, -5000, ["sill -5000 above Level 2 is under", "a sill of -3000 or more"]),
            (&low, 5900, ["sill 5900 is at or over the top", "lower its sill to 5899"]),
            (&low, -1, ["sill -1 is under", "a sill of 0 or more"]),
        ] {
            let e = s.execute("modify", &json!({"id": id, "sill": sill})).unwrap_err();
            assert!(says.iter().all(|t| e.contains(t)), "{e}");
        }
    }

    #[test]
    fn a_floor_raised_takes_its_doors_and_windows_with_it() {
        let (mut s, wall) = house();
        let up = upper_window(&mut s);
        let low = run(&mut s, "window", json!({"at": [1000, 0], "level": "Level 1", "sill": 900}))["id"].clone();
        let second = level(&mut s, "Level 2");
        let at = |s: &mut Session, id: &Value| {
            let e = get(s, id);
            (e["level"].clone(), e["sill"].clone(), stored(s, id))
        };
        let r = run(&mut s, "modify", json!({"id": second, "elevation": 3300}));
        assert_eq!((&r["openings_moved"], r.get("openings_left")), (&json!(1), None), "{r}");
        assert_eq!(at(&mut s, &up), (second.clone(), json!(900.0), 4200.0));
        assert_eq!(stored(&s, &low), 900.0);
        run(&mut s, "undo", json!({}));
        assert_eq!(at(&mut s, &up), (second.clone(), json!(900.0), 3900.0), "one step");
        // Raised past what the wall holds, it stays, and the reply says which.
        let r = run(&mut s, "modify", json!({"id": second, "elevation": 5500}));
        assert_eq!((r.get("openings_moved"), &r["openings_left"]), (None, &json!([up])), "{r}");
        assert_eq!(stored(&s, &up), 3900.0);
        run(&mut s, "undo", json!({}));
        // With its wall's level raised as far, it has gone up with the wall already.
        let first = level(&mut s, "Level 1");
        run(&mut s, "modify", json!({"id": first, "elevation": 300}));
        assert_eq!(at(&mut s, &up), (second.clone(), json!(900.0), 3600.0), "the wall went up, and it stays on its floor");
        // Another name alone moves nothing.
        assert!(run(&mut s, "modify", json!({"id": second, "name": "Upstairs"})).get("openings_moved").is_none());
        assert_eq!(get(&mut s, &wall)["base_offset"], 0.0);
    }

    #[test]
    fn one_on_its_walls_level_keeps_no_level_and_goes_with_its_wall() {
        let (mut s, wall) = house();
        run(&mut s, "modify", json!({"id": wall, "height": 2500, "base_offset": 200}));
        let id = run(&mut s, "window", json!({"at": [4000, 0], "level": "Level 1", "sill": 900}))["id"].clone();
        assert_eq!(get(&mut s, &id)["sill"], 900.0, "over its level, not the wall's base");
        run(&mut s, "modify", json!({"id": wall, "level": "Level 2"}));
        let (now, two) = (get(&mut s, &id), level(&mut s, "Level 2"));
        assert_eq!((&now["level"], &now["sill"]), (&two, &json!(900.0)));
    }

    #[test]
    fn a_sill_is_over_its_level_whatever_the_walls_base_does() {
        let (mut s, wall) = house();
        let place = |s: &mut Session, kind: &str, x: f64, more: Value| {
            let mut p = json!({"wall": wall, "at": [x, 0]});
            p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            run(s, kind, p)["id"].clone()
        };
        let before = place(&mut s, "window", 1000.0, json!({"level": "Level 1", "sill": 900}));
        let up = upper_window(&mut s);
        let door = place(&mut s, "door", 2500.0, json!({}));
        // The wall dropped to cover the rim: nothing in it goes down, and what is put in it stands on the floor.
        let r = run(&mut s, "modify", json!({"id": wall, "base_offset": -300}));
        assert_eq!((&r["openings_kept"], r.get("openings_with_base"), r.get("openings_moved")), (&json!(3), None, None), "{r}");
        let after = place(&mut s, "window", 6000.0, json!({"level": "Level 1", "sill": 900}));
        let another = place(&mut s, "door", 7200.0, json!({}));
        for (id, sill, z) in
            [(&before, 900.0, 1200.0), (&after, 900.0, 1200.0), (&up, 900.0, 4200.0), (&door, 0.0, 300.0), (&another, 0.0, 300.0)]
        {
            assert_eq!((get(&mut s, id)["sill"].clone(), stored(&s, id)), (json!(sill), z));
        }
        // Raised onto a curb: the windows stay, and the doors go up with it, for the wall has nothing under them.
        let r = run(&mut s, "modify", json!({"id": wall, "base_offset": 150}));
        assert_eq!((&r["openings_kept"], &r["openings_with_base"]), (&json!(3), &json!([door, another])), "{r}");
        assert_eq!((get(&mut s, &before)["sill"].clone(), stored(&s, &before)), (json!(900.0), 750.0));
        // Onto the curb and no higher; higher with it, then down with it again, as low as the floor.
        for (base, sill, z) in [
            (150, 150.0, 0.0),
            (400, 400.0, 0.0),
            (100, 100.0, 0.0),
            (0, 0.0, 0.0),
            (-300, 0.0, 300.0),
            (150, 150.0, 0.0),
            (-300, 0.0, 300.0),
        ] {
            run(&mut s, "modify", json!({"id": wall, "base_offset": base}));
            assert_eq!((get(&mut s, &door)["sill"].clone(), stored(&s, &door)), (json!(sill), z), "a base at {base}");
            assert_eq!(get(&mut s, &before)["sill"], 900.0, "a base at {base}");
        }
        run(&mut s, "undo", json!({}));
        assert_eq!((stored(&s, &before), stored(&s, &door)), (750.0, 0.0), "one step");
    }

    #[test]
    fn a_sill_given_under_the_walls_base_is_refused_and_a_types_stands_on_it() {
        let (mut s, wall) = house();
        run(&mut s, "modify", json!({"id": wall, "base_offset": 200}));
        for (kind, more) in
            [("window", json!({"sill": 100})), ("window", json!({"sill": 190, "level": "Level 1"})), ("door", json!({"sill": 0}))]
        {
            let mut p = json!({"wall": wall, "at": [1000, 0]});
            p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let e = s.execute(kind, &p).unwrap_err();
            assert!(e.contains(&format!("wall {wall} starts 200 above Level 1: give a `sill` of 200 or more")), "{e}");
        }
        assert_eq!(run(&mut s, "window", json!({"wall": wall, "at": [1000, 0], "sill": 200}))["sill"], 200.0);
        assert_eq!(run(&mut s, "door", json!({"wall": wall, "at": [2500, 0]}))["sill"], 200.0, "on the curb");
        assert_eq!(run(&mut s, "window", json!({"wall": wall, "at": [4000, 0], "level": "Level 2", "sill": 900}))["sill"], 900.0);
    }

    #[test]
    fn its_sill_is_typed_from_its_level_and_its_level_alone_never_moves_it() {
        let (mut s, _) = house();
        let id = upper_window(&mut s);
        let height = |s: &mut Session, id: &Value| {
            let m = &s.model;
            let e = m.elements.get(id.as_u64().unwrap()).unwrap();
            let bimcraft_core::model::Element::Window(o) = e else { panic!("a window") };
            m.opening_placement(o).unwrap().origin[2]
        };
        assert_eq!(height(&mut s, &id), 3900.0);
        assert_eq!(run(&mut s, "modify", json!({"id": id, "sill": 1000}))["sill"], 1000.0);
        assert_eq!(height(&mut s, &id), 4000.0);
        // Put on the wall's level: it stays, and reads from there; and back.
        assert_eq!(run(&mut s, "modify", json!({"id": id, "level": "Level 1"}))["sill"], 4000.0);
        assert_eq!(height(&mut s, &id), 4000.0);
        assert_eq!(run(&mut s, "modify", json!({"id": id, "level": "Level 2"}))["sill"], 1000.0);
        // Both: the sill is above the new level.
        run(&mut s, "modify", json!({"id": id, "level": "Level 1", "sill": 800}));
        assert_eq!(height(&mut s, &id), 800.0);
        run(&mut s, "undo", json!({}));
        assert_eq!(height(&mut s, &id), 4000.0);
        // What isn't a level is refused.
        for bad in [json!("Nowhere"), json!(id), json!(999_999_999)] {
            assert!(s.execute("modify", &json!({"id": id, "level": bad})).is_err());
        }
        assert_eq!(height(&mut s, &id), 4000.0);
    }

    #[test]
    fn its_tag_is_in_its_own_plan_and_one_in_the_walls_plan_may_stay() {
        let (mut s, _) = house();
        let id = upper_window(&mut s);
        assert!(s.execute("tag", &json!({"level": "Level 1"})).is_err(), "nothing of Level 1 to tag");
        let tag = run(&mut s, "tag", json!({"level": "Level 2"}))["ids"][0].clone();
        let two = level(&mut s, "Level 2");
        assert_eq!(get(&mut s, &tag)["level"], two);
        let one = level(&mut s, "Level 1");
        let plan = run(&mut s, "duplicate_view", json!({"view": one, "name": "Working"}))["id"].clone();
        run(&mut s, "modify", json!({"id": id, "level": "Level 1"}));
        run(&mut s, "tag", json!({"ids": [id], "level": plan}));
        run(&mut s, "modify", json!({"id": id, "level": "Level 2"}));
    }

    #[test]
    fn ifc_contains_it_in_its_own_storey() {
        let (mut s, _) = house();
        upper_window(&mut s);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("house.ifc");
        run(&mut s, "save", json!({"path": path}));
        let f = step::parse(&std::fs::read(path).unwrap()).unwrap();
        let storey_of = |class: &str| {
            let rel = f
                .entities
                .values()
                .find(|e| {
                    e.name == "IFCRELCONTAINEDINSPATIALSTRUCTURE"
                        && matches!(&e.args[4], V::List(l) if l.iter().any(|v| matches!(v, V::Ref(r) if f.entities[r].name == class)))
                })
                .unwrap();
            let V::Ref(storey) = &rel.args[5] else { panic!("a storey") };
            format!("{:?}", f.entities[storey].args[2])
        };
        assert!(storey_of("IFCWINDOW").contains("Level 2"), "{}", storey_of("IFCWINDOW"));
        assert!(storey_of("IFCWALL").contains("Level 1"));
    }

    #[test]
    fn it_survives_save_copy_and_paste_onto_another_level() {
        let (mut s, wall) = house();
        let id = upper_window(&mut s);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("house.bimc");
        run(&mut s, "save", json!({"path": path}));
        let before = get(&mut s, &id);
        let opened = run(&mut s, "open", json!({"path": path}));
        assert!(opened.get("left_out").is_none(), "{opened}");
        assert_eq!(before["sill"], 900.0);
        assert_eq!(get(&mut s, &id), before);
        run(&mut s, "copy", json!({"ids": [wall], "by": [0, 5000]}));
        assert_eq!(row(&mut s, "window", json!(["Level", "Sill"])), json!([["Level 2", 900.0], ["Level 2", 900.0]]));
        // The wall a level up takes its Level 2 window to Level 3.
        run(&mut s, "copy_to_clipboard", json!({"ids": [wall]}));
        run(&mut s, "paste", json!({"mode": "levels", "levels": ["Level 2"]}));
        let rows = row(&mut s, "window", json!(["Level", "Sill"]));
        assert_eq!(rows, json!([["Level 2", 900.0], ["Level 2", 900.0], ["Level 3", 900.0]]));
    }

    #[test]
    fn a_wall_put_a_level_up_takes_it_a_level_up() {
        let (mut s, wall) = house();
        upper_window(&mut s);
        run(&mut s, "modify", json!({"id": wall, "level": "Level 2"}));
        assert_eq!(row(&mut s, "window", json!(["Level", "Sill"])), json!([["Level 3", 900.0]]));
        // Put on another level where it stands, its window stays on the floor it is on.
        run(&mut s, "undo", json!({}));
        run(&mut s, "change_level", json!({"ids": [wall], "level": "Level 2"}));
        assert_eq!(row(&mut s, "window", json!(["Level", "Sill"])), json!([["Level 2", 900.0]]));
    }

    #[test]
    fn deleting_its_level_leaves_it_on_its_walls() {
        let (mut s, _) = house();
        let id = upper_window(&mut s);
        let two = level(&mut s, "Level 2");
        run(&mut s, "delete", json!({"ids": [two]}));
        assert_eq!(row(&mut s, "window", json!(["Level", "Sill"])), json!([["Level 1", 3900.0]]));
        run(&mut s, "undo", json!({}));
        assert_eq!(get(&mut s, &id)["sill"], 900.0);
    }

    #[test]
    fn a_group_of_the_wall_keeps_it_on_its_floor() {
        let (mut s, wall) = house();
        upper_window(&mut s);
        run(&mut s, "create_group", json!({"ids": [wall], "name": "Bay"}));
        assert_eq!(row(&mut s, "window", json!(["Level", "Sill"])), json!([["Level 2", 900.0]]));
    }
}
