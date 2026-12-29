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
fn a_sweeps_profile_is_worked_out_once_until_the_families_change() {
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Small", "height": 1000}));
    // Every piece, end and extent of four walls' sweeps, drawn twice, reads the profile's one type at most once.
    let before = crate::family::profile::evals();
    let first: Vec<_> = ids.iter().map(|id| sweeps(&s.model, *id)).collect();
    let again: Vec<_> = ids.iter().map(|id| sweeps(&s.model, *id)).collect();
    assert_eq!(first, again);
    let evals = crate::family::profile::evals() - before;
    assert!(evals <= 1, "the profile was worked out {evals} times");
    // The profile drawn deeper, every sweep stands out further: a change of the families is a profile worked out again.
    let deep = |m: &Model| sweeps(m, ids[0])[0].iter().flatten().map(|p| -p[0]).fold(f64::MIN, f64::max);
    let was = deep(&s.model);
    run(&mut s, "family", json!({"name": "Band", "types": {"Small": {"Depth": 400}}}));
    let now = deep(&s.model);
    assert!(now > was + 250.0, "{was} then {now}");
    // Undone, the profile is as it was, and so is every sweep.
    run(&mut s, "undo", json!({}));
    assert_eq!(deep(&s.model), was);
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
fn a_door_or_window_stops_a_sweep_at_its_jambs_and_one_over_it_runs_on() {
    use crate::model::Element;
    let (mut s, ids) = room();
    let door = run(&mut s, "door", json!({"wall": ids[0], "offset": 2000}))["id"].as_u64().unwrap();
    let hole = {
        let m = &s.model;
        let (Some(e @ (Element::Door(o) | Element::Window(o))), Some(w)) = (m.elements.get(door), m.wall(ids[0])) else {
            panic!("no door")
        };
        crate::walls::hole(m, w, e, o).unwrap()
    };
    assert!(hole.s0 > 500.0 && hole.s1 < 3500.0 && hole.top < 2900.0, "{} {} {}", hole.s0, hole.s1, hole.top);
    // At the floor: two pieces, one each side, each stopping square at a jamb.
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 0}));
    let pieces = crate::walls::sweeps::built(&s.model, ids[0], None);
    assert_eq!(pieces.len(), 2);
    let t = face(&s.model, ids[0]);
    let all: Vec<[P3; 3]> = pieces.iter().flat_map(|b| b.tris.iter().copied()).collect();
    assert!(!all.iter().flatten().any(|p| p[1] > hole.s0 + 1e-6 && p[1] < hole.s1 - 1e-6), "nothing across the door");
    for y in [hole.s0, hole.s1] {
        assert!(has(&all, [-t - 100.0, y, 0.0]) && has(&all, [-t, y, 200.0]), "a square end at {y}");
    }
    let volume_of: f64 = pieces.iter().map(|b| volume(&b.tris)).sum();
    let length = 4000.0 + 2.0 * t - (hole.s1 - hole.s0);
    assert!((volume_of - 100.0 * 200.0 * length).abs() < 1.0, "{volume_of} against {}", 100.0 * 200.0 * length);
    // Over the door: one piece, the door under it.
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 2900}));
    assert_eq!(crate::walls::sweeps::built(&s.model, ids[0], None).len(), 3);
    // The plan sees the two pieces at the floor and not the door's width.
    let view = crate::render::View { angle: 0.0, scale: 0.2, cx: 0.0, cy: 2000.0, width: 1600, height: 1200 };
    let d = crate::render::draw(&s.model, s.model.levels()[0].0, view);
    use crate::geom::P2;
    assert!(drawn_at(&d, ids[0], P2(-t - 100.0, (hole.s0 / 2.0).max(300.0))).is_some());
    assert!(drawn_at(&d, ids[0], P2(-t - 100.0, (hole.s0 + hole.s1) / 2.0)).is_none(), "nothing seen across the door");
}

#[test]
fn a_free_end_returns_into_the_wall_mitred_on_itself_and_stays_within_its_end() {
    let mut s = Session::new();
    band(&mut s);
    // One wall on its own, west to east: its exterior is north (left of its way), its sweep's run east to west.
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    // What the tool shows before the click is what the click makes.
    let listed: Vec<String> = crate::family::profile::choices(&s.model).iter().map(|c| c.label()).collect();
    assert!(["Band : Large", "Band : Small"].iter().all(|b| listed.iter().any(|l| l == b)), "{listed:?}");
    let ghost = crate::walls::sweeps::WallSweep {
        id: 0,
        guid: Default::default(),
        profile: "Band".into(),
        type_name: "Small".into(),
        face: crate::walls::sweeps::SweepFace::Exterior,
        height: 1000.0,
        offset: 0.0,
        flip: false,
        material: String::new(),
        returns: Default::default(),
        vertical: false,
        start_offset: 0.0,
        end_offset: 0.0,
        along: 0.0,
        comments: String::new(),
        mark: String::new(),
    };
    let shown = volume(&crate::walls::sweeps::preview(&s.model, w, &ghost));
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": 1000, "returns": true}));
    assert!((shown - volume(&sweeps(&s.model, w).concat())).abs() < 1.0, "{shown}");
    let t = face(&s.model, w);
    let all: Vec<[P3; 3]> = crate::walls::sweeps::built(&s.model, w, None).into_iter().flat_map(|b| b.tris).collect();
    // A 90° return takes what the square end held, turned: the run stops short by the profile's depth, mitred, and a wedge
    // of the profile turned against the wall fills to the end. A band's volume is the same; its corners are not.
    let (area, depth) = (100.0 * 200.0, 100.0);
    assert!((volume(&all) - area * 5000.0).abs() < 1.0, "{}", volume(&all));
    assert_eq!(crate::walls::sweeps::built(&s.model, w, None).len(), 3, "the run and a wedge at each end");
    // Within the wall's ends, its outer corner at each end mitred back to the face.
    assert!(all.iter().flatten().all(|p| p[0] >= -1e-6 && p[0] <= 5000.0 + 1e-6), "past an end");
    for x in [0.0, 5000.0] {
        assert!(has(&all, [x, t, 1000.0]) && has(&all, [x, t + 100.0, 1200.0]), "the return at {x}");
    }
    // The run stops short by the profile's depth, where the mitre starts at the face.
    assert!(has(&all, [100.0, t, 1000.0]) && has(&all, [4900.0, t, 1000.0]));
    // Modify Returns: back to square at the start (the wall's west end); the east end still returns.
    run(&mut s, "wall_sweep_returns", json!({"wall": w, "sweep": 0, "start": false}));
    let all: Vec<[P3; 3]> = crate::walls::sweeps::built(&s.model, w, None).into_iter().flat_map(|b| b.tris).collect();
    assert!(!has(&all, [100.0, t, 1000.0]) && has(&all, [0.0, t + 100.0, 1000.0]), "square at the start");
    assert!(has(&all, [4900.0, t, 1000.0]), "returned at the end");
    assert!((volume(&all) - area * 5000.0).abs() < 1.0);
    assert_eq!(crate::walls::sweeps::built(&s.model, w, None).len(), 2, "the run and a wedge at the east end");
    // At an opening's jambs too, when asked.
    run(&mut s, "door", json!({"wall": w, "offset": 2500}));
    run(&mut s, "wall_sweep_returns", json!({"wall": w, "sweep": 0, "openings": true}));
    let pieces = crate::walls::sweeps::built(&s.model, w, None);
    assert_eq!(pieces.iter().filter(|b| volume(&b.tris) > area * depth).count(), 2, "two runs either side of the door");
    assert_eq!(pieces.len(), 5, "and a wedge at each jamb and at the east end");
    let e = err(&mut s, "wall_sweep_returns", json!({"wall": w, "sweep": 3, "end": true}));
    assert!(e.contains("sweep"), "{e}");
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
fn a_return_turns_in_at_its_angle_and_a_sweeps_ends_stop_short_where_dragged() {
    let mut s = Session::new();
    band(&mut s);
    // West to east: the exterior sweep runs east to west, so the wall's start is the run's last end.
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    let t = face(&s.model, w);
    run(
        &mut s,
        "wall_sweep",
        json!({"walls": [w], "profile": "Band", "type": "Small", "height": 1000,
                                     "returns": {"start": true, "start_angle": 45}}),
    );
    let xs = |s: &Session| {
        let all = sweeps(&s.model, w).concat();
        let x: Vec<f64> = all.iter().flatten().map(|p| p[0]).collect();
        (all, x.iter().copied().fold(f64::INFINITY, f64::min), x.iter().copied().fold(f64::NEG_INFINITY, f64::max))
    };
    // At 45° the run stops the depth over sin 45° short, and the turned profile, cut by the face, ends at the wall's end.
    let (all, lo, hi) = xs(&s);
    let reach = 100.0 / 45f64.to_radians().sin();
    assert!(has(&all, [reach, t, 1000.0]) && lo.abs() < 1e-6 && (hi - 5000.0).abs() < 1e-6, "{lo}..{hi}");
    assert!(has(&all, [0.0, t, 1200.0]), "its outer corner turned back to the face at the end");
    // Modify Returns' angle goes to the end it names.
    let r = run(&mut s, "wall_sweep_returns", json!({"wall": w, "sweep": 0, "start": true, "angle": 60}));
    assert_eq!((r["start_angle"].clone(), r["end_angle"].clone()), (json!(60.0), json!(90.0)));
    let reach = 100.0 / 60f64.to_radians().sin();
    assert!(has(&xs(&s).0, [reach, t, 1000.0]));
    // Dragged ends: 500 short of the wall's start, 300 of its end; the return goes with its end.
    let r = run(&mut s, "wall_sweep_extent", json!({"wall": w, "sweep": 0, "start_offset": 500, "end_offset": 300}));
    assert_eq!((r["start_offset"].clone(), r["end_offset"].clone()), (json!(500.0), json!(300.0)));
    let (all, lo, hi) = xs(&s);
    assert!((lo - 500.0).abs() < 1e-6 && (hi - 4700.0).abs() < 1e-6, "{lo}..{hi}");
    assert!(has(&all, [500.0 + reach, t, 1000.0]), "returned at its new end");
    // What's refused.
    assert!(err(&mut s, "wall_sweep_extent", json!({"wall": w, "sweep": 0})).contains("start_offset"));
    assert!(err(&mut s, "wall_sweep_extent", json!({"wall": w, "sweep": 0, "end_offset": -1})).contains("end_offset"));
    assert!(err(&mut s, "wall_sweep_returns", json!({"wall": w, "sweep": 0, "angle": 30})).contains("angle"));
    assert!(err(&mut s, "wall_sweep_returns", json!({"wall": w, "sweep": 0, "end": true, "angle": 180})).contains("angle"));
}

#[test]
fn an_elevation_looks_at_the_face_it_meets_first() {
    let mut s = Session::new();
    // Two walls one behind the other, west to east, their exteriors north (left of their way): seen from the south, an
    // elevation meets the near wall's interior face first.
    let near = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    run(&mut s, "wall", json!({"points": [[0, 3000], [5000, 3000]], "height": 3000}));
    let (ext, int) = crate::walls::faces(&s.model, s.model.wall(near).unwrap());
    let hit = crate::walls::sweeps::wall_on_ray(&s.model, [2000.0, -9000.0, 1200.0], [2000.0, -8000.0, 1200.0], &|_| true);
    let (id, at, exterior) = hit.expect("a wall in front");
    assert_eq!((id, exterior), (near, false));
    assert!((at[1] - int).abs() < 1e-6 && (at[0] - 2000.0).abs() < 1e-6 && (at[2] - 1200.0).abs() < 1e-6, "{at:?}");
    // Looking south from between them, the near wall's exterior; past a wall's end or over its top, none.
    let (_, at, exterior) =
        crate::walls::sweeps::wall_on_ray(&s.model, [2000.0, 1500.0, 1200.0], [2000.0, 1000.0, 1200.0], &|_| true).unwrap();
    assert!(exterior && (at[1] - ext).abs() < 1e-6);
    assert!(crate::walls::sweeps::wall_on_ray(&s.model, [6000.0, -9000.0, 1200.0], [6000.0, -8000.0, 1200.0], &|_| true).is_none());
    assert!(crate::walls::sweeps::wall_on_ray(&s.model, [2000.0, -9000.0, 3500.0], [2000.0, -8000.0, 3500.0], &|_| true).is_none());
}

#[test]
fn an_elevation_works_out_how_far_a_face_runs_only_for_the_walls_nearest_its_ray() {
    let mut s = Session::new();
    // Forty walls one behind the other, each 3 m north of the last: the ray from the south crosses every one's line.
    for i in 0..40 {
        let y = i * 3000;
        run(&mut s, "wall", json!({"points": [[0, y], [5000, y]], "height": 3000}));
    }
    let before = crate::walls::sweeps::spans_measured();
    let hit = crate::walls::sweeps::wall_on_ray(&s.model, [2000.0, -9000.0, 1200.0], [2000.0, -8000.0, 1200.0], &|_| true);
    assert!(hit.is_some_and(|(_, at, exterior)| !exterior && at[1] < 1000.0), "{hit:?}");
    // The nearest face is met and taken: no face farther along the ray is worked out.
    let spans = crate::walls::sweeps::spans_measured() - before;
    assert!(spans <= 2, "{spans} faces' runs worked out for one ray");
}

#[test]
fn a_vertical_sweep_runs_up_the_face_from_base_to_top_where_it_stands_along_the_wall() {
    use crate::geom::P2;
    let mut s = Session::new();
    band(&mut s);
    // West to east, 3000 tall: its exterior is north.
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    let t = face(&s.model, w);
    let r = run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": 1000}));
    assert_eq!(r["sweeps"], json!([0]));
    let all = sweeps(&s.model, w).concat();
    // The band's 100 out from the face and 200 the wall's way, 3000 tall.
    assert!((volume(&all) - 100.0 * 200.0 * 3000.0).abs() < 1.0, "{}", volume(&all));
    for p in [[1000.0, t, 0.0], [1200.0, t + 100.0, 0.0], [1000.0, t + 100.0, 3000.0], [1200.0, t, 3000.0]] {
        assert!(has(&all, p), "a corner at {p:?}");
    }
    // A plan cuts it where it stands: its outer face drawn in the cut pen.
    let level = s.model.levels()[0].0;
    let view = crate::render::View { angle: 0.0, scale: 0.2, cx: 2500.0, cy: 0.0, width: 1600, height: 1200 };
    assert!(drawn_at(&crate::render::draw(&s.model, level, view), w, P2(1100.0, t + 100.0)).is_some(), "cut in plan");
    // It keeps through a save, and on the interior face it stands out of the other side.
    let saved = crate::element_json(&s.model, w);
    assert_eq!((saved["sweeps"][0]["vertical"].clone(), saved["sweeps"][0]["along"].clone()), (json!(true), json!(1000.0)));
    run(
        &mut s,
        "wall_sweep",
        json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": 4000, "face": "interior"}),
    );
    let inner = &sweeps(&s.model, w)[1];
    assert!(inner.iter().flatten().all(|p| p[1] < 0.0 && p[0] >= 4000.0 - 1e-6 && p[0] <= 4200.0 + 1e-6), "inside, at 4000");
    // A vertical sweep never mitres with a horizontal one, and has no returns.
    let e = err(&mut s, "wall_sweep_returns", json!({"wall": w, "sweep": 0, "start": true}));
    assert!(e.contains("vertical sweep has no returns"), "{e}");
    let e = err(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "height": 100}));
    assert!(e.contains("along"), "{e}");
    let e = err(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "along": 100, "height": 100}));
    assert!(e.contains("vertical"), "{e}");
    let e = err(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": -5}));
    assert!(e.contains("along"), "{e}");
    // A wall shortened past it keeps the sweep, not built until it reaches again.
    run(&mut s, "wall_length", json!({"id": w, "value": 3000}));
    assert_eq!(sweeps(&s.model, w).len(), 1, "only the one at 1000");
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
    let leaning = run(&mut s, "wall", json!({"points": [[10000, 0], [14000, 0]], "slant": 10}))["ids"][0].as_u64().unwrap();
    let e = err(&mut s, "wall_sweep", json!({"walls": [leaning], "profile": "Band", "type": "Small", "height": 0}));
    assert!(e.contains("slanted"), "{e}");
    // A profile family a wall sweeps can't be emptied of the type it uses.
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 0}));
    assert!(s.execute("family", &json!({"name": "Band", "types": {"Small": null}})).is_err());
    assert!(s.execute("family", &json!({"name": "Band", "types": {"Large": null}})).is_ok());
}

