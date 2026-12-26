//! Revit's Rafter or Truss on a roof whose edges were picked on walls (`Roof::rafter_or_truss`, `SketchLine::picked`): the
//! plate height is where the underside meets the wall's inside face (rafter) or outside face (truss), of the face kind the
//! line was picked on (finish, or core with Extend into wall).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, Roof};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn roof_of(s: &Session, id: Id) -> Roof {
    let Some(Element::Roof(r)) = s.model.elements.get(id) else { panic!("no roof {id}") };
    r.clone()
}

/// A box of 200 mm walls, 8000 by 6000 on their centre lines, drawn clockwise so their exterior sides face out: 50 mm of
/// finish each side of a 100 mm core. South, east, north, west.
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

/// A 30° hip roof picked on every wall's `face`, `offset` out from it (its overhang), saying `how` (rafter, truss or none).
fn picked_roof(s: &mut Session, walls: &[Id], face: &str, offset: f64, how: Option<&str>) -> Id {
    let sketch: Vec<Value> = walls.iter().map(|w| json!({"picked": {"wall": w, "face": face, "offset": offset}})).collect();
    let mut p = json!({"sketch": sketch, "slope": 30});
    if let Some(how) = how {
        p["rafter_or_truss"] = json!(how);
    }
    run(s, "roof", p)["id"].as_u64().unwrap_or_default()
}

/// Its underside over (`x`, `y`).
fn under(s: &Session, id: Id, x: f64, y: f64) -> f64 {
    let q = P2(x, y);
    let faces = s.model.roof_faces(&roof_of(s, id)).unwrap();
    faces.iter().filter(|(loops, _)| loops.first().is_some_and(|l| geom::contains(l, q))).map(|(_, p)| p.at(q)).next().unwrap_or(f64::NAN)
}

