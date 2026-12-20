//! `Face::Layer(k)` wall layer references and `building_dimension_plan`: classification, bounds,
//! junctions, the chain groups and their options, placement and refusals.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, End, Face, Model, Reference};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn first(v: &Value) -> u64 {
    v["ids"][0].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

fn ids(v: &Value) -> Vec<u64> {
    v["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

fn level(s: &Session) -> u64 {
    s.model.levels()[0].0
}

/// A 400 mm wall type, outside in: 100 brick, 180 concrete and 120 plaster.
fn composite(s: &mut Session) {
    run(
        s,
        "type",
        json!({"category": "wall", "name": "Composite 400", "function": "exterior", "layers": [
            {"function": "finish", "material": "Brick", "thickness": 100},
            {"function": "structure", "material": "Concrete", "thickness": 180},
            {"function": "finish", "material": "Plaster", "thickness": 120}
        ]}),
    );
}

fn boxed(s: &mut Session, outer: &str) -> Vec<u64> {
    ids(&run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "type": outer})))
}

/// An 8000 x 6000 house of 400 mm exterior walls, two rooms and a partition, a door and a window in its
/// bottom wall and a door in its right one: the exterior walls (bottom, right, top, left) and the partition.
fn house(s: &mut Session) -> (Vec<u64>, u64) {
    composite(s);
    let walls = boxed(s, "Composite 400");
    let partition = first(&run(s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"})));
    run(s, "room", json!({"point": [2000, 3000], "name": "West"}));
    run(s, "room", json!({"point": [6000, 3000], "name": "East"}));
    run(s, "door", json!({"wall": walls[0], "offset": 2000, "type": "Single 900 x 2100"}));
    run(s, "window", json!({"wall": walls[0], "offset": 6000, "type": "Fixed 1200 x 1500"}));
    run(s, "door", json!({"wall": walls[1], "offset": 3000, "type": "Single 900 x 2100"}));
    (walls, partition)
}

fn plan(s: &mut Session, extra: Value) -> Value {
    let level = level(s);
    let mut p = json!({"level": level});
    if let Value::Object(o) = extra {
        for (k, v) in o {
            p[k] = v;
        }
    }
    run(s, "building_dimension_plan", p)
}

fn values(c: &Value) -> Vec<f64> {
    c["values"].as_array().unwrap_or_else(|| panic!("no values in {c}")).iter().map(|v| v.as_f64().unwrap()).collect()
}

fn sorted(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    v
}

fn chains<'a>(plan: &'a Value, group: &str) -> Vec<&'a Value> {
    plan["chains"].as_array().unwrap().iter().filter(|c| c["group"] == group).collect()
}

fn chain<'a>(plan: &'a Value, key: &str) -> &'a Value {
    plan["chains"].as_array().unwrap().iter().find(|c| c["key"] == key).unwrap_or_else(|| panic!("no chain {key} in {plan}"))
}

fn groups(plan: &Value) -> BTreeSet<String> {
    plan["chains"].as_array().unwrap().iter().map(|c| c["group"].as_str().unwrap().to_string()).collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

// ---------- Face::Layer ----------

#[test]
fn layer_faces_measure_a_walls_layers() {
    let mut s = Session::new();
    composite(&mut s);
    // It runs west, so its left is south: Layer(0) is its left face and Layer(3) its right one.
    let wall = first(&run(&mut s, "wall", json!({"points": [[8000, 0], [0, 0]], "type": "Composite 400"})));
    let guid = s.model.guid(wall);
    let line = |s: &Session, face: Face| s.model.reference_line(&Reference::line(guid, face)).unwrap();
    assert_eq!(line(&s, Face::Layer(0)), line(&s, Face::Left));
    assert_eq!(line(&s, Face::Layer(3)), line(&s, Face::Right));
    for k in [1, 2] {
        let l = line(&s, Face::Layer(k));
        assert!(l.0.1.abs() < 200.0 && l.1.1.abs() < 200.0, "layer {k} is between the faces: {l:?}");
    }
    // A layer boundary's point is the end of its line.
    let at = |end| s.model.reference_point(&Reference { point: Some(end), ..Reference::line(guid, Face::Layer(1)) }).unwrap();
    assert_eq!(at(End::Start), P2(8000.0, -100.0));
    assert_eq!(at(End::End), P2(0.0, -100.0));
    // The thicknesses of the layers, in station order: 100, 180, 120.
    let level = level(&s);
    let d = run(
        &mut s,
        "dimension",
        json!({"level": level, "at": [4000, 1000], "refs": [
            {"id": wall, "face": {"layer": 0}}, {"id": wall, "face": {"layer": 1}},
            {"id": wall, "face": {"layer": 2}}, {"id": wall, "face": {"layer": 3}}
        ]}),
    );
    assert_eq!(d["values"], json!([100.0, 180.0, 120.0]));
    let d = run(
        &mut s,
        "dimension",
        json!({"level": level, "at": [4000, 1000], "refs": [
            {"id": wall, "face": {"layer": 0}}, {"id": wall, "face": {"layer": 3}}
        ]}),
    );
    assert_eq!(d["values"], json!([400.0]));
    // A wall without layers has a left and a right face, and no third boundary.
    let plain = first(&run(&mut s, "wall", json!({"points": [[0, 2000], [4000, 2000]], "type": "Generic - 200mm"})));
    let g = s.model.guid(plain);
    let line = |s: &Session, face: Face| s.model.reference_line(&Reference::line(g, face)).unwrap();
    assert_eq!(line(&s, Face::Layer(0)), line(&s, Face::Left));
    assert_eq!(line(&s, Face::Layer(1)), line(&s, Face::Right));
    let e = s.model.reference_line(&Reference::line(g, Face::Layer(2))).unwrap_err();
    assert!(e.contains("has no layer boundary 2") && e.contains("1 layer(s)"), "{e}");
    let e = s.model.reference_line(&Reference::line(guid, Face::Layer(4))).unwrap_err();
    assert!(e.contains("has no layer boundary 4") && e.contains("3 layer(s)"), "{e}");
}

#[test]
fn layer_faces_of_other_elements_say_what_to_measure_to() {
    let mut s = Session::new();
    let arc = first(&run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "arc": 90})));
    let guid = s.model.guid(arc);
    let e = s.model.reference_line(&Reference::line(guid, Face::Layer(0))).unwrap_err();
    assert!(e.contains("faces are arcs"), "{e}");
    let r = Reference { point: Some(End::Start), ..Reference::line(guid, Face::Layer(0)) };
    let e = s.model.reference_point(&r).unwrap_err();
    assert!(e.contains("faces are arcs"), "{e}");
    let wall = first(&run(&mut s, "wall", json!({"points": [[0, 3000], [6000, 3000]]})));
    let door = run(&mut s, "door", json!({"wall": wall, "offset": 3000}))["id"].as_u64().unwrap();
    let e = s.model.reference_line(&Reference::line(s.model.guid(door), Face::Layer(0))).unwrap_err();
    assert!(e.contains("jambs"), "{e}");
}

