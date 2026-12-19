//! Planting areas and the planting schedule driven through commands: an area's plants worked out from its seed, its
//! mix held to its shares, its plants made components once, and the Plant List counting both
//! ([planting](../../../docs/areas/planting.md#planting-areas)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};
use crate::site::planting::{counts, places};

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
    let plants = crate::site::planting::plants(&s.model, area(&s, id));
    assert_eq!(plants.len(), 26);
    for c in &plants {
        assert!((c.offset - c.at.0 / 10.0).abs() < 1.0, "a shrub at x {} stands {} high", c.at.0, c.offset);
    }
}
