//! A roof picked on walls follows them, as a floor does (`pick_walls::follow`): the user checked in Revit 2027 that the eave
//! moves with a moved wall and with a thicker type, and that the overhang stays the same out from the face.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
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
    house_types(s);
    let r = run(s, "wall", json!({"points": [[0, 0], [0, 6000], [8000, 6000], [8000, 0]], "closed": true, "type": "Studs"}));
    let ids: Vec<Id> = r["ids"].as_array().map(|ids| ids.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    ids.into_iter().rev().collect()
}

/// The two wall types.
fn house_types(s: &mut Session) {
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

/// A house with a half round south end, its other three walls straight, exteriors out: the west, north and east walls, then the
/// round one; and a roof picked on them all, 600 out, the round end's many edges before the north edge in its footprint.
fn round_house(s: &mut Session) -> (Vec<Id>, Id) {
    house_types(s);
    let mut walls: Vec<Id> = Vec::new();
    for p in [
        json!({"points": [[0, 0], [0, 6000]], "type": "Studs"}),
        json!({"points": [[0, 6000], [8000, 6000]], "type": "Studs"}),
        json!({"points": [[8000, 6000], [8000, 0]], "type": "Studs"}),
        json!({"points": [[8000, 0], [0, 0]], "arc": -180, "type": "Studs"}),
    ] {
        walls.push(run(s, "wall", p)["ids"][0].as_u64().unwrap());
    }
    let sketch: Vec<Value> = walls.iter().map(|w| json!({"picked": {"wall": w, "face": "exterior-finish", "offset": 600}})).collect();
    let id = run(s, "roof", json!({"sketch": sketch, "slope": 30}))["id"].as_u64().unwrap();
    (walls, id)
}

/// Fascia `n` of roof `id`: the footprint's edges it runs along, ends in order.
fn under(s: &Session, id: Id, n: usize) -> Vec<(P2, P2)> {
    let r = roof_of(s, id);
    let edges: Vec<(P2, P2)> = r.edges().collect();
    r.fascias[n].edges.iter().map(|k| edges[*k]).collect()
}

/// The box fascia `n` of roof `id` stands in, in plan: least x and y, greatest x and y.
fn stands(s: &Session, id: Id, n: usize) -> [f64; 4] {
    let (_, built) = crate::fascia::built_each(&s.model, id).into_iter().find(|(i, _)| *i == n).expect("a fascia built");
    built
        .iter()
        .flat_map(|b| b.tris.iter().flatten())
        .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

#[test]
fn a_fascia_stays_on_its_eave_and_up_its_gable_as_the_roof_follows_a_moved_wall() {
    let mut s = Session::new();
    let w = house(&mut s);
    let id = roof(&mut s, &w);
    let r = roof_of(&s, id);
    let south = edge_at(&r, -700.0).expect("the south eave");
    let east = r.edges().position(|(a, b)| (a.0 - 8700.0).abs() < 1e-6 && (b.0 - 8700.0).abs() < 1e-6).expect("the east edge");
    run(&mut s, "modify", json!({"id": id, "gables": [east]}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [south], "type": "1x8"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [east], "type": "1x8", "rake_cut": "horizontal"}));
    let guids: Vec<_> = roof_of(&s, id).fascias.iter().map(|f| f.guid).collect();
    let before = [stands(&s, id, 0), stands(&s, id, 1)];
    let (was, scene) = (s.model.clone(), crate::view3d::Scene::new(&s.model));
    run(&mut s, "move", json!({"ids": [w[0]], "by": [0, -500]}));
    run(&mut s, "move", json!({"ids": [w[1]], "by": [250, 0]}));
    // The eave's board 500 further south with its wall, the gable's boards 250 further east with theirs.
    assert!((stands(&s, id, 0)[1] - (before[0][1] - 500.0)).abs() < 1e-6, "{:?}", stands(&s, id, 0));
    assert!((stands(&s, id, 1)[2] - (before[1][2] + 250.0)).abs() < 1e-6, "{:?}", stands(&s, id, 1));
    assert!(under(&s, id, 0).iter().all(|(a, b)| (a.1 + 1200.0).abs() < 1e-6 && (b.1 + 1200.0).abs() < 1e-6));
    assert!(under(&s, id, 1).iter().all(|(a, b)| (a.0 - 8950.0).abs() < 1e-6 && (b.0 - 8950.0).abs() < 1e-6));
    assert_eq!(roof_of(&s, id).fascias.iter().map(|f| f.guid).collect::<Vec<_>>(), guids, "the same two fascias");
    // The 3D view brought up to date is the one made afresh.
    let (now, fresh) = (scene.update(&was, &s.model), crate::view3d::Scene::new(&s.model));
    let cam = fresh.fit(20.0, -10.0, 500, 400);
    assert_eq!(now.render(&cam, &[]).png(), fresh.render(&cam, &[]).png());
    // Undone, the walls and the boards together.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!([stands(&s, id, 0), stands(&s, id, 1)], before);
}

#[test]
fn a_fascia_stays_on_its_edge_where_a_round_wall_followed_is_drawn_in_another_number_of_edges() {
    // The round end's edges come before the north one in the footprint: with thicker walls its eave has a longer radius and is
    // drawn in more of them, so the north gable's edge has another number.
    let mut s = Session::new();
    let (w, id) = round_house(&mut s);
    let north = |r: &Roof| {
        let top = r.boundary.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        edge_at(r, top).expect("the north edge")
    };
    let round = |r: &Roof| -> Vec<usize> { r.edges().enumerate().filter(|(_, (a, b))| a.1.min(b.1) < -1.0).map(|(k, _)| k).collect() };
    let r = roof_of(&s, id);
    let (edge, count) = (north(&r), r.edges().count());
    assert!(round(&r).len() > 20 && edge > 20, "{edge} of {count}");
    run(&mut s, "modify", json!({"id": id, "gables": [edge]}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [edge], "type": "1x8"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": round(&r), "type": "1x6"}));
    let said = run(&mut s, "modify", json!({"ids": w, "type": "Studs, thick siding"}));
    let r = roof_of(&s, id);
    assert_ne!(r.edges().count(), count, "the round eave is drawn in another number of edges");
    assert_ne!(north(&r), edge, "so the north edge has another number");
    assert_eq!(r.gables, [north(&r)]);
    assert_eq!(r.fascias[0].edges, [north(&r)], "up the north gable still");
    // Round the round end still: every edge of it, and no other.
    let mut boards = r.fascias[1].edges.clone();
    boards.sort_unstable();
    assert_eq!(boards, round(&r));
    assert!(said.get("fascias_on_rakes").is_none(), "no eave became a gable: {said}");
}

#[test]
fn a_wall_moved_so_that_a_gable_changes_ends_says_which_fascia_climbs_now() {
    // `gable` stands a rectangle's two short ends upright: the house made deeper than it is wide, they are the other two.
    let mut s = Session::new();
    let w = house(&mut s);
    let id = roof(&mut s, &w);
    run(&mut s, "modify", json!({"id": id, "gable": true}));
    let south = edge_at(&roof_of(&s, id), -700.0).expect("the south eave");
    run(&mut s, "fascia", json!({"roof": id, "edges": [south], "type": "1x8"}));
    let said = run(&mut s, "move", json!({"ids": [w[0]], "by": [0, -5000]}));
    let south = edge_at(&roof_of(&s, id), -5700.0).expect("moved with its wall");
    assert_eq!(roof_of(&s, id).fascias[0].edges, [south]);
    assert_eq!(said["fascias_on_rakes"], json!([{"roof": id, "fascia": 0, "edges": [south]}]), "{said}");
}

#[test]
fn a_board_on_a_low_roof_follows_it_where_a_wall_it_bears_on_is_retyped() {
    // A low roof bearing (as a rafter) on the inside face of a wall drawn by its outside face: made thicker inside, the wall
    // leaves the low roof's outline where it is and lets its eave down, and the high gable's horizontal cut goes with it.
    let mut s = Session::new();
    house_types(&mut s);
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Studs, thick lining", "layers": [
            {"function": "finish", "thickness": 50}, {"function": "structure", "thickness": 100}, {"function": "finish", "thickness": 150}
        ]}),
    );
    // Walls enough that one edit isn't most of the project.
    for k in 0..60 {
        run(&mut s, "wall", json!({"points": [[k * 2000, -50_000], [k * 2000, -49_000]]}));
    }
    let wall = run(&mut s, "wall", json!({"points": [[8000, 6000], [8000, 0]], "type": "Studs", "location": "exterior-finish"}))["ids"][0]
        .as_u64()
        .unwrap();
    let high = run(&mut s, "roof", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "gables": [1, 3]}))["id"]
        .as_u64()
        .unwrap();
    let low = run(
        &mut s,
        "roof",
        json!({"sketch": [
            {"start": [7000, 0], "end": [8000, 0]},
            {"start": [8000, 0], "end": [8000, 6000], "picked": {"wall": wall, "face": "exterior-finish"}},
            {"start": [8000, 6000], "end": [7000, 6000]}, {"start": [7000, 6000], "end": [7000, 0]}
        ], "slope": 10, "gables": [0, 2, 3], "offset": -150, "overhang": 0, "rafter_or_truss": "rafter"}),
    )["id"]
        .as_u64()
        .unwrap();
    let r = run(&mut s, "fascia", json!({"roof": high, "edges": [1], "type": "1x8", "rake_cut": "horizontal"}));
    assert_eq!(r["lands_on"], json!([low]), "{r}");
    let foot = |s: &Session| {
        crate::fascia::built(&s.model, high).iter().flat_map(|b| b.tris.iter().flatten()).map(|p| p[2]).fold(f64::MAX, f64::min)
    };
    let (z, outline) = (foot(&s), roof_of(&s, low).boundary);
    let (was, scene) = (s.model.clone(), crate::view3d::Scene::new(&s.model));
    run(&mut s, "modify", json!({"ids": [wall], "type": "Studs, thick lining"}));
    assert_eq!(roof_of(&s, low).boundary, outline, "its outside face, and the outline on it, stay");
    let down = 100.0 * 10f64.to_radians().tan();
    assert!((foot(&s) - (z - down)).abs() < 1e-3, "{} after {z}", foot(&s));
    let (now, fresh) = (scene.update(&was, &s.model), crate::view3d::Scene::new(&s.model));
    let cam = fresh.fit(20.0, -10.0, 500, 400);
    assert_eq!(now.render(&cam, &[]).png(), fresh.render(&cam, &[]).png());
}

