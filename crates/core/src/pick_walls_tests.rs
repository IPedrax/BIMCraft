//! Floors sketched with Pick Walls (#680): each picked edge remembers its wall, the face it was picked on and its offset,
//! and stays on that face as the wall moves or its type changes, as Revit's do.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

/// A box of 200 mm walls, 8000 by 6000 on their centre lines, drawn clockwise so their exterior (left) sides face out: 50 mm of
/// finish each side of a 100 mm core, so the core's exterior face is 50 mm out from the centre line. South, east, north, west.
fn house(s: &mut Session) -> Vec<Id> {
    run(
        s,
        "type",
        json!({"category": "wall", "name": "Studs", "layers": [
            {"function": "finish", "thickness": 50},
            {"function": "structure", "thickness": 100},
            {"function": "finish", "thickness": 50}
        ]}),
    );
    let r = run(s, "wall", json!({"points": [[0, 0], [0, 6000], [8000, 6000], [8000, 0]], "closed": true, "type": "Studs"}));
    let ids: Vec<Id> = r["ids"].as_array().map(|ids| ids.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    ids.into_iter().rev().collect()
}

/// The floor picked on each wall's `face`, as Pick Walls makes it: the lines given by their walls alone.
fn picked_floor(s: &mut Session, walls: &[Id], face: &str) -> Id {
    let sketch: Vec<Value> = walls.iter().map(|w| json!({"picked": {"wall": w, "face": face}})).collect();
    run(s, "floor", json!({"sketch": sketch}))["id"].as_u64().unwrap_or_default()
}

fn floor(s: &Session, id: Id) -> crate::model::Floor {
    match s.model.elements.get(id) {
        Some(Element::Floor(f)) => f.clone(),
        other => panic!("{id} is {other:?}"),
    }
}

fn area(s: &Session, id: Id) -> f64 {
    crate::geom::area(&floor(s, id).boundary).abs() / 1e6
}

fn has_corner(s: &Session, id: Id, at: P2) -> bool {
    floor(s, id).boundary.iter().any(|p| p.dist(at) < 1e-6)
}

#[test]
fn a_floor_picked_on_the_walls_core_faces_lies_on_them_and_keeps_its_picks() {
    let mut s = Session::new();
    let w = house(&mut s);
    let f = picked_floor(&mut s, &w, "exterior-core");
    assert!((area(&s, f) - 8.1 * 6.1).abs() < 1e-6, "{}", area(&s, f));
    assert!(has_corner(&s, f, P2(8050.0, -50.0)), "{:?}", floor(&s, f).boundary);
    // Each line keeps the wall it was picked on, by GUID, its face and its offset, in the file and in what `elements` says.
    let fl = floor(&s, f);
    for (line, wall) in fl.sketch.iter().zip(&w) {
        let p = line.picked.as_ref().expect("a picked line");
        assert_eq!(p.wall, s.model.guid(*wall));
        assert_eq!(p.face, crate::walls::Face::ExteriorCore);
    }
    let said = crate::commands::element_json(&s.model, f);
    assert_eq!(said["sketch"][0]["picked"]["face"], json!("exterior-core"), "{said}");
    let back: crate::model::Floor = serde_json::from_value(serde_json::to_value(&fl).unwrap_or_default()).expect("reads back");
    assert_eq!(back, fl);
    // The interior core faces and the finish faces, as the face named says; an offset moves the line out from the face.
    let inside = picked_floor(&mut s, &w, "interior-core");
    assert!((area(&s, inside) - 7.9 * 5.9).abs() < 1e-6, "{}", area(&s, inside));
    let sketch: Vec<Value> = w.iter().map(|w| json!({"picked": {"wall": w, "face": "exterior-finish", "offset": 25}})).collect();
    let out = run(&mut s, "floor", json!({"sketch": sketch}))["id"].as_u64().unwrap_or_default();
    assert!((area(&s, out) - 8.25 * 6.25).abs() < 1e-6, "{}", area(&s, out));
}

#[test]
fn a_picked_edge_follows_its_wall_when_the_wall_moves() {
    let mut s = Session::new();
    let w = house(&mut s);
    let f = picked_floor(&mut s, &w, "exterior-core");
    run(&mut s, "move", json!({"ids": [w[1]], "by": [1000, 0]}));
    assert!((area(&s, f) - 9.1 * 6.1).abs() < 1e-6, "{}", area(&s, f));
    assert!(has_corner(&s, f, P2(9050.0, 6050.0)), "{:?}", floor(&s, f).boundary);
    // In the same step: one undo puts both back.
    run(&mut s, "undo", json!({}));
    assert!((area(&s, f) - 8.1 * 6.1).abs() < 1e-6, "{}", area(&s, f));
}

#[test]
fn a_picked_edge_stays_on_the_core_face_when_the_walls_type_changes() {
    let mut s = Session::new();
    let w = house(&mut s);
    let f = picked_floor(&mut s, &w, "exterior-core");
    // Thicker siding on the east wall: its core face stays where it was, the finish moves out.
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Studs, thick siding", "layers": [
            {"function": "finish", "thickness": 150},
            {"function": "structure", "thickness": 100},
            {"function": "finish", "thickness": 50}
        ]}),
    );
    run(&mut s, "modify", json!({"ids": [w[1]], "type": "Studs, thick siding"}));
    let east = s.model.wall(w[1]).cloned().expect("the east wall");
    let core = crate::walls::core_faces(&s.model, &east).expect("a core").0;
    let x = 8000.0 + core;
    let xs: Vec<f64> = floor(&s, f).boundary.iter().map(|p| p.0).collect();
    assert!(xs.iter().any(|v| (v - x).abs() < 1e-6), "the east edge at {x}: {xs:?}");
    // Editing the type every wall has moves every edge with its core.
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Studs", "layers": [
            {"function": "finish", "thickness": 50},
            {"function": "structure", "thickness": 140},
            {"function": "finish", "thickness": 50}
        ]}),
    );
    let fl = floor(&s, f);
    assert!(fl.boundary.iter().any(|p| (p.1 + 70.0).abs() < 1e-6), "the south edge on the wider core: {:?}", fl.boundary);
}