#[test]
fn layer_faces_are_written_as_layer_numbers_and_survive_a_mirror() {
    assert_eq!(serde_json::to_value(Face::Layer(2)).unwrap(), json!({"layer": 2}));
    let mut s = Session::new();
    composite(&mut s);
    let wall = first(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Composite 400"})));
    let guid = s.model.guid(wall);
    let level = level(&s);
    let refs = json!([
        {"id": wall, "face": {"layer": 0}}, {"id": wall, "face": {"layer": 1}},
        {"id": wall, "face": {"layer": 2}}, {"id": wall, "face": {"layer": 3}}
    ]);
    let id = run(&mut s, "dimension", json!({"level": level, "refs": refs, "at": [4000, 1000]}))["id"].as_u64().unwrap();
    let stored = |s: &Session| match s.model.elements.get(id) {
        Some(Element::Dimension(d)) => d.clone(),
        other => panic!("no dimension {id}: {other:?}"),
    };
    // A save and read keep the layer faces.
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    match back.elements.get(id) {
        Some(Element::Dimension(d)) => {
            let faces: Vec<Face> = d.refs.iter().map(|r| r.face).collect();
            assert_eq!(faces, vec![Face::Layer(0), Face::Layer(1), Face::Layer(2), Face::Layer(3)]);
        }
        other => panic!("no dimension {id}: {other:?}"),
    }
    // Mirroring the wall keeps the layer number of every reference.
    run(&mut s, "mirror", json!({"ids": [wall], "axis": [[4000, -1000], [4000, 1000]]}));
    for (i, r) in stored(&s).refs.iter().enumerate() {
        assert_eq!((r.id, r.face), (guid, Face::Layer(i as u32)));
    }
}

// ---------- building_dimension_plan ----------

#[test]
fn a_house_plans_its_walls_openings_offsets_and_overall_extents() {
    let mut s = Session::new();
    let (walls, partition) = house(&mut s);
    let level = level(&s);
    let level_guid = s.model.guid(level);
    let guids: Vec<Value> = walls.iter().map(|w| json!(s.model.guid(*w))).collect();
    let partition_guid = json!(s.model.guid(partition));
    let before = Arc::clone(&s.model);
    let history = s.history().len();
    let p = plan(&mut s, json!({}));
    assert_eq!(p["level"], json!(level_guid));
    // 400 mm walls about their centre lines: their outer faces are 200 mm out.
    assert_eq!(p["bounds"], json!([-200.0, -200.0, 8200.0, 6200.0]));
    assert_eq!(p["center"], json!([4000.0, 3000.0]));
    assert_eq!(p["exterior_walls"], json!(guids));
    assert_eq!(p["internal_walls"], json!([partition_guid]));
    assert_eq!(p["junctions"], json!([[0.0, 0.0], [0.0, 6000.0], [4000.0, 0.0], [4000.0, 6000.0], [8000.0, 0.0], [8000.0, 6000.0]]));
    assert_eq!(p["skipped"], json!([]));
    // Planning changes nothing, starts no undo step, works read-only, and gives the same JSON every time.
    assert!(Arc::ptr_eq(&before, &s.model), "planning must not replace the model");
    assert_eq!(s.history().len(), history);
    assert_eq!(plan(&mut s, json!({})), p);
    s.read_only = Some("test");
    assert_eq!(plan(&mut s, json!({})), p);
    s.read_only = None;
    // Each exterior wall's layer boundaries and thickness.
    for w in &walls {
        let g = s.model.guid(*w);
        let layers = chain(&p, &format!("wall:{g}:layers"));
        assert_eq!(layers["ok"], json!(true), "{layers}");
        assert_eq!(sorted(values(layers)), vec![100.0, 120.0, 180.0], "{layers}");
        let faces: Vec<Value> = layers["refs"].as_array().unwrap().iter().map(|r| r["face"].clone()).collect();
        assert_eq!(faces, vec![json!({"layer": 0}), json!({"layer": 1}), json!({"layer": 2}), json!({"layer": 3})]);
        let thickness = chain(&p, &format!("wall:{g}:thickness"));
        assert_eq!(thickness["ok"], json!(true), "{thickness}");
        assert_eq!(values(thickness), vec![400.0]);
    }
    // The bottom wall's openings in station order from its mitred west end (-200) to its east one (8200):
    // 1750, the door 900, 2950, the window 1200, 1600. The first outer offset (900) is taken by the left
    // wall's thickness chain below the corner, so the next one (1300) places it at y = -200 - 1300.
    let openings = chain(&p, &format!("wall:{}:openings", s.model.guid(walls[0])));
    assert_eq!(openings["ok"], json!(true), "{openings}");
    assert_eq!(values(openings), vec![1750.0, 900.0, 2950.0, 1200.0, 1600.0]);
    assert_eq!(openings["at"], json!([4000.0, -1500.0]), "{openings}");
    assert_eq!(openings["heuristic"], json!(""), "{openings}");
    // The right wall's door has its own chain outside it, clear of the bottom wall's. Its first offset
    // (900) meets the bottom wall's thickness chain under the corner, so the next (1300) places it at
    // x = 8000 + 200 + 1300.
    let right = chain(&p, &format!("wall:{}:openings", s.model.guid(walls[1])));
    assert_eq!(right["ok"], json!(true), "{right}");
    assert_eq!(values(right), vec![2750.0, 900.0, 2750.0], "{right}");
    assert_eq!(right["at"], json!([9500.0, 3000.0]), "{right}");
    assert_eq!(right["heuristic"], json!(""), "{right}");
    assert_ne!(right["at"], openings["at"]);
    // The offsets between parallel facades, and the overall extents below and to the right.
    let offsets = chains(&p, "offsets");
    assert_eq!(offsets.len(), 2, "{p}");
    let mut all = Vec::new();
    for c in &offsets {
        all.extend(values(c));
    }
    assert_eq!(sorted(all), vec![6400.0, 8400.0]);
    let horizontal = chain(&p, "overall:horizontal");
    let vertical = chain(&p, "overall:vertical");
    assert_eq!(values(horizontal), vec![8400.0]);
    assert_eq!(values(vertical), vec![6400.0]);
    assert_eq!((horizontal["kind"].clone(), horizontal["orient"].clone()), (json!("linear"), json!("horizontal")));
    assert_eq!((vertical["kind"].clone(), vertical["orient"].clone()), (json!("linear"), json!("vertical")));
    assert!(horizontal["at"][1].as_f64().unwrap() < -200.0, "below the building: {horizontal}");
    assert!(vertical["at"][0].as_f64().unwrap() > 8200.0, "right of it: {vertical}");
    // Every chain the plan says is ok is a dimension `dimension` accepts, with the same numbers.
    let ok: Vec<Value> = p["chains"].as_array().unwrap().iter().filter(|c| c["ok"] == json!(true)).cloned().collect();
    assert!(ok.len() >= 10, "{p}");
    for ch in ok {
        let mut q = json!({"level": level, "refs": ch["refs"], "at": ch["at"], "kind": ch["kind"]});
        if !ch["orient"].is_null() {
            q["orient"] = ch["orient"].clone();
        }
        let made = run(&mut s, "dimension", q);
        assert_eq!(made["values"], ch["values"], "{}: {made}", ch["key"]);
    }
}

/// A 8000 x 6000 box of `Exterior - 300mm` walls with a partition, a door in it and rooms where given:
/// the plan, and the partition's openings chain key.
fn partition_case(rooms: &[[f64; 2]]) -> (Value, String) {
    let mut s = Session::new();
    let _ = boxed(&mut s, "Exterior - 300mm");
    let partition = first(&run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Generic - 200mm"})));
    run(&mut s, "door", json!({"wall": partition, "offset": 3000, "type": "Single 900 x 2100"}));
    for (i, at) in rooms.iter().enumerate() {
        run(&mut s, "room", json!({"point": at, "name": format!("Room {}", i + 1)}));
    }
    let level = level(&s);
    let key = format!("wall:{}:openings", s.model.guid(partition));
    (run(&mut s, "building_dimension_plan", json!({"level": level})), key)
}

#[test]
fn the_outer_side_follows_rooms_and_function() {
    // A room only west of the partition: its outer side is east, so its chain lies east of it.
    let (p, key) = partition_case(&[[2000.0, 3000.0]]);
    assert!(chain(&p, &key)["at"][0].as_f64().unwrap() > 4000.0, "{p}");
    // A room only east: the outer side is west.
    let (p, key) = partition_case(&[[6000.0, 3000.0]]);
    assert!(chain(&p, &key)["at"][0].as_f64().unwrap() < 4000.0, "{p}");
    // Rooms on both sides, or none: a Generic wall is internal, and has no openings chain.
    for rooms in [&[[2000.0, 3000.0], [6000.0, 3000.0]][..], &[][..]] {
        let (p, key) = partition_case(rooms);
        assert!(p["chains"].as_array().unwrap().iter().all(|c| c["key"] != key.as_str()), "{p}");
    }
}

#[test]
fn each_option_takes_out_only_its_groups() {
    let mut s = Session::new();
    house(&mut s);
    let full = plan(&mut s, json!({}));
    assert_eq!(groups(&full), set(&["layers", "thickness", "openings", "offsets", "overall"]));
    for (flag, removed) in [
        ("layers", vec!["layers", "thickness"]),
        ("openings", vec!["openings"]),
        ("offsets", vec!["offsets"]),
        ("overall", vec!["overall"]),
    ] {
        let mut extra = serde_json::Map::new();
        extra.insert(flag.to_string(), json!(false));
        let p = plan(&mut s, Value::Object(extra));
        let mut expected = groups(&full);
        for r in &removed {
            expected.remove(*r);
        }
        assert_eq!(groups(&p), expected, "`{flag}: false`");
        for key in ["exterior_walls", "internal_walls", "bounds", "center", "junctions", "skipped"] {
            assert_eq!(p[key], full[key], "`{flag}: false` changes only chains: {key}");
        }
    }
}

#[test]
fn walls_it_cannot_chain_are_skipped() {
    let mut s = Session::new();
    let level = level(&s);
    let arc = first(&run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "arc": 90, "type": "Exterior - 300mm"})));
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Curtain 1000", "curtain": {"columns": {"segments": [1000.0]}, "rows": {"segments": [1000.0]}}}),
    );
    let curtain = first(&run(&mut s, "wall", json!({"points": [[10000, 0], [14000, 0]], "type": "Curtain 1000", "height": 3000})));
    let straight = first(&run(&mut s, "wall", json!({"points": [[0, 20000], [4000, 20000]], "type": "Exterior - 300mm"})));
    let p = run(&mut s, "building_dimension_plan", json!({"level": level}));
    let skipped = p["skipped"].as_array().unwrap();
    let seen = |g, why: &str| skipped.iter().any(|k| k["wall"] == json!(g) && k["reason"] == json!(why));
    assert!(seen(s.model.guid(arc), "curved wall"), "{p}");
    assert!(seen(s.model.guid(curtain), "curtain wall"), "{p}");
    assert!(!seen(s.model.guid(straight), "degenerate wall"), "{p}");
    // A wall of no length is refused by `wall`, so it is broken here as a bad file could hold it: the plan
    // changes nothing, so it runs on the model as it is.
    if let Some(Element::Wall(w)) = s.model_mut().elements.get_mut(straight) {
        w.end = w.start;
    }
    let p = run(&mut s, "building_dimension_plan", json!({"level": level}));
    assert!(
        p["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k["wall"] == json!(s.model.guid(straight)) && k["reason"] == json!("degenerate wall")),
        "{p}"
    );
}

