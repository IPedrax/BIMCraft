//! Wall sweeps: a project's profile family carried along walls' faces (`wall_sweep`). A sweep stands out from its face by the
//! profile, follows its wall, mitres with the same sweep on the next wall where their origins meet, is cut square where they
//! don't, draws in the 3D view, saves and reads again, follows its profile's rename, and is refused where it can't be.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;
use crate::model::Model;
use crate::view3d::P3;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn err(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(r) => panic!("{id} {p} should have been refused, and did {r}"),
        Err(e) => e,
    }
}

/// A 4 m square room of walls drawn clockwise (their exterior faces out), 3 m high, and a profile family "Band": a 100 deep
/// by 200 high rectangle out from the face above its origin (type `Small`), 150 by 300 (`Large`).
fn room() -> (Session, Vec<Id>) {
    let mut s = Session::new();
    band(&mut s);
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000], [4000, 4000], [4000, 0], [0, 0]], "height": 3000}));
    let ids = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
    (s, ids)
}

/// The profile family "Band" of [`room`].
fn band(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Band", "category": "profile",
               "parameters": [{"name": "Depth", "kind": "length", "value": 100}, {"name": "Height", "kind": "length", "value": 200}],
               "types": {"Small": {}, "Large": {"Depth": 150, "Height": 300}},
               "profile": [{"start": [0, 0], "end": ["Depth", 0]}, {"start": ["Depth", 0], "end": ["Depth", "Height"]},
                           {"start": ["Depth", "Height"], "end": [0, "Height"]}, {"start": [0, "Height"], "end": [0, 0]}]}),
    );
}

/// Wall `id`'s sweeps' triangles.
fn sweeps(m: &Model, id: Id) -> Vec<Vec<[P3; 3]>> {
    crate::walls::sweeps::meshes(m, id, None).into_iter().map(|(t, _)| t).collect()
}

fn has(tris: &[[P3; 3]], p: [f64; 3]) -> bool {
    tris.iter().flatten().any(|q| (0..3).all(|k| (q[k] - p[k]).abs() < 1e-6))
}

fn volume(tris: &[[P3; 3]]) -> f64 {
    use crate::view3d::{cross, dot};
    tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum()
}

/// How far out from the walls' location lines their exterior faces lie.
fn face(m: &Model, id: Id) -> f64 {
    crate::walls::faces(m, m.wall(id).unwrap()).0
}

#[test]
fn the_same_sweep_round_a_room_mitres_at_every_corner() {
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Small", "height": 1000}));
    let t = face(&s.model, ids[0]);
    // The west wall (0, 0) to (0, 4000): its sweep's outer top edge reaches the mitre's corner past the room's at both ends.
    let west = &sweeps(&s.model, ids[0])[0];
    assert!(volume(west) > 0.0);
    for p in [[-t - 100.0, 4000.0 + t + 100.0, 1200.0], [-t - 100.0, -t - 100.0, 1000.0], [-t, 4000.0 + t, 1000.0]] {
        assert!(has(west, p), "west sweep reaches {p:?}");
    }
    // Every wall's: four pieces, which together are the profile carried round the outside of the room.
    let total: f64 = ids.iter().map(|id| volume(&sweeps(&s.model, *id)[0])).sum();
    let side = 4000.0 + 2.0 * t;
    let ring = (side + 2.0 * 100.0).powi(2) - side.powi(2);
    assert!((total - ring * 200.0).abs() < 1.0, "{total} against {}", ring * 200.0);
}

#[test]
fn sweeps_whose_origins_dont_meet_are_cut_square() {
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 1000}));
    run(&mut s, "wall_sweep", json!({"walls": [ids[1], ids[2], ids[3]], "profile": "Band", "type": "Small", "height": 1200}));
    let t = face(&s.model, ids[0]);
    let west = &sweeps(&s.model, ids[0])[0];
    // At the north-west corner it ends square at the face's corner: nothing past it.
    assert!(has(west, [-t - 100.0, 4000.0 + t, 1000.0]));
    assert!(!west.iter().flatten().any(|q| q[1] > 4000.0 + t + 1e-6));
    // Another type, or the other face, doesn't mitre either.
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Large", "height": 1000}));
    run(&mut s, "wall_sweep", json!({"walls": [ids[1]], "profile": "Band", "type": "Small", "height": 1000}));
    assert!(!sweeps(&s.model, ids[0])[0].iter().flatten().any(|q| q[1] > 4000.0 + t + 1e-6));
}