#[test]
fn a_drawn_line_meeting_a_picked_edge_runs_on_to_meet_it_again() {
    let mut s = Session::new();
    let w = house(&mut s);
    // South, east and west picked; the north edge drawn by hand along the north wall's core face.
    let sketch = json!([
        {"picked": {"wall": w[0], "face": "exterior-core"}},
        {"picked": {"wall": w[1], "face": "exterior-core"}},
        {"start": [8050, 6050], "end": [-50, 6050]},
        {"picked": {"wall": w[3], "face": "exterior-core"}},
    ]);
    let f = run(&mut s, "floor", json!({"sketch": sketch}))["id"].as_u64().unwrap_or_default();
    assert!(floor(&s, f).sketch[2].picked.is_none(), "a drawn line isn't picked");
    run(&mut s, "move", json!({"ids": [w[1]], "by": [500, 0]}));
    let north = &floor(&s, f).sketch[2];
    let ends = [north.start(), north.end()];
    assert!(ends.iter().any(|p| p.dist(P2(8550.0, 6050.0)) < 1e-6), "{ends:?}");
    assert!(ends.iter().any(|p| p.dist(P2(-50.0, 6050.0)) < 1e-6), "{ends:?}");
    // The north wall moving moves nothing: that edge was drawn, not picked.
    let before = floor(&s, f);
    run(&mut s, "move", json!({"ids": [w[2]], "by": [0, 300]}));
    assert_eq!(floor(&s, f).boundary, before.boundary);
}

