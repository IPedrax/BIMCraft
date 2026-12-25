//! Planting areas and the planting schedule driven through commands: an area's plants worked out from its seed, its
//! mix held to its shares, its plants made components once, and the Plant List counting both
//! ([planting](../../../docs/areas/planting.md#planting-areas)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};
use crate::site::planting::{Bed, counts, places, plants};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    let before = serde_json::to_value(&*s.model).unwrap();
    let e = match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} was taken: {v}"),
        Err(e) => e,
    };
    assert_eq!(serde_json::to_value(&*s.model).unwrap(), before, "{id} {p} refused, but the project changed");
    e
}

/// A new project with a type of the plant family for each of perennials, grasses and groundcover.
fn garden() -> Session {
    let mut s = Session::new();
    for habit in ["perennial", "grass", "groundcover"] {
        run(&mut s, "plant", json!({"habit": habit}));
    }
    s
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}")) as Id
}

fn area(s: &Session, id: Id) -> &crate::model::PlantingArea {
    match s.model.elements.get(id) {
        Some(Element::PlantingArea(a)) => a,
        _ => panic!("{id} is no planting area"),
    }
}

/// The plants of a planting area or a hedge, each as the component it would be.
fn planted(s: &Session, id: Id) -> Vec<crate::model::Component> {
    plants(&s.model, &s.model.elements.get(id).and_then(Bed::of).unwrap())
}

/// A bed 10 m by 6 m of perennials and grasses, three to one, four a m².
fn bed(s: &mut Session) -> Id {
    id_of(&run(
        s,
        "planting_area",
        json!({"boundary": [[0, 0], [10000, 0], [10000, 6000], [0, 6000]], "density": 4, "seed": 7,
               "mix": [{"family": "Plant", "type": "Perennial", "share": 75}, {"family": "Plant", "type": "Grass", "share": 25}]}),
    ))
}

#[test]
fn a_planting_area_derives_the_same_positions_from_its_seed() {
    let mut s = garden();
    let id = bed(&mut s);
    let told = crate::commands::element_json(&s.model, id);
    assert_eq!(
        (told["count"].as_u64(), told["area_m2"].as_f64(), told["spacing"].as_f64()),
        (Some(240), Some(60.0), Some(500.0)),
        "{told}"
    );
    let first = places(area(&s, id)).to_vec();
    assert_eq!(first.len(), 240);
    // Every one in the area and in from its edge by half the least distance between two, no two nearer than that.
    assert!(first.iter().all(|p| (175.0..=9825.0).contains(&p.at.0) && (175.0..=5825.0).contains(&p.at.1)), "a plant on the edge");
    let near = first
        .iter()
        .enumerate()
        .filter(|(i, p)| first.iter().skip(i + 1).any(|o| (o.at.0 - p.at.0).hypot(o.at.1 - p.at.1) < 350.0 - 1e-6))
        .count();
    // Random places come close to filling it: the rare plant with no room left takes the roomiest place there is.
    assert!(near <= first.len() / 100, "{near} plants nearer another than 350 mm");
    // The same from a project saved and opened again, and after another area is made beside it.
    let text = serde_json::to_string(&*s.model).unwrap();
    let mut again = Session::new();
    *again.model_mut() = crate::model::Model::read(&text).unwrap().0;
    assert_eq!(places(area(&again, id)).to_vec(), first);
    run(
        &mut s,
        "planting_area",
        json!({"boundary": [[20000, 0], [25000, 0], [25000, 5000]], "plant": {"family": "Plant", "type": "Generic Shrub"}, "spacing": 1500}),
    );
    assert_eq!(places(area(&s, id)).to_vec(), first);
    // Another seed, other places; the seed back, the first again.
    run(&mut s, "planting_area", json!({"id": id, "seed": 8}));
    assert_ne!(places(area(&s, id)).to_vec(), first);
    run(&mut s, "planting_area", json!({"id": id, "seed": 7}));
    assert_eq!(places(area(&s, id)).to_vec(), first);
    // Asked for, the command tells where each stands.
    let all = run(&mut s, "planting_area", json!({"id": id, "places": true}));
    assert_eq!(all["places"].as_array().map(Vec::len), Some(240));
    // Moved, its plants go with it: the same places, shifted.
    run(&mut s, "move", json!({"ids": [id], "by": [1000, 500]}));
    let moved = places(area(&s, id)).to_vec();
    assert_eq!(moved.len(), 240);
    assert!(moved.iter().all(|p| p.at.0 >= 1175.0 && p.at.1 >= 675.0));
}

