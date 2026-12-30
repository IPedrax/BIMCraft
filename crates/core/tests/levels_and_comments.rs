//! What every placed item answers in a schedule: the level it is on, how high it is over it, and Mark and Comments.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::library::Kind;
    use bimcraft_core::model::{Element, Id, Model};
    use bimcraft_core::schedule;
    use bimcraft_core::type_mark::{COMMENTS, COMMENTS_GUID, MARK};
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
    }

    fn id(v: &Value) -> Id {
        v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
    }

    fn read(m: &Model, id: Id, field: &str) -> Option<String> {
        schedule::field_text(m, id, field)
    }

    /// Level and Elevation from Level of `id`, as a schedule has them.
    fn stands(s: &Session, id: Id) -> (String, String) {
        (read(&s.model, id, "Level").unwrap_or_default(), read(&s.model, id, "Elevation from Level").unwrap_or_default())
    }

    fn at(level: &str, up: &str) -> (String, String) {
        (level.into(), up.into())
    }

    /// A wall 6 m high from Level 1 (0) past Level 2 (3000), with a door type 2100 high and a window type 1200 high.
    fn tall() -> (Session, Id) {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "door", "name": "D", "width": 900, "height": 2100}));
        run(&mut s, "type", json!({"category": "window", "name": "W", "width": 900, "height": 1200, "sill": 900}));
        let levels: Vec<(String, f64)> = s.model.levels().into_iter().map(|(_, l)| (l.name.clone(), l.elevation)).collect();
        assert_eq!(levels[..2], [("Level 1".to_string(), 0.0), ("Level 2".to_string(), 3000.0)]);
        let wall = id(&run(&mut s, "wall", json!({"level": "Level 1", "points": [[0, 0], [12000, 0]], "height": 6000})));
        (s, wall)
    }

    fn window(s: &mut Session, wall: Id, offset: f64, more: Value) -> Id {
        opening(s, "window", "W", wall, offset, more)
    }

    fn opening(s: &mut Session, what: &str, kind: &str, wall: Id, offset: f64, more: Value) -> Id {
        let mut p = json!({"wall": wall, "offset": offset, "type": kind});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        id(&run(s, what, p))
    }

    #[test]
    fn an_opening_given_no_level_is_on_the_floor_it_stands_on() {
        let (mut s, wall) = tall();
        let low = window(&mut s, wall, 1000.0, json!({"sill": 900}));
        let up = window(&mut s, wall, 3000.0, json!({"sill": 3900}));
        // A clerestory whose sill is under Level 2 is the first floor's.
        let clerestory = window(&mut s, wall, 5000.0, json!({"sill": 2700}));
        // A door 150 under Level 2 is still on it.
        let door = opening(&mut s, "door", "D", wall, 7000.0, json!({"sill": 2850}));
        assert_eq!(stands(&s, low), at("Level 1", "900"));
        assert_eq!(stands(&s, up), at("Level 2", "900"));
        assert_eq!(read(&s.model, up, "Sill").as_deref(), Some("900"));
        assert_eq!(read(&s.model, up, "Head Height").as_deref(), Some("2100"));
        assert_eq!(stands(&s, clerestory), at("Level 1", "2700"));
        assert_eq!(stands(&s, door), at("Level 2", "-150"));
        // Nothing is stored for it.
        let Some(Element::Window(o)) = s.model.elements.get(up) else { panic!() };
        assert_eq!((o.level, o.sill), (None, 3900.0));
    }

    #[test]
    fn a_level_that_is_no_building_story_has_no_openings() {
        let (mut s, wall) = tall();
        let plate = id(&run(&mut s, "level", json!({"name": "T.O. Plate", "elevation": 2400, "building_story": false})));
        let w = window(&mut s, wall, 1000.0, json!({"sill": 2500}));
        assert_eq!(stands(&s, w), at("Level 1", "2500"));
        run(&mut s, "modify", json!({"id": plate, "building_story": true}));
        assert_eq!(stands(&s, w), at("T.O. Plate", "100"));
        let rows = run(&mut s, "schedule", json!({"name": "L", "category": "level", "fields": ["Name", "Building Story"]}))["rows"].clone();
        assert!(rows.as_array().unwrap().iter().all(|r| r[1] == true), "{rows}");
        run(&mut s, "modify", json!({"id": plate, "building_story": false}));
        assert_eq!(stands(&s, w), at("Level 1", "2500"));
    }

    #[test]
    fn a_sill_typed_stays_on_the_floor_it_was_typed_on() {
        let (mut s, wall) = tall();
        let w = window(&mut s, wall, 1000.0, json!({"sill": 900}));
        run(&mut s, "modify", json!({"id": w, "sill": 3500}));
        assert_eq!(stands(&s, w), at("Level 1", "3500"));
        assert_eq!(read(&s.model, w, "Sill").as_deref(), Some("3500"));
        // Asked for on its wall's level however high, it is.
        let high = window(&mut s, wall, 3000.0, json!({"level": "Level 1", "sill": 3300}));
        assert_eq!(stands(&s, high), at("Level 1", "3300"));
        // Another level alone moves nothing; null is the one it stands on.
        run(&mut s, "modify", json!({"id": high, "level": "Level 2"}));
        assert_eq!(stands(&s, high), at("Level 2", "300"));
        run(&mut s, "modify", json!({"id": w, "level": null}));
        assert_eq!(stands(&s, w), at("Level 2", "500"));
        // Its head typed on an upper floor, over that floor.
        run(&mut s, "modify", json!({"id": high, "head_height": 2000}));
        assert_eq!((stands(&s, high), read(&s.model, high, "Head Height").as_deref()), (at("Level 2", "800"), Some("2000")));
    }

    #[test]
    fn deleting_the_upper_level_leaves_the_openings_in_the_wall() {
        let (mut s, wall) = tall();
        let up = window(&mut s, wall, 1000.0, json!({"sill": 3900}));
        let kept = window(&mut s, wall, 3000.0, json!({"level": "Level 2", "sill": -200}));
        let level = s.model.levels()[1].0;
        run(&mut s, "delete", json!({"ids": [level]}));
        assert_eq!((stands(&s, up), stands(&s, kept)), (at("Level 1", "3900"), at("Level 1", "2800")));
        assert!(s.model.elements.get(wall).is_some());
    }

    #[test]
    fn every_kind_says_its_level_and_how_high_it_is_over_it() {
        let (mut s, wall) = tall();
        let square = json!([[0, 0], [4000, 0], [4000, 4000], [0, 4000]]);
        run(&mut s, "modify", json!({"id": wall, "base_offset": -200}));
        assert_eq!(stands(&s, wall), at("Level 1", "-200"));
        let made = [
            ("floor", json!({"level": "Level 2", "boundary": square, "offset": -50}), at("Level 2", "-50")),
            ("ceiling", json!({"level": "Level 1", "boundary": square, "offset": 2600}), at("Level 1", "2600")),
            ("soffit", json!({"level": "Level 2", "boundary": square, "offset": -300}), at("Level 2", "-300")),
            ("column", json!({"level": "Level 1", "at": [2000, 2000], "base_offset": 100}), at("Level 1", "100")),
            ("mass", json!({"level": "Level 2", "boundary": square, "height": 1000}), at("Level 2", "0")),
            // A pipe that falls answers its low end.
            (
                "pipe",
                json!({"level": "Level 1", "points": [[0, 1000], [4000, 1000]], "offset": 2500, "end_offset": 2400}),
                at("Level 1", "2400"),
            ),
        ];
        for (what, p, says) in made {
            let id = id(&run(&mut s, what, p));
            assert_eq!(stands(&s, id), says, "{what}");
        }
        // Every built category has both fields; a keynote, a revision and its clouds stand nowhere, an area lies on its level, and an
        // irrigation zone is what its valve feeds, no thing of its own. A view, a material's layer and a symbol are not built.
        for cat in schedule::categories().into_iter().filter(|c| {
            !matches!(
                *c,
                "level"
                    | "sheet"
                    | "massfloor"
                    | "stairstorey"
                    | "framingmember"
                    | "rebar"
                    | "keynote"
                    | "area"
                    | "revision"
                    | "revisioncloud"
                    | "irrigationzone"
                    | "view"
                    | "materiallayer"
                    | "annotation"
            )
        }) {
            let names: Vec<String> = schedule::fields(&s.model, cat).into_iter().map(|(n, _)| n).collect();
            for f in ["Level", "Elevation from Level"] {
                assert_eq!(names.iter().filter(|n| *n == f).count(), 1, "{cat}: {f}");
            }
        }
    }

    #[test]
    fn a_roofs_gutters_and_downspouts_are_on_a_level_at_a_height() {
        let mut s = Session::new();
        let square = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
        let roof = id(&run(&mut s, "roof", json!({"level": "Level 2", "boundary": square, "slope": 30, "offset": 200})));
        run(&mut s, "gutter", json!({"roof": roof, "type": "K-Style 5 in"}));
        run(&mut s, "downspout", json!({"roof": roof, "at": [2000, 0], "level": "Level 1", "offset": 150}));
        for (cat, says) in [("gutter", json!([["Level 2", 200.0]])), ("downspout", json!([["Level 1", 150.0]]))] {
            let t = run(&mut s, "schedule", json!({"name": cat, "category": cat, "fields": ["Level", "Elevation from Level"]}));
            assert_eq!(t["rows"], says, "{cat}");
        }
    }

    #[test]
    fn a_curtain_walls_panels_are_on_its_level() {
        let mut s = Session::new();
        let kind = s.model.types.wall.iter().find(|(_, t)| t.curtain.is_some()).map(|(n, _)| n.clone()).expect("a curtain wall type");
        run(&mut s, "wall", json!({"level": "Level 2", "points": [[0, 0], [6000, 0]], "height": 3000, "type": kind, "base_offset": 100}));
        for cat in ["curtainpanel", "mullion"] {
            let t = run(&mut s, "schedule", json!({"name": cat, "category": cat, "fields": ["Level", "Elevation from Level"]}));
            let rows = t["rows"].as_array().unwrap();
            assert!(!rows.is_empty() && rows.iter().all(|r| *r == json!(["Level 2", 100.0])), "{cat}: {t}");
        }
    }

    #[test]
    fn everything_built_has_comments_and_a_mark_before_any_is_given() {
        let (mut s, wall) = tall();
        let w = window(&mut s, wall, 1000.0, json!({"sill": 900}));
        for cat in ["wall", "door", "window", "room", "floor", "component", "beam", "stair", "duct"] {
            assert!(schedule::fields(&s.model, cat).iter().any(|(n, _)| n == COMMENTS), "{cat}");
        }
        assert!(!s.model.parameters.contains_key(COMMENTS), "nothing is held for it");
        run(&mut s, "modify", json!({"ids": [wall, w], "params": {"Comments": "Keep"}}));
        assert_eq!((read(&s.model, wall, COMMENTS).as_deref(), read(&s.model, w, COMMENTS).as_deref()), (Some("Keep"), Some("Keep")));
        assert_eq!(s.model.library.guid(&Kind::Parameter, COMMENTS), Some(COMMENTS_GUID));
        // A window's Mark is its own, and a wall's is this.
        run(&mut s, "modify", json!({"id": wall, "params": {"Mark": "W-1"}}));
        run(&mut s, "modify", json!({"id": w, "mark": "7"}));
        assert_eq!((read(&s.model, wall, MARK).as_deref(), read(&s.model, w, MARK).as_deref()), (Some("W-1"), Some("7")));
        assert_eq!(schedule::fields(&s.model, "window").iter().filter(|(n, _)| n == MARK).count(), 1);
        // Renamed, the name every doc has still means it; a file keeps it.
        run(&mut s, "parameter", json!({"name": "Comments", "rename": "Notes"}));
        run(&mut s, "modify", json!({"id": w, "params": {"Comments": "Replace"}}));
        assert_eq!(read(&s.model, w, "Notes").as_deref(), Some("Replace"));
        let back = Model::read(&s.model.to_json().unwrap()).unwrap().0;
        assert_eq!(read(&back, w, "Notes").as_deref(), Some("Replace"));
        // One undo each: the first value and the parameter it made go together.
        let (mut s, wall) = tall();
        run(&mut s, "modify", json!({"id": wall, "params": {"Comments": "x"}}));
        run(&mut s, "undo", json!({}));
        assert!(!s.model.parameters.contains_key(COMMENTS) && read(&s.model, wall, COMMENTS).is_none());
    }

    #[test]
    fn a_schedule_of_many_kinds_has_marks_comments_and_heights() {
        let (mut s, wall) = tall();
        let door = id(&run(&mut s, "door", json!({"wall": wall, "offset": 2000, "mark": "D1"})));
        run(&mut s, "modify", json!({"id": wall, "params": {"Comments": "Check", "Mark": "W1"}}));
        run(&mut s, "modify", json!({"id": door, "params": {"Comments": "Fire rated"}}));
        let of = json!({"name": "All", "category": "multicategory", "categories": ["wall", "door"],
            "fields": ["Category", "Mark", "Comments", "Elevation from Level"], "sort": ["Mark"]});
        let rows = run(&mut s, "schedule", of.clone())["rows"].clone();
        assert_eq!(rows, json!([["door", "D1", "Fire rated", 0.0], ["wall", "W1", "Check", 0.0]]));
        // Called something else, they are read all the same.
        run(&mut s, "parameter", json!({"name": "Comments", "rename": "Notes"}));
        assert_eq!(run(&mut s, "schedule", of)["rows"], rows);
    }

    #[test]
    fn a_familys_own_comments_win_and_a_projects_own_parameter_is_the_one() {
        let mut s = Session::new();
        let form = json!([{"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "from": 0, "to": 800, "material": ""}]);
        let own = json!([{"name": "Comments", "kind": "text", "instance": true, "value": "From the family"}]);
        run(&mut s, "family", json!({"name": "Fan", "category": "generic", "parameters": own, "types": {"A": {}}, "forms": form}));
        run(&mut s, "family", json!({"name": "Pump", "category": "generic", "parameters": [], "types": {"A": {}}, "forms": form}));
        let fan = id(&run(&mut s, "component", json!({"family": "Fan", "at": [0, 0]})));
        let pump = id(&run(&mut s, "component", json!({"family": "Pump", "at": [2000, 0]})));
        run(&mut s, "modify", json!({"id": pump, "params": {"Comments": "Loud"}}));
        assert_eq!(read(&s.model, fan, COMMENTS).as_deref(), Some("From the family"), "an empty one of the project's hides nothing");
        run(&mut s, "modify", json!({"ids": [fan, pump], "params": {"Comments": "Both"}}));
        assert_eq!((read(&s.model, fan, COMMENTS).as_deref(), read(&s.model, pump, COMMENTS).as_deref()), (Some("Both"), Some("Both")));
        // One a project made for walls is what walls have, and the others' from then on.
        let (mut s, wall) = tall();
        run(&mut s, "parameter", json!({"name": "Comments", "kind": "text", "categories": ["wall"]}));
        let guid = s.model.library.guid(&Kind::Parameter, COMMENTS);
        let w = window(&mut s, wall, 1000.0, json!({"sill": 900}));
        run(&mut s, "modify", json!({"ids": [wall, w], "params": {"Comments": "x"}}));
        assert_eq!(read(&s.model, w, COMMENTS).as_deref(), Some("x"));
        assert_eq!(s.model.library.guid(&Kind::Parameter, COMMENTS), guid);
        // One of another kind is not taken over.
        let (mut s, wall) = tall();
        run(&mut s, "parameter", json!({"name": "Comments", "kind": "number", "categories": ["wall"]}));
        let w = window(&mut s, wall, 1000.0, json!({"sill": 900}));
        assert!(!schedule::fields(&s.model, "window").iter().any(|(n, _)| n == COMMENTS));
        assert!(s.execute("modify", &json!({"id": w, "params": {"Comments": "x"}})).is_err());
    }

    #[test]
    fn hostile_levels_and_comments_are_refused_and_change_nothing() {
        let (mut s, wall) = tall();
        let w = window(&mut s, wall, 1000.0, json!({"sill": 900}));
        let before = s.model.to_json().unwrap();
        for p in [
            json!({"id": w, "level": wall}),
            json!({"id": w, "level": 999}),
            json!({"id": w, "level": "Nowhere"}),
            json!({"id": w, "params": {"Comments": 5}}),
            json!({"id": w, "params": {"Comments": "x".repeat(1_000_000)}}),
            json!({"id": wall, "params": {"Comments": ["x"]}}),
        ] {
            assert!(s.execute("modify", &p).is_err(), "{}", &p.to_string()[..60.min(p.to_string().len())]);
            assert_eq!(s.model.to_json().unwrap(), before);
        }
        assert!(s.execute("level", &json!({"elevation": 5000, "building_story": "maybe"})).is_err());
    }
}