#[test]
fn a_floor_moved_off_its_walls_lets_them_go_and_a_wall_deleted_leaves_its_edge() {
    let mut s = Session::new();
    let w = house(&mut s);
    let f = picked_floor(&mut s, &w, "exterior-core");
    // Moved on its own, it no longer lies on the walls: as a line drawn by hand, it's no longer picked.
    run(&mut s, "move", json!({"ids": [f], "by": [300, 500]}));
    assert!(floor(&s, f).sketch.iter().all(|l| l.picked.is_none()), "{:?}", floor(&s, f).sketch);
    let before = floor(&s, f);
    run(&mut s, "move", json!({"ids": [w[1]], "by": [1000, 0]}));
    assert_eq!(floor(&s, f).boundary, before.boundary);
    // Moved with its walls, it keeps them.
    let g = picked_floor(&mut s, &w, "interior-core");
    run(&mut s, "move", json!({"ids": [g, w[0], w[1], w[2], w[3]], "by": [0, 300]}));
    assert!(floor(&s, g).sketch.iter().all(|l| l.picked.is_some()), "{:?}", floor(&s, g).sketch);
    // A wall deleted: its edge stays where it was, no longer picked; the others still follow theirs.
    let was = floor(&s, g);
    run(&mut s, "delete", json!({"ids": [w[2]]}));
    let now = floor(&s, g);
    assert_eq!(now.boundary, was.boundary);
    assert!(now.sketch[2].picked.is_none() && now.sketch[0].picked.is_some(), "{:?}", now.sketch);
}

#[test]
fn edit_boundary_keeps_the_picks_it_is_given_and_picks_are_refused_where_they_mean_nothing() {
    let mut s = Session::new();
    let w = house(&mut s);
    let f = picked_floor(&mut s, &w, "exterior-core");
    // Sent back as they are, by id, the lines stay picked; a line sent without its pick is drawn.
    let mut lines = serde_json::to_value(&floor(&s, f).sketch).unwrap_or_default();
    if let Some(l) = lines.get_mut(0).and_then(Value::as_object_mut) {
        l.remove("picked");
    }
    run(&mut s, "edit_boundary", json!({"id": f, "sketch": lines}));
    let fl = floor(&s, f);
    assert!(fl.sketch[0].picked.is_none() && fl.sketch[1].picked.is_some(), "{:?}", fl.sketch);
    // A wall by its GUID, as a file names it.
    let g = s.model.guid(w[0]);
    let sketch: Vec<Value> = w.iter().map(|w| json!({"picked": {"wall": s.model.guid(*w), "face": "exterior-core"}})).collect();
    run(&mut s, "floor", json!({"sketch": sketch}));
    // What can't be picked says why.
    let e = err(&mut s, "floor", json!({"sketch": [{"picked": {"wall": 1, "face": "exterior-core"}}]}));
    assert!(e.contains("wall") && e.contains('1'), "{e}");
    let level = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).map(|(id, _)| *id).unwrap_or_default();
    let e = err(&mut s, "floor", json!({"sketch": [{"picked": {"wall": level, "face": "exterior-core"}}]}));
    assert!(e.contains("isn't a wall"), "{e}");
    let e = err(&mut s, "floor", json!({"sketch": [{"picked": {"wall": w[0], "face": "middle"}}]}));
    assert!(e.contains("exterior-core") && e.contains("middle"), "{e}");
    let e = err(&mut s, "floor", json!({"sketch": [{"picked": {"wall": w[0], "face": "exterior-core", "offset": 1e12}}]}));
    assert!(e.contains("offset"), "{e}");
    let ceiling = json!([
        {"picked": {"wall": g, "face": "exterior-core"}, "start": [0, 0], "end": [1000, 0]},
        {"start": [1000, 0], "end": [1000, 1000]},
        {"start": [1000, 1000], "end": [0, 0]},
    ]);
    let e = err(&mut s, "ceiling", json!({"sketch": ceiling}));
    assert!(e.contains("floor"), "{e}");
}

#[test]
fn a_picked_edge_follows_a_wall_that_a_locked_dimension_moved() {
    let mut s = Session::new();
    let w = house(&mut s);
    let f = picked_floor(&mut s, &w, "exterior-core");
    // West wall to east wall, locked: the east wall goes where the west wall goes.
    let d = run(&mut s, "dimension", json!({"refs": [{"id": w[3]}, {"id": w[1]}], "at": [4000, -1000]}))["id"].as_u64().unwrap_or_default();
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": [0]}));
    run(&mut s, "move", json!({"ids": [w[3]], "by": [-500, 0]}));
    let east = s.model.wall(w[1]).cloned().expect("east");
    assert!((east.start.0 - 7500.0).abs() < 1e-6, "the lock moved the east wall: {:?}", east.start);
    let xs: Vec<f64> = floor(&s, f).boundary.iter().map(|p| p.0).collect();
    let lo = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!((lo + 550.0).abs() < 1e-6, "west edge on the west wall's core face: {lo}");
    assert!((hi - 7550.0).abs() < 1e-6, "east edge on the east wall's core face, where the lock put it: {hi}");
}