#[test]
fn an_empty_level_plans_nothing() {
    let mut s = Session::new();
    let empty = run(&mut s, "level", json!({"elevation": 6000}))["id"].as_u64().unwrap();
    let guid = s.model.guid(empty);
    let before = Arc::clone(&s.model);
    let history = s.history().len();
    let p = run(&mut s, "building_dimension_plan", json!({"level": guid}));
    assert_eq!(p["level"], json!(guid));
    assert_eq!(p["bounds"], json!([]));
    assert_eq!(p["center"], Value::Null);
    assert_eq!(p["chains"], json!([]));
    assert_eq!(p["exterior_walls"], json!([]));
    assert_eq!(p["internal_walls"], json!([]));
    assert_eq!(p["junctions"], json!([]));
    assert_eq!(p["skipped"], json!([]));
    assert!(Arc::ptr_eq(&before, &s.model));
    assert_eq!(s.history().len(), history);
    assert_eq!(run(&mut s, "building_dimension_plan", json!({"level": empty})), p);
}

#[test]
fn an_l_shaped_facade_dimensions_each_parallel_pair_once() {
    let mut s = Session::new();
    run(
        &mut s,
        "wall",
        json!({"points": [[0, 0], [8000, 0], [8000, 4000], [4000, 4000], [4000, 8000], [0, 8000]], "closed": true, "type": "Exterior - 300mm"}),
    );
    run(&mut s, "room", json!({"point": [2000, 2000], "name": "Inside"}));
    let p = plan(&mut s, json!({}));
    // Two pairs of parallel facades overlap along the facade: the south and the lower roof (4300), and the
    // west and the upper roof (4300); the second roof and the other end roof meet at the inside corner only,
    // with no overlap along them, so they make no chain.
    let offsets = chains(&p, "offsets");
    assert_eq!(offsets.len(), 2, "{p}");
    for c in &offsets {
        assert_eq!(c["ok"], json!(true), "{c}");
        assert_eq!(values(c), vec![4300.0], "{c}");
        assert_ne!(c["refs"][0]["id"], c["refs"][1]["id"], "two different walls: {c}");
    }
    let keys: BTreeSet<&str> = offsets.iter().map(|c| c["key"].as_str().unwrap()).collect();
    assert_eq!(keys.len(), 2, "each pair is named once: {p}");
}