#[test]
fn a_sweep_follows_its_wall_and_its_profiles_offset_and_flip() {
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 1000, "offset": 25}));
    let t = face(&s.model, ids[0]);
    let west = &sweeps(&s.model, ids[0])[0];
    assert!(west.iter().flatten().any(|q| (q[0] + t + 125.0).abs() < 1e-6 && (q[2] - 1200.0).abs() < 1e-6));
    assert!(west.iter().flatten().all(|q| q[0] <= -t - 25.0 + 1e-6));
    // Raised with its wall's base.
    run(&mut s, "modify", json!({"id": ids[0], "base_offset": 500}));
    assert!(sweeps(&s.model, ids[0])[0].iter().flatten().all(|q| q[2] >= 1500.0 - 1e-6));
    // Flipped, it stands into the wall from its face.
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 1000, "flip": true}));
    assert!(sweeps(&s.model, ids[0])[0].iter().flatten().all(|q| q[0] >= -t - 1e-6));
    // Interior: out from the inside face, into the room.
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 1000, "face": "interior"}));
    let inside = crate::walls::faces(&s.model, s.model.wall(ids[0]).unwrap()).1;
    assert!(sweeps(&s.model, ids[0])[0].iter().flatten().all(|q| q[0] >= -inside - 1e-6), "into the room");
    // Taken off again.
    run(&mut s, "wall_sweep_remove", json!({"wall": ids[0], "sweep": 0}));
    assert!(s.model.wall(ids[0]).unwrap().sweeps.is_empty());
}

#[test]
fn a_sweep_draws_in_3d_saves_reads_again_and_follows_its_profiles_rename() {
    let (mut s, ids) = room();
    let before = crate::view3d::solids(&s.model).len();
    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Small", "height": 1000}));
    assert_eq!(crate::view3d::solids(&s.model).len(), before + 4);
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.wall(ids[0]).unwrap().sweeps, s.model.wall(ids[0]).unwrap().sweeps);
    run(&mut s, "family", json!({"name": "Band", "rename": "Frieze"}));
    assert_eq!(s.model.wall(ids[0]).unwrap().sweeps[0].profile, "Frieze");
    assert_eq!(sweeps(&s.model, ids[0]).len(), 1);
}

#[test]
fn a_sweep_shows_in_the_3d_views_picture() {
    let (mut s, ids) = room();
    let picture = |s: &mut Session, name: &str| {
        let path = std::env::temp_dir().join(format!("bimcraft-sweep-{}-{name}.png", std::process::id()));
        run(
            s,
            "render",
            json!({"view": "{3D}", "azimuth": 225, "elevation": 10, "width": 400, "height": 300, "path": path.to_str().unwrap()}),
        );
        let pm = tiny_skia::Pixmap::load_png(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        pm
    };
    let before = picture(&mut s, "before");
    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Large", "height": 1000}));
    let after = picture(&mut s, "after");
    let changed = |a: &tiny_skia::Pixmap, b: &tiny_skia::Pixmap| a.pixels().iter().zip(b.pixels()).filter(|(a, b)| a != b).count();
    assert!(changed(&before, &after) > 200, "{} pixels changed", changed(&before, &after));
    // On walls of layers too: none of them cuts it away.
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Stone on Stud", "layers": [
        {"function": "finish", "material": "Concrete", "thickness": 100}, {"function": "structure", "material": "Concrete", "thickness": 140}]}),
    );
    band(&mut s);
    let r = run(
        &mut s,
        "wall",
        json!({"points": [[0, 0], [0, 4000], [4000, 4000], [4000, 0], [0, 0]], "height": 3000, "type": "Stone on Stud"}),
    );
    let ids: Vec<Id> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
    let layered = picture(&mut s, "layered");
    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Large", "height": 1000}));
    let swept = picture(&mut s, "swept");
    assert!(changed(&layered, &swept) > 200, "{} pixels changed on layered walls", changed(&layered, &swept));
}

#[test]
fn a_sweep_draws_on_a_wall_another_program_drew() {
    use crate::model::{Element, ImportedPart, ImportedShape};
    let (mut s, ids) = room();
    let m = s.model_mut();
    let key = crate::imported::key(m, ids[0]).unwrap();
    let tris = vec![[[0.0, 0.0, 0.0], [0.0, 4000.0, 0.0], [0.0, 0.0, 3000.0]]];
    let shape = ImportedShape { key, parts: vec![ImportedPart { material: String::new(), tris: std::sync::Arc::new(tris) }] };
    if let Some(slot) = m.elements.get_mut(ids[0]).and_then(Element::imported_mut) {
        *slot = Some(shape);
    }
    let owned = |s: &Session| crate::view3d::solids(&s.model).iter().filter(|x| x.owner() == ids[0]).count();
    let before = owned(&s);
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 1000}));
    assert!(s.model.elements.get(ids[0]).and_then(Element::imported).is_some(), "the shape stays the wall's");
    assert_eq!(owned(&s), before + 1);
}

/// Whether plan `d` draws a line of wall `owner` through `p` (mm), and how wide the widest such line is.
fn drawn_at(d: &crate::render::Drawing, owner: Id, p: crate::geom::P2) -> Option<f32> {
    use crate::render::Prim;
    d.prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(owner))
        .filter_map(|(prim, _)| match prim {
            Prim::Line { pts, closed, width, .. } => {
                let pts: Vec<crate::geom::P2> = pts.iter().map(|q| d.view.mm(*q)).collect();
                let n = pts.len();
                let ends = if *closed { n } else { n.saturating_sub(1) };
                (0..ends).any(|i| crate::geom::dist_to_segment(p, pts[i], pts[(i + 1) % n]) < 2.0).then_some(*width)
            }
            _ => None,
        })
        .reduce(f32::max)
}