#[test]
fn a_floor_pasted_without_its_walls_lets_them_go_and_one_pasted_with_them_follows_the_copies() {
    let mut s = Session::new();
    let w = house(&mut s);
    let f = picked_floor(&mut s, &w, "exterior-core");
    run(&mut s, "level", json!({"name": "L2", "elevation": 3000}));
    let new_floor = |s: &Session, old: &[Id]| -> Id {
        s.model.elements.iter().find(|(id, e)| matches!(e, Element::Floor(_)) && !old.contains(id)).map(|(id, _)| *id).unwrap_or_default()
    };
    // The floor alone: its edges stay where they are, drawn, and the walls below no longer move it.
    run(&mut s, "copy_to_clipboard", json!({"ids": [f], "view": 100000}));
    run(&mut s, "paste", json!({"mode": "levels", "levels": ["L2"]}));
    let alone = new_floor(&s, &[f]);
    assert!((area(&s, alone) - 8.1 * 6.1).abs() < 1e-6);
    assert!(floor(&s, alone).sketch.iter().all(|l| l.picked.is_none()), "{:?}", floor(&s, alone).sketch);
    assert_eq!(floor(&s, f).sketch.iter().filter(|l| l.picked.is_some()).count(), 4, "the original keeps its picks");
    run(&mut s, "move", json!({"ids": [w[1]], "by": [1000, 0]}));
    assert!((area(&s, alone) - 8.1 * 6.1).abs() < 1e-6, "the pasted floor stays put");
    assert!((area(&s, f) - 9.1 * 6.1).abs() < 1e-6, "the original follows its wall");
    run(&mut s, "undo", json!({}));
    // With its walls: the copy's picks name the copied walls, which move it, and the walls below don't.
    let mut all = w.clone();
    all.push(f);
    run(&mut s, "copy_to_clipboard", json!({"ids": all, "view": 100000}));
    let pasted = run(&mut s, "paste", json!({"mode": "levels", "levels": ["L2"]}));
    let up = new_floor(&s, &[f, alone]);
    let copies: Vec<Id> =
        pasted["ids"].as_array().map(|v| v.iter().filter_map(Value::as_u64).filter(|id| *id != up).collect()).unwrap_or_default();
    assert_eq!(copies.len(), 4, "{pasted}");
    let named: Vec<crate::ids::Guid> = floor(&s, up).sketch.iter().filter_map(|l| l.picked.as_ref().map(|p| p.wall)).collect();
    assert_eq!(named.len(), 4);
    assert!(named.iter().all(|g| copies.iter().any(|c| s.model.guid(*c) == *g)), "the copy's picks name the copied walls");
    run(&mut s, "move", json!({"ids": [w[1]], "by": [1000, 0]}));
    assert!((area(&s, up) - 8.1 * 6.1).abs() < 1e-6, "the walls below don't move the copy");
}