/// One straight wall west to east, 5000 long and 3000 high (its exterior north), and the "Band" profile.
fn one_wall() -> (Session, Id) {
    let mut s = Session::new();
    band(&mut s);
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    (s, w)
}

/// All of wall `w`'s sweeps' triangles' corners.
fn corners(m: &Model, w: Id) -> Vec<P3> {
    sweeps(m, w).concat().into_iter().flatten().collect()
}

#[test]
fn end_offsets_that_leave_a_sweep_no_length_are_refused() {
    let (mut s, w) = one_wall();
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": 1000}));
    let e = err(&mut s, "wall_sweep_extent", json!({"wall": w, "sweep": 0, "start_offset": 3000, "end_offset": 2500}));
    assert!(e.contains("start_offset") && e.contains("end_offset"), "{e}");
    run(&mut s, "wall_sweep_extent", json!({"wall": w, "sweep": 0, "start_offset": 3000, "end_offset": 1500}));
    // A wall shortened under its sweep's offsets is no error: the sweep isn't built until there's room again.
    run(&mut s, "move", json!({"ids": [w], "by": [-2000, 0], "end": "end"}));
    assert!(corners(&s.model, w).is_empty(), "nothing of it fits on a wall 3000 long");
    run(&mut s, "move", json!({"ids": [w], "by": [2000, 0], "end": "end"}));
    assert!(!corners(&s.model, w).is_empty(), "built again once the wall is long enough");
}

#[test]
fn offsets_are_measured_along_the_face_the_sweep_runs_on_past_the_location_line() {
    // The room's north wall: its exterior face runs past the location line's 4000 by the face's offset at each corner.
    let (mut s, ids) = room();
    let t = face(&s.model, ids[1]);
    run(&mut s, "wall_sweep", json!({"walls": [ids[1]], "profile": "Band", "type": "Small", "height": 1000}));
    // Offsets that add up to more than the location line, less than the face: what's left is 1.5 t long.
    run(&mut s, "wall_sweep_extent", json!({"wall": ids[1], "sweep": 0, "start_offset": 2000, "end_offset": 2000.0 + t / 2.0}));
    let xs: Vec<f64> = corners(&s.model, ids[1]).iter().map(|p| p[0]).collect();
    let (lo, hi) = (xs.iter().cloned().fold(f64::MAX, f64::min), xs.iter().cloned().fold(f64::MIN, f64::max));
    assert!((lo - (2000.0 - t)).abs() < 1e-3 && (hi - (2000.0 + t / 2.0)).abs() < 1e-3, "{lo} {hi} (t {t})");
    // Split where the location line is 2000 along: nothing of it lost or moved.
    run(&mut s, "wall_sweep_extent", json!({"wall": ids[1], "sweep": 0, "start_offset": 2000.0 + t / 2.0, "end_offset": 0}));
    let before = corners(&s.model, ids[1]);
    let r = run(&mut s, "split", json!({"id": ids[1], "at": [2000, 4000]}));
    let second = r["ids"][1].as_u64().unwrap() as Id;
    let mut after = corners(&s.model, ids[1]);
    after.extend(corners(&s.model, second));
    let x_range = |c: &[P3]| {
        let xs = c.iter().map(|p| p[0]);
        (xs.clone().fold(f64::MAX, f64::min), xs.fold(f64::MIN, f64::max))
    };
    let (b, a) = (x_range(&before), x_range(&after));
    assert!((b.0 - a.0).abs() < 1e-3 && (b.1 - a.1).abs() < 1e-3, "before {b:?}, after {a:?}");
    // And its grips, the UI's length, the face's.
    let len = crate::walls::sweeps::run_length(&s.model, second, 0).unwrap();
    assert!((len - (2000.0 + t)).abs() < 1e-3, "{len}");
}