/// The gutter, downspout and soffit types the next tests hang on [`round_house`], with a fascia under each: on its north eave
/// and round its round end. Gives the two downspouts and the two soffits, the north one's first.
fn hung(s: &mut Session, w: &[Id], id: Id, north: usize, round: &[usize]) -> [Id; 4] {
    run(s, "fascia", json!({"roof": id, "edges": [north], "type": "1x8"}));
    run(s, "fascia", json!({"roof": id, "edges": round, "type": "1x6"}));
    run(s, "gutter", json!({"roof": id, "edges": [north], "type": "K-Style 5 in"}));
    run(s, "gutter", json!({"roof": id, "edges": round, "type": "Half Round 5 in"}));
    let made = |r: Value| r["id"].as_u64().unwrap();
    let north_pipe = made(run(s, "downspout", json!({"roof": id, "at": [2000, 6700]})));
    let round_pipe = made(run(s, "downspout", json!({"roof": id, "at": [4000, -4700]})));
    let north_soffit = made(run(
        s,
        "soffit",
        json!({"offset": 2500, "loops": [[
            {"roof": id, "edge": north}, [[1000, 0], [1000, 100]], {"wall": w[1]}, [[7000, 0], [7000, 100]]
        ]]}),
    ));
    let mut picks: Vec<Value> = round.iter().map(|k| json!({"roof": id, "edge": k})).collect();
    picks.push(json!([[0, -500], [100, -500]]));
    let round_soffit = made(run(s, "soffit", json!({"offset": 2500, "loops": [picks]})));
    [north_pipe, round_pipe, north_soffit, round_soffit]
}