/// How a house is copied: Copy along two of its walls, along the other two and across them all, a mirror image, a turned
/// copy, and the second copy of a row (an ungrouped array).
fn copied(s: &mut Session, how: &str, ids: &[Id]) -> Vec<Id> {
    let (c, p) = match how {
        "along x" => ("copy", json!({"ids": ids, "by": [20000, 0]})),
        "along y" => ("copy", json!({"ids": ids, "by": [0, 15000]})),
        "across" => ("copy", json!({"ids": ids, "by": [20000, 15000]})),
        "mirror" => ("mirror", json!({"ids": ids, "axis": [[20000, 0], [20000, 1000]], "copy": true})),
        "rotate" => ("rotate", json!({"ids": ids, "about": [20000, 0], "angle": 90, "copy": true})),
        "row" => {
            run(s, "copy", json!({"ids": ids, "by": [20000, 0]}));
            ("copy", json!({"ids": ids, "by": [40000, 0]}))
        }
        _ => panic!("{how}"),
    };
    let r = run(s, c, p);
    r["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

const WAYS: [&str; 6] = ["along x", "along y", "across", "mirror", "rotate", "row"];

/// Moves wall `w` 500 mm off the middle of floor `f`.
fn push_out(s: &mut Session, w: Id, f: Id) {
    let b = floor(s, f).boundary;
    let middle = b.iter().fold(P2(0.0, 0.0), |a, p| a + *p) * (1.0 / b.len() as f64);
    let wall = s.model.wall(w).cloned().expect("a wall");
    let across = (wall.end - wall.start).unit().perp();
    let out = if across.dot(wall.start - middle) > 0.0 { across } else { across * -1.0 };
    run(s, "move", json!({"ids": [w], "by": [(out.0 * 500.0).round(), (out.1 * 500.0).round()]}));
}

fn picks(s: &Session, f: Id) -> Vec<crate::ids::Guid> {
    floor(s, f).sketch.iter().filter_map(|l| l.picked.as_ref().map(|p| p.wall)).collect()
}

#[test]
fn a_floor_copied_with_its_walls_follows_the_copies_and_never_the_originals() {
    for how in WAYS {
        let mut s = Session::new();
        let w = house(&mut s);
        let f = picked_floor(&mut s, &w, "exterior-core");
        let made = copied(&mut s, how, &[w.as_slice(), &[f]].concat());
        let (walls, copy) = (&made[..4], made[4]);
        let named = picks(&s, copy);
        assert_eq!(named.len(), 4, "{how}: the copy keeps its four picks");
        assert!(walls.iter().all(|c| named.contains(&s.model.guid(*c))), "{how}: they name the copied walls");
        assert!((area(&s, copy) - 8.1 * 6.1).abs() < 1e-3, "{how}: {}", area(&s, copy));
        // The original's south wall moves the original floor alone.
        let was = floor(&s, copy).boundary;
        push_out(&mut s, w[0], f);
        assert!((area(&s, f) - 8.1 * 6.6).abs() < 1e-3, "{how}: the original follows its wall: {}", area(&s, f));
        assert_eq!(floor(&s, copy).boundary, was, "{how}: the copy stays put");
        // The copy's south wall moves the copy alone.
        let was = floor(&s, f).boundary;
        push_out(&mut s, walls[0], copy);
        assert!((area(&s, copy) - 8.1 * 6.6).abs() < 1e-3, "{how}: the copy follows its own wall: {}", area(&s, copy));
        assert_eq!(floor(&s, f).boundary, was, "{how}: the original stays put");
    }
}

#[test]
fn a_floor_copied_without_a_wall_lets_that_wall_go() {
    for how in WAYS {
        let mut s = Session::new();
        let w = house(&mut s);
        let f = picked_floor(&mut s, &w, "exterior-core");
        let alone = copied(&mut s, how, &[f])[0];
        assert_eq!(picks(&s, alone), [], "{how}: copied alone, its edges are drawn");
        assert_eq!(picks(&s, f).len(), 4, "{how}: the original keeps its picks");
        // With one wall of the four, it keeps that one.
        let made = copied(&mut s, how, &[w[0], f]);
        let some = made[1];
        assert_eq!(picks(&s, some), [s.model.guid(made[0])], "{how}: copied with one wall");
        let was = (floor(&s, alone).boundary, floor(&s, some).boundary);
        for wall in &w {
            push_out(&mut s, *wall, f);
        }
        assert!((area(&s, f) - 9.1 * 7.1).abs() < 1e-3, "{how}: {}", area(&s, f));
        assert_eq!((floor(&s, alone).boundary, floor(&s, some).boundary), was, "{how}: the copies stay put");
        push_out(&mut s, made[0], some);
        assert!((area(&s, some) - 8.1 * 6.6).abs() < 1e-3, "{how}: it follows the wall copied with it: {}", area(&s, some));
    }
}
