//! The parameters every project has from the start: which categories have which, that they cost nothing until one is given, and
//! that a ready-made schedule reads the same ones.

#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::library::Kind;
    use bimcraft_core::model::{Model, PARAMETER_CATEGORIES, Scope};
    use bimcraft_core::{parameters, schedule, type_mark};
    use serde_json::{Value, json};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    fn id(v: &Value) -> u64 {
        v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
    }

    fn has(m: &Model, cat: &str, name: &str) -> bool {
        schedule::fields(m, cat).iter().filter(|(n, _)| n == name).count() == 1
    }

    /// A wall with a door in it.
    fn house() -> (Session, u64, u64) {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "wall", "name": "Party", "thickness": 250}));
        let wall = id(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Party"})));
        let door = id(&run(&mut s, "door", json!({"wall": wall, "offset": 5000})));
        (s, wall, door)
    }

    #[test]
    fn each_category_has_the_parameters_that_say_something_of_it() {
        let m = &Session::new().model;
        let typed = ["Type Mark", "Type Comments", "Description"];
        let bought = ["Manufacturer", "Model", "URL"];
        for cat in ["wall", "floor", "door", "window", "component", "pipe", "railing", "curb", "soffit", "truss", "irrigationpipe"] {
            assert!(typed.iter().chain(&bought).all(|n| has(m, cat, n)), "{cat}");
        }
        // What is poured or dug on site has no maker.
        for cat in ["footing", "stripfooting"] {
            assert!(typed.iter().all(|n| has(m, cat, n)) && !bought.iter().any(|n| has(m, cat, n)), "{cat}");
        }
        // Rated for fire as IFC has it (`FireRating` of each common set), for sound what parts two rooms.
        for cat in ["wall", "floor", "ceiling", "roof", "door", "window", "column", "structuralcolumn", "beam", "component"] {
            assert!(has(m, cat, "Fire Rating"), "{cat}");
        }
        for cat in ["footing", "railing", "pipe", "duct", "toposolid", "room", "stair"] {
            assert!(!has(m, cat, "Fire Rating"), "{cat}");
        }
        assert!(has(m, "wall", "Acoustic Rating") && has(m, "door", "Acoustic Rating") && !has(m, "beam", "Acoustic Rating"));
        for name in ["Frame Type", "Door Finish", "Hardware Set"] {
            assert!(has(m, "door", name) && !has(m, "wall", name), "{name}");
        }
        for name in ["Department", "Occupancy", "Occupant", "Floor Finish", "Base Finish", "Wall Finish", "Ceiling Finish"] {
            assert!(has(m, "room", name) && !has(m, "floor", name), "{name}");
        }
        for cat in ["wall", "soffit", "irrigationpipe", "hardscape", "stair", "mass"] {
            assert!(has(m, cat, "Mark") && has(m, cat, "Comments"), "{cat}");
        }
        assert!(m.parameters.is_empty(), "a new project holds nothing for them");
    }

    #[test]
    fn every_one_can_be_made_for_all_its_categories() {
        let mut guids = std::collections::BTreeSet::new();
        for g in &type_mark::ALL {
            assert!(guids.insert(g.guid), "{} has another's GUID", g.name);
            for cat in g.categories {
                assert!(PARAMETER_CATEGORIES.contains(cat), "{}: {cat}", g.name);
                assert!(!schedule::own_field(cat, g.name), "{cat}s have a {} of their own", g.name);
                assert!(g.scope == Scope::Instance || !parameters::typeless(cat, false), "{}: {cat} has no types", g.name);
            }
        }
        // Given all at once: every type parameter to a wall's type, a door's and a component's, every other to a room and a door.
        let (mut s, wall, door) = house();
        run(&mut s, "wall", json!({"points": [[8000, 0], [8000, 5000], [0, 5000], [0, 0]]}));
        let room = id(&run(&mut s, "room", json!({"point": [4000, 2500], "name": "Office"})));
        let ty = |s: &Session, id: u64| schedule::field_text(&s.model, id, "Type").unwrap();
        for (cat, e) in [("wall", wall), ("door", door)] {
            let of = type_mark::ALL.iter().filter(|g| g.scope == Scope::Type && g.categories.contains(&cat));
            let values: serde_json::Map<String, Value> = of.map(|g| (g.name.to_string(), json!(format!("{cat} {}", g.name)))).collect();
            let name = ty(&s, e);
            run(&mut s, "type_parameter", json!({"category": cat, "type": name, "values": values.clone()}));
            for name in values.keys() {
                assert_eq!(schedule::field_text(&s.model, e, name).as_deref(), Some(format!("{cat} {name}").as_str()));
            }
        }
        for (cat, e) in [("room", room), ("door", door)] {
            let of = type_mark::ALL.iter().filter(|g| g.scope == Scope::Instance && g.categories.contains(&cat));
            let params: serde_json::Map<String, Value> = of.map(|g| (g.name.to_string(), json!(g.name))).collect();
            run(&mut s, "modify", json!({"id": e, "params": params.clone()}));
            for name in params.keys() {
                assert_eq!(schedule::field_text(&s.model, e, name).as_deref(), Some(name.as_str()));
            }
        }
        assert!(s.model.check().is_ok());
        let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        for g in &type_mark::ALL {
            assert_eq!(back.library.guid(&Kind::Parameter, g.name), s.model.library.guid(&Kind::Parameter, g.name));
        }
    }

    #[test]
    fn a_soffits_and_a_downspouts_type_take_a_value() {
        for cat in ["soffit", "downspout", "truss", "irrigationpipe"] {
            let mut s = Session::new();
            let name = s.model.type_names(cat).first().map(ToString::to_string).unwrap_or_else(|| panic!("no {cat} types"));
            let r = run(&mut s, "type_parameter", json!({"category": cat, "type": name, "values": {"Type Mark": "T1"}}));
            assert_eq!(r["values"]["Type Mark"], "T1", "{cat}");
        }
    }

    #[test]
    fn a_fire_rating_is_the_types_and_a_door_schedule_reads_it() {
        let (mut s, wall, door) = house();
        run(&mut s, "type_parameter", json!({"category": "wall", "type": "Party", "values": {"Fire Rating": "EI 60"}}));
        let t = run(&mut s, "schedule", json!({"template": "door_schedule"}));
        assert_eq!(t["parameters_added"], json!(["Hardware Set"]), "the rating is there already");
        let name = schedule::field_text(&s.model, door, "Type").unwrap();
        run(&mut s, "type_parameter", json!({"category": "door", "type": name, "values": {"Fire Rating": "EI 30"}}));
        let read = |s: &Session, e: u64| schedule::field_text(&s.model, e, "Fire Rating");
        assert_eq!((read(&s, wall).as_deref(), read(&s, door).as_deref()), (Some("EI 60"), Some("EI 30")));
        // Given to an element it is refused, saying where it goes; before any is given too.
        for s in [&mut s, &mut house().0] {
            let e = s.execute("modify", &json!({"id": door, "params": {"Fire Rating": "EI 90"}})).unwrap_err();
            assert!(e.to_string().contains("type_parameter"), "{e}");
        }
        // Whoever rates each door makes it the elements' own, and every value goes along.
        run(&mut s, "parameter", json!({"name": "Fire Rating", "scope": "instance"}));
        run(&mut s, "modify", json!({"id": door, "params": {"Fire Rating": "EI 90"}}));
        assert_eq!((read(&s, wall).as_deref(), read(&s, door).as_deref()), (Some("EI 60"), Some("EI 90")));
    }

    #[test]
    fn a_project_that_rated_each_door_before_keeps_it() {
        let (mut s, wall, door) = house();
        run(&mut s, "parameter", json!({"name": "Fire Rating", "kind": "text", "categories": ["door"]}));
        run(&mut s, "modify", json!({"id": door, "params": {"Fire Rating": "20 MIN"}}));
        let t = run(&mut s, "schedule", json!({"template": "door_schedule"}));
        assert_eq!(t["parameters_added"], json!(["Hardware Set"]));
        assert_eq!(schedule::field_text(&s.model, door, "Fire Rating").as_deref(), Some("20 MIN"));
        assert_eq!(s.model.parameters["Fire Rating"].scope, Scope::Instance);
        assert!(!has(&s.model, "wall", "Fire Rating"), "walls have none until it is said to be for them");
        let _ = wall;
    }

    #[test]
    fn a_schedule_of_many_kinds_lists_what_types_say() {
        let (mut s, _, door) = house();
        run(&mut s, "type_parameter", json!({"category": "wall", "type": "Party", "values": {"Type Mark": "W1", "Description": "Brick"}}));
        let name = schedule::field_text(&s.model, door, "Type").unwrap();
        let values = json!({"Manufacturer": "Acme", "Model": "D-9", "Fire Rating": "EI 30"});
        run(&mut s, "type_parameter", json!({"category": "door", "type": name, "values": values}));
        let fields = json!(["Category", "Type Mark", "Description", "Manufacturer", "Model", "Fire Rating"]);
        let of =
            json!({"name": "All", "category": "multicategory", "categories": ["wall", "door"], "fields": fields, "sort": ["Category"]});
        let rows = run(&mut s, "schedule", of)["rows"].clone();
        assert_eq!(rows, json!([["door", null, null, "Acme", "D-9", "EI 30"], ["wall", "W1", "Brick", null, null, null]]));
    }

    #[test]
    fn a_schedule_that_names_one_before_it_has_a_value_opens_again() {
        let (mut s, ..) = house();
        run(&mut s, "schedule", json!({"name": "Rated", "category": "wall", "fields": ["Type", "Fire Rating", "Manufacturer"]}));
        assert!(s.model.parameters.is_empty());
        let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
        assert!(left_out.is_empty() && back.check().is_ok(), "{left_out:?}");
    }

    #[test]
    fn a_familys_own_maker_is_its_components() {
        let mut s = Session::new();
        let form = json!([{"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "from": 0, "to": 800, "material": ""}]);
        let own = json!([{"name": "Manufacturer", "kind": "text", "value": ""}]);
        run(
            &mut s,
            "family",
            json!({"name": "Fan", "category": "generic", "parameters": own, "types": {"A": {"Manufacturer": "Acme"}}, "forms": form}),
        );
        run(&mut s, "family", json!({"name": "Pump", "category": "generic", "parameters": [], "types": {"A": {}}, "forms": form}));
        let fan = id(&run(&mut s, "component", json!({"family": "Fan", "at": [0, 0]})));
        let pump = id(&run(&mut s, "component", json!({"family": "Pump", "at": [2000, 0]})));
        run(&mut s, "type_parameter", json!({"family": "Pump", "type": "A", "values": {"Manufacturer": "Flow"}}));
        let read = |e: u64| schedule::field_text(&s.model, e, "Manufacturer");
        assert_eq!((read(fan).as_deref(), read(pump).as_deref()), (Some("Acme"), Some("Flow")));
    }
}
