//! A roof picked on walls follows them, as a floor does (`pick_walls::follow`): the user checked in Revit 2027 that the eave
//! moves with a moved wall and with a thicker type, and that the overhang stays the same out from the face.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id, Roof};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn roof_of(s: &Session, id: Id) -> Roof {
    let Some(Element::Roof(r)) = s.model.elements.get(id) else { panic!("no roof {id}") };
    r.clone()
}

/// A box of 200 mm walls (50 finish, 100 core, 50 finish), 8000 by 6000 on their centre lines, exteriors out, and a thicker
/// type (300 finish outside). South, east, north, west.
fn house(s: &mut Session) -> Vec<Id> {
    for (name, outside) in [("Studs", 50), ("Studs, thick siding", 300)] {
        run(
            s,
            "type",
            json!({"category": "wall", "name": name, "layers": [
                {"function": "finish", "thickness": outside}, {"function": "structure", "thickness": 100},
                {"function": "finish", "thickness": 50}
            ]}),
        );
    }
    let r = run(s, "wall", json!({"points": [[0, 0], [0, 6000], [8000, 6000], [8000, 0]], "closed": true, "type": "Studs"}));
    let ids: Vec<Id> = r["ids"].as_array().map(|ids| ids.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    ids.into_iter().rev().collect()
}

/// A rafter roof picked on every wall's exterior finish, 600 out (its overhang).
fn roof(s: &mut Session, walls: &[Id]) -> Id {
    let sketch: Vec<Value> = walls.iter().map(|w| json!({"picked": {"wall": w, "face": "exterior-finish", "offset": 600}})).collect();
    run(s, "roof", json!({"sketch": sketch, "slope": 30, "rafter_or_truss": "rafter"}))["id"].as_u64().unwrap_or_default()
}

/// The roof's edge along y = `y`, if it has one.
fn edge_at(r: &Roof, y: f64) -> Option<usize> {
    r.edges().position(|(a, b)| (a.1 - y).abs() < 1e-6 && (b.1 - y).abs() < 1e-6)
}

#[test]
fn a_moved_wall_takes_its_eave_with_it_and_the_edge_keeps_what_it_had() {
    let mut s = Session::new();
    let w = house(&mut s);
    let id = roof(&mut s, &w);
    // The south eave 600 out from the south wall's exterior finish (y -100): y -700. Raise its plate 300.
    let south = edge_at(&roof_of(&s, id), -700.0).expect("the south eave at y -700");
    let mut plates = vec![0.0; roof_of(&s, id).edges().count()];
    plates[south] = 300.0;
    run(&mut s, "modify", json!({"id": id, "plate_offsets": plates}));
    run(&mut s, "move", json!({"ids": [w[0]], "by": [0, -500]}));
    let r = roof_of(&s, id);
    let south = edge_at(&r, -1200.0).expect("the south eave moved 500 with its wall");
    assert_eq!(r.plate_offsets.get(south), Some(&300.0), "the plate offset stays with its edge: {:?}", r.plate_offsets);
    assert_eq!(s.model.roof_bearing(&r, south), Some(800.0), "still bearing on the wall's inside face");
    assert!(r.sketch.iter().all(|l| l.picked.is_some()), "every line still picked");
}

#[test]
fn a_thicker_wall_type_moves_its_eave_out_by_the_finish_and_keeps_the_overhang() {
    let mut s = Session::new();
    let w = house(&mut s);
    let id = roof(&mut s, &w);
    run(&mut s, "modify", json!({"ids": [w[0]], "type": "Studs, thick siding"}));
    let r = roof_of(&s, id);
    // The exterior finish moved out by the thicker siding: the eave 600 out from where it is now.
    let face = crate::walls::face_line(&s.model, w[0], crate::walls::Face::ExteriorFinish, 0.0).expect("its face");
    let y = face.start().1 - 600.0;
    assert!(y < -700.0 - 1.0, "the face moved out: {y}");
    assert!(edge_at(&r, y).is_some(), "the south eave at y {y}: {:?}", r.boundary);
    assert!(edge_at(&r, -700.0).is_none());
}

#[test]
fn a_gable_stays_a_gable_and_a_deleted_wall_leaves_its_edge_drawn() {
    let mut s = Session::new();
    let w = house(&mut s);
    let id = roof(&mut s, &w);
    let east = roof_of(&s, id).edges().position(|(a, b)| (a.0 - 8700.0).abs() < 1e-6 && (b.0 - 8700.0).abs() < 1e-6).unwrap();
    run(&mut s, "modify", json!({"id": id, "gables": [east]}));
    run(&mut s, "move", json!({"ids": [w[1]], "by": [250, 0]}));
    let r = roof_of(&s, id);
    let east = r.edges().position(|(a, b)| (a.0 - 8950.0).abs() < 1e-6 && (b.0 - 8950.0).abs() < 1e-6).expect("moved east");
    assert_eq!(r.gables, vec![east], "the gable moved with its edge");
    let said = run(&mut s, "delete", json!({"ids": [w[2]]}));
    assert!(said.to_string().contains("is gone"), "{said}");
    let r = roof_of(&s, id);
    assert_eq!(r.sketch.iter().filter(|l| l.picked.is_none()).count(), 1, "the north line drawn now");
    assert!(s.model.roof_faces(&r).is_ok_and(|f| !f.is_empty()));
}

#[test]
fn a_roof_given_an_overhang_over_picked_lines_keeps_it_out_from_the_face_as_its_wall_moves() {
    let mut s = Session::new();
    let w = house(&mut s);
    let sketch: Vec<Value> = w.iter().map(|w| json!({"picked": {"wall": w, "face": "exterior-finish"}})).collect();
    let id = run(&mut s, "roof", json!({"sketch": sketch, "slope": 30, "overhang": 600, "rafter_or_truss": "rafter"}))["id"]
        .as_u64()
        .unwrap_or_default();
    let r = roof_of(&s, id);
    assert!(r.sketch.iter().all(|l| l.picked.is_some_and(|p| p.offset == 600.0)), "the overhang is the picks' offset");
    assert!(edge_at(&r, -700.0).is_some(), "the south eave 600 out from the face: {:?}", r.boundary);
    run(&mut s, "move", json!({"ids": [w[0]], "by": [0, -500]}));
    let r = roof_of(&s, id);
    let south = edge_at(&r, -1200.0).expect("the eave moved with its wall, 600 out still");
    assert_eq!(s.model.roof_bearing(&r, south), Some(800.0), "still bearing on the wall's inside face");
}

#[test]
fn an_overhang_goes_out_from_the_roof_on_a_drawn_line_and_on_an_inside_face_too() {
    // Three walls picked, the east on its inside face, and the north edge drawn: 600 of overhang moves all four out.
    let mut s = Session::new();
    let w = house(&mut s);
    let sketch = json!([
        {"start": [-100, -100], "end": [7900, -100], "picked": {"wall": w[0], "face": "exterior-finish"}},
        {"start": [7900, -100], "end": [7900, 6100], "picked": {"wall": w[1], "face": "interior-finish"}},
        {"start": [7900, 6100], "end": [-100, 6100]},
        {"start": [-100, 6100], "end": [-100, -100], "picked": {"wall": w[3], "face": "exterior-finish"}},
    ]);
    let id = run(&mut s, "roof", json!({"sketch": sketch, "slope": 30, "overhang": 600}))["id"].as_u64().unwrap_or_default();
    let r = roof_of(&s, id);
    let b = crate::geom::ring_box(&r.boundary, 0.0);
    assert!(b.iter().zip([-700.0, -700.0, 8500.0, 6700.0]).all(|(a, b)| (a - b).abs() < 1e-6), "{b:?}");
    assert_eq!(r.sketch.iter().filter(|l| l.picked.is_some()).count(), 3);
    run(&mut s, "move", json!({"ids": [w[1]], "by": [300, 0]}));
    let b = crate::geom::ring_box(&roof_of(&s, id).boundary, 0.0);
    assert!((b[2] - 8800.0).abs() < 1e-6 && (b[3] - 6700.0).abs() < 1e-6, "{b:?}");
}

#[test]
fn a_roof_pasted_without_its_walls_lets_them_go_and_one_pasted_with_them_follows_the_copies() {
    let mut s = Session::new();
    let w = house(&mut s);
    let id = roof(&mut s, &w);
    run(&mut s, "level", json!({"name": "L2", "elevation": 3000}));
    let new_roof = |s: &Session, old: &[Id]| -> Id {
        s.model.elements.iter().find(|(i, e)| matches!(e, Element::Roof(_)) && !old.contains(i)).map(|(i, _)| *i).unwrap_or_default()
    };
    // The roof alone: its edges stay where they are, drawn, and the walls below no longer move it.
    run(&mut s, "copy_to_clipboard", json!({"ids": [id], "view": 100000}));
    run(&mut s, "paste", json!({"mode": "levels", "levels": ["L2"]}));
    let alone = new_roof(&s, &[id]);
    assert!(roof_of(&s, alone).sketch.iter().all(|l| l.picked.is_none()));
    run(&mut s, "move", json!({"ids": [w[0]], "by": [0, -500]}));
    assert!(edge_at(&roof_of(&s, alone), -700.0).is_some(), "the pasted roof stays put");
    assert!(edge_at(&roof_of(&s, id), -1200.0).is_some(), "the original follows its wall");
    run(&mut s, "undo", json!({}));
    // With its walls: the copy's picks name the copied walls, and the walls below don't move it.
    let mut all = w.clone();
    all.push(id);
    run(&mut s, "copy_to_clipboard", json!({"ids": all, "view": 100000}));
    run(&mut s, "paste", json!({"mode": "levels", "levels": ["L2"]}));
    let up = new_roof(&s, &[id, alone]);
    let named: Vec<crate::ids::Guid> = roof_of(&s, up).sketch.iter().filter_map(|l| l.picked.map(|p| p.wall)).collect();
    assert_eq!(named.len(), 4);
    assert!(named.iter().all(|g| !w.iter().any(|o| s.model.guid(*o) == *g)), "the copy's picks name the copies");
    run(&mut s, "move", json!({"ids": [w[0]], "by": [0, -500]}));
    assert!(edge_at(&roof_of(&s, up), -700.0).is_some(), "the walls below don't move the copy");
}

#[test]
fn a_roof_copied_with_its_walls_follows_the_copies_and_one_copied_alone_follows_none() {
    let across = |r: &Roof| {
        let (xs, ys): (Vec<f64>, Vec<f64>) = r.boundary.iter().map(|p| (p.0, p.1)).unzip();
        let long = |v: &[f64]| v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min);
        (long(&xs), long(&ys))
    };
    let is = |r: &Roof, x: f64, y: f64| (across(r).0 - x).abs() < 1e-3 && (across(r).1 - y).abs() < 1e-3;
    for (how, extra) in [
        ("copy", json!({"by": [20000, 0]})),
        ("copy", json!({"by": [0, 15000]})),
        ("mirror", json!({"axis": [[20000, 0], [20000, 1000]], "copy": true})),
    ] {
        let mut s = Session::new();
        let w = house(&mut s);
        let id = roof(&mut s, &w);
        let copied = |s: &mut Session, ids: &[Id]| -> Vec<Id> {
            let mut p = extra.clone();
            p["ids"] = json!(ids);
            run(s, how, p)["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
        };
        let made = copied(&mut s, &[w.as_slice(), &[id]].concat());
        let (walls, with) = (made[..4].to_vec(), made[4]);
        let alone = copied(&mut s, &[id])[0];
        let named: Vec<_> = roof_of(&s, with).sketch.iter().filter_map(|l| l.picked.as_ref().map(|p| p.wall)).collect();
        assert!(named.len() == 4 && walls.iter().all(|c| named.contains(&s.model.guid(*c))), "{how} {extra}: on the copied walls");
        assert!(roof_of(&s, alone).sketch.iter().all(|l| l.picked.is_none()), "{how} {extra}: copied alone, drawn");
        // The house's own south wall takes its own roof only.
        let was = (roof_of(&s, with).boundary, roof_of(&s, alone).boundary);
        run(&mut s, "move", json!({"ids": [w[0]], "by": [0, -500]}));
        assert!(is(&roof_of(&s, id), 9400.0, 7900.0), "{how} {extra}: {:?}", across(&roof_of(&s, id)));
        assert_eq!((roof_of(&s, with).boundary, roof_of(&s, alone).boundary), was, "{how} {extra}: the copies stay put");
        // The copy's own takes the copy, its overhang kept.
        let was = roof_of(&s, id).boundary;
        run(&mut s, "move", json!({"ids": [walls[0]], "by": [0, -500]}));
        assert!(is(&roof_of(&s, with), 9400.0, 7900.0), "{how} {extra}: {:?}", across(&roof_of(&s, with)));
        assert_eq!(roof_of(&s, id).boundary, was, "{how} {extra}: the original stays put");
    }
}