/// The number of its edge along y = `y` (as `gables` numbers them).
fn edge_at(s: &Session, id: Id, y: f64) -> usize {
    roof_of(s, id).edges().position(|(a, b)| (a.1 - y).abs() < 1e-6 && (b.1 - y).abs() < 1e-6).unwrap_or(usize::MAX)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The roof's plate height: its level's elevation and its offset.
fn plate(s: &Session, id: Id) -> f64 {
    let r = roof_of(s, id);
    s.model.elevation(r.level) + r.offset
}

#[test]
fn a_truss_bears_at_the_outside_face_and_a_rafter_at_the_inside_face() {
    let mut s = Session::new();
    let w = house(&mut s);
    let tan = 30f64.to_radians().tan();
    // Picked on the exterior finish (y -100 on the south wall), no overhang. The inside finish face is at y 100.
    let truss = picked_roof(&mut s, &w, "exterior-finish", 0.0, Some("truss"));
    let rafter = picked_roof(&mut s, &w, "exterior-finish", 0.0, Some("rafter"));
    let neither = picked_roof(&mut s, &w, "exterior-finish", 0.0, None);
    let z = plate(&s, truss);
    assert!(near(under(&s, truss, 4000.0, -100.0 + 1.0), z + tan), "a truss: the plate height at the outside face");
    assert!(near(under(&s, rafter, 4000.0, 100.0), z), "a rafter: the plate height at the inside face");
    assert!(near(under(&s, rafter, 4000.0, -100.0 + 1.0), z - 199.0 * tan), "the rafter's eave lower by the wall's run");
    assert!(near(under(&s, neither, 4000.0, -99.0), under(&s, truss, 4000.0, -99.0)), "none: at the eave, as a truss here");
    // Each eave's height says so too.
    let south = edge_at(&s, rafter, -100.0);
    assert!(near(s.model.eave_height(&roof_of(&s, rafter), south), z - 200.0 * tan));
    assert!(near(s.model.eave_height(&roof_of(&s, truss), edge_at(&s, truss, -100.0)), z));
    assert_eq!(s.model.roof_bearing(&roof_of(&s, rafter), south), Some(200.0));
}

#[test]
fn extend_into_wall_measures_from_the_core_faces_and_an_overhang_moves_the_eave_out() {
    let mut s = Session::new();
    let w = house(&mut s);
    // On the core (y -50 to 50 on the south wall), 600 out.
    let truss = picked_roof(&mut s, &w, "exterior-core", 600.0, Some("truss"));
    let rafter = picked_roof(&mut s, &w, "exterior-core", 600.0, Some("rafter"));
    let z = plate(&s, truss);
    assert!(near(under(&s, truss, 4000.0, -50.0), z), "a truss: at the core's outside face");
    assert!(near(under(&s, rafter, 4000.0, 50.0), z), "a rafter: at the core's inside face");
    assert_eq!(s.model.roof_bearing(&roof_of(&s, truss), edge_at(&s, truss, -650.0)), Some(600.0));
    assert_eq!(s.model.roof_bearing(&roof_of(&s, rafter), edge_at(&s, rafter, -650.0)), Some(700.0));
    // Its plate offset still raises the plate height: all four alike, so the whole roof.
    run(&mut s, "modify", json!({"id": truss, "plate_offsets": [300, 300, 300, 300]}));
    assert!(near(under(&s, truss, 4000.0, -50.0), z + 300.0), "raised 300 at the outside face");
}

#[test]
fn a_line_drawn_by_hand_bears_at_the_eave_and_a_picked_one_follows_its_wall() {
    let mut s = Session::new();
    let w = house(&mut s);
    // Drawn by hand along the outside finish faces: no picks, so the eave datum.
    let drawn = run(
        &mut s,
        "roof",
        json!({"boundary": [[-100, -100], [8100, -100], [8100, 6100], [-100, 6100]], "slope": 30, "rafter_or_truss": "rafter"}),
    )["id"]
        .as_u64()
        .unwrap_or_default();
    assert_eq!(s.model.roof_bearing(&roof_of(&s, drawn), edge_at(&s, drawn, -100.0)), None);
    let rafter = picked_roof(&mut s, &w, "exterior-finish", 0.0, Some("rafter"));
    let south = edge_at(&s, rafter, -100.0);
    assert_eq!(s.model.roof_bearing(&roof_of(&s, rafter), south), Some(200.0));
    // The south wall moved 500 south: the roof's line follows it, and the edge still bears on the wall's inside face.
    run(&mut s, "move", json!({"ids": [w[0]], "by": [0, -500]}));
    let south = edge_at(&s, rafter, -600.0);
    assert_eq!(s.model.roof_bearing(&roof_of(&s, rafter), south), Some(200.0), "followed");
    assert!(under(&s, rafter, 4000.0, 3000.0).is_finite());
}

#[test]
fn rafter_or_truss_is_written_only_when_given_and_refuses_other_words() {
    let mut s = Session::new();
    let w = house(&mut s);
    let none = picked_roof(&mut s, &w, "exterior-finish", 0.0, None);
    let v = serde_json::to_value(roof_of(&s, none)).unwrap();
    assert!(v.get("rafter_or_truss").is_none(), "{v}");
    assert!(v["sketch"][0].get("picked").is_some(), "the roof keeps its picks: {v}");
    let truss = picked_roof(&mut s, &w, "exterior-finish", 0.0, Some("truss"));
    assert_eq!(serde_json::to_value(roof_of(&s, truss)).unwrap()["rafter_or_truss"], json!("truss"));
    let e = s.execute("roof", &json!({"boundary": [[0, 0], [8000, 0], [8000, 6000]], "rafter_or_truss": "girder"})).unwrap_err();
    assert!(e.contains("rafter_or_truss"), "{e}");
}

#[test]
fn a_truss_on_the_finish_faces_of_one_slope_is_the_roof_as_before() {
    let mut s = Session::new();
    let w = house(&mut s);
    let truss = picked_roof(&mut s, &w, "exterior-finish", 0.0, Some("truss"));
    let neither = picked_roof(&mut s, &w, "exterior-finish", 0.0, None);
    assert_eq!(s.model.roof_faces(&roof_of(&s, truss)).unwrap(), s.model.roof_faces(&roof_of(&s, neither)).unwrap());
}

#[test]
fn bearings_that_cannot_be_built_are_left_out_and_never_refuse_a_wall_edit() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Studs", "layers": [
            {"function": "finish", "thickness": 50}, {"function": "structure", "thickness": 100}, {"function": "finish", "thickness": 50}
        ]}),
    );
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Deep studs", "layers": [
            {"function": "finish", "thickness": 50}, {"function": "structure", "thickness": 300}, {"function": "finish", "thickness": 50}
        ]}),
    );
    // The south side two walls in one line, so two edges of the roof in one line.
    let r =
        run(&mut s, "wall", json!({"points": [[0, 0], [0, 6000], [8000, 6000], [8000, 0], [4000, 0]], "closed": true, "type": "Studs"}));
    let w: Vec<Id> = r["ids"].as_array().map(|ids| ids.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    assert_eq!(w.len(), 5);
    let roof = picked_roof(&mut s, &w, "exterior-finish", 0.0, Some("rafter"));
    assert!(!s.model.roof_bearings_held(&roof_of(&s, roof)), "alike, the two in-line eaves build");
    // A deeper wall under one of them: its line is off its face now, so that eave is at the datum and its neighbour in line
    // at the rafter's bearing. The type change goes through, and the bearings are left out, saying so.
    run(&mut s, "modify", json!({"ids": [w[4]], "type": "Deep studs"}));
    let r = roof_of(&s, roof);
    assert!(s.model.roof_bearings_held(&r));
    assert!(s.model.roof_faces(&r).is_ok_and(|f| !f.is_empty()));
    let said = run(&mut s, "elements", json!({"category": "roof"}));
    let note = said["elements"][0]["bearing_note"].as_str().unwrap_or_default().to_string();
    assert!(note.contains("Rafter or Truss"), "{said}");
}