#[test]
fn a_rays_pick_never_takes_a_wall_behind_where_it_starts() {
    let mut s = Session::new();
    // Looking south from y 1000: one wall 500 behind the eye, one 500 in front of where the ray's 1000 mm end is.
    run(&mut s, "wall", json!({"points": [[0, 1500], [5000, 1500]], "height": 3000}));
    let front = run(&mut s, "wall", json!({"points": [[0, -500], [5000, -500]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    let hit = crate::walls::sweeps::wall_on_ray(&s.model, [2000.0, 1000.0, 1200.0], [2000.0, 0.0, 1200.0], &|_| true);
    assert_eq!(hit.map(|h| h.0), Some(front));
}

#[test]
fn a_vertical_sweep_stops_at_a_door_and_goes_on_over_it() {
    use crate::model::Element;
    let (mut s, w) = one_wall();
    let door = run(&mut s, "door", json!({"wall": w, "offset": 2000}))["id"].as_u64().unwrap();
    let hole = {
        let m = &s.model;
        let (Some(e @ (Element::Door(o) | Element::Window(o))), Some(wall)) = (m.elements.get(door), m.wall(w)) else { panic!() };
        crate::walls::hole(m, wall, e, o).unwrap()
    };
    // Standing where the door is, it stands only over the door's head.
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": 1900}));
    let all = corners(&s.model, w);
    assert!(!all.is_empty());
    assert!(all.iter().all(|p| p[2] >= hole.top - 1e-6), "nothing below the head at {}", hole.top);
    // Clear of it, base to top.
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": 500}));
    assert!(corners(&s.model, w).iter().any(|p| p[2].abs() < 1e-6));
}

#[test]
fn a_sweep_follows_a_walls_edited_profile() {
    let (mut s, w) = one_wall();
    // The wall steps down to 1500 over its east half.
    run(&mut s, "modify", json!({"id": w, "profile": [[[0, 0], [5000, 0], [5000, 1500], [2500, 1500], [2500, 3000], [0, 3000]]]}));
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": 2500}));
    let all = corners(&s.model, w);
    assert!(!all.is_empty());
    assert!(all.iter().all(|p| p[0] <= 2500.0 + 1e-6), "nothing over the low half");
    // Low enough, it runs the whole length; vertical, it stops at the low half's top.
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": 500}));
    assert!(corners(&s.model, w).iter().any(|p| p[0] >= 5000.0 - 1e-6));
    run(&mut s, "wall_sweep_remove", json!({"wall": w, "sweep": 1}));
    run(&mut s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": 4000}));
    let top = corners(&s.model, w).iter().map(|p| p[2]).fold(f64::MIN, f64::max);
    assert!((top - 1500.0).abs() < 1e-6, "{top}");
}

#[test]
fn a_curtain_wall_and_an_empty_profile_are_refused() {
    let (mut s, w) = one_wall();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "CW", "curtain": {"columns": {"segments": [1000]}, "rows": {"segments": [1000]}}}),
    );
    let cw = run(&mut s, "wall", json!({"points": [[0, 3000], [5000, 3000]], "height": 3000, "type": "CW"}))["ids"][0].as_u64().unwrap();
    assert!(err(&mut s, "wall_sweep", json!({"walls": [cw], "profile": "Band", "type": "Small", "height": 1000})).contains("curtain"));
    assert!(
        crate::walls::sweeps::wall_on_ray(&s.model, [2000.0, 9000.0, 1200.0], [2000.0, 8000.0, 1200.0], &|_| true)
            .is_some_and(|h| h.0 == w)
    );
    run(&mut s, "family", json!({"name": "Empty", "category": "profile", "types": {"A": {}}}));
    let e = err(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Empty", "type": "A", "height": 1000}));
    assert!(e.contains("Empty"), "{e}");
}

#[test]
fn a_sweep_cut_back_from_a_corner_leaves_its_neighbour_free_to_end_or_return() {
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": [ids[0], ids[1]], "profile": "Band", "type": "Small", "height": 1000}));
    let t = face(&s.model, ids[0]);
    // The north wall's sweep pulled back 500 from the north-west corner, its start.
    run(&mut s, "wall_sweep_extent", json!({"wall": ids[1], "sweep": 0, "start_offset": 500}));
    let west = sweeps(&s.model, ids[0]).concat();
    assert!(!west.iter().flatten().any(|q| q[1] > 4000.0 + t + 1e-6), "the west sweep ends square, mitred to nothing");
    let ends = crate::walls::sweep_ends::ends(&s.model, ids[0]);
    assert!(ends.iter().all(|e| e.free), "both its ends free");
}

#[test]
fn flipping_splitting_scaling_and_mirroring_a_wall_keep_its_sweeps_where_they_were() {
    let (mut s, w) = one_wall();
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": 1000}));
    run(
        &mut s,
        "wall_sweep",
        json!({"walls": [w], "profile": "Band", "type": "Small", "height": 1000, "start_offset": 300, "returns": {"start": true}}),
    );
    let before = corners(&s.model, w);
    let bounds = |c: &[P3]| {
        let f =
            |k: usize, lo: bool| c.iter().map(|p| p[k]).fold(if lo { f64::MAX } else { f64::MIN }, if lo { f64::min } else { f64::max });
        [f(0, true), f(0, false), f(1, true), f(1, false), f(2, true), f(2, false)]
    };
    let close = |a: [f64; 6], b: [f64; 6]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3);
    // Flipped: the same sweeps on the same face, at the same places.
    run(&mut s, "flip", json!({"ids": [w]}));
    assert!(close(bounds(&corners(&s.model, w)), bounds(&before)), "{:?} {:?}", bounds(&corners(&s.model, w)), bounds(&before));
    run(&mut s, "flip", json!({"ids": [w]}));
    // Mirrored about x = 2500: the image of what it was.
    run(&mut s, "mirror", json!({"ids": [w], "axis": [[2500, -100], [2500, 100]]}));
    let b = bounds(&before);
    let image = [5000.0 - b[1], 5000.0 - b[0], b[2], b[3], b[4], b[5]];
    assert!(close(bounds(&corners(&s.model, w)), image), "{:?} {:?}", bounds(&corners(&s.model, w)), image);
    run(&mut s, "mirror", json!({"ids": [w], "axis": [[2500, -100], [2500, 100]]}));
    // Split at 2000: the vertical sweep only on the first half, the band on both, its start's offset and return on the first.
    let r = run(&mut s, "split", json!({"id": w, "at": [2000, 0]}));
    let second = r["ids"][1].as_u64().unwrap() as Id;
    let (a, b) = (&s.model.wall(w).unwrap().sweeps, &s.model.wall(second).unwrap().sweeps);
    assert_eq!((a.iter().filter(|x| x.vertical).count(), b.iter().filter(|x| x.vertical).count()), (1, 0));
    let band_a = a.iter().find(|x| !x.vertical).unwrap();
    let band_b = b.iter().find(|x| !x.vertical).unwrap();
    assert_eq!((band_a.start_offset, band_a.returns.start, band_a.returns.end), (300.0, true, false));
    assert_eq!((band_b.start_offset, band_b.returns.start), (0.0, false));
    assert!(band_a.guid != band_b.guid, "each half's band its own");
    let mut joined = corners(&s.model, w);
    joined.extend(corners(&s.model, second));
    assert!(close(bounds(&joined), bounds(&before)));
    // Scaled twice about the wall's start: the vertical sweep twice as far along it.
    let (mut s, w) = one_wall();
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": 1000}));
    run(&mut s, "scale_elements", json!({"ids": [w], "about": [0, 0], "factor": 2}));
    assert_eq!(s.model.wall(w).unwrap().sweeps[0].along, 2000.0);
}

#[test]
fn each_sweep_has_its_own_id_and_guid_and_is_named_by_either() {
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 500}));
    let r = run(&mut s, "wall_sweep", json!({"walls": [ids[0], ids[1]], "profile": "Band", "type": "Small", "height": 1000}));
    assert_eq!(r["sweeps"], json!([1, 0]), "each wall's own index");
    let sw = s.model.wall(ids[0]).unwrap().sweeps[1].clone();
    assert!(!crate::ids::unset(&sw.id) && !sw.guid.is_nil());
    let other = s.model.wall(ids[1]).unwrap().sweeps[0].clone();
    assert!(sw.guid != other.guid && sw.id != other.id);
    // Named by its GUID or its id: the band at 1000, not the one at 500.
    run(&mut s, "wall_sweep_returns", json!({"wall": ids[0], "sweep": sw.guid.to_string(), "start": true}));
    assert!(s.model.wall(ids[0]).unwrap().sweeps[1].returns.start);
    run(&mut s, "wall_sweep_remove", json!({"wall": ids[0], "sweep": sw.id}));
    let left = &s.model.wall(ids[0]).unwrap().sweeps;
    assert_eq!((left.len(), left[0].height), (1, 500.0));
    // Kept through a save.
    let (back, _) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(back.wall(ids[1]).unwrap().sweeps[0].guid, other.guid);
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
        ("wall_sweep", json!({"walls": [a, b], "profile": "Sweep Band", "type": "A", "vertical": true, "along": 500})),
        ("wall_sweep", json!({"walls": [a], "profile": "Sweep Band", "type": "A", "vertical": true, "along": 1e300})),
        ("wall_sweep", json!({"walls": [a], "profile": "Sweep Band", "type": "A", "vertical": "yes", "along": f64::NAN})),
        ("wall_sweep", json!({"walls": [b], "profile": "Sweep Band", "type": "A", "vertical": true, "along": 1e9, "returns": true})),
        ("wall_sweep_returns", json!({"wall": b, "sweep": 0, "end": true, "angle": 1e-300})),
        ("wall_sweep_returns", json!({"wall": a, "sweep": 0, "openings": true, "angle": 179.999})),
        ("wall_sweep_returns", json!({"wall": a, "sweep": 0, "angle": f64::NAN})),
        (
            "wall_sweep",
            json!({"walls": [a], "profile": "Sweep Band", "type": "A", "height": 10, "returns": {"start_angle": 0.001, "start": true}}),
        ),
        ("wall_sweep_extent", json!({"wall": a, "sweep": 0, "start_offset": 1e300, "end_offset": 3999})),
        ("wall_sweep_extent", json!({"wall": b, "sweep": 0, "start_offset": -1})),
        ("wall_sweep_extent", json!({"wall": a, "sweep": 0, "end_offset": "far"})),
        ("wall_sweep_set", json!({"wall": a, "sweep": 0, "type": "B", "profile": "Nothing", "material": "Nothing"})),
        ("wall_sweep_set", json!({"wall": a, "sweep": 0, "height": 1e300, "offset": f64::NAN, "flip": "yes"})),
        ("wall_sweep_set", json!({"wall": b, "sweep": 0, "height": -1e9, "face": "up"})),
        ("wall_sweep_set", json!({"wall": a, "sweep": 99, "along": 5, "offset": null})),
        ("wall_sweep_set", json!({"wall": a, "sweep": 0, "offset": null})),
        ("wall_sweep_set", json!({"wall": "x", "sweep": [], "material": 5})),
        ("wall_sweep_remove", json!({"wall": a, "sweep": 0})),
        ("wall_sweep_remove", json!({"wall": a, "sweep": 1e300})),
        ("wall_sweep_remove", json!({"wall": b, "sweep": -1})),
        ("wall_sweep_remove", json!({"wall": 100000, "sweep": f64::NAN})),
        ("wall_sweep_remove", json!({"wall": a, "sweep": "00000000-0000-0000-0000-000000000000"})),
        ("wall_sweep_returns", json!({"wall": a, "sweep": "not a guid", "start": true})),
        ("wall_sweep_extent", json!({"wall": b, "sweep": 999999, "end_offset": 10})),
        ("wall_sweep_extent", json!({"wall": a, "sweep": {"id": 1}, "end_offset": 10})),
        ("wall_sweep_extent", json!({"wall": a, "sweep": 0, "start_offset": 2000, "end_offset": 2000})),
    ]
}