#[test]
fn collinear_facades_with_one_offset_make_one_chain() {
    let mut s = Session::new();
    // An 8000 x 6000 box of 300 mm walls whose bottom side is two collinear walls: their outer faces share
    // one offset, so they are one line, and the box has two offset chains, not three.
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": "Exterior - 300mm"}));
    run(&mut s, "wall", json!({"points": [[4000, 0], [8000, 0]], "type": "Exterior - 300mm"}));
    run(&mut s, "wall", json!({"points": [[8000, 0], [8000, 6000], [0, 6000], [0, 0]], "type": "Exterior - 300mm"}));
    run(&mut s, "room", json!({"point": [4000, 3000], "name": "Inside"}));
    let p = plan(&mut s, json!({}));
    let offsets = chains(&p, "offsets");
    assert_eq!(offsets.len(), 2, "{p}");
    let mut all = Vec::new();
    for c in &offsets {
        assert_eq!(c["ok"], json!(true), "{c}");
        assert_ne!(c["refs"][0]["id"], c["refs"][1]["id"], "two lines, never one wall twice: {c}");
        all.extend(values(c));
    }
    assert_eq!(sorted(all), vec![6300.0, 8300.0], "{p}");
}

#[test]
fn a_chain_with_every_candidate_taken_falls_back_to_overlap() {
    let mut s = Session::new();
    composite(&mut s);
    let wall = first(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Composite 400"})));
    // Its thickness chain's six candidates stand 400 apart from x = 9000; a note at each takes them all.
    for x in [9000.0, 9400.0, 9800.0, 10200.0, 10600.0, 11000.0] {
        run(&mut s, "text", json!({"text": "x", "at": [x, 0.0]}));
    }
    let p = plan(&mut s, json!({}));
    let thickness = chain(&p, &format!("wall:{}:thickness", s.model.guid(wall)));
    assert_eq!(thickness["ok"], json!(true), "{thickness}");
    assert_eq!(thickness["heuristic"], json!("overlap"), "{thickness}");
    assert_eq!(thickness["at"], json!([9000.0, 0.0]), "{thickness}");
    assert_eq!(values(thickness), vec![400.0]);
}

#[test]
fn bad_parameters_are_refused() {
    let mut s = Session::new();
    let wall = first(&run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]})));
    let level = level(&s);
    let e = err(&mut s, "building_dimension_plan", json!({}));
    assert!(e.contains("`level` is required"), "{e}");
    let e = err(&mut s, "building_dimension_plan", json!({"level": 999999}));
    assert!(e.contains("no element"), "{e}");
    let e = err(&mut s, "building_dimension_plan", json!({"level": wall}));
    assert!(e.contains("`level` must name a level") && e.contains("is a wall"), "{e}");
    for (key, bad, what) in [
        ("layers", json!("x"), "`layers` must be true or false"),
        ("openings", json!(1), "`openings` must be true or false"),
        ("offsets", json!([]), "`offsets` must be true or false"),
        ("overall", json!({}), "`overall` must be true or false"),
    ] {
        let mut p = json!({"level": level});
        p[key] = bad;
        let e = err(&mut s, "building_dimension_plan", p);
        assert!(e.contains(what), "{e}");
    }
}