#[test]
fn walls_attached_to_the_roof_picked_on_them_stop_under_it_as_revit_draws_a_pick_walls_roof() {
    // The roof bears on its walls' faces and the walls' tops follow the roof: where a face lies is read in plan, so the
    // two don't ask each other round in a circle.
    let mut s = Session::new();
    let w = house(&mut s);
    let rafter = picked_roof(&mut s, &w, "exterior-core", 450.0, Some("rafter"));
    run(&mut s, "modify", json!({"ids": w, "attach_top": rafter}));
    let r = roof_of(&s, rafter);
    let south = edge_at(&s, rafter, -500.0);
    assert_eq!(s.model.roof_bearing(&r, south), Some(550.0), "still at the core's inside face");
    let z = plate(&s, rafter);
    assert!(near(under(&s, rafter, 4000.0, 50.0), z), "the plate height at the core's inside face");
    // The walls stand under it, and the 3D view builds them.
    let Some(Element::Wall(south_wall)) = s.model.elements.get(w[0]) else { panic!("no wall") };
    let (base, top) = crate::walls::heights(&s.model, south_wall);
    assert!(base.is_finite() && top.is_finite() && top > base, "a wall of a height: {base}..{top}");
    let key = s.model.elements.id(w[0]).unwrap();
    assert!(crate::view3d::shaded(&s.model).iter().any(|x| x.owner() == key), "the wall drawn in 3D");
}

#[test]
fn a_fascia_hangs_at_the_eave_a_rafter_or_a_truss_is_brought_down_to() {
    // 600 of overhang at 30°: a rafter's eave is that and the wall under the plate height, and its fascia with it.
    let mut s = Session::new();
    let w = house(&mut s);
    run(
        &mut s,
        "family",
        json!({"name": "Board", "category": "profile", "types": {"Std": {}},
               "profile": [{"start": [0, 0], "end": [0, -200]}, {"start": [0, -200], "end": [40, -200]},
                           {"start": [40, -200], "end": [40, 0]}, {"start": [40, 0], "end": [0, 0]}]}),
    );
    run(&mut s, "type", json!({"category": "fascia", "name": "Board", "profile": "Board", "profile_type": "Std"}));
    let tan = 30f64.to_radians().tan();
    for (how, in_from) in [(Some("rafter"), 800.0), (Some("truss"), 600.0), (None, 0.0)] {
        let id = picked_roof(&mut s, &w, "exterior-finish", 600.0, how);
        run(&mut s, "fascia", json!({"roof": id, "type": "Board"}));
        let want = plate(&s, id) - in_from * tan;
        let built = crate::fascia::built(&s.model, id);
        assert_eq!(built.len(), 4, "{how:?}: one run an eave");
        assert!(built.iter().all(|b| near(b.top, want)), "{how:?}: {} not {want}", built[0].top);
        assert!(near(want, under(&s, id, 4000.0, -699.999) - 0.001 * tan), "{how:?}: the roof's underside at its eave");
    }
}