fn north_of(r: &Roof) -> usize {
    edge_at(r, r.boundary.iter().map(|p| p.1).fold(f64::MIN, f64::max)).expect("the north edge")
}

fn round_of(r: &Roof) -> Vec<usize> {
    r.edges().enumerate().filter(|(_, (a, b))| a.1.min(b.1) < -1.0).map(|(k, _)| k).collect()
}

/// Everything [`hung`] on roof `id` is on its own eave as the roof stands now: nothing on another, nothing left behind.
fn all_on_their_eaves(s: &Session, w: &[Id], id: Id, [north_pipe, round_pipe, north_soffit, round_soffit]: [Id; 4], what: &str) {
    let r = roof_of(s, id);
    let (north, round) = (north_of(&r), round_of(&r));
    let sorted = |edges: &[usize]| {
        let mut e = edges.to_vec();
        e.sort_unstable();
        e
    };
    assert_eq!(r.fascias.iter().map(|f| sorted(&f.edges)).collect::<Vec<_>>(), [vec![north], round.clone()], "{what}: the fascias");
    assert_eq!(r.gutters.iter().map(|g| sorted(&g.edges)).collect::<Vec<_>>(), [vec![north], round.clone()], "{what}: the gutters");
    let edges: Vec<(P2, P2)> = r.edges().collect();
    let top = edges[north].0.1;
    let pipe = |id: Id| match s.model.elements.get(id) {
        Some(Element::Downspout(d)) => d.clone(),
        _ => panic!("{what}: downspout {id} is gone"),
    };
    let d = pipe(north_pipe);
    assert!((d.at.1 - top).abs() < 1e-6, "{what}: the north pipe hangs from the north eave: {:?}, {top}", d.at);
    assert_eq!(d.wall, Some(s.model.guid(w[1])), "{what}: before the north wall");
    let d = pipe(round_pipe);
    let off = round.iter().map(|k| crate::geom::dist_to_segment(d.at, edges[*k].0, edges[*k].1)).fold(f64::MAX, f64::min);
    assert!(off < 1e-6 && (d.at.0 - 4000.0).abs() < 400.0, "{what}: the round pipe hangs from the round eave: {:?}, {off}", d.at);
    let soffit = |id: Id| match s.model.elements.get(id) {
        Some(Element::Soffit(so)) => so.clone(),
        _ => panic!("{what}: soffit {id} is gone"),
    };
    // The north one from the wall's face to the eave.
    let so = soffit(north_soffit);
    assert_eq!(so.locks.iter().filter_map(|k| k.edge).collect::<Vec<_>>(), [north], "{what}: the north soffit's lock");
    let face = crate::walls::face_line(&s.model, w[1], crate::walls::Face::ExteriorFinish, 0.0).unwrap().start().1;
    let (lo, hi) = so.boundary.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    assert!((lo - face).abs() < 1e-6 && (hi - top).abs() < 1e-6, "{what}: the north soffit is from {lo} to {hi}, not {face} to {top}");
    // The round one is the round eave's own shape: a line on each of its edges, a corner at each of its corners.
    let so = soffit(round_soffit);
    assert_eq!(
        sorted(&so.locks.iter().filter_map(|k| k.edge).collect::<Vec<_>>()),
        round,
        "{what}: a line on every edge of the round eave"
    );
    assert_eq!(so.sketch.len(), round.len() + 1, "{what}: and the line across");
    for p in so.boundary.iter().filter(|p| (p.1 + 500.0).abs() > 1e-6) {
        assert!(r.boundary.iter().any(|q| q.dist(*p) < 1e-3), "{what}: {p:?} is no corner of the eave");
    }
    assert!(so.sketch.iter().all(|l| l.id != 0 && !l.guid.is_nil()), "{what}: each line a part with an id");
}