// ---------- axes (TZ-078.15) ----------

fn grid(s: &mut Session, start: [f64; 2], end: [f64; 2]) -> u64 {
    run(s, "grid", json!({"start": start, "end": end}))["id"].as_u64().unwrap()
}

fn chain_at(c: &Value) -> [f64; 2] {
    let at = c["at"].as_array().unwrap_or_else(|| panic!("no at in {c}"));
    [at[0].as_f64().unwrap(), at[1].as_f64().unwrap()]
}

#[test]
fn axes_are_optional_and_keep_the_078_14_plan() {
    let mut s = Session::new();
    house(&mut s);
    let base = plan(&mut s, json!({}));
    assert_eq!(base["grids_skipped"], json!([]));
    assert!(!groups(&base).contains("axes"));
    // Grids don't change a plan that doesn't ask for axes.
    grid(&mut s, [0.0, -1000.0], [0.0, 7400.0]);
    grid(&mut s, [7000.0, -1000.0], [7000.0, 7400.0]);
    let off = plan(&mut s, json!({"axes": false}));
    assert_eq!(off["chains"], base["chains"]);
    assert_eq!(off["grids_skipped"], json!([]));
    for key in ["level", "bounds", "center", "exterior_walls", "internal_walls", "junctions", "skipped"] {
        assert_eq!(off[key], base[key], "{key}");
    }
    // With axes on, the house's chains keep their keys, values, refs, places and status; the axes group adds its
    // chains between offsets and overall.
    let with = plan(&mut s, json!({"axes": true}));
    assert_eq!(groups(&with), set(&["layers", "thickness", "openings", "offsets", "axes", "overall"]));
    for ch in base["chains"].as_array().unwrap() {
        let key = ch["key"].as_str().unwrap();
        let now = chain(&with, key);
        for field in ["group", "refs", "at", "values", "ok", "kind", "orient"] {
            assert_eq!(now[field], ch[field], "{key}: {field}");
        }
    }
    let rows = with["chains"].as_array().unwrap();
    let first_axis = rows.iter().position(|c| c["group"] == json!("axes")).unwrap();
    let last_offset = rows.iter().rposition(|c| c["group"] == json!("offsets")).unwrap();
    let first_overall = rows.iter().position(|c| c["group"] == json!("overall")).unwrap();
    assert!(last_offset < first_axis && first_axis < first_overall, "{with}");
}