#[test]
fn a_profile_family_is_never_placed_as_a_component() {
    let (mut s, _) = one_wall();
    let e = err(&mut s, "component", json!({"family": "Band", "type": "Small", "at": [1000, 1000]}));
    assert!(e.contains("profile"), "{e}");
}

#[test]
fn a_rays_pick_skips_walls_the_view_hides_and_meets_a_face_as_far_as_it_runs() {
    let (s, ids) = room();
    let t = face(&s.model, ids[1]);
    // From the north, looking south at the north wall's exterior: past the location line's end at x -t/2, still its face.
    let (a, b) = ([-t / 2.0, 9000.0, 1200.0], [-t / 2.0, 8000.0, 1200.0]);
    let hit = crate::walls::sweeps::wall_on_ray(&s.model, a, b, &|_| true).expect("the face runs to the corner");
    assert_eq!((hit.0, hit.2), (ids[1], true));
    // The north wall hidden: the ray goes on to the south wall's interior.
    let hit = crate::walls::sweeps::wall_on_ray(&s.model, [2000.0, 9000.0, 1200.0], [2000.0, 8000.0, 1200.0], &|w| w != ids[1]);
    assert_eq!(hit.map(|h| (h.0, h.2)), Some((ids[3], false)));
}

#[test]
fn a_walls_sweeps_together_are_held_to_a_number_of_triangles() {
    let (mut s, w) = one_wall();
    // A round moulding of 1000 sides: each sweep of it some thousands of triangles.
    let n = 1000;
    let at = |k: usize| {
        let a = std::f64::consts::TAU * k as f64 / n as f64;
        json!([260.0 + 250.0 * a.cos(), 260.0 + 250.0 * a.sin()])
    };
    let lines: Vec<Value> = (0..n).map(|k| json!({"start": at(k), "end": at((k + 1) % n)})).collect();
    run(&mut s, "family", json!({"name": "Round", "category": "profile", "types": {"A": {}}, "profile": lines}));
    let mut refused = None;
    for k in 0..crate::walls::sweeps::MAX_SWEEPS {
        match s.execute("wall_sweep", &json!({"walls": [w], "profile": "Round", "type": "A", "height": 100 + 80 * k})) {
            Ok(_) => {}
            Err(e) => {
                refused = Some(e);
                break;
            }
        }
    }
    let e = refused.expect("refused before the wall holds them all");
    assert!(e.contains("triangles"), "{e}");
    let built: usize = sweeps(&s.model, w).iter().map(Vec::len).sum();
    assert!(built <= crate::walls::sweeps::MAX_SWEEP_TRIANGLES, "{built}");
}

/// Section `id` of `s` as it draws, fitted.
fn section_drawing(s: &Session, id: Id) -> crate::render::Drawing {
    crate::render::section(&s.model, id, crate::render::section_fit(&s.model, id, 1600, 1200))
}

/// Whether section `d` draws a line of wall `owner` through `p` (along the section's line, up; mm).
fn section_has(d: &crate::render::Drawing, owner: Id, p: crate::geom::P2) -> bool {
    use crate::render::Prim;
    d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(owner)).any(|(prim, _)| match prim {
        Prim::Line { pts, closed, .. } => {
            let pts: Vec<crate::geom::P2> = pts.iter().map(|q| d.view.mm(*q)).collect();
            let n = pts.len();
            let ends = if *closed { n } else { n.saturating_sub(1) };
            (0..ends).any(|i| crate::geom::dist_to_segment(p, pts[i], pts[(i + 1) % n]) < 3.0)
        }
        _ => false,
    })
}

#[test]
fn a_profiles_symbolic_lines_draw_where_a_section_cuts_its_sweep_square_and_build_nothing() {
    use crate::geom::P2;
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 1000}));
    let built = sweeps(&s.model, ids[0]);
    let t = face(&s.model, ids[0]);
    // A section across the west wall, looking north: x east along it from -2000.
    let across = run(&mut s, "section", json!({"start": [-2000, 2000], "end": [1000, 2000]}))["id"].as_u64().unwrap() as Id;
    // The diagonal of the band's cross-section, which nothing else draws.
    let mid = P2(2000.0 - t - 50.0, 1100.0);
    assert!(!section_has(&section_drawing(&s, across), ids[0], mid), "no symbolic line yet");
    // Blocking drawn in the profile as a symbolic line: corner to corner, sized by the type.
    run(&mut s, "family", json!({"name": "Band", "symbols": [{"line": [[0, 0], ["Depth", "Height"]]}]}));
    assert_eq!(sweeps(&s.model, ids[0]), built, "a symbolic line builds nothing");
    let lines = crate::walls::sweeps::symbolic(&s.model, ids[0], P2(-2000.0, 2000.0), P2(1.0, 0.0), None);
    let want = [P2(2000.0 - t, 1000.0), P2(2000.0 - t - 100.0, 1200.0)];
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].pts.iter().zip(want).all(|(a, b)| a.dist(b) < 1e-6), "{lines:?}");
    assert!(section_has(&section_drawing(&s, across), ids[0], mid), "drawn over the cut");
    // The Large type sizes it with the outline.
    run(&mut s, "wall_sweep_remove", json!({"wall": ids[0], "sweep": 0}));
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Large", "height": 1000}));
    let lines = crate::walls::sweeps::symbolic(&s.model, ids[0], P2(-2000.0, 2000.0), P2(1.0, 0.0), None);
    assert!(lines[0].pts[1].dist(P2(2000.0 - t - 150.0, 1300.0)) < 1e-6, "{lines:?}");
    // A section along the sweep cuts it, but not square: no symbolic lines; nor one past the sweep's end.
    assert!(crate::walls::sweeps::symbolic(&s.model, ids[0], P2(-t - 50.0, -1000.0), P2(0.0, 1.0), None).is_empty());
    let past = crate::walls::sweeps::symbolic(&s.model, ids[0], P2(-2000.0, 9000.0), P2(1.0, 0.0), None);
    assert!(past.is_empty(), "{past:?}");
    // Flipped, it stands the other way about its origin.
    run(&mut s, "wall_sweep_remove", json!({"wall": ids[0], "sweep": 0}));
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Small", "height": 1000, "flip": true}));
    let lines = crate::walls::sweeps::symbolic(&s.model, ids[0], P2(-2000.0, 2000.0), P2(1.0, 0.0), None);
    assert!(lines[0].pts[1].dist(P2(2000.0 - t + 100.0, 1200.0)) < 1e-6, "{lines:?}");
    // The file keeps them.
    let text = serde_json::to_string(&s.model).unwrap();
    let back = Model::read(&text).unwrap().0;
    assert_eq!(back.families["Band"].symbols, s.model.families["Band"].symbols);
}

#[test]
fn a_placed_sweep_changes_its_type_offsets_face_flip_and_material() {
    let (mut s, w) = one_wall();
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": 1000}));
    let guid = s.model.wall(w).unwrap().sweeps[0].guid;
    // Revit's Wall Sweeps properties: its type, Offset From Wall, Offset From Level; and which face, flip and material.
    let r = run(
        &mut s,
        "wall_sweep_set",
        json!({"wall": w, "sweep": 0, "type": "Large", "offset": 25, "height": 1500, "flip": true, "material": "Concrete"}),
    );
    assert_eq!(r["sweep"], 0);
    let sw = &s.model.wall(w).unwrap().sweeps[0];
    assert_eq!((sw.type_name.as_str(), sw.offset, sw.height, sw.flip, sw.material.as_str()), ("Large", 25.0, 1500.0, true, "Concrete"));
    assert_eq!(sw.guid, guid, "the same sweep, changed");
    assert!(corners(&s.model, w).iter().all(|q| q[2] >= 1500.0 - 1e-6 && q[2] <= 1800.0 + 1e-6), "300 high from 1500");
    // Revit's Identity Data: Comments and Mark, saved and read again.
    run(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 0, "comments": "Bullnose", "mark": "WS-1"}));
    let sw = &s.model.wall(w).unwrap().sweeps[0];
    assert_eq!((sw.comments.as_str(), sw.mark.as_str()), ("Bullnose", "WS-1"));
    let e = err(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 0, "mark": "x".repeat(300)}));
    assert!(e.contains("mark"), "{e}");
    // A key left out is kept; an empty material is the wall's again; the other face.
    run(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": guid.to_string(), "material": "", "face": "interior"}));
    let sw = &s.model.wall(w).unwrap().sweeps[0];
    assert_eq!((sw.type_name.as_str(), sw.material.as_str(), sw.face), ("Large", "", crate::walls::sweeps::SweepFace::Interior));
    // What can't be is refused, and the sweep stays as it was.
    let e = err(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 0, "type": "Huge"}));
    assert!(e.contains("Huge"), "{e}");
    let e = err(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 0, "profile": "Crown"}));
    assert!(e.contains("Crown"), "{e}");
    let e = err(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 0, "height": "high"}));
    assert!(!e.is_empty());
    let e = err(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 0, "along": 100}));
    assert!(e.contains("vertical"), "{e}");
    let e = err(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 0}));
    assert!(e.contains("change"), "{e}");
    assert_eq!(s.model.wall(w).unwrap().sweeps[0].type_name, "Large");
    // A vertical sweep moves along the wall, and has no height to set.
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": 1000}));
    run(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 1, "along": 2000}));
    assert_eq!(s.model.wall(w).unwrap().sweeps[1].along, 2000.0);
    let e = err(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 1, "height": 100}));
    assert!(e.contains("vertical"), "{e}");
    // Undone in one step.
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.wall(w).unwrap().sweeps[1].along, 1000.0);
}