#[test]
fn all_that_hangs_on_a_roof_stays_on_its_eaves_where_a_round_wall_followed_is_drawn_in_another_number_of_edges() {
    let mut s = Session::new();
    let (w, id) = round_house(&mut s);
    let r = roof_of(&s, id);
    let (north, round, count) = (north_of(&r), round_of(&r), r.edges().count());
    let hung = hung(&mut s, &w, id, north, &round);
    all_on_their_eaves(&s, &w, id, hung, "as made");
    let drawn = s.model.clone();
    let scene = crate::view3d::Scene::new(&s.model);
    // Thicker walls: a longer radius, more edges, the north eave another number.
    let said = run(&mut s, "modify", json!({"ids": w, "type": "Studs, thick siding"}));
    let r = roof_of(&s, id);
    assert!(
        r.edges().count() > count && north_of(&r) != north,
        "the round eave is drawn in more edges, so the north one has another number"
    );
    all_on_their_eaves(&s, &w, id, hung, "walls thicker");
    assert!(said.get("downspouts").is_none(), "nothing became of a downspout: {said}");
    let (now, fresh) = (scene.update(&drawn, &s.model), crate::view3d::Scene::new(&s.model));
    let cam = fresh.fit(20.0, -10.0, 500, 400);
    assert_eq!(now.render(&cam, &[]).png(), fresh.render(&cam, &[]).png());
    // Thin again: fewer edges, all where it was.
    run(&mut s, "modify", json!({"ids": w, "type": "Studs"}));
    assert_eq!(roof_of(&s, id).edges().count(), count);
    all_on_their_eaves(&s, &w, id, hung, "walls thin again");
    // One wall moved: its eave takes its own with it.
    run(&mut s, "move", json!({"ids": [w[1]], "by": [0, 750]}));
    all_on_their_eaves(&s, &w, id, hung, "the north wall moved");
}