#[test]
fn orthographic_axes_plan_adjacent_and_overall_chains() {
    let mut s = Session::new();
    house(&mut s);
    let xs = [
        grid(&mut s, [0.0, -1000.0], [0.0, 7000.0]),
        grid(&mut s, [3000.0, -1000.0], [3000.0, 7000.0]),
        grid(&mut s, [8000.0, -1000.0], [8000.0, 7000.0]),
    ];
    let ys = [
        grid(&mut s, [-1000.0, 0.0], [9000.0, 0.0]),
        grid(&mut s, [-1000.0, 3000.0], [9000.0, 3000.0]),
        grid(&mut s, [-1000.0, 6000.0], [9000.0, 6000.0]),
    ];
    let p = plan(&mut s, json!({"axes": true}));
    assert_eq!(p["grids_skipped"], json!([]));
    let gx: Vec<String> = xs.iter().map(|id| s.model.guid(*id).to_string()).collect();
    let gy: Vec<String> = ys.iter().map(|id| s.model.guid(*id).to_string()).collect();
    let check = |key: String, a: &str, b: &str, expected: f64| -> Value {
        let c = chain(&p, &key).clone();
        assert_eq!(c["ok"], json!(true), "{c}");
        assert_eq!(c["group"], json!("axes"), "{c}");
        assert_eq!(c["wall"], Value::Null, "{c}");
        assert_eq!(c["kind"], json!("aligned"), "{c}");
        assert_eq!(c["orient"], Value::Null, "{c}");
        assert_eq!(c["heuristic"], json!(""), "{c}");
        assert_eq!(c["values"], json!([expected]), "{c}");
        assert_eq!(c["refs"], json!([{"id": a, "face": "centre"}, {"id": b, "face": "centre"}]), "{c}");
        let at = chain_at(&c);
        assert!(at[0].is_finite() && at[1].is_finite());
        c
    };
    let x12 = check(format!("axis:{}:{}", gx[0], gx[1]), &gx[0], &gx[1], 3000.0);
    let x23 = check(format!("axis:{}:{}", gx[1], gx[2]), &gx[1], &gx[2], 5000.0);
    let x13 = check(format!("axis:overall:{}:{}", gx[0], gx[2]), &gx[0], &gx[2], 8000.0);
    let y12 = check(format!("axis:{}:{}", gy[0], gy[1]), &gy[0], &gy[1], 3000.0);
    let y23 = check(format!("axis:{}:{}", gy[1], gy[2]), &gy[1], &gy[2], 3000.0);
    let y13 = check(format!("axis:overall:{}:{}", gy[0], gy[2]), &gy[0], &gy[2], 6000.0);
    assert_eq!(chains(&p, "axes").len(), 6, "{p}");
    // Each direction group shares one dimension line outside the building's bounds [-200, -200]..[8200, 6200].
    let (x_at, y_at) = (chain_at(&x12), chain_at(&y12));
    for c in [&x12, &x23, &x13] {
        let at = chain_at(c);
        assert_eq!(at[1], x_at[1], "vertical axes share one line: {c}");
        assert!(at[1] <= -1200.0 + 0.01 || at[1] >= 7200.0 - 0.01, "station beyond y bounds: {at:?}");
    }
    for c in [&y12, &y23, &y13] {
        let at = chain_at(c);
        assert_eq!(at[0], y_at[0], "horizontal axes share one line: {c}");
        assert!(at[0] <= -1200.0 + 0.01 || at[0] >= 9200.0 - 0.01, "station beyond x bounds: {at:?}");
    }
    // Groups sort by canonical angle (horizontal 0 before vertical 90°); within one group adjacent pairs grow
    // along the normal, then the overall chain.
    let rows = p["chains"].as_array().unwrap();
    let pos = |key: &str| rows.iter().position(|c| c["key"] == json!(key)).unwrap();
    assert!(pos(&format!("axis:{}:{}", gy[0], gy[1])) < pos(&format!("axis:{}:{}", gy[1], gy[2])));
    assert!(pos(&format!("axis:{}:{}", gy[1], gy[2])) < pos(&format!("axis:overall:{}:{}", gy[0], gy[2])));
    assert!(pos(&format!("axis:overall:{}:{}", gy[0], gy[2])) < pos(&format!("axis:{}:{}", gx[0], gx[1])));
    assert!(pos(&format!("axis:{}:{}", gx[0], gx[1])) < pos(&format!("axis:{}:{}", gx[1], gx[2])));
    assert!(pos(&format!("axis:{}:{}", gx[1], gx[2])) < pos(&format!("axis:overall:{}:{}", gx[0], gx[2])));
    // Every chain is accepted by `dimension` with the same values.
    let level = level(&s);
    for c in chains(&p, "axes") {
        let made = run(&mut s, "dimension", json!({"level": level, "refs": c["refs"], "at": c["at"], "kind": c["kind"]}));
        assert_eq!(made["values"], c["values"], "{}", c["key"]);
    }
}