#[test]
fn the_mix_shares_hold_to_within_one_plant() {
    let mut s = garden();
    for (density, shares) in
        [(4.0, vec![75.0, 25.0]), (0.37, vec![33.34, 33.33, 33.33]), (9.3, vec![50.0, 30.0, 15.0, 5.0]), (0.05, vec![60.0, 40.0])]
    {
        let types = ["Perennial", "Grass", "Generic Shrub", "Groundcover"];
        let mix: Vec<Value> = shares.iter().zip(types).map(|(share, t)| json!({"family": "Plant", "type": t, "share": share})).collect();
        let id = id_of(&run(
            &mut s,
            "planting_area",
            json!({"boundary": [[0, 0], [9000, 0], [9000, 7000], [3000, 9000], [0, 7000]], "density": density, "mix": mix}),
        ));
        let a = area(&s, id);
        let (n, by) = (crate::site::planting::count(a), counts(a));
        assert_eq!(by.iter().sum::<usize>(), n);
        for (share, got) in shares.iter().zip(&by) {
            assert!((*got as f64 - n as f64 * share / 100.0).abs() <= 1.0, "{density}: {got} of {n} at {share} %");
        }
        // And the places are dealt as counted.
        let dealt = places(a);
        for (i, want) in by.iter().enumerate() {
            assert_eq!(dealt.iter().filter(|p| p.of == i).count(), *want);
        }
    }
    // Shares left out split what the others leave.
    let id = id_of(&run(
        &mut s,
        "planting_area",
        json!({"boundary": [[0, 20000], [4000, 20000], [4000, 24000], [0, 24000]], "density": 1,
               "mix": [{"family": "Plant", "type": "Generic Shrub", "share": 50}, {"family": "Plant", "type": "Grass"}, {"family": "Plant", "type": "Perennial"}]}),
    ));
    assert_eq!(area(&s, id).mix.iter().map(|x| x.share).collect::<Vec<_>>(), vec![50.0, 25.0, 25.0]);
}

#[test]
fn a_planting_area_is_checked_and_says_what_to_fix() {
    let mut s = garden();
    let ring = json!([[0, 0], [10000, 0], [10000, 10000], [0, 10000]]);
    let no = |s: &mut Session, extra: Value| {
        let mut p = json!({"boundary": ring, "plant": {"family": "Plant", "type": "Generic Shrub"}, "density": 1});
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        refused(s, "planting_area", p)
    };
    assert!(
        no(&mut s, json!({"plant": null, "mix": [{"family": "Plant", "type": "Generic Shrub", "share": 60}, {"family": "Plant", "type": "Grass", "share": 30}]}))
            .contains("add up to 90 %, not 100")
    );
    assert!(no(&mut s, json!({"density": 0.001})).contains("0.01 to 100 plants a m²"));
    assert!(no(&mut s, json!({"density": 250})).contains("0.01 to 100 plants a m²"));
    assert!(no(&mut s, json!({"density": 2, "spacing": 500})).contains("not both"));
    assert!(no(&mut s, json!({"plant": "Table"})).contains("no planting family"));
    assert!(no(&mut s, json!({"plant": {"family": "Plant", "type": "Nope"}})).contains("has no type"));
    assert!(
        no(
            &mut s,
            json!({"plant": null, "mix": [{"family": "Plant", "type": "Generic Shrub"}, {"family": "Plant", "type": "Generic Shrub"}]})
        )
        .contains("in its mix twice")
    );
    assert!(!no(&mut s, json!({"boundary": [[0, 0], [10000, 0]]})).is_empty(), "two points bound nothing");
    // More than an area holds: refused with the count and what to do.
    let e = refused(
        &mut s,
        "planting_area",
        json!({"name": "Meadow", "boundary": [[0, 0], [100000, 0], [100000, 100000], [0, 100000]], "plant": {"family": "Plant", "type": "Grass"}, "density": 9}),
    );
    assert!(e.contains("planting area `Meadow` would hold 90000 plants: lower its density or split it"), "{e}");
    // A type of its mix cannot be deleted under it, and a renamed one is followed.
    let id = id_of(&run(
        &mut s,
        "planting_area",
        json!({"boundary": ring, "plant": {"family": "Plant", "type": "Generic Shrub"}, "density": 1}),
    ));
    run(&mut s, "rename_type", json!({"family": "Plant", "type": "Generic Shrub", "name": "Box"}));
    assert_eq!(area(&s, id).mix[0].type_name, "Box");
}