#[test]
fn a_plan_draws_a_sweep_it_cuts_in_the_cut_pen_and_one_below_seen() {
    use crate::geom::P2;
    let (mut s, ids) = room();
    let view = crate::render::View { angle: 0.0, scale: 0.2, cx: 0.0, cy: 2000.0, width: 1600, height: 1200 };
    let level = s.model.levels()[0].0;
    let t = face(&s.model, ids[0]);
    let out = P2(-t - 100.0, 2000.0);
    assert!(drawn_at(&crate::render::draw(&s.model, level, view), ids[0], out).is_none(), "no sweep yet");
    // One at the floor, under the 1200 cut plane: its outer edge, seen.
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 0}));
    let seen = drawn_at(&crate::render::draw(&s.model, level, view), ids[0], out).expect("the sweep below, seen");
    // One the cut plane crosses: cut, wider.
    run(&mut s, "wall_sweep_remove", json!({"wall": ids[0], "sweep": 0}));
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 1100}));
    let cut = drawn_at(&crate::render::draw(&s.model, level, view), ids[0], out).expect("the sweep cut");
    assert!(cut > seen, "cut {cut} against seen {seen}");
    // One above the cut plane: not in the plan.
    run(&mut s, "wall_sweep_remove", json!({"wall": ids[0], "sweep": 0}));
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 2000}));
    assert!(drawn_at(&crate::render::draw(&s.model, level, view), ids[0], out).is_none(), "above the cut");
}

#[test]
fn a_sweep_names_a_profile_family_of_the_project_and_one_of_its_types() {
    let (mut s, ids) = room();
    let e = err(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Crown", "type": "Small", "height": 0}));
    assert!(e.contains("Crown"), "{e}");
    let e = err(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Huge", "height": 0}));
    assert!(e.contains("Huge") && e.contains("Small"), "{e}");
    run(&mut s, "family", json!({"name": "Chair", "category": "furniture", "types": {"A": {}}}));
    let e = err(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Chair", "type": "A", "height": 0}));
    assert!(e.contains("isn't a profile family"), "{e}");
    let e = err(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": f64::MAX}));
    assert!(!e.is_empty());
    let arc = run(&mut s, "wall", json!({"points": [[10000, 0], [14000, 0]], "arc": 90}))["ids"][0].as_u64().unwrap();
    let e = err(&mut s, "wall_sweep", json!({"walls": [arc], "profile": "Band", "type": "Small", "height": 0}));
    assert!(e.contains("curved"), "{e}");
    // A profile family a wall sweeps can't be emptied of the type it uses.
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 0}));
    assert!(s.execute("family", &json!({"name": "Band", "types": {"Small": null}})).is_err());
    assert!(s.execute("family", &json!({"name": "Band", "types": {"Large": null}})).is_ok());
}

/// For the hostile-parameters sweep: a profile family and two walls joined at a corner in `base`, and payloads that sweep,
/// mitre and take off sweeps with what they can't be.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    run(
        base,
        "family",
        json!({"name": "Sweep Band", "category": "profile", "types": {"A": {}},
               "profile": [{"start": [0, 0], "end": [50, 0]}, {"start": [50, 0], "end": [50, 80]}, {"start": [50, 80], "end": [0, 0]}]}),
    );
    let r = run(base, "wall", json!({"points": [[30000, -30000], [30000, -26000], [34000, -26000]]}));
    let (a, b) = (r["ids"][0].clone(), r["ids"][1].clone());
    vec![
        ("wall_sweep", json!({"walls": [a, b], "profile": "Sweep Band", "type": "A", "height": 900})),
        ("wall_sweep", json!({"walls": [a, a], "profile": "Sweep Band", "type": "A", "height": 900})),
        ("wall_sweep", json!({"walls": [a], "profile": "Sweep Band", "type": "A", "height": 1e300, "offset": -1e300})),
        ("wall_sweep", json!({"walls": [b], "profile": "Sweep Band", "type": "A", "height": "x", "face": "up", "flip": 5})),
        ("wall_sweep", json!({"walls": [a], "profile": "Sweep Band", "type": "B", "height": 0, "material": "Nothing"})),
        ("wall_sweep", json!({"walls": [], "profile": "", "type": ""})),
        ("wall_sweep", json!({"walls": "x", "profile": 5})),
        ("wall_sweep_remove", json!({"wall": a, "sweep": 0})),
        ("wall_sweep_remove", json!({"wall": a, "sweep": 1e300})),
        ("wall_sweep_remove", json!({"wall": b, "sweep": -1})),
        ("wall_sweep_remove", json!({"wall": 100000, "sweep": f64::NAN})),
    ]
}