#[test]
fn diagonal_axes_plan_by_normal_distance() {
    let mut s = Session::new();
    house(&mut s);
    let a = 30f64.to_radians();
    let (ca, sa) = (a.cos(), a.sin());
    let (cx, cy) = (4000.0, 3000.0);
    let mut diag = Vec::new();
    for o in [-1000.0, 1000.0, 2500.0] {
        let (px, py) = (cx - sa * o, cy + ca * o);
        diag.push(grid(&mut s, [px - ca * 12000.0, py - sa * 12000.0], [px + ca * 12000.0, py + sa * 12000.0]));
    }
    let yg = [grid(&mut s, [-1000.0, 0.0], [9000.0, 0.0]), grid(&mut s, [-1000.0, 3000.0], [9000.0, 3000.0])];
    let p = plan(&mut s, json!({"axes": true}));
    assert_eq!(p["grids_skipped"], json!([]));
    let dguids: Vec<String> = diag.iter().map(|id| s.model.guid(*id).to_string()).collect();
    let yguids: Vec<String> = yg.iter().map(|id| s.model.guid(*id).to_string()).collect();
    let corners = [(-200.0, -200.0), (-200.0, 6200.0), (8200.0, -200.0), (8200.0, 6200.0)];
    let umin = corners.iter().map(|(x, y)| x * ca + y * sa).fold(f64::INFINITY, f64::min);
    let umax = corners.iter().map(|(x, y)| x * ca + y * sa).fold(f64::NEG_INFINITY, f64::max);
    let axes = chains(&p, "axes");
    assert_eq!(axes.len(), 4, "{p}");
    let mut keys = BTreeSet::new();
    let mut diag_values = Vec::new();
    let mut overalls = 0;
    for c in &axes {
        assert_eq!(c["ok"], json!(true), "{c}");
        assert_eq!(c["group"], json!("axes"));
        assert_eq!(c["kind"], json!("aligned"));
        assert_eq!(c["orient"], Value::Null);
        let key = c["key"].as_str().unwrap().to_string();
        assert!(keys.insert(key.clone()), "unique keys: {c}");
        let ids: Vec<String> = c["refs"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids.len(), 2);
        for r in c["refs"].as_array().unwrap() {
            assert_eq!(r["face"], json!("centre"));
        }
        let at = chain_at(c);
        assert!(at[0].is_finite() && at[1].is_finite());
        if ids.iter().all(|g| dguids.contains(g)) {
            let s_at = at[0] * ca + at[1] * sa;
            assert!(s_at <= umin - 1000.0 + 0.05 || s_at >= umax + 1000.0 - 0.05, "{key}: {at:?} station {s_at}");
            if key.starts_with("axis:overall:") {
                overalls += 1;
                assert_eq!(values(c), vec![3500.0], "{c}");
            } else {
                diag_values.push(values(c)[0]);
            }
        } else {
            assert!(ids.iter().all(|g| yguids.contains(g)), "{c}");
            assert!(at[0] <= -1200.0 + 0.05 || at[0] >= 9200.0 - 0.05, "horizontal axes beyond x bounds: {key}: {at:?}");
            assert_eq!(values(c), vec![3000.0], "{c}");
            assert!(!key.starts_with("axis:overall:"));
        }
    }
    assert_eq!(overalls, 1);
    diag_values.sort_by(f64::total_cmp);
    assert_eq!(diag_values, vec![1500.0, 2000.0]);
}

#[test]
fn two_axes_make_no_overall_chain() {
    let mut s = Session::new();
    house(&mut s);
    let a = 30f64.to_radians();
    let (ca, sa) = (a.cos(), a.sin());
    for o in [0.0, 2500.0] {
        let (px, py) = (4000.0 - sa * o, 3000.0 + ca * o);
        grid(&mut s, [px - ca * 12000.0, py - sa * 12000.0], [px + ca * 12000.0, py + sa * 12000.0]);
    }
    let p = plan(&mut s, json!({"axes": true}));
    let axes = chains(&p, "axes");
    assert_eq!(axes.len(), 1, "{p}");
    assert_eq!(axes[0]["ok"], json!(true), "{p}");
    assert_eq!(values(axes[0]), vec![2500.0]);
    let key = axes[0]["key"].as_str().unwrap();
    assert!(key.starts_with("axis:") && !key.starts_with("axis:overall:"), "{key}");
}