#[test]
fn a_sweep_off_its_walls_height_is_refused_and_one_a_lowered_wall_leaves_isnt_built() {
    let (mut s, w) = one_wall();
    // The Band runs 200 up from its origin: over the 3000 wall's top, or below its base, it would float.
    for height in [3100.0, -300.0] {
        let e = err(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": height}));
        assert!(e.contains("misses the wall"), "{e}");
    }
    // On its top, a cornice, and just under its base, a base band, are on the wall.
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": 3000}));
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": -150}));
    assert_eq!(sweeps(&s.model, w).len(), 2);
    let e = err(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 0, "height": 5000}));
    assert!(e.contains("misses the wall"), "{e}");
    // Lowered under it, the wall keeps the cornice but doesn't build it, as a wall too short for its sweep; raised again, it's back.
    run(&mut s, "modify", json!({"id": w, "height": 2500}));
    assert_eq!(s.model.wall(w).unwrap().sweeps.len(), 2);
    assert_eq!(sweeps(&s.model, w).len(), 1, "no cornice in mid-air");
    assert!(corners(&s.model, w).iter().all(|q| q[2] <= 50.0 + 1e-6));
    run(&mut s, "modify", json!({"id": w, "height": 3000}));
    assert_eq!(sweeps(&s.model, w).len(), 2);
}

#[test]
fn a_sweep_its_lowered_wall_no_longer_builds_leaves_its_neighbours_end_free() {
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": [ids[0], ids[1]], "profile": "Band", "type": "Small", "height": 2600}));
    let t = face(&s.model, ids[0]);
    // Mitred at the north-west corner, the west wall's sweep reaches past the room's corner.
    assert!(has(&sweeps(&s.model, ids[0])[0], [-t - 100.0, 4000.0 + t + 100.0, 2600.0]));
    run(&mut s, "modify", json!({"id": ids[1], "height": 2000}));
    assert!(sweeps(&s.model, ids[1]).is_empty(), "the north wall's isn't built");
    // The west wall's end is cut square at the corner now, mitred toward nothing no longer.
    let west = &sweeps(&s.model, ids[0])[0];
    assert!(!has(west, [-t - 100.0, 4000.0 + t + 100.0, 2600.0]), "no mitre");
    assert!(crate::walls::sweep_ends::ends(&s.model, ids[1]).is_empty(), "an unbuilt sweep has no ends to pick");
    assert!(
        crate::walls::sweep_ends::ends(&s.model, ids[0]).iter().all(|e| e.free),
        "{:?}",
        crate::walls::sweep_ends::ends(&s.model, ids[0])
    );
}

/// How long a 3D scene takes with and without sweeps, whole and brought up to date after one wall moves: a measure, not a
/// check. `cargo test -p bimcraft-core --lib sweep_scene_timing -- --ignored --nocapture`.
#[test]
#[ignore]
fn sweep_scene_timing() {
    use std::time::Instant;
    for swept in [false, true] {
        let mut s = Session::new();
        band(&mut s);
        // 12 rooms of 4 walls, 3 bands each round every room.
        let mut all = Vec::new();
        for k in 0..12 {
            let x = (k % 4) as f64 * 6000.0;
            let y = (k / 4) as f64 * 6000.0;
            let r = run(
                &mut s,
                "wall",
                json!({"points": [[x, y], [x, y + 4000.0], [x + 4000.0, y + 4000.0], [x + 4000.0, y], [x, y]], "height": 3000}),
            );
            let ids: Vec<Id> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
            if swept {
                for h in [0.0, 1000.0, 2800.0] {
                    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Small", "height": h, "returns": true}));
                }
            }
            all.extend(ids);
        }
        let t = Instant::now();
        let scene = crate::view3d::Scene::new(&s.model);
        let whole = t.elapsed();
        let before = std::sync::Arc::clone(&s.model);
        run(&mut s, "move", json!({"ids": [all[0]], "by": [-200, 0]}));
        let t = Instant::now();
        let _ = scene.update(&before, &s.model);
        let update = t.elapsed();
        let t = Instant::now();
        for id in &all {
            let _ = crate::walls::sweeps::built(&s.model, *id, None);
        }
        let sweeps_alone = t.elapsed();
        println!("swept {swept}: whole scene {whole:?}, update after one move {update:?}, every wall's sweeps alone {sweeps_alone:?}");
    }
}

#[test]
fn a_sweeps_cut_square_to_its_run_is_its_profile_and_its_face_run_is_what_it_is_measured_along() {
    // The room's south wall runs from (4000, 0) to (0, 0) (drawn clockwise), its exterior face to the south.
    let (mut s, ids) = room();
    let w = ids[3];
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": 1000}));
    let m = &s.model;
    let (a, b) = crate::walls::sweeps::face_run(m, w, crate::walls::sweeps::SweepFace::Exterior).unwrap();
    // From its end at the wall's start to its end at the wall's end, out of the face's side of the location line.
    let f = face(m, w);
    assert!(a.0 > b.0 && (a.1 + f).abs() < 1e-6 && (b.1 + f).abs() < 1e-6, "{a:?} {b:?}");
    assert!((a.dist(b) - crate::walls::sweeps::run_length(m, w, 0).unwrap()).abs() < 1e-6);
    // Cut square to the run half way along, looking out of the face (south): the 100 by 200 band, 1000 up, on the face.
    let tris = &sweeps(m, w)[0];
    let mid = crate::geom::P2((a.0 + b.0) / 2.0, a.1);
    let loops = crate::view3d::cut_upright(tris, mid, crate::geom::P2(0.0, -1.0)).unwrap();
    let [ring] = &loops[..] else { panic!("{loops:?}") };
    let (lo, hi) = ring
        .iter()
        .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| ([lo[0].min(p.0), lo[1].min(p.1)], [hi[0].max(p.0), hi[1].max(p.1)]));
    assert!([lo[0], lo[1], hi[0], hi[1]].iter().zip([0.0, 1000.0, 100.0, 1200.0]).all(|(g, w)| (g - w).abs() < 1e-6), "{ring:?}");
    // An L-shaped extrusion cut off the axes reads as its L, stretched by the angle; a direction of no length cuts nothing.
    let l = [[0.0, 0.0], [300.0, 0.0], [300.0, 100.0], [100.0, 100.0], [100.0, 400.0], [0.0, 400.0]];
    let mut ext: Vec<[P3; 3]> = Vec::new();
    let (x0, x1) = (-500.0, 500.0);
    for k in 0..l.len() {
        let (p, q) = (l[k], l[(k + 1) % l.len()]);
        let c = |x: f64, v: [f64; 2]| [x, v[0], v[1]];
        ext.push([c(x0, p), c(x1, p), c(x1, q)]);
        ext.push([c(x0, p), c(x1, q), c(x0, q)]);
    }
    let caps = [[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 5]];
    for t in caps {
        ext.push(t.map(|i| [x1, l[i][0], l[i][1]]));
        ext.push([t[0], t[2], t[1]].map(|i| [x0, l[i][0], l[i][1]]));
    }
    let turn = 20f64.to_radians();
    let loops = crate::view3d::cut_upright(&ext, crate::geom::P2(0.0, 0.0), crate::geom::P2(turn.sin(), turn.cos())).unwrap();
    let [ring] = &loops[..] else { panic!("{loops:?}") };
    // Its area is the L's, 60000 mm², stretched (the cut's corners include points on its straight sides, where triangles meet).
    assert!((crate::geom::area(ring).abs() - 60_000.0 / turn.cos()).abs() < 1e-3, "{ring:?}");
    let widest = ring.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    assert!((widest - 300.0 / turn.cos()).abs() < 1e-3, "{widest}");
    assert!(crate::view3d::cut_upright(&ext, crate::geom::P2(0.0, 0.0), crate::geom::P2(0.0, 0.0)).is_none());
}

fn quarter_circle() -> (Session, Id) {
    let mut s = Session::new();
    band(&mut s);
    let id = run(&mut s, "wall", json!({"points": [[4000,0],[0,4000]], "arc":90,"height":3000}))["ids"][0].as_u64().unwrap();
    (s, id)
}

#[test]
fn curved_sweep_keeps_the_finish_radius_offset_and_solid_after_reload_and_reversal() {
    use crate::walls::sweeps::run_length;
    let (mut s, id) = quarter_circle();
    let radius = 4000.0 - face(&s.model, id);
    let length = radius * std::f64::consts::FRAC_PI_2;
    run(
        &mut s,
        "wall_sweep",
        json!({"walls":[id],"profile":"Band","type":"Small","height":350,"offset":25,"start_offset":150,"end_offset":80}),
    );
    assert!((run_length(&s.model, id, 0).unwrap() - length).abs() < 1e-6);
    let mesh = sweeps(&s.model, id);
    assert_eq!(mesh.len(), 1);
    let actual = volume(&mesh[0]);
    let exact = (radius - 75.0) * (length - 230.0) / radius * 100.0 * 200.0;
    assert!((actual / exact - 1.0).abs() < 0.001, "{actual} vs {exact}");
    for p in mesh[0].iter().flatten() {
        let r = p[0].hypot(p[1]);
        assert!((r - radius + 25.0).abs() < 1e-6 || (r - radius + 125.0).abs() < 1e-6);
        let at = p[1].atan2(p[0]) * radius;
        assert!((150.0 - 1e-6..=length - 80.0 + 1e-6).contains(&at));
    }
    let (loaded, omitted) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(omitted.is_empty());
    assert_eq!(loaded.wall(id).unwrap().sweeps, s.model.wall(id).unwrap().sweeps);
    assert!((volume(&sweeps(&loaded, id)[0]) - actual).abs() < 1.0);
    run(&mut s, "flip", json!({"ids":[id]}));
    let reversed = sweeps(&s.model, id);
    assert!(mesh[0].iter().flatten().all(|p| has(&reversed[0], *p)));
}

#[test]
fn curved_sweep_stops_at_radial_jambs_and_returns_into_the_face() {
    use crate::model::Element;
    use crate::walls;
    let (mut s, id) = quarter_circle();
    let door = run(&mut s, "door", json!({"wall":id,"offset":3000}))["id"].as_u64().unwrap();
    run(&mut s, "wall_sweep", json!({"walls":[id],"profile":"Band","type":"Small","height":100}));
    let w = s.model.wall(id).unwrap();
    let Some(e @ Element::Door(o)) = s.model.elements.get(door) else { panic!() };
    let h = walls::hole(&s.model, w, e, o).unwrap();
    let axis = walls::Axis::of(w);
    let mesh = sweeps(&s.model, id);
    assert_eq!(mesh.len(), 2);
    for p in mesh.iter().flatten().flatten() {
        let at = axis.project(crate::geom::P2(p[0], p[1])).0;
        assert!(at <= h.s0 + 1e-6 || at >= h.s1 - 1e-6, "{at} in the opening");
    }
    for station in [h.s0, h.s1] {
        let p = axis.at(station, face(&s.model, id));
        assert!(mesh.iter().any(|t| has(t, [p.0, p.1, 100.0])));
    }
    run(&mut s, "wall_sweep_returns", json!({"wall":id,"sweep":0,"start":true,"end":true,"openings":true}));
    let returned = sweeps(&s.model, id);
    assert_eq!(returned.len(), 6);
    assert!(returned.iter().all(|tris| volume(tris) > 0.0));
}