#[test]
fn bake_turns_positions_into_components_once() {
    let mut s = garden();
    let id = bed(&mut s);
    let stood: Vec<(i64, i64)> = places(area(&s, id)).iter().map(|p| (p.at.0.round() as i64, p.at.1.round() as i64)).collect();
    let by = counts(area(&s, id));
    let baked = run(&mut s, "planting_area", json!({"id": id, "bake": true}));
    assert_eq!((baked["count"].as_u64(), baked["baked"].as_bool()), (Some(240), Some(true)), "{baked}");
    assert_eq!(baked["group_name"].as_str(), Some("Planting – Perennial"));
    // The area is gone, and each plant is a component where it stood, of the type it was.
    assert!(s.model.elements.get(id).is_none());
    let made: Vec<&crate::model::Component> =
        s.model.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c) } else { None }).collect();
    assert_eq!(made.len(), 240);
    let mut at: Vec<(i64, i64)> = made.iter().map(|c| (c.at.0.round() as i64, c.at.1.round() as i64)).collect();
    let mut want = stood.clone();
    at.sort();
    want.sort();
    assert_eq!(at, want);
    assert_eq!(made.iter().filter(|c| c.type_name == "Perennial").count(), by[0]);
    assert_eq!(made.iter().filter(|c| c.type_name == "Grass").count(), by[1]);
    // Once: there is no area left to bake again, and one undo brings it back with no component.
    assert!(refused(&mut s, "planting_area", json!({"id": id, "bake": true})).contains("planting_area"));
    run(&mut s, "undo", json!({}));
    assert!(matches!(s.model.elements.get(id), Some(Element::PlantingArea(_))));
    assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::Component(_))).count(), 0);
}

