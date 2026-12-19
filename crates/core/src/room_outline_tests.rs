//! Room boundaries in `elements`: the outline, islands and edge lengths of an enclosed room at the project's or a
//! call's `room_area` measure.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, RoomArea};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

/// A 4000 x 3000 box of 300 mm walls on their centre lines, and a room in it: the walls' ids and the room's.
fn boxed(s: &mut Session) -> (Vec<u64>, u64) {
    let walls = run(s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true, "type": "Exterior - 300mm"}));
    let walls: Vec<u64> = walls["ids"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    let room = run(s, "room", json!({"point": [2000, 1500], "name": "Living"}))["id"].as_u64().unwrap();
    (walls, room)
}

/// The room `id` as `elements` reports it, at the project's measure or `room_area`.
fn room(s: &mut Session, id: u64, room_area: Option<&str>) -> Value {
    let mut p = json!({"category": "room"});
    if let Some(at) = room_area {
        p["room_area"] = json!(at);
    }
    let all = run(s, "elements", p);
    all["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).cloned().unwrap_or_else(|| panic!("no room {id} in {all}"))
}

fn points(v: &Value) -> Vec<(f64, f64)> {
    v.as_array().unwrap().iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect()
}

fn ring_length(ring: &[(f64, f64)]) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
        })
        .sum()
}

/// The boundary a room gives: a closed `outline` with no repeated closing point, each `segment` from a point to the
/// next with its length in mm, and `perimeter_m` agreeing with the outline and the holes.
fn check_boundary(room: &Value) {
    let outline = points(&room["outline"]);
    assert!(outline.len() >= 3, "{outline:?}");
    assert_ne!(outline.first(), outline.last(), "the closing point is not repeated");
    let holes = room["holes"].as_array().unwrap();
    let mut perimeter = ring_length(&outline);
    for hole in holes {
        let ring = points(hole);
        assert!(ring.len() >= 3, "{ring:?}");
        assert_ne!(ring.first(), ring.last(), "a hole's closing point is not repeated");
        perimeter += ring_length(&ring);
    }
    let segments = room["segments"].as_array().unwrap();
    assert_eq!(segments.len(), outline.len());
    let mut total = 0.0;
    for (i, seg) in segments.iter().enumerate() {
        let from = (seg["from"][0].as_f64().unwrap(), seg["from"][1].as_f64().unwrap());
        let to = (seg["to"][0].as_f64().unwrap(), seg["to"][1].as_f64().unwrap());
        let next = outline[(i + 1) % outline.len()];
        assert_eq!(from, outline[i], "segment {i} starts at its point");
        assert_eq!(to, next, "segment {i} ends at the next point");
        let dist = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
        let length = seg["length"].as_f64().unwrap();
        assert!((length - dist).abs() <= 0.011, "{length} vs {dist}");
        total += length;
    }
    let edges = ring_length(&outline);
    assert!((total - edges).abs() <= 0.01 * outline.len() as f64 + 0.01, "{total} mm vs {edges} mm");
    let perimeter_m = room["perimeter_m"].as_f64().unwrap();
    assert!((perimeter / 1000.0 - perimeter_m).abs() <= 0.011, "{perimeter} mm vs {perimeter_m} m");
}

#[test]
fn an_enclosed_room_gives_its_outline_holes_and_segments() {
    let mut s = Session::new();
    let (_, id) = boxed(&mut s);
    let r = room(&mut s, id, None);
    assert_eq!(r["enclosed"], json!(true));
    assert_eq!(r["area_m2"], json!(12.0));
    assert_eq!(r["holes"], json!([]));
    check_boundary(&r);
    let outline = points(&r["outline"]);
    assert_eq!(outline.len(), 4);
    // At the project's centre measure the outline runs along the walls' axes.
    for (x, y) in outline {
        assert!((x.abs() < 1e-6 || (x - 4000.0).abs() < 1e-6) && (y.abs() < 1e-6 || (y - 3000.0).abs() < 1e-6), "{x}, {y}");
    }
}

#[test]
fn room_area_picks_the_measure_for_this_call_only() {
    let mut s = Session::new();
    let (_, id) = boxed(&mut s);
    let centre = room(&mut s, id, Some("centre"));
    let finish = room(&mut s, id, Some("finish"));
    assert_eq!(centre["area_m2"], json!(12.0));
    assert_eq!(finish["area_m2"], json!(9.99), "(4000 - 300) x (3000 - 300)");
    check_boundary(&centre);
    check_boundary(&finish);
    // 300 mm walls: the finish outline lies 150 mm inside the axes on every side.
    for (x, y) in points(&finish["outline"]) {
        assert!((x - 150.0).abs() < 1e-6 || (x - 3850.0).abs() < 1e-6, "{x}");
        assert!((y - 150.0).abs() < 1e-6 || (y - 2850.0).abs() < 1e-6, "{y}");
    }
    // The call changes nothing in the model or its setting.
    assert_eq!(s.model.room_area, RoomArea::Centre);
    assert_eq!(room(&mut s, id, None)["area_m2"], json!(12.0));
    // The setting still drives `elements` without the parameter.
    run(&mut s, "room_area", json!({"at": "finish"}));
    assert_eq!(room(&mut s, id, None)["area_m2"], json!(9.99));
    // `wall` follows the walls: with no wall override it uses the project's last centre/finish setting.
    assert_eq!(room(&mut s, id, Some("wall"))["area_m2"], json!(9.99));
    // `centre` overrides the project's finish setting for the call alone.
    assert_eq!(room(&mut s, id, Some("centre"))["area_m2"], json!(12.0));
    assert_eq!(s.model.room_area, RoomArea::Finish);
}