#[test]
fn curved_sweeps_share_both_mitre_edges_with_a_line_or_another_arc() {
    for arc in [0, 60, -90, 90] {
        let (mut s, id) = quarter_circle();
        let other = run(&mut s, "wall", json!({"points":[[0,4000],[0,8000]],"arc":arc,"height":3000}))["ids"][0].as_u64().unwrap();
        run(&mut s, "wall_sweep", json!({"walls":[id,other],"profile":"Band","type":"Small","height":700,"returns":true}));
        let a = sweeps(&s.model, id);
        let b = sweeps(&s.model, other);
        if arc == 90 {
            // At this acute corner, the finish tangents would meet beyond the wall's join limit.
            // Both host faces stop square, so the sweeps keep their separate returns.
            let finish = |wall| crate::walls::face_line(&s.model, wall, crate::walls::Face::ExteriorFinish, 0.0).unwrap();
            assert!(finish(id).end().dist(finish(other).start()) > 1.0);
            assert_eq!((a.len(), b.len()), (3, 3));
            continue;
        }
        assert_eq!((a.len(), b.len()), (2, 2), "only the two free ends return, arc {arc}");
        let mut common = Vec::new();
        for p in a.iter().flatten().flatten() {
            if b.iter().any(|t| has(t, *p)) && !common.contains(p) {
                common.push(*p);
            }
        }
        assert_eq!(common.len(), 4, "all four cap corners coincide, arc {arc}: {common:?}");
    }
}

#[test]
fn curved_sweep_vertical_uses_the_axis_and_plan_rays_hit_the_nearest_finish() {
    use crate::walls::{Axis, sweeps::wall_on_ray};
    let (mut s, id) = quarter_circle();
    run(&mut s, "wall_sweep", json!({"walls":[id],"profile":"Band","type":"Small","vertical":true,"along":6000}));
    let axis = Axis::of(s.model.wall(id).unwrap());
    let p = axis.at(6000.0, face(&s.model, id));
    assert!(has(&sweeps(&s.model, id)[0], [p.0, p.1, 0.0]));
    let (picked, at, exterior) = wall_on_ray(&s.model, [0.0, 0.0, 300.0], [p.0, p.1, 300.0], &|_| true).unwrap();
    assert_eq!(picked, id);
    assert!(exterior && (at[0] - p.0).hypot(at[1] - p.1) < 1e-6);
    run(&mut s, "flip", json!({"ids":[id]}));
    assert!(has(&sweeps(&s.model, id)[0], [p.0, p.1, 0.0]));
}

#[test]
fn curved_sweep_rejects_a_profile_crossing_the_axis_centre() {
    let (mut s, id) = quarter_circle();
    let e = err(&mut s, "wall_sweep", json!({"walls":[id],"profile":"Band","type":"Small","height":150,"offset":4000}));
    assert!(e.contains("radius"), "{e}");
}

/// A mirror image of a wall with an edited profile has its shape the mirrored way round, and mirrored back is the wall again:
/// the image runs back the other way, so its profile is measured from the other end.
#[test]
fn a_mirrored_walls_profile_is_the_mirror_image_of_it() {
    let mut s = Session::new();
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap();
    run(
        &mut s,
        "modify",
        json!({"id": wall, "profile": [[[0, 0], [6000, 0], [6000, 2000], [0, 4000]],
            [[1000, 500], [2000, 500], [2000, 1500], [1000, 1500]]]}),
    );
    // Its corners along x and up, as the 3D view has them.
    let corners = |s: &Session, id: u64| {
        let mut out = std::collections::BTreeSet::new();
        for solid in crate::view3d::solids(&s.model).iter().filter(|x| x.owner() == id) {
            let mut tris = Vec::new();
            solid.tris(&mut tris);
            out.extend(tris.iter().flat_map(|t| t.p).map(|p| (p[0].round() as i64, p[2].round() as i64)));
        }
        out
    };
    let was = corners(&s, wall);
    assert!([(0, 4000), (6000, 2000), (1000, 1500)].iter().all(|c| was.contains(c)), "{was:?}");
    let held = s.model.wall(wall).unwrap().clone();
    let r = run(&mut s, "mirror", json!({"ids": [wall], "axis": [[-1000, 0], [-1000, 1000]], "copy": true}));
    let copy = s.model.elements.iter().find(|(id, e)| **id != wall && matches!(e, crate::model::Element::Wall(_))).map(|(id, _)| *id);
    let copy = copy.unwrap_or_else(|| panic!("a copy: {r}"));
    assert_eq!(corners(&s, copy), was.iter().map(|(x, z)| (-2000 - x, *z)).collect());
    // Twice over, it is what it was, loops and all.
    for _ in 0..2 {
        run(&mut s, "mirror", json!({"ids": [wall], "axis": [[2500, 0], [2500, 1000]]}));
    }
    assert_eq!(s.model.wall(wall).unwrap(), &held);
}

#[test]
fn a_vertical_sweep_stays_where_it_stands_as_its_wall_is_trimmed_and_one_in_the_part_cut_away_is_refused() {
    let mut s = Session::new();
    band(&mut s);
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": 4000}));
    let mut at = |x: i64| run(&mut s, "wall", json!({"points": [[x, -500], [x, 500]]}))["ids"][0].as_u64().unwrap();
    let (a, b, c, d) = (at(1000), at(7000), at(5000), at(3000));
    run(&mut s, "trim_extend", json!({"boundary": a, "ids": [w], "keep": [[5000, 0]]}));
    assert_eq!(s.model.wall(w).unwrap().sweeps[0].along, 3000.0);
    run(&mut s, "trim_extend", json!({"boundary": b, "ids": [w], "keep": [[5000, 0]]}));
    assert_eq!(s.model.wall(w).unwrap().sweeps[0].along, 3000.0);
    // Past it from either end.
    for (to, keep) in [(c, 6000), (d, 2000)] {
        let e = err(&mut s, "trim_extend", json!({"boundary": to, "ids": [w], "keep": [[keep, 0]]}));
        assert!(e.contains("vertical sweep") && e.contains("the trim cuts away"), "{e}");
    }
}

/// A profile family `name` of one type `A`: a 100 deep rectangle out from the face, from `lo` to `hi` along its y.
fn slab_profile(s: &mut Session, name: &str, lo: f64, hi: f64) {
    run(
        s,
        "family",
        json!({"name": name, "category": "profile", "types": {"A": {}},
               "profile": [{"start": [0, lo], "end": [100, lo]}, {"start": [100, lo], "end": [100, hi]},
                           {"start": [100, hi], "end": [0, hi]}, {"start": [0, hi], "end": [0, lo]}]}),
    );
}

/// The hole of door `door` in wall `w`.
fn hole_of(s: &Session, w: Id, door: u64) -> crate::walls::Hole {
    use crate::model::Element;
    let m = &s.model;
    let (Some(e @ (Element::Door(o) | Element::Window(o))), Some(wall)) = (m.elements.get(door), m.wall(w)) else { panic!("no door") };
    crate::walls::hole(m, wall, e, o).unwrap()
}