#[test]
fn a_slopes_pattern_and_a_lock_to_it_stay_with_their_slope_where_a_followed_roof_numbers_its_edges_again() {
    let mut s = Session::new();
    let (w, id) = round_house(&mut s);
    let north = north_of(&roof_of(&s, id));
    run(&mut s, "modify", json!({"id": id, "surface_patterns": [{"edge": north, "start": [1000, 100], "angle": 20}]}));
    // A wall of its own, its siding locked to the north slope.
    let free = run(&mut s, "wall", json!({"points": [[12000, 0], [12000, 4000]], "type": "Studs"}))["ids"][0].as_u64().unwrap();
    run(&mut s, "align_pattern", json!({"id": free, "side": "exterior", "lock": {"id": id, "face": {"edge": north}}}));
    let laid = |s: &Session| {
        let r = roof_of(s, id);
        assert_eq!(r.surface_patterns.iter().map(|p| (p.edge as usize, p.angle)).collect::<Vec<_>>(), [(north_of(&r), 20.0)]);
        let to = s.model.wall(free).unwrap().surface_patterns.exterior.lock.map(|l| l.to.face);
        assert_eq!(to, Some(crate::model::Face::Edge(north_of(&r) as u32)), "the lock names the north slope");
        crate::fills::slope::of(&s.model, id, north_of(&r) as u32).unwrap().starts()
    };
    let was = laid(&s);
    for (to, moved) in [("Studs, thick siding", true), ("Studs", false)] {
        let said = run(&mut s, "modify", json!({"ids": w, "type": to}));
        assert!(said.get("patterns_dropped").is_none() && said.get("unlocked").is_none(), "{said}");
        assert_eq!(north_of(&roof_of(&s, id)) != north, moved, "{to}: the north edge's number");
        assert!((laid(&s)[0] - was[0]).abs() < 0.01, "{to}: its joints stay where they were along the eave");
    }
}