#[test]
fn the_plant_list_schedule_counts_area_plants_too() {
    let mut s = garden();
    let l = crate::plants::library().unwrap();
    let grass = l
        .entries
        .iter()
        .find(|e| e.habit == "grass" && e.water_mm_week.is_some())
        .or_else(|| l.entries.iter().find(|e| e.habit == "grass"))
        .unwrap();
    let tree = l.entries.iter().find(|e| e.habit == "tree_round").unwrap();
    let g = run(&mut s, "plant", json!({"plant": grass.botanical}));
    let t = run(&mut s, "plant", json!({"plant": tree.botanical}));
    // Three trees placed, one of them young; and a bed of the grass with a perennial of no database.
    for (x, age) in [(0, 0), (9000, 0), (18000, 5)] {
        run(&mut s, "component", json!({"family": t["family"], "type": t["type"], "at": [x, 20000], "age": age}));
    }
    run(
        &mut s,
        "planting_area",
        json!({"boundary": [[0, 0], [10000, 0], [10000, 5000], [0, 5000]], "density": 2,
               "mix": [{"family": g["family"], "type": g["type"], "share": 80}, {"family": "Plant", "type": "Perennial", "share": 20}]}),
    );
    let list = run(&mut s, "schedule", json!({"template": "plant_list"}));
    assert_eq!(list["name"].as_str(), Some("Plant List"), "{list}");
    let columns: Vec<&str> =
        list["columns"].as_array().unwrap().iter().map(|c| c.as_str().or_else(|| c["name"].as_str()).unwrap()).collect();
    assert_eq!(columns, vec!["Botanical Name", "Common Name", "Habit", "Mature Height", "Count"]);
    let rows = list["rows"].as_array().unwrap();
    let count_of = |name: &str| -> Option<f64> {
        rows.iter().find(|r| r[0].as_str().unwrap_or_default() == name).and_then(|r| r[4].as_f64().or_else(|| r[4].as_str()?.parse().ok()))
    };
    assert_eq!(count_of(&tree.botanical), Some(3.0), "{rows:?}");
    assert_eq!(count_of(&grass.botanical), Some(80.0), "{rows:?}");
    // The perennial of no plant has no botanical name: a row of its own, with its twenty.
    assert_eq!(count_of(""), Some(20.0), "{rows:?}");
    // A planting schedule has the plant's values and each plant's own.
    let all = run(
        &mut s,
        "schedule",
        json!({"name": "Planting", "category": "planting", "fields": ["Botanical Name", "Type", "Count", "Age", "Shown Height", "Mature Height", "Area", "Share", "Growth Rate"]}),
    );
    let rows = all["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 5, "three trees and the bed's two plants: {rows:?}");
    let available: Vec<&str> = all["available"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for (_, name, _) in crate::plants::params::PARAMS.iter().filter(|(_, n, _)| !matches!(*n, "Plant" | "Family")) {
        assert!(available.contains(name), "a planting schedule has no `{name}`");
    }
    assert!(available.contains(&"Plant Family") && available.contains(&"Water Need Total"));
}

#[test]
fn a_planting_area_is_drawn_in_plan_and_in_3d_and_hidden_with_planting() {
    let mut s = garden();
    let id = bed(&mut s);
    let view = crate::render::View { scale: 0.05, cx: 5000.0, cy: 3000.0, width: 900, height: 600, angle: 0.0 };
    let lines = |s: &Session| -> usize {
        let d = crate::render::draw(&s.model, 100000, view);
        d.prims.iter().enumerate().filter(|(i, _)| d.owners.get(*i) == Some(&Some(id))).count()
    };
    // Its edge and each plant's symbol: at coarse a circle and a cross each.
    run(&mut s, "detail", json!({"view": 100000, "detail": "coarse"}));
    assert!(lines(&s) >= 240 * 3, "{} primitives", lines(&s));
    // With planting hidden, nothing of it.
    run(&mut s, "graphics", json!({"view": "Level 1", "categories": {"planting": {"hidden": true}}}));
    assert_eq!(lines(&s), 0);
    // The 3D view has it, each plant a copy of its type's shape.
    let scene = crate::view3d::Scene::new(&s.model);
    assert!(scene.ids().any(|o| o == id));
    // On a toposolid, its plants stand on the ground.
    let mut s = garden();
    let ground = id_of(&run(
        &mut s,
        "toposolid",
        json!({"boundary": [[0, 0], [20000, 0], [20000, 20000], [0, 20000]], "points": [[0, 0, 0], [20000, 0, 2000], [20000, 20000, 2000], [0, 20000, 0]]}),
    ));
    let id = id_of(&run(
        &mut s,
        "planting_area",
        json!({"boundary": [[2000, 2000], [18000, 2000], [18000, 18000], [2000, 18000]], "plant": {"family": "Plant", "type": "Generic Shrub"}, "density": 0.1, "host": ground}),
    ));
    let plants = planted(&s, id);
    assert_eq!(plants.len(), 26);
    for c in &plants {
        assert!((c.offset - c.at.0 / 10.0).abs() < 1.0, "a shrub at x {} stands {} high", c.at.0, c.offset);
    }
}

/// A bed of trees of two ages and one of a height, a year and a half's difference to see.
fn aged(s: &mut Session) -> Id {
    id_of(&run(
        s,
        "planting_area",
        json!({"boundary": [[0, 0], [40000, 0], [40000, 40000], [0, 40000]], "density": 0.02, "seed": 3, "age": 10,
               "mix": [{"family": "Plant", "type": "Generic Tree", "share": 50},
                       {"family": "Plant", "type": "Generic Tree", "share": 25, "age": 3},
                       {"family": "Plant", "type": "Generic Tree", "share": 25, "planted_height": 2500}]}),
    ))
}

#[test]
fn an_areas_plants_have_the_ages_its_mix_says() {
    let mut s = garden();
    let id = aged(&mut s);
    // The area's age is each plant's that says none, and one type may stand at several ages.
    let mix = &area(&s, id).mix;
    assert_eq!(
        mix.iter().map(|x| (x.age, x.planted_height)).collect::<Vec<_>>(),
        [(Some(10.0), None), (Some(3.0), None), (None, Some(2500.0))]
    );
    let heights = |s: &Session, id: Id| -> Vec<f64> {
        let mut all: Vec<f64> = planted(s, id)
            .iter()
            .map(|c| crate::plants::generic::shown(&s.model, &s.model.families[&c.family], c).unwrap().height)
            .collect();
        all.sort_by(f64::total_cmp);
        all.dedup();
        all
    };
    let seen = heights(&s, id);
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert!(seen.contains(&2500.0) && seen.iter().all(|h| *h < 10_000.0), "{seen:?}");
    // The schedule has a row for each, at the height it is shown.
    let all = run(&mut s, "schedule", json!({"name": "P", "category": "planting", "fields": ["Age", "Shown Height", "Count"]}));
    assert_eq!(all["rows"].as_array().unwrap().len(), 3, "{all}");
    // Baked, each plant keeps its own.
    let was = planted(&s, id).len();
    run(&mut s, "planting_area", json!({"id": id, "bake": true}));
    let aged: Vec<f64> = s
        .model
        .elements
        .values()
        .filter_map(|e| if let Element::Component(c) = e { c.params.get("Age").and_then(Value::as_f64) } else { None })
        .collect();
    assert_eq!((was, aged.iter().filter(|a| **a == 10.0).count(), aged.iter().filter(|a| **a == 3.0).count()), (32, 16, 8));
    // An area that exists takes an age for all of it, and null says none again.
    run(&mut s, "undo", json!({}));
    run(&mut s, "planting_area", json!({"id": id, "mix": [{"family": "Plant", "type": "Generic Tree"}]}));
    run(&mut s, "planting_area", json!({"id": id, "age": 5}));
    assert_eq!(area(&s, id).mix[0].age, Some(5.0));
    run(&mut s, "planting_area", json!({"id": id, "age": null}));
    assert_eq!(area(&s, id).mix[0].age, None);
    // Twice alike, an age over any plant's, or an age and a height together: refused.
    let no = |s: &mut Session, mix: Value| refused(s, "planting_area", json!({"id": id, "mix": mix}));
    let tree = |age: Value| json!({"family": "Plant", "type": "Generic Tree", "age": age});
    assert!(no(&mut s, json!([tree(json!(4)), tree(json!(4))])).contains("in its mix twice"));
    assert!(no(&mut s, json!([tree(json!(1e9))])).contains("Age"));
    assert!(no(&mut s, json!([tree(json!("old"))])).contains("age"));
}

#[test]
fn a_planting_area_goes_to_ifc_with_each_of_its_plants() {
    let mut s = garden();
    let oak = run(&mut s, "plant", json!({"plant": "Acer saccharum"}));
    let id = id_of(&run(
        &mut s,
        "planting_area",
        json!({"name": "East grove", "boundary": [[0, 0], [40000, 0], [40000, 20000], [0, 20000]], "density": 0.02, "seed": 3,
               "mix": [{"family": oak["family"], "type": oak["type"], "share": 50, "age": 20}, {"family": "Plant", "type": "Generic Shrub", "share": 50}]}),
    ));
    let write = |s: &mut Session, schema: &str| -> String {
        let path = std::env::temp_dir().join(format!("bimcraft-area-{schema}-{}.ifc", std::process::id()));
        run(s, "export", json!({"format": "ifc", "path": path, "schema": schema}));
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        text
    };
    let text = write(&mut s, "ifc4");
    let lines = |key: &str| text.lines().filter(|l| l.contains(key)).collect::<Vec<_>>();
    let geographic = lines("IFCGEOGRAPHICELEMENT(");
    let plants: Vec<&&str> = geographic.iter().filter(|l| l.contains("'Planting'")).collect();
    assert_eq!(plants.len(), 16, "each plant is an element");
    let whole: Vec<&&str> = geographic.iter().filter(|l| l.contains("'PlantingArea'")).collect();
    assert_eq!(whole.len(), 1);
    // The area is itself, by its GUID and name; its plants are its parts.
    assert!(whole[0].contains(&format!("'{}'", crate::ifc::compress(s.model.guid(id).as_u128()))) && whole[0].contains("'East grove'"));
    let number = whole[0].split('=').next().unwrap().trim();
    let parts = lines("IFCRELAGGREGATES(").into_iter().find(|l| l.contains(&format!(",{number},("))).expect("its parts");
    assert_eq!(parts.rsplit('(').next().unwrap().matches('#').count(), 16);
    // Each shape is written once and placed, each plant with a GlobalId of its own, the same in the next export.
    assert_eq!(lines("IFCREPRESENTATIONMAP(").len(), 2, "one shape a type");
    assert_eq!(lines("IFCMAPPEDITEM(").len(), 16);
    let ids = |t: &str| -> Vec<String> {
        t.lines().filter(|l| l.contains("IFCGEOGRAPHICELEMENT(")).map(|l| l.split('\'').nth(1).unwrap().to_string()).collect()
    };
    let own: std::collections::BTreeSet<String> = ids(&text).into_iter().collect();
    assert_eq!(own.len(), 17);
    assert_eq!(ids(&write(&mut s, "ifc4")), ids(&text));
    // One plant's parameters, said of all of its kind at once.
    assert!(text.contains("'BotanicalName',$,IFCTEXT('Acer saccharum')") || text.contains("'Acer saccharum'"));
    let set = lines("'BIMCraft_Planting'").into_iter().next().expect("the plants' own set").split('=').next().unwrap().trim().to_string();
    let told = lines("IFCRELDEFINESBYPROPERTIES(").into_iter().find(|l| l.ends_with(&format!("{set});"))).expect("said of them");
    assert_eq!(told.matches('#').count(), 1 + 8 + 1, "the relation, the eight maples and their set: {told}");
    let areas = lines("'BIMCraft_PlantingArea'");
    assert_eq!(areas.len(), 1);
    // The other schemas have it too: IFC2x3 as proxies.
    assert_eq!(write(&mut s, "ifc4x3").lines().filter(|l| l.contains("IFCMAPPEDITEM(")).count(), 16);
    assert_eq!(write(&mut s, "ifc2x3").lines().filter(|l| l.contains("IFCMAPPEDITEM(")).count(), 16);
}

#[test]
fn a_views_season_colours_what_blooms_in_its_month() {
    let mut s = garden();
    let tree = crate::plants::library()
        .unwrap()
        .entries
        .iter()
        .find(|e| {
            e.habit.starts_with("tree")
                && e.flower_color.is_some()
                && e.foliage_color != e.flower_color
                && e.bloom.as_ref().is_some_and(|b| b.len() < 6)
        })
        .unwrap()
        .clone();
    let (yes, no) = {
        let b = tree.bloom.as_ref().unwrap();
        (b[0], (1..=12u8).find(|m| !b.contains(m)).unwrap())
    };
    let made = run(&mut s, "plant", json!({"plant": tree.botanical}));
    let own = id_of(&run(&mut s, "component", json!({"family": made["family"], "type": made["type"], "at": [0, 0]})));
    let bed = id_of(&run(
        &mut s,
        "planting_area",
        json!({"boundary": [[50000, 0], [90000, 0], [90000, 40000], [50000, 40000]], "density": 0.01,
               "mix": [{"family": "Plant", "type": "Generic Tree"}, {"family": made["family"], "type": made["type"]}]}),
    ));
    let flower = crate::site::season::rgb(tree.flower_color.as_deref().unwrap()).unwrap();
    let leaf = {
        let f = &s.model.families[made["family"].as_str().unwrap()];
        s.model.materials[crate::plants::generic::foliage(f, made["type"].as_str().unwrap()).unwrap()].color
    };
    let canopy = crate::site::season::tint(crate::render::Rgb(leaf[0], leaf[1], leaf[2]), flower);
    // How many triangles of each element the 3D view shades as a canopy in flower.
    let blooming = |s: &Session, id: Id| -> (usize, usize) {
        let scene = crate::view3d::Scene::new(&s.model);
        let look = crate::graphics::Look::of_3d(&s.model);
        let of = scene.shaded_of(id, &look);
        (of.iter().filter(|c| **c == canopy).count(), of.len())
    };
    assert_eq!((blooming(&s, own).0, blooming(&s, bed).0), (0, 0), "no season, no bloom");
    run(&mut s, "graphics", json!({"view": "{3D}", "season": yes}));
    let ((a, of_a), (b, of_b)) = (blooming(&s, own), blooming(&s, bed));
    assert!(a > 0 && a < of_a, "its canopy blooms and its trunk does not: {a} of {of_a}");
    assert!(b > 0 && b < of_b / 2 + of_a, "the bed's trees of its kind bloom and the others do not: {b} of {of_b}");
    run(&mut s, "graphics", json!({"view": "{3D}", "season": no}));
    assert_eq!((blooming(&s, own).0, blooming(&s, bed).0), (0, 0), "out of its months");
    // A plan's symbols take it, and a view that says nothing keeps its own.
    let view = crate::render::View { scale: 0.02, cx: 45000.0, cy: 20000.0, width: 1900, height: 900, angle: 0.0 };
    let filled = |s: &Session| {
        let d = crate::render::draw(&s.model, 100000, view);
        d.prims
            .iter()
            .filter(|p| matches!(p, crate::render::Prim::Fill { color, .. } if *color == crate::site::season::pale(flower)))
            .count()
    };
    assert_eq!(filled(&s), 0);
    let r = run(&mut s, "graphics", json!({"view": "Level 1", "season": yes}));
    assert_eq!(r["season"], json!(yes));
    assert!(filled(&s) > 8, "{}", filled(&s));
    run(&mut s, "graphics", json!({"view": "Level 1", "season": null}));
    assert_eq!(filled(&s), 0);
    assert!(refused(&mut s, "graphics", json!({"view": "Level 1", "season": 13})).contains("season"));
}

#[test]
fn a_coarse_view_draws_plants_lighter_and_a_fine_one_as_they_were() {
    let mut s = garden();
    let id = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": "Generic Tree", "at": [0, 0]})));
    let drawn = |s: &mut Session, detail: &str| -> usize {
        run(s, "detail", json!({"view": "{3D}", "detail": detail}));
        crate::view3d::Scene::new(&s.model).shaded_of(id, &crate::graphics::Look::of_3d(&s.model)).len()
    };
    let (coarse, medium, fine) = (drawn(&mut s, "coarse"), drawn(&mut s, "medium"), drawn(&mut s, "fine"));
    assert!(coarse * 3 < fine && medium * 3 < fine * 2 && coarse < medium, "{coarse}, {medium}, {fine}");
    // What is exported, counted and measured is the one whole shape.
    let c = match s.model.elements.get(id) {
        Some(Element::Component(c)) => c.clone(),
        _ => panic!(),
    };
    assert_eq!(s.model.component_family_pieces(&c).iter().map(|p| p.tris.len()).sum::<usize>(), fine);
}

// ---- Hedges: a line planted in rows, one element (`site::hedge`) ----

fn hedge_of(s: &Session, id: Id) -> &crate::model::Hedge {
    match s.model.elements.get(id) {
        Some(Element::Hedge(h)) => h,
        other => panic!("no hedge {id}: {other:?}"),
    }
}

/// A hedge of the plant family's shrub along x from 0 to 6 m, a plant a metre.
fn shrubs(s: &mut Session, more: Value) -> Value {
    let mut p = json!({"line": [[0, 0], [6000, 0]], "plant": {"family": "Plant", "type": "Generic Shrub"}, "spacing": 1000});
    for (k, v) in more.as_object().unwrap() {
        p[k] = v.clone();
    }
    run(s, "hedge", p)
}

#[test]
fn a_hedge_is_one_element_whose_plants_follow_its_line_and_its_values() {
    let mut s = Session::new();
    let r = shrubs(&mut s, json!({}));
    let id = r["id"].as_u64().unwrap() as Id;
    assert_eq!((r["count"].clone(), r["length"].clone(), r["category"].clone()), (json!(7), json!(6000.0), json!("hedge")), "{r}");
    assert_eq!(s.model.elements.get(id).map(|e| e.category()), Some("planting"));
    // One element: no component and no group.
    let kinds: Vec<&str> = s.model.elements.values().map(|e| e.category()).collect();
    assert!(!kinds.contains(&"component") && !kinds.contains(&"modelgroup"), "{kinds:?}");
    let count = |s: &Session| planted(s, id).len();
    // Its values are its own, changed as any element's.
    run(&mut s, "modify", json!({"id": id, "spacing": 500}));
    assert_eq!(count(&s), 13);
    run(&mut s, "modify", json!({"id": id, "rows": 2, "stagger": true}));
    assert_eq!(count(&s), 25);
    run(&mut s, "modify", json!({"id": id, "type": "Generic Tree", "age": 4}));
    assert_eq!((hedge_of(&s, id).type_name.as_str(), hedge_of(&s, id).age), ("Generic Tree", Some(4.0)));
    // Its line redrawn, the same hedge: the corner's plant is on the leg that reaches it.
    run(&mut s, "modify", json!({"id": id, "line": [[0, 0], [2000, 0], [2000, 2000]], "rows": 1, "spacing": 1000, "rotate": "along"}));
    let all = run(&mut s, "hedge", json!({"id": id, "places": true}));
    let at = |x: i64, y: i64, angle: f64| json!({"at": [x as f64, y as f64], "of": 0, "angle": angle});
    assert_eq!(
        all["places"],
        json!([at(0, 0, 0.0), at(1000, 0, 0.0), at(2000, 0, 0.0), at(2000, 1000, 90.0), at(2000, 2000, 90.0)]),
        "{all}"
    );
    // Through `hedge` too, what is left out staying; and undone, each its own step.
    run(&mut s, "hedge", json!({"id": id, "spacing": 2000, "age": null}));
    let h = hedge_of(&s, id);
    assert_eq!((h.spacing, h.age, h.type_name.as_str(), h.line.len()), (2000.0, None, "Generic Tree", 3));
    run(&mut s, "undo", json!({}));
    assert_eq!((hedge_of(&s, id).spacing, hedge_of(&s, id).age), (1000.0, Some(4.0)));
}

#[test]
fn a_hedge_that_comes_back_to_its_start_has_one_plant_there() {
    let mut s = Session::new();
    let r = shrubs(&mut s, json!({"line": [[0, 0], [4000, 0], [4000, 3000], [0, 3000], [0, 0]]}));
    assert_eq!(r["count"], json!(14), "{r}");
}

#[test]
fn a_hedge_stands_on_the_ground_its_line_is_over_and_follows_it() {
    let mut s = Session::new();
    let points = json!([[0, -5000, 0], [0, 5000, 0], [10000, -5000, 2000], [10000, 5000, 2000]]);
    let plot = json!([[0, -5000], [10000, -5000], [10000, 5000], [0, 5000]]);
    let ground = run(&mut s, "toposolid", json!({"boundary": plot, "points": points}))["id"].as_u64().unwrap();
    let id = shrubs(&mut s, json!({}))["id"].as_u64().unwrap() as Id;
    let heights = |s: &Session| -> Vec<f64> { planted(s, id).iter().map(|c| c.offset.round()).collect() };
    assert_eq!(hedge_of(&s, id).host, Some(s.model.guid(ground as Id)));
    assert_eq!(heights(&s), [0.0, 200.0, 400.0, 600.0, 800.0, 1000.0, 1200.0]);
    // The ground raised, the scene brought up to date is the scene made anew, plants and all.
    let (before, scene) = (s.model.clone(), crate::view3d::Scene::new(&s.model));
    run(&mut s, "modify", json!({"id": ground, "offset": 1000}));
    assert_eq!(heights(&s)[0], 1000.0);
    let top = |scene: &crate::view3d::Scene| scene.bounds().map(|(_, hi)| hi[2]);
    assert_eq!(top(&scene.update(&before, &s.model)), top(&crate::view3d::Scene::new(&s.model)));
    // Taken off it, on its level; and the ground gone, the same rule as a planting area's.
    run(&mut s, "hedge", json!({"id": id, "host": null, "offset": 50}));
    assert_eq!(heights(&s), [50.0; 7]);
    run(&mut s, "hedge", json!({"id": id, "ground": true, "offset": 0}));
    assert_eq!(heights(&s)[6], 2200.0);
}

#[test]
fn a_hedge_is_drawn_counted_exported_and_baked() {
    let mut s = Session::new();
    let id = shrubs(&mut s, json!({"name": "Beech Hedge", "age": 3}))["id"].as_u64().unwrap() as Id;
    // In plan at each of its places, picked by its own id; in 3D, its own shape.
    let view = crate::render::View { scale: 0.05, cx: 3000.0, cy: 0.0, width: 900, height: 600, angle: 0.0 };
    let d = crate::render::draw(&s.model, s.model.levels()[0].0, view);
    let own = d.prims.iter().enumerate().filter(|(i, _)| d.owners.get(*i) == Some(&Some(id))).count();
    assert!(own > 7, "{own} primitives");
    assert!(crate::view3d::Scene::new(&s.model).ids().any(|o| o == id));
    // A planting schedule counts its plants, by plant.
    let rows = crate::plants::schedule::rows(&s.model);
    let row = &rows.iter().find(|r| r.0 == id).unwrap().2;
    assert_eq!((row["count"].clone(), row["type"].clone()), (json!(7), json!("Generic Shrub")), "{row}");
    // IFC: the hedge, made of its seven plants.
    let path = std::env::temp_dir().join(format!("bimcraft-hedge-{}.ifc", std::process::id()));
    run(&mut s, "export", json!({"format": "ifc", "path": path}));
    let ifc = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(ifc.contains("'Beech Hedge',$,'Hedge'") && ifc.contains("BIMCraft_Hedge") && ifc.contains(&format!("'{id}.7'")));
    // Saved and read back, whole.
    let text = serde_json::to_string(&s.model).unwrap();
    let back = crate::model::Model::read(&text).unwrap().0;
    assert_eq!(serde_json::to_string(&back).unwrap(), text);
    let baked = run(&mut s, "hedge", json!({"id": id, "bake": true}));
    assert_eq!((baked["count"].clone(), baked["group_name"].clone()), (json!(7), json!("Beech Hedge")), "{baked}");
    assert!(s.model.elements.get(id).is_none());
}

#[test]
fn a_hedge_is_checked_and_says_what_to_fix() {
    let mut s = Session::new();
    let id = shrubs(&mut s, json!({}))["id"].as_u64().unwrap();
    for (change, says) in [
        (json!({"spacing": 1}), "`spacing`"),
        (json!({"rows": 4}), "`rows`"),
        (json!({"line": [[0, 0]]}), "`line`"),
        (json!({"line": [[0, 0], [5e6, 0]]}), "2000 plants"),
        (json!({"type": "Oak"}), "no type `Oak`"),
        (json!({"age": -1}), "age"),
    ] {
        let mut p = change;
        p["id"] = json!(id);
        let e = refused(&mut s, "modify", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
    assert!(refused(&mut s, "hedge", json!({"id": id, "rotate": "wild"})).contains("along"));
    assert!(refused(&mut s, "hedge", json!({"line": [[0, 0], [1, 1]], "plant": "Oak", "spacing": 100})).contains("no family `Oak`"));
}