#[test]
fn an_opening_cuts_a_sweep_only_where_its_origin_runs_through_it() {
    let (mut s, w) = one_wall();
    let door = run(&mut s, "door", json!({"wall": w, "offset": 2000}))["id"].as_u64().unwrap();
    let h = hole_of(&s, w, door);
    // Hanging 300 under an origin 100 over the head: the profile reaches into the door, its origin doesn't, so it runs on.
    slab_profile(&mut s, "Drop", -300.0, 0.0);
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Drop", "type": "A", "height": h.top + 100.0}));
    assert_eq!(crate::walls::sweeps::built(&s.model, w, None).len(), 1, "one piece over the door");
    run(&mut s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
    // Standing 200 to 400 over an origin 100 under the head: the profile clears the door, its origin runs through it.
    slab_profile(&mut s, "Raised", 200.0, 400.0);
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Raised", "type": "A", "height": h.top - 100.0}));
    let pieces = crate::walls::sweeps::built(&s.model, w, None);
    assert_eq!(pieces.len(), 2, "a piece each side of the door");
    assert!(!pieces.iter().flat_map(|b| b.tris.iter().flatten()).any(|p| p[0] > h.s0 + 1e-6 && p[0] < h.s1 - 1e-6));
    run(&mut s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
    // An origin on the head, or 0.099 mm under it, runs on whole even with the profile hanging into the door; 0.198 mm under
    // it, it is cut.
    let count = |s: &mut Session, profile: &str, kind: &str, height: f64| {
        run(s, "wall_sweep", json!({"walls": [w], "profile": profile, "type": kind, "height": height}));
        let n = crate::walls::sweeps::built(&s.model, w, None).len();
        run(s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
        n
    };
    assert_eq!(count(&mut s, "Drop", "A", h.top), 1, "on the head");
    assert_eq!(count(&mut s, "Drop", "A", h.top - 0.099), 1, "0.099 mm under the head");
    assert_eq!(count(&mut s, "Drop", "A", h.top - 0.198), 2, "0.198 mm under the head");
    assert_eq!(count(&mut s, "Band", "Small", h.top), 1, "standing on the head");
    // A baseboard's origin on the floor, the door's bottom edge, with the profile standing up into the door: cut.
    assert_eq!(count(&mut s, "Band", "Small", h.bottom), 2, "a baseboard at the door");
    // Hanging down from the floor line, nothing of it in the door: whole.
    assert_eq!(count(&mut s, "Drop", "A", h.bottom), 1, "hanging under the door's bottom edge");
}

#[test]
fn a_cornice_and_a_separate_piece_below_it_run_over_a_window_its_origin_misses() {
    let (mut s, w) = one_wall();
    // A 200 deep cornice over its origin and a 40 by 50 piece of its own 400 under it.
    run(
        &mut s,
        "family",
        json!({"name": "Cornice", "category": "profile", "types": {"A": {}},
               "profile": [{"start": [0, 0], "end": [200, 0]}, {"start": [200, 0], "end": [200, 220]},
                           {"start": [200, 220], "end": [0, 220]}, {"start": [0, 220], "end": [0, 0]},
                           {"start": [0, -400], "end": [0, -450]}, {"start": [0, -450], "end": [40, -450]},
                           {"start": [40, -450], "end": [40, -400]}, {"start": [40, -400], "end": [0, -400]}]}),
    );
    let window = run(&mut s, "window", json!({"wall": w, "offset": 2500, "sill": 900}))["id"].as_u64().unwrap();
    let h = hole_of(&s, w, window);
    // The lower piece crosses the window, the origin stands 200 over its head: one run, both pieces over the window.
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Cornice", "type": "A", "height": h.top + 200.0}));
    let built = crate::walls::sweeps::built(&s.model, w, None);
    assert_eq!(built.len(), 1, "one run over the window");
    let all: Vec<[P3; 3]> = built.iter().flat_map(|b| b.tris.iter().copied()).collect();
    for z in [h.top + 200.0, h.top - 250.0] {
        assert!(has(&all, [0.0, face(&s.model, w), z]) && has(&all, [5000.0, face(&s.model, w), z]), "both pieces end to end at {z}");
    }
    // Lowered so the origin runs through the window: both pieces stop at its jambs and return.
    run(&mut s, "wall_sweep_returns", json!({"wall": w, "sweep": 0, "openings": true}));
    run(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 0, "height": h.top - 50.0}));
    let built = crate::walls::sweeps::built(&s.model, w, None);
    assert!(built.len() > 2, "{} pieces", built.len());
    assert!(!built.iter().flat_map(|b| b.tris.iter().flatten()).any(|p| p[0] > h.s0 + 1e-6 && p[0] < h.s1 - 1e-6));
}

#[test]
fn a_vertical_sweep_is_cut_where_its_origin_line_crosses_a_door() {
    let (mut s, w) = one_wall();
    let door = run(&mut s, "door", json!({"wall": w, "offset": 2000}))["id"].as_u64().unwrap();
    let h = hole_of(&s, w, door);
    // Its origin 50 short of the jamb, the band reaching 200 the wall's way over the door: base to top.
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": h.s0 - 50.0}));
    assert!(corners(&s.model, w).iter().any(|p| p[2].abs() < 1e-6), "down to the base");
    run(&mut s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
    // Its origin on the jamb, or 0.099 mm inside it, runs base to top, as at a head; 0.198 mm inside, it stands over the head only.
    for (along, whole) in [(h.s0, true), (h.s0 + 0.099, true), (h.s0 + 0.198, false)] {
        run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": along}));
        assert_eq!(corners(&s.model, w).iter().any(|p| p[2].abs() < 1e-6), whole, "along {along}");
        run(&mut s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
    }
    // Its origin 50 inside the jamb: only over the head.
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": h.s0 + 50.0}));
    assert!(corners(&s.model, w).iter().all(|p| p[2] >= h.top - 1e-6));
}

#[test]
fn a_baseboard_always_stops_at_a_door_whatever_its_sill_and_a_window_keeps_the_origin_rule() {
    let (mut s, w) = one_wall();
    let flush = run(&mut s, "door", json!({"wall": w, "offset": 1200}))["id"].as_u64().unwrap();
    let raised = run(&mut s, "door", json!({"wall": w, "offset": 3500, "sill": 150}))["id"].as_u64().unwrap();
    let (f, r) = (hole_of(&s, w, flush), hole_of(&s, w, raised));
    assert!(f.bottom.abs() < 1e-6 && (r.bottom - 150.0).abs() < 1e-6, "{} {}", f.bottom, r.bottom);
    let gaps = |s: &Session| -> Vec<(f64, f64)> {
        let b = crate::walls::sweeps::built(&s.model, w, None);
        let mut xs: Vec<(f64, f64)> =
            b.iter().map(|p| p.tris.iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q[0]), hi.max(q[0])))).collect();
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        xs.windows(2).map(|p| (p[0].1, p[1].0)).filter(|(a, b)| b - a > 1.0).collect()
    };
    // At the floor, 20 mm over it, and under the raised door's sill: stopped at both doors, jamb to jamb.
    for height in [0.0, 20.0, 100.0] {
        run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": height}));
        let g = gaps(&s);
        assert_eq!(g.len(), 2, "at {height}: {g:?}");
        for ((a, b), h) in g.iter().zip([f, r]) {
            assert!((a - h.s0).abs() < 1e-6 && (b - h.s1).abs() < 1e-6, "at {height}: {a}..{b} against {}..{}", h.s0, h.s1);
        }
        run(&mut s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
    }
    // A window keeps the origin rule: a band under its sill runs on, one through it stops.
    let window = run(&mut s, "window", json!({"wall": w, "offset": 2300, "sill": 900}))["id"].as_u64().unwrap();
    let h = hole_of(&s, w, window);
    let at = |s: &mut Session, height: f64| {
        run(s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": height}));
        let g = gaps(s);
        run(s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
        g.iter().any(|(a, b)| (a - h.s0).abs() < 1e-6 && (b - h.s1).abs() < 1e-6)
    };
    assert!(!at(&mut s, h.bottom - 200.0), "under the window's sill: runs on over it");
    assert!(at(&mut s, h.bottom + 100.0), "through the window: stopped");
}

#[test]
fn a_door_high_in_a_tall_wall_counts_down_only_to_its_own_floor() {
    let mut s = Session::new();
    band(&mut s);
    // A new project's levels stand at 0 and 3000.
    assert!(s.model.levels().iter().any(|(_, l)| (l.elevation - 3000.0).abs() < 1e-6));
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 6000}))["ids"][0].as_u64().unwrap() as Id;
    let door = run(&mut s, "door", json!({"wall": w, "offset": 2500, "sill": 3000}))["id"].as_u64().unwrap();
    let h = hole_of(&s, w, door);
    assert!((h.bottom - 3000.0).abs() < 1e-6, "{}", h.bottom);
    let count = |s: &mut Session, height: f64| {
        run(s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": height}));
        let n = crate::walls::sweeps::built(&s.model, w, None).len();
        run(s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
        n
    };
    // A water table at 300 and the lower floor's baseboard stay whole under the upper door.
    assert_eq!(count(&mut s, 300.0), 1, "the water table");
    assert_eq!(count(&mut s, 0.0), 1, "the lower floor's baseboard");
    // The upper floor's baseboard stops at it.
    assert_eq!(count(&mut s, 3000.0), 2, "the upper floor's baseboard");
    assert_eq!(count(&mut s, 3020.0), 2, "a baseboard just over the upper floor");
}

/// Where wall `w`'s sweeps stop and start again along x: each gap between two of its pieces.
fn gaps_along_x(s: &Session, w: Id) -> Vec<(f64, f64)> {
    let b = crate::walls::sweeps::built(&s.model, w, None);
    let mut xs: Vec<(f64, f64)> =
        b.iter().map(|p| p.tris.iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q[0]), hi.max(q[0])))).collect();
    xs.sort_by(|a, b| a.0.total_cmp(&b.0));
    xs.windows(2).map(|p| (p[0].1, p[1].0)).filter(|(a, b)| b - a > 1.0).collect()
}

/// Wall `w`'s gaps with one "Band" sweep at `height` on `face`, taken off again after.
fn gaps_at(s: &mut Session, w: Id, height: f64, face: &str) -> Vec<(f64, f64)> {
    run(s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": height, "face": face}));
    let g = gaps_along_x(s, w);
    run(s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
    g
}

/// An arched window family, 1000 wide with its sill at 900: its void, 400 deep through the wall, is a rectangle 1000 high
/// with a half circle of 500 on it, so its top is at 2400.
fn arched(s: &mut Session) {
    let mut profile = vec![json!([-500, 0]), json!([500, 0])];
    for k in 0..=16 {
        let a = std::f64::consts::PI * f64::from(k) / 16.0;
        profile.push(json!([(500.0 * a.cos()).round(), (1000.0 + 500.0 * a.sin()).round()]));
    }
    run(
        s,
        "family",
        json!({"name": "Arched", "category": "window", "types": {"A": {}},
        "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1500}, {"name": "Sill Height", "value": 900}],
        "forms": [
            {"void": true, "plane": "xz", "profile": profile, "from": -200, "to": 200},
            {"profile": [[-500, -40], [500, -40], [500, 40], [-500, 40]], "from": 0, "to": 40, "material": ""}
        ]}),
    );
}

#[test]
fn a_windows_own_void_cuts_a_sweep_in_its_shape_not_its_rectangle() {
    let (mut s, w) = one_wall();
    arched(&mut s);
    run(&mut s, "window", json!({"wall": w, "offset": 2500, "family": "Arched"}));
    // Through its square part: jamb to jamb.
    let g = gaps_at(&mut s, w, 1400.0, "exterior");
    assert!(g.len() == 1 && (g[0].0 - 2000.0).abs() < 2.0 && (g[0].1 - 3000.0).abs() < 2.0, "{g:?}");
    // Through its arch, 400 over the arch's springing: only as wide as the arch there (600 for a true circle), not 1000.
    let g = gaps_at(&mut s, w, 2300.0, "exterior");
    assert_eq!(g.len(), 1, "{g:?}");
    let wide = g[0].1 - g[0].0;
    assert!(wide > 540.0 && wide < 620.0 && ((g[0].0 + g[0].1) / 2.0 - 2500.0).abs() < 2.0, "{g:?}");
    // Over the arch: whole.
    assert!(gaps_at(&mut s, w, 2450.0, "exterior").is_empty());
    // A vertical sweep 400 off its middle stands below its sill and again over the arch where it passes, under its rectangle's
    // head: the arch is 1300 over the sill there.
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "vertical": true, "along": 2900}));
    let b = crate::walls::sweeps::built(&s.model, w, None);
    let mut spans: Vec<(f64, f64)> = b.iter().map(|p| (p.bottom, p.top)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(spans.len(), 2, "{spans:?}");
    assert!((spans[0].1 - 900.0).abs() < 1.0 && spans[1].0 > 2150.0 && spans[1].0 < 2230.0, "{spans:?}");
}