#[test]
fn a_room_with_an_island_reports_it_in_holes_and_not_in_segments() {
    let mut s = Session::new();
    // A 6000 x 4000 box with a closed 1000 x 1000 ring of walls inside it.
    run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true}));
    run(&mut s, "wall", json!({"points": [[2500, 1500], [3500, 1500], [3500, 2500], [2500, 2500]], "closed": true}));
    let id = run(&mut s, "room", json!({"point": [1000, 1000]}))["id"].as_u64().unwrap();
    let r = room(&mut s, id, Some("centre"));
    assert_eq!(r["enclosed"], json!(true), "{r}");
    let holes = r["holes"].as_array().unwrap();
    assert_eq!(holes.len(), 1, "the closed ring inside is one island: {r}");
    assert_eq!(holes[0].as_array().unwrap().len(), 4);
    let outline = points(&r["outline"]);
    assert_eq!(r["segments"].as_array().unwrap().len(), outline.len(), "segments list only the outline's edges");
    check_boundary(&r);
    assert!(r["area_m2"].as_f64().unwrap() < 24.0, "the island is taken out of the area: {r}");
}

#[test]
fn an_unclosed_room_has_no_boundary_keys() {
    let mut s = Session::new();
    let id = run(&mut s, "room", json!({"point": [500, 500]}))["id"].as_u64().unwrap();
    let r = room(&mut s, id, None);
    assert_eq!(r["enclosed"], json!(false));
    for key in ["outline", "holes", "segments"] {
        assert!(r.get(key).is_none(), "{key} must be left out of an unclosed room: {r}");
    }
}

#[test]
fn a_frozen_room_reports_its_kept_boundary() {
    let mut s = Session::new();
    let (walls, id) = boxed(&mut s);
    run(&mut s, "modify", json!({"id": id, "frozen": true}));
    run(&mut s, "delete", json!({"ids": walls}));
    let centre = room(&mut s, id, Some("centre"));
    assert_eq!(centre["enclosed"], json!(true), "{centre}");
    assert_eq!(centre["area_m2"], json!(12.0));
    check_boundary(&centre);
    let finish = room(&mut s, id, Some("finish"));
    assert_eq!(finish["area_m2"], json!(9.99));
    check_boundary(&finish);
    // Moving the frozen room carries its boundary along.
    run(&mut s, "move", json!({"ids": [id], "by": [10000, 0]}));
    let moved = room(&mut s, id, Some("centre"));
    assert!(points(&moved["outline"]).iter().all(|(x, _)| *x >= 10000.0 - 1e-6), "{moved}");
    check_boundary(&moved);
}

#[test]
fn elements_refuses_an_unknown_room_area_and_leaves_the_model_alone() {
    let mut s = Session::new();
    boxed(&mut s);
    let before = serde_json::to_value(&*s.model).unwrap();
    let e = err(&mut s, "elements", json!({"category": "room", "room_area": "core"}));
    assert!(e.contains("`room_area` is centre, finish or wall") && e.contains("core"), "{e}");
    assert_eq!(serde_json::to_value(&*s.model).unwrap(), before);
}

#[test]
fn a_dimension_on_the_finish_outline_binds_to_the_wall_faces() {
    let mut s = Session::new();
    let (walls, room_id) = boxed(&mut s);
    let r = room(&mut s, room_id, Some("finish"));
    assert_eq!(points(&r["outline"]).len(), 4);
    // Points of the finish outline on the left and right walls' finish faces.
    let made = run(&mut s, "dimension", json!({"refs": [[150, 1500], [3850, 1500]], "at": [2000, 700]}));
    let d = made["id"].as_u64().unwrap();
    assert_eq!(made["values"], json!([3700.0]));
    let Some(Element::Dimension(dim)) = s.model.elements.get(d) else { panic!("no dimension {d}") };
    assert_eq!(dim.refs.len(), 2);
    for reference in &dim.refs {
        assert!(reference.point.is_none(), "a reference to a face, not a point: {reference:?}");
        let wall = s.model.elements.id(reference.id).expect("a reference to a wall");
        assert!(walls.contains(&wall), "{wall} is not one of the walls {walls:?}");
    }
    // The reply's references name walls, not coordinates.
    let edit = run(&mut s, "dimension", json!({"id": d}));
    let refs = edit["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 2);
    let guids: Vec<Value> = walls.iter().map(|&w| serde_json::to_value(s.model.guid(w)).unwrap()).collect();
    for reference in refs {
        assert!(reference.is_object(), "{reference}");
        assert!(guids.contains(&reference["id"]), "{reference} is not one of the walls");
    }
    // Moving the right wall takes the dimension with it: the face-to-face length grows by 1000 mm.
    run(&mut s, "move", json!({"ids": [walls[1]], "by": [1000, 0]}));
    let Some(Element::Dimension(moved)) = s.model.elements.get(d) else { panic!("no dimension {d}") };
    let values: Vec<f64> = s.model.dimension_values(moved).into_iter().map(crate::commands::hundredth).collect();
    assert_eq!(values, vec![4700.0]);
}