#[test]
fn grids_skipped_lists_degenerate_and_duplicate_axes() {
    let mut s = Session::new();
    house(&mut s);
    let a = grid(&mut s, [1000.0, -1000.0], [1000.0, 7000.0]);
    let b = grid(&mut s, [3500.0, -1000.0], [3500.0, 7000.0]);
    let c = grid(&mut s, [3500.0, -2000.0], [3500.0, 8000.0]); // the same line as b
    let _outside = grid(&mut s, [20000.0, -1000.0], [20000.0, 7000.0]); // its line misses the house
    let _single = grid(&mut s, [-1000.0, 3000.0], [9000.0, 3000.0]); // one axis in its direction: no chain, not skipped
    let degenerate = grid(&mut s, [500.0, -1000.0], [2500.0, 500.0]);
    if let Some(Element::Grid(g)) = s.model_mut().elements.get_mut(degenerate) {
        g.end = g.start;
    }
    let p = plan(&mut s, json!({"axes": true}));
    let (ga, gb, gc, gd) = (s.model.guid(a), s.model.guid(b), s.model.guid(c), s.model.guid(degenerate));
    let (kept, dropped) = if gb < gc { (gb, gc) } else { (gc, gb) };
    let mut want = [(gd, "degenerate grid"), (dropped, "duplicate grid")];
    want.sort_by_key(|x| x.0);
    let want: Vec<Value> = want.iter().map(|(g, r)| json!({"grid": g, "reason": r})).collect();
    assert_eq!(p["grids_skipped"], json!(want), "{p}");
    let axes = chains(&p, "axes");
    assert_eq!(axes.len(), 1, "{p}");
    assert_eq!(axes[0]["ok"], json!(true), "{p}");
    assert_eq!(values(axes[0]), vec![2500.0]);
    assert_eq!(axes[0]["refs"], json!([{"id": ga, "face": "centre"}, {"id": kept, "face": "centre"}]), "{p}");
    assert_eq!(axes[0]["key"], json!(format!("axis:{ga}:{kept}")));
}

#[test]
fn axes_on_an_empty_level_make_no_chains_or_skipped() {
    let mut s = Session::new();
    let empty = run(&mut s, "level", json!({"elevation": 6000}))["id"].as_u64().unwrap();
    let guid = s.model.guid(empty);
    let _g = grid(&mut s, [0.0, -1000.0], [0.0, 7000.0]);
    let degenerate = grid(&mut s, [500.0, -1000.0], [2500.0, 500.0]);
    if let Some(Element::Grid(g)) = s.model_mut().elements.get_mut(degenerate) {
        g.end = g.start;
    }
    let p = run(&mut s, "building_dimension_plan", json!({"level": guid, "axes": true}));
    assert_eq!(p["bounds"], json!([]));
    assert_eq!(p["center"], Value::Null);
    assert_eq!(p["chains"], json!([]));
    assert_eq!(p["grids_skipped"], json!([]));
    assert_eq!(p["exterior_walls"], json!([]));
    assert_eq!(p["skipped"], json!([]));
}

#[test]
fn a_taken_axis_station_takes_the_next_or_overlaps() {
    let mut s = Session::new();
    let _ = boxed(&mut s, "Exterior - 300mm");
    run(&mut s, "room", json!({"point": [4000, 3000], "name": "Inside"}));
    let _y1 = grid(&mut s, [0.0, 0.0], [8000.0, 0.0]);
    let _y2 = grid(&mut s, [0.0, 4000.0], [8000.0, 4000.0]);
    let only = json!({"axes": true, "layers": false, "openings": false, "offsets": false, "overall": false});
    let p = plan(&mut s, only.clone());
    assert_eq!(groups(&p), set(&["axes"]));
    let axes = chains(&p, "axes");
    assert_eq!(axes.len(), 1, "{p}");
    assert_eq!(axes[0]["ok"], json!(true), "{p}");
    assert_eq!(values(axes[0]), vec![4000.0]);
    assert_eq!(axes[0]["heuristic"], json!(""), "{p}");
    // The 300 mm box about its centre lines bounds to [-150, -150]..[8150, 6150]; the first station sits
    // 1000 mm beyond umin along the axis direction: (-1150, 2000).
    assert_eq!(axes[0]["at"], json!([-1150.0, 2000.0]), "{p}");
    run(&mut s, "text", json!({"text": "keep clear", "at": [-1150.0, 2000.0]}));
    let p = plan(&mut s, only.clone());
    let c = chains(&p, "axes")[0];
    assert_eq!(c["ok"], json!(true), "{p}");
    assert_eq!(c["heuristic"], json!(""), "{p}");
    assert_eq!(c["at"], json!([9150.0, 2000.0]), "the next station, on the other side: {p}");
    // Every station taken: the first candidate with the least overlap is used, still ok.
    for d in [1400.0, 1800.0, 2200.0, 2600.0, 3000.0] {
        run(&mut s, "text", json!({"text": "keep clear", "at": [-150.0 - d, 2000.0]}));
        run(&mut s, "text", json!({"text": "keep clear", "at": [8150.0 + d, 2000.0]}));
    }
    run(&mut s, "text", json!({"text": "keep clear", "at": [9150.0, 2000.0]}));
    let p = plan(&mut s, only.clone());
    let c = chains(&p, "axes")[0];
    assert_eq!(c["ok"], json!(true), "{p}");
    assert_eq!(c["heuristic"], json!("overlap"), "{p}");
    assert_eq!(c["at"], json!([-1150.0, 2000.0]), "{p}");
    assert_eq!(plan(&mut s, only), p, "deterministic");
}