#[test]
fn a_niche_cuts_the_sweep_on_its_own_face_and_leaves_the_other_faces_whole() {
    let (mut s, w) = one_wall();
    // A shallow niche: a void 400 square and 50 deep into the face it is placed on.
    run(
        &mut s,
        "family",
        json!({"name": "Niche", "category": "generic", "types": {"A": {}},
               "options": {"work_plane_based": true, "always_vertical": false},
               "forms": [{"void": true, "profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "from": -50, "to": 10}]}),
    );
    let y = face(&s.model, w);
    run(&mut s, "component", json!({"family": "Niche", "at": [2500, y, 1200], "host": {"face": {"element": w, "face": "exterior"}}}));
    let g = gaps_at(&mut s, w, 1200.0, "exterior");
    assert!(g.len() == 1 && (g[0].0 - 2300.0).abs() < 2.0 && (g[0].1 - 2700.0).abs() < 2.0, "{g:?}");
    assert!(gaps_at(&mut s, w, 1200.0, "interior").is_empty(), "the niche never reaches the interior face");
    assert!(gaps_at(&mut s, w, 1500.0, "exterior").is_empty(), "over the niche");
}

#[test]
fn a_void_cut_into_the_wall_with_cut_geometry_cuts_its_sweep() {
    let (mut s, w) = one_wall();
    run(
        &mut s,
        "family",
        json!({"name": "Cutter", "category": "generic", "types": {"A": {}}, "options": {"cut_with_voids_when_loaded": true},
               "forms": [{"void": true, "profile": [[-200, -400], [200, -400], [200, 400], [-200, 400]], "from": 900, "to": 1500}]}),
    );
    let c = run(&mut s, "component", json!({"family": "Cutter", "at": [2500, 0]}))["id"].as_u64().unwrap();
    assert!(gaps_at(&mut s, w, 1200.0, "exterior").is_empty(), "not cut yet");
    run(&mut s, "cut_geometry", json!({"target": w, "cutter": c}));
    let g = gaps_at(&mut s, w, 1200.0, "exterior");
    assert!(g.len() == 1 && (g[0].0 - 2300.0).abs() < 2.0 && (g[0].1 - 2700.0).abs() < 2.0, "{g:?}");
    assert!(gaps_at(&mut s, w, 1600.0, "interior").is_empty(), "over the void");
}

/// A door family 900 wide whose own void starts `from` over its bottom, with a threshold under it.
fn voided_door(s: &mut Session, name: &str, from: f64) {
    run(
        s,
        "family",
        json!({"name": name, "category": "door", "types": {"A": {}},
        "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
        "forms": [
            {"void": true, "plane": "xz", "profile": [[-450, from], [450, from], [450, 2100], [-450, 2100]], "from": -200, "to": 200},
            {"profile": [[-450, -20], [450, -20], [450, 20], [-450, 20]], "from": 0, "to": 40, "material": ""}
        ]}),
    );
}

#[test]
fn a_door_with_its_own_void_still_stops_a_baseboard_under_a_raised_sill_or_a_raised_void() {
    for (sill, from) in [(150, 0.0), (0, 20.0), (0, 180.0), (150, 60.0)] {
        let (mut s, w) = one_wall();
        voided_door(&mut s, "Voided Door", from);
        run(&mut s, "door", json!({"wall": w, "offset": 2500, "sill": sill, "family": "Voided Door"}));
        for height in [0.0, 10.0, 100.0, 1000.0] {
            let g = gaps_at(&mut s, w, height, "exterior");
            let whole = g.len() == 1 && (g[0].0 - 2050.0).abs() < 2.0 && (g[0].1 - 2950.0).abs() < 2.0;
            assert!(whole, "sill {sill}, void from {from}, at {height}: {g:?}");
        }
        assert!(gaps_at(&mut s, w, 2400.0, "exterior").is_empty(), "over its head");
        // One hanging from its origin right where the void begins falls between neither.
        let begins = f64::from(sill) + from;
        if begins > 0.0 {
            slab_profile(&mut s, "Hung", -10.0, 0.0);
            for height in [begins - 0.1, begins, begins + 0.1] {
                run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Hung", "type": "A", "height": height}));
                assert_eq!(gaps_along_x(&s, w).len(), 1, "sill {sill}, void from {from}, hung at {height}");
                run(&mut s, "wall_sweep_remove", json!({"wall": w, "sweep": 0}));
            }
        }
    }
}

#[test]
fn a_windows_own_void_cuts_the_sweep_of_a_curved_wall() {
    let mut s = Session::new();
    band(&mut s);
    arched(&mut s);
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "arc": 60, "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    run(&mut s, "window", json!({"wall": w, "offset": 3000, "family": "Arched"}));
    for face in ["exterior", "interior"] {
        let g = gaps_at(&mut s, w, 1400.0, face);
        assert!(g.len() == 1 && (g[0].1 - g[0].0 - 1000.0).abs() < 60.0, "{face}: {g:?}");
        assert!(gaps_at(&mut s, w, 2450.0, face).is_empty(), "{face}: over the arch");
    }
}

#[test]
fn a_baseboard_on_the_subfloor_level_stops_at_a_door_over_the_finish_floor_level() {
    let (mut s, w) = one_wall();
    voided_door(&mut s, "Voided Door", 20.0);
    // The finish floor 20 over the subfloor, on which the wall and its baseboard stand; both doors' sills raised.
    run(&mut s, "level", json!({"name": "Finish floor", "elevation": 20}));
    run(&mut s, "door", json!({"wall": w, "offset": 1200, "sill": 150}));
    run(&mut s, "door", json!({"wall": w, "offset": 3500, "sill": 150, "family": "Voided Door"}));
    for height in [0.0, 5.0, 20.0, 100.0] {
        assert_eq!(gaps_at(&mut s, w, height, "exterior").len(), 2, "at {height}");
    }
    // A strip that lies wholly under the finish floor never reaches the doors' floor: it runs on.
    slab_profile(&mut s, "Strip", 0.0, 15.0);
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Strip", "type": "A", "height": 0}));
    assert!(gaps_along_x(&s, w).is_empty());
}

#[test]
fn a_band_under_an_upper_door_runs_on_even_where_it_reaches_over_that_floor() {
    let mut s = Session::new();
    band(&mut s);
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 6000}))["ids"][0].as_u64().unwrap() as Id;
    run(&mut s, "door", json!({"wall": w, "offset": 2500, "sill": 3000}));
    // 200 high: well under the upper floor, just under it, and across its line, from an origin on no level of that floor.
    for height in [0.0, 300.0, 2700.0, 2800.0, 2900.0, 2990.0] {
        assert!(gaps_at(&mut s, w, height, "exterior").is_empty(), "one floor level, a band at {height}");
    }
    // With a subfloor 20 under that floor, only what stands on the subfloor stops; a band from under it still runs on.
    run(&mut s, "level", json!({"name": "Upper subfloor", "elevation": 2980}));
    for height in [0.0, 300.0, 2700.0, 2900.0, 2970.0] {
        assert!(gaps_at(&mut s, w, height, "exterior").is_empty(), "with a subfloor, a band at {height}");
    }
    for height in [2980.0, 2990.0, 3000.0] {
        assert_eq!(gaps_at(&mut s, w, height, "exterior").len(), 1, "a baseboard at {height}");
    }
}

#[test]
fn a_baseboard_at_a_walls_foot_under_the_finish_floor_level_stops_at_its_doors() {
    let mut s = Session::new();
    band(&mut s);
    // The subfloor is no level of its own: the wall's base stands 20 under the only floor level.
    let p = json!({"points": [[0, 0], [5000, 0]], "height": 3000, "base_offset": -20});
    let w = run(&mut s, "wall", p)["ids"][0].as_u64().unwrap() as Id;
    assert!((s.model.base_z(s.model.wall(w).unwrap()) + 20.0).abs() < 1e-6);
    // One door on the level, one with a raised sill, each sill over the level.
    let flush = run(&mut s, "door", json!({"wall": w, "offset": 1200, "sill": 0}))["id"].as_u64().unwrap();
    run(&mut s, "door", json!({"wall": w, "offset": 3500, "sill": 150}));
    assert!(hole_of(&s, w, flush).bottom.abs() < 1e-6);
    for height in [0.0, 5.0, 20.0] {
        assert_eq!(gaps_at(&mut s, w, height, "exterior").len(), 2, "at {height}");
    }
    // Under the floor altogether, it runs on.
    slab_profile(&mut s, "Strip", 0.0, 15.0);
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Strip", "type": "A", "height": 0}));
    assert!(gaps_along_x(&s, w).is_empty());
}

#[test]
fn a_wall_takes_the_same_sweep_in_the_same_place_once() {
    let mut s = Session::new();
    band(&mut s);
    slab_profile(&mut s, "Other", 0.0, 50.0);
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    let other = run(&mut s, "wall", json!({"points": [[0, 4000], [5000, 4000]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    let at = |more: Value| {
        let mut p = json!({"walls": [w], "profile": "Other", "type": "A", "height": 1000});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        p
    };
    let count = |s: &Session, w: Id| s.model.wall(w).unwrap().sweeps.len();
    run(&mut s, "wall_sweep", at(json!({})));
    // Again, within the model's tolerance (1 mm), painted, or on a list of walls that has one with it: refused whole.
    for p in [at(json!({})), at(json!({"height": 1000.5})), at(json!({"material": "Oak"})), at(json!({"walls": [other, w]}))] {
        let e = s.execute("wall_sweep", &p).unwrap_err();
        assert!(e.contains("already"), "{e}");
        assert_eq!((count(&s, w), count(&s, other)), (1, 0));
    }
    // Another height, face, offset or flip is another sweep, and so is a vertical one, once.
    run(&mut s, "wall_sweep", at(json!({"height": 1010})));
    run(&mut s, "wall_sweep", at(json!({"face": "interior"})));
    run(&mut s, "wall_sweep", at(json!({"offset": 10})));
    run(&mut s, "wall_sweep", at(json!({"flip": true})));
    let up = json!({"walls": [w], "profile": "Other", "type": "A", "vertical": true, "along": 2000});
    run(&mut s, "wall_sweep", up.clone());
    assert!(s.execute("wall_sweep", &up).unwrap_err().contains("already"));
    assert_eq!(count(&s, w), 6);
    // Two runs that share the height and not the length stand side by side; one that overlaps them doesn't.
    run(&mut s, "wall_sweep", at(json!({"height": 2000, "end_offset": 3000})));
    run(&mut s, "wall_sweep", at(json!({"height": 2000, "start_offset": 2000})));
    assert!(s.execute("wall_sweep", &at(json!({"height": 2000, "start_offset": 1000}))).unwrap_err().contains("already"));
}

#[test]
fn a_sweep_isnt_moved_onto_its_double_but_a_double_from_a_file_can_still_be_edited() {
    let mut s = Session::new();
    slab_profile(&mut s, "Other", 0.0, 50.0);
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    for height in [1000, 2000] {
        run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Other", "type": "A", "height": height}));
    }
    let e = s.execute("wall_sweep_set", &json!({"wall": w, "sweep": 1, "height": 1000})).unwrap_err();
    assert!(e.contains("already"), "{e}");
    assert_eq!(s.model.wall(w).unwrap().sweeps[1].height, 2000.0);
    // An older file may hold a double: its mark can be typed, and it can be moved off.
    if let Some(crate::model::Element::Wall(x)) = s.model_mut().elements.get_mut(w) {
        x.sweeps[1].height = 1000.0;
    }
    run(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 1, "mark": "B"}));
    run(&mut s, "wall_sweep_set", json!({"wall": w, "sweep": 1, "height": 1500}));
}
