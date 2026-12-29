//! Wall reveals: a project's profile family cut into walls' faces as a groove (`wall_reveal`). A reveal takes its profile out
//! of its wall, mitres with the same reveal on the next wall, runs out through a free end and across openings, shows in 3D,
//! plans and sections, goes to IFC as a recess, never stops a sweep, follows its wall's edits, and is refused where it can't be.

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

/// A profile family "Joint": 20 deep by 50 high over its origin (`Small`), 40 by 50 (`Deep`), 500 by 50 (`Through`); and "Vee",
/// a V 20 deep and 40 high about its origin.
fn profiles(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Joint", "category": "profile",
               "parameters": [{"name": "Depth", "kind": "length", "value": 20}, {"name": "Height", "kind": "length", "value": 50}],
               "types": {"Small": {}, "Deep": {"Depth": 40}, "Through": {"Depth": 500}},
               "profile": [{"start": [0, 0], "end": ["Depth", 0]}, {"start": ["Depth", 0], "end": ["Depth", "Height"]},
                           {"start": ["Depth", "Height"], "end": [0, "Height"]}, {"start": [0, "Height"], "end": [0, 0]}]}),
    );
    run(
        s,
        "family",
        json!({"name": "Vee", "category": "profile", "types": {"V": {}},
               "profile": [{"start": [0, -20], "end": [20, 0]}, {"start": [20, 0], "end": [0, 20]}, {"start": [0, 20], "end": [0, -20]}]}),
    );
}

/// One straight wall 5 m long and 3 m high along x from the origin, joined to nothing.
fn lone() -> (Session, Id) {
    let mut s = Session::new();
    profiles(&mut s);
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 3000}));
    let id = r["ids"][0].as_u64().unwrap() as Id;
    (s, id)
}

/// A 4 m square room of walls drawn clockwise (their exterior faces out), 3 m high.
fn room() -> (Session, Vec<Id>) {
    let mut s = Session::new();
    profiles(&mut s);
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000], [4000, 4000], [4000, 0], [0, 0]], "height": 3000}));
    let ids = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
    (s, ids)
}

/// What wall `id` is made of in the 3D view, as one volume in mm³.
fn volume(m: &Model, id: Id) -> f64 {
    crate::view3d::drawn_wall_volume(m, id)
}

fn cutter(m: &Model, id: Id) -> Vec<P3> {
    crate::walls::sweeps::reveals::cutters(m, id, None).into_iter().flat_map(|(_, t)| t).flatten().collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 5.0
}

#[test]
fn a_reveal_takes_its_profile_out_of_its_wall_from_end_to_end() {
    let (mut s, w) = lone();
    let whole = volume(&s.model, w);
    let r = run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1000}));
    assert_eq!(r["reveals"], json!([0]));
    let cut = whole - volume(&s.model, w);
    assert!(near(cut, 5000.0 * 20.0 * 50.0), "{cut}");
    // The V: half its box. Its lip out of the face takes nothing more.
    let (mut s, w) = lone();
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Vee", "type": "V", "height": 1000, "face": "interior"}));
    let cut = whole - volume(&s.model, w);
    assert!(near(cut, 5000.0 * 20.0 * 40.0 / 2.0), "{cut}");
    // On the interior face, not the exterior.
    let (ext, int) = crate::walls::faces(&s.model, s.model.wall(w).unwrap());
    assert!(cutter(&s.model, w).iter().all(|p| (p[1] - int).abs() < 21.0 && (p[1] - ext).abs() > 21.0));
    // Taken off, the wall is whole again.
    run(&mut s, "wall_reveal_remove", json!({"wall": w, "reveal": 0}));
    assert!(near(volume(&s.model, w), whole));
}

#[test]
fn offsets_stop_a_reveal_short_of_its_walls_ends_and_a_vertical_one_runs_base_to_top() {
    let (mut s, w) = lone();
    let whole = volume(&s.model, w);
    let p = json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1000, "start_offset": 500, "end_offset": 1000});
    run(&mut s, "wall_reveal", p);
    assert!(near(whole - volume(&s.model, w), 3500.0 * 20.0 * 50.0));
    let x: Vec<f64> = cutter(&s.model, w).iter().map(|p| p[0]).collect();
    assert!(near(x.iter().copied().fold(f64::MAX, f64::min), 500.0) && near(x.iter().copied().fold(f64::MIN, f64::max), 4000.0));
    let (mut s, w) = lone();
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "vertical": true, "along": 2000}));
    assert!(near(whole - volume(&s.model, w), 3000.0 * 20.0 * 50.0));
    // Two that cross take their crossing once.
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1000}));
    assert!(near(whole - volume(&s.model, w), (3000.0 + 5000.0 - 50.0) * 20.0 * 50.0));
}

#[test]
fn the_same_reveal_round_a_room_mitres_at_every_corner_inside_and_out() {
    for face in ["exterior", "interior"] {
        let (mut s, ids) = room();
        let whole: f64 = ids.iter().map(|id| volume(&s.model, *id)).sum();
        run(&mut s, "wall_reveal", json!({"walls": ids, "profile": "Joint", "type": "Small", "height": 1000, "face": face}));
        let left: f64 = ids.iter().map(|id| volume(&s.model, *id)).sum();
        let (ext, int) = crate::walls::faces(&s.model, s.model.wall(ids[0]).unwrap());
        let side = 4000.0 + 2.0 * if face == "exterior" { ext } else { int };
        let ring = if face == "exterior" { side.powi(2) - (side - 40.0).powi(2) } else { (side + 40.0).powi(2) - side.powi(2) };
        assert!((whole - left - ring * 50.0).abs() < 50.0, "{face}: {} against {}", whole - left, ring * 50.0);
    }
}

#[test]
fn a_reveal_ends_square_at_a_corner_the_next_walls_reveal_doesnt_meet() {
    let (mut s, ids) = room();
    run(&mut s, "wall_reveal", json!({"walls": [ids[0]], "profile": "Joint", "type": "Small", "height": 1000}));
    let t = crate::walls::faces(&s.model, s.model.wall(ids[0]).unwrap()).0;
    let y = cutter(&s.model, ids[0]).iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    assert!((y - 4000.0 - t).abs() < 1e-6, "{y}");
}

#[test]
fn a_door_interrupts_a_reveal_and_the_groove_goes_on_past_it() {
    let (mut s, w) = lone();
    run(&mut s, "door", json!({"wall": w, "offset": 2500}));
    let whole = volume(&s.model, w);
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1000}));
    let width = s.model.elements.values().find_map(|e| s.model.opening_type(e)).unwrap().width;
    let cut = whole - volume(&s.model, w);
    assert!(near(cut, (5000.0 - width) * 20.0 * 50.0), "{cut} with a door {width} wide");
}

#[test]
fn a_reveal_never_stops_the_trim_set_over_it() {
    let (mut s, w) = lone();
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1010}));
    let before = crate::walls::sweeps::meshes(&s.model, w, None);
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1000}));
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Deep", "vertical": true, "along": 2500}));
    let after = crate::walls::sweeps::meshes(&s.model, w, None);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].0, after[0].0, "the band is whole over both grooves");
}

#[test]
fn a_reveal_on_a_curved_wall_follows_its_face() {
    let mut s = Session::new();
    profiles(&mut s);
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "arc": 106, "height": 3000}));
    let w = r.get("id").or_else(|| r["ids"].get(0)).and_then(Value::as_u64).unwrap() as Id;
    let whole = volume(&s.model, w);
    for face in ["exterior", "interior"] {
        run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1000, "face": face}));
        let cut = whole - volume(&s.model, w);
        let length = crate::walls::Axis::of(s.model.wall(w).unwrap()).length();
        assert!((cut / (length * 20.0 * 50.0) - 1.0).abs() < 0.04, "{face}: {cut} along {length}");
        run(&mut s, "wall_reveal_remove", json!({"wall": w, "reveal": 0}));
    }
}

#[test]
fn a_reveal_that_would_cut_nothing_or_cut_through_is_refused_and_says_why() {
    let (mut s, w) = lone();
    let p = |ty: &str, height: f64| json!({"walls": [w], "profile": "Joint", "type": ty, "height": height});
    assert!(err(&mut s, "wall_reveal", p("Through", 1000.0)).contains("shallower"));
    assert!(err(&mut s, "wall_reveal", p("Small", 3000.0)).contains("clear of the wall"));
    assert!(err(&mut s, "wall_reveal", p("None", 1000.0)).contains("no type"));
    assert!(err(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small"})).contains("`height`"));
    assert!(
        err(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1000, "flip": true}))
            .contains("flip")
    );
    let past = json!({"walls": [w], "profile": "Joint", "type": "Small", "vertical": true, "along": 9000});
    assert!(err(&mut s, "wall_reveal", past).contains("along a wall"));
    run(&mut s, "wall_reveal", p("Small", 1000.0));
    assert!(err(&mut s, "wall_reveal", p("Small", 1000.0)).contains("takes nothing"));
    assert_eq!(s.model.wall(w).unwrap().reveals.len(), 1);
    // A slanted wall, and a profile drawn behind its origin.
    run(
        &mut s,
        "family",
        json!({"name": "Behind", "category": "profile", "types": {"B": {}},
               "profile": [{"start": [0, 0], "end": [-20, 0]}, {"start": [-20, 0], "end": [-20, 20]},
                           {"start": [-20, 20], "end": [0, 20]}, {"start": [0, 20], "end": [0, 0]}]}),
    );
    assert!(err(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Behind", "type": "B", "height": 500})).contains("+x"));
    assert!(err(&mut s, "modify", json!({"id": w, "slant": 10})).contains("reveal"));
}

#[test]
fn a_wall_lowered_under_its_reveal_keeps_it_uncut_and_warns() {
    let (mut s, w) = lone();
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 2500}));
    assert!(!s.model.warnings().iter().any(|t| t.contains("reveal")));
    run(&mut s, "modify", json!({"id": w, "height": 2000}));
    assert!(cutter(&s.model, w).is_empty());
    assert!(s.model.warnings().iter().any(|t| t.contains("reveal 0 isn't cut")), "{:?}", s.model.warnings());
    // Its words can still be changed, and it is cut again once it's on the wall.
    run(&mut s, "wall_reveal_set", json!({"wall": w, "reveal": 0, "mark": "R1"}));
    run(&mut s, "wall_reveal_set", json!({"wall": w, "reveal": 0, "height": 500}));
    assert!(!cutter(&s.model, w).is_empty());
}

#[test]
fn a_reveal_is_a_part_with_its_own_ids_and_follows_its_walls_edits() {
    let (mut s, w) = lone();
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1000, "start_offset": 500}));
    let r = s.model.wall(w).unwrap().reveals[0].clone();
    assert!(r.id >= crate::ids::FIRST_ID && !r.guid.is_nil());
    run(&mut s, "wall_reveal_set", json!({"wall": w, "reveal": r.guid.to_string(), "type": "Deep"}));
    let kept = s.model.wall(w).unwrap().reveals[0].clone();
    assert_eq!((kept.id, kept.guid, kept.type_name.as_str()), (r.id, r.guid, "Deep"));
    // Its profile renamed, it follows.
    run(&mut s, "family", json!({"name": "Joint", "rename": "Groove"}));
    assert_eq!(s.model.wall(w).unwrap().reveals[0].profile, "Groove");
    // Flipped, it stays where it is.
    let was = cutter(&s.model, w);
    run(&mut s, "flip", json!({"ids": [w]}));
    let now = cutter(&s.model, w);
    let ends = |v: &[P3], k: usize| v.iter().map(|p| p[k]).fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
    for k in 0..3 {
        let (a, b) = (ends(&was, k), ends(&now, k));
        assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6, "axis {k}: {a:?} then {b:?}");
    }
    // Split, each part keeps its share and they cut as much as before.
    let whole = volume(&s.model, w);
    run(&mut s, "split", json!({"id": w, "at": [2000, 0]}));
    let walls: Vec<Id> = s.model.elements.iter().filter(|(_, e)| matches!(e, crate::model::Element::Wall(_))).map(|(id, _)| *id).collect();
    assert_eq!(walls.len(), 2);
    let left: f64 = walls.iter().map(|id| volume(&s.model, *id)).sum();
    assert!(near(whole, left), "{whole} then {left}");
    // Saved and read again, the same.
    let text = serde_json::to_string(&s.model).unwrap();
    let back: Model = serde_json::from_str(&text).unwrap();
    assert_eq!(back.wall(w).unwrap().reveals, s.model.wall(w).unwrap().reveals);
}

#[test]
fn a_reveal_goes_to_ifc_as_a_recess() {
    let (mut s, w) = lone();
    let before = crate::ifc::export(&s.model);
    assert!(!before.contains(".RECESS."));
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "vertical": true, "along": 2000}));
    let r = s.model.wall(w).unwrap().reveals[0].clone();
    let file = crate::ifc::export(&s.model);
    let id = crate::ifc::compress(r.guid.as_u128());
    let line = file.lines().find(|l| l.contains(".RECESS.")).expect("a recess");
    assert!(line.contains(&id) && line.contains("IFCOPENINGELEMENT"), "{line}");
    let opening = line.split('=').next().unwrap();
    assert!(file.lines().any(|l| l.contains("IFCRELVOIDSELEMENT") && l.contains(&format!("{opening})"))));
}

#[test]
fn a_project_with_no_profile_gets_the_starter_groove_in_its_units() {
    let mut s = Session::new();
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "height": 3000}));
    let w = r["ids"][0].as_u64().unwrap() as Id;
    let whole = volume(&s.model, w);
    // None but the starter fascias' and gutters', which no reveal takes unasked.
    let profiles = |s: &Session| s.model.families.values().filter(|f| f.is_profile()).count();
    let starters = profiles(&s);
    run(&mut s, "wall_reveal", json!({"walls": [w], "height": 1000}));
    let r = s.model.wall(w).unwrap().reveals[0].clone();
    assert!(s.model.families[&r.profile].is_profile());
    let z: Vec<f64> = cutter(&s.model, w).iter().map(|p| p[2]).collect();
    let (lo, hi) = (z.iter().copied().fold(f64::MAX, f64::min), z.iter().copied().fold(f64::MIN, f64::max));
    assert!(near(lo + hi, 2000.0) && hi - lo < 21.0, "about its height: {lo} to {hi}");
    assert!(whole - volume(&s.model, w) > 1.0e6);
    // Again, and it is the same family; undone, the first took both the groove and its family.
    run(&mut s, "wall_reveal", json!({"walls": [w], "height": 2000}));
    assert_eq!(profiles(&s), starters + 1);
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(profiles(&s), starters);
}

#[test]
fn grooves_back_to_back_may_not_cut_the_wall_in_two() {
    let (mut s, w) = lone();
    let thick = s.model.thickness(s.model.wall(w).unwrap());
    run(&mut s, "family", json!({"name": "Joint", "types": {"Half": {"Depth": thick * 0.6}}}));
    let p = |face: &str, height: f64| json!({"walls": [w], "profile": "Joint", "type": "Half", "height": height, "face": face});
    run(&mut s, "wall_reveal", p("exterior", 1000.0));
    assert!(err(&mut s, "wall_reveal", p("interior", 1020.0)).contains("in two"));
    // Clear of it in height, it may be as deep.
    run(&mut s, "wall_reveal", p("interior", 1100.0));
    assert!(err(&mut s, "wall_reveal_set", json!({"wall": w, "reveal": 1, "height": 1010})).contains("in two"));
}

#[test]
fn a_point_on_a_groove_or_near_its_edge_picks_it_and_its_strip_stops_at_a_door() {
    use crate::walls::sweeps::reveals::{length, strip, which};
    let (mut s, w) = lone();
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1000}));
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "vertical": true, "along": 1000}));
    let y = crate::walls::faces(&s.model, s.model.wall(w).unwrap()).0;
    assert_eq!(which(&s.model, w, [3000.0, y, 1025.0], 0.0), Some(0));
    assert_eq!(which(&s.model, w, [3000.0, y, 1060.0], 15.0), Some(0));
    assert_eq!(which(&s.model, w, [3000.0, y, 1080.0], 15.0), None);
    assert_eq!(which(&s.model, w, [1025.0, y, 2000.0], 0.0), Some(1));
    assert_eq!(which(&s.model, w, [3000.0, -y, 1025.0], 0.0), None, "the other face");
    let r = s.model.wall(w).unwrap().reveals[0].clone();
    assert!(near(length(&s.model, w, &r).unwrap(), 5000.0));
    run(&mut s, "door", json!({"wall": w, "offset": 2500}));
    let width = s.model.elements.values().find_map(|e| s.model.opening_type(e)).unwrap().width;
    assert!(near(length(&s.model, w, &r).unwrap(), 5000.0 - width));
    assert_eq!(strip(&s.model, w, &r, (0.0, 50.0)).len(), 4);
}

#[test]
fn a_groove_crosses_the_joint_of_two_walls_in_line_with_no_skin_left() {
    let mut s = Session::new();
    profiles(&mut s);
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [2000, 0], [5000, 0]], "height": 3000}));
    let ids: Vec<Id> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
    let whole: f64 = ids.iter().map(|id| volume(&s.model, *id)).sum();
    run(&mut s, "wall_reveal", json!({"walls": ids, "profile": "Joint", "type": "Small", "height": 1000}));
    let left: f64 = ids.iter().map(|id| volume(&s.model, *id)).sum();
    assert!(near(whole - left, 5000.0 * 20.0 * 50.0), "{}", whole - left);
}

#[test]
fn a_plan_shows_an_upright_groove_and_not_one_along_the_wall_nor_any_at_coarse() {
    use crate::render::{Prim, View, draw};
    let (mut s, w) = lone();
    let level = s.model.levels()[0].0;
    let view = View { angle: 0.0, cx: 2500.0, cy: 0.0, scale: 0.25, width: 1600, height: 800 };
    let corners = |m: &Model| -> Vec<(f64, f64)> {
        let d = draw(m, level, view);
        let mine = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(w)).map(|(p, _)| p);
        let pts = mine.flat_map(|p| match p {
            Prim::Line { pts, .. } => pts.clone(),
            Prim::Fill { rings, .. } => rings.concat(),
            _ => Vec::new(),
        });
        pts.map(|q| view.mm(q)).map(|q| (q.0, q.1)).collect()
    };
    let face = crate::walls::faces(&s.model, s.model.wall(w).unwrap()).0.abs();
    let notch = |m: &Model| corners(m).iter().any(|q| near(q.0, 2000.0) && (q.1.abs() - (face - 20.0)).abs() < 1.0);
    run(&mut s, "detail", json!({"view": level, "detail": "fine"}));
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1190}));
    assert!(
        corners(&s.model).iter().all(|q| q.1.abs() > face - 1.0 || q.0 < 1.0 || q.0 > 4999.0),
        "a joint along the wall leaves its outline"
    );
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "vertical": true, "along": 2000}));
    assert!(notch(&s.model), "{:?}", corners(&s.model));
    run(&mut s, "detail", json!({"view": level, "detail": "coarse"}));
    assert!(!notch(&s.model));
}

/// Twelve courses round the face of a 9 m wall with six windows, and eight on a curved wall: what a rusticated floor asks for.
/// Prints how long each takes: `cargo test -p bimcraft-core --lib -- --ignored --nocapture reveal_timing`.
#[test]
#[ignore]
fn reveal_timing() {
    let mut s = Session::new();
    profiles(&mut s);
    let straight = run(&mut s, "wall", json!({"points": [[0, 0], [9000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap();
    for k in 0..6 {
        run(&mut s, "window", json!({"wall": straight, "offset": 900 + 1440 * k, "width": 800, "height": 1200, "sill": 900}));
    }
    let round = run(&mut s, "wall", json!({"points": [[0, 9000], [6000, 9000]], "arc": 120, "height": 3000}))["ids"][0].as_u64().unwrap();
    let time = |what: &str, f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        println!("{what}: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    };
    time("straight wall, no grooves", &mut || assert!(volume(&s.model, straight) > 0.0));
    time("curved wall, no grooves", &mut || assert!(volume(&s.model, round) > 0.0));
    for (wall, n) in [(straight, 12), (round, 8)] {
        for k in 0..n {
            time(&format!("wall {wall}, placing groove {k}"), &mut || {
                run(&mut s, "wall_reveal", json!({"walls": [wall], "profile": "Joint", "type": "Small", "height": 200 + 230 * k}));
            });
        }
    }
    time("straight wall, 12 grooves", &mut || assert!(volume(&s.model, straight) > 0.0));
    time("curved wall, 8 grooves", &mut || assert!(volume(&s.model, round) > 0.0));
    let cut = run(&mut s, "section", json!({"start": [4500, -3000], "end": [4500, 12000]}))["id"].as_u64().unwrap() as Id;
    let view = crate::render::View { angle: 0.0, cx: 7500.0, cy: 1500.0, scale: 0.1, width: 1600, height: 800 };
    time("a section through both", &mut || drop(crate::render::section(&s.model, cut, view)));
    time("warnings", &mut || assert!(s.model.warnings().iter().all(|w| !w.contains("reveal"))));
}

/// A curved wall's cut is held to a number of faces: 120 degrees on a 6 m chord takes thirteen square grooves, and says so in
/// the wall's words when it can take no more. The number may grow, never shrink.
#[test]
fn a_curved_wall_takes_thirteen_grooves_and_says_when_it_can_take_no_more() {
    let mut s = Session::new();
    profiles(&mut s);
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "arc": 120, "height": 3000}))["ids"][0].as_u64().unwrap();
    for k in 0..32 {
        let p = json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 100 + 90 * k});
        if let Err(e) = s.execute("wall_reveal", &p) {
            assert!(k >= 13, "only {k}: {e}");
            assert!(e.contains(&format!("curved wall {w} can take no more grooves of this profile: {k} are cut")), "{e}");
            assert!(s.model.warnings().iter().all(|w| !w.contains("reveal")), "those cut stay cut");
            return;
        }
    }
}

#[test]
fn a_wall_split_at_an_upright_groove_keeps_it_at_the_joint() {
    let (mut s, w) = lone();
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "vertical": true, "along": 2000}));
    run(&mut s, "split", json!({"id": w, "at": [2000, 0]}));
    let kept: Vec<f64> =
        s.model.elements.iter().filter_map(|(id, _)| s.model.wall(*id)).flat_map(|w| &w.reveals).map(|r| r.along).collect();
    assert_eq!(kept, [0.0]);
    assert!(s.model.warnings().iter().all(|w| !w.contains("reveal")), "{:?}", s.model.warnings());
}

#[test]
fn a_tool_is_told_which_walls_cant_take_a_reveal_and_steps_its_height_in_the_projects_units() {
    use crate::walls::sweeps::reveals::{self, WallReveal};
    let (mut s, w) = lone();
    let low = run(&mut s, "wall", json!({"points": [[0, 5000], [5000, 5000]], "height": 500}))["ids"][0].as_u64().unwrap();
    let r = WallReveal { height: 900.0, ..WallReveal::named("Joint", "Small") };
    assert_eq!(reveals::refusal(&s.model, w, &r), None);
    assert!(reveals::refusal(&s.model, low, &r).unwrap().contains("clear of the wall"));
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 900}));
    assert!(reveals::refusal(&s.model, w, &r).unwrap().contains("has that reveal"));
    assert_eq!((reveals::step(&s.model, 200.0), reveals::step(&s.model, 5.0)), (10.0, 1.0));
    run(&mut s, "units", json!({"length": "ft-in"}));
    assert_eq!((reveals::step(&s.model, 200.0), reveals::step(&s.model, 5.0)), (25.4, 3.175));
    // The starter groove, before it is in the project.
    let (name, ty, _) = reveals::starter(&s.model);
    assert_eq!(reveals::refusal(&s.model, low, &WallReveal { height: 200.0, ..WallReveal::named(&name, ty) }), None);
}

/// Payloads for the hostile sweep, with two joined walls of their own in its base project.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    run(
        base,
        "family",
        json!({"name": "Sweep Joint", "category": "profile", "types": {"A": {}},
               "profile": [{"start": [0, 0], "end": [20, 0]}, {"start": [20, 0], "end": [20, 50]}, {"start": [20, 50], "end": [0, 0]}]}),
    );
    let r = run(base, "wall", json!({"points": [[40000, -30000], [40000, -26000], [44000, -26000]]}));
    let (a, b) = (r["ids"][0].clone(), r["ids"][1].clone());
    run(base, "wall_reveal", json!({"walls": [a, b], "profile": "Sweep Joint", "type": "A", "height": 600}));
    let of = |more: Value| {
        let mut p = json!({"walls": [a, b], "profile": "Sweep Joint", "type": "A"});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ("wall_reveal", p)
    };
    vec![
        of(json!({"height": 900})),
        of(json!({"height": 1e300, "start_offset": -1e300})),
        of(json!({"height": "x", "face": "up"})),
        of(json!({"height": 900, "walls": [a, a]})),
        of(json!({"height": 900, "start_offset": 1e9, "end_offset": 1e9})),
        of(json!({"height": 900, "type": "B"})),
        of(json!({"vertical": true, "along": 500})),
        of(json!({"vertical": true, "along": -1e300, "face": "interior"})),
        of(json!({"vertical": "yes", "along": f64::NAN})),
        of(json!({"vertical": true, "along": 5, "height": 5})),
        ("wall_reveal", json!({"walls": [a], "height": 1200})),
        ("wall_reveal", json!({"walls": "x", "profile": 5, "height": []})),
        ("wall_reveal", json!({"walls": []})),
        ("wall_reveal_set", json!({"wall": a, "reveal": 0, "height": 1e300})),
        ("wall_reveal_set", json!({"wall": a, "reveal": 0, "height": 700, "face": "interior", "mark": "R1", "comments": "x"})),
        ("wall_reveal_set", json!({"wall": a, "reveal": 0, "start_offset": f64::NAN, "end_offset": "far"})),
        ("wall_reveal_set", json!({"wall": b, "reveal": 0, "profile": "Nothing", "type": "B"})),
        ("wall_reveal_set", json!({"wall": b, "reveal": 99, "along": 5})),
        ("wall_reveal_set", json!({"wall": "x", "reveal": [], "face": 5})),
        ("wall_reveal_remove", json!({"wall": a, "reveal": 1e300})),
        ("wall_reveal_remove", json!({"wall": b, "reveal": -1})),
        ("wall_reveal_remove", json!({"wall": a, "reveal": 0})),
        ("wall_reveal_remove", json!({"wall": 100000, "reveal": f64::NAN})),
    ]
}

#[test]
fn a_height_near_another_walls_groove_is_level_with_it_and_its_own_wall_and_vertical_ones_dont_count() {
    use crate::walls::sweeps::reveals::level_with;
    let mut s = Session::default();
    profiles(&mut s);
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "height": 3000}));
    run(&mut s, "wall", json!({"points": [[0, 5000], [8000, 5000]], "height": 3000, "base_offset": 200}));
    let mut walls: Vec<Id> =
        s.model.elements.iter().filter(|(_, e)| matches!(e, crate::model::Element::Wall(_))).map(|(id, _)| *id).collect();
    walls.sort_unstable();
    let base = s.model.base_z(s.model.wall(walls[1]).unwrap());
    let groove = |h: f64| json!({"walls": [walls[1]], "profile": "Joint", "type": "Small", "height": h});
    run(&mut s, "wall_reveal", groove(1000.0));
    run(&mut s, "wall_reveal", groove(1100.0));
    run(&mut s, "wall_reveal", json!({"walls": [walls[1]], "profile": "Joint", "type": "Small", "vertical": true, "along": 400}));
    let near = |id: Id, z: f64| {
        level_with(&s.model, id, z, 60.0, &|_| true).map(|(w, z)| {
            assert_eq!(w, walls[1]);
            z
        })
    };
    assert_eq!(near(walls[0], base + 1080.0), Some(base + 1100.0), "the nearer of two, by its height in the model");
    assert_eq!(near(walls[0], base + 1030.0), Some(base + 1000.0));
    assert_eq!(near(walls[0], base + 1200.0), None, "past the reach");
    assert_eq!(near(walls[0], base), None, "a vertical one has no height");
    assert_eq!(near(walls[1], base + 1000.0), None, "not its own");
    assert_eq!(level_with(&s.model, walls[0], base + 1080.0, 60.0, &|w| w != walls[1]), None, "nor one on a wall not shown");
}

#[test]
fn a_kept_cut_is_the_one_made_again_after_every_kind_of_edit() {
    let mut s = Session::default();
    profiles(&mut s);
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 5000]], "height": 3000}));
    run(&mut s, "wall", json!({"points": [[0, 9000], [6000, 9000]], "arc": 120, "height": 3000}));
    let mut walls: Vec<Id> =
        s.model.elements.iter().filter(|(_, e)| matches!(e, crate::model::Element::Wall(_))).map(|(id, _)| *id).collect();
    walls.sort_unstable();
    // The model's solids by what's kept, and by a copy that keeps nothing.
    let same = |s: &Session, after: &str| {
        let mut bare = Model::clone(&s.model);
        bare.derived = Default::default();
        let (kept, made) = (crate::view3d::solids(&s.model), crate::view3d::solids(&bare));
        assert!(kept == made, "after {after}");
        assert!(crate::view3d::solids(&s.model) == made, "asked again after {after}");
    };
    run(&mut s, "wall_reveal", json!({"walls": walls, "profile": "Joint", "type": "Small", "height": 1000}));
    same(&s, "the first cut");
    run(&mut s, "wall_reveal", json!({"walls": [walls[0]], "profile": "Joint", "type": "Small", "height": 2000}));
    same(&s, "a second groove");
    run(&mut s, "door", json!({"wall": walls[0], "offset": 3000}));
    same(&s, "a door");
    run(&mut s, "wall_reveal_set", json!({"wall": walls[0], "reveal": 0, "height": 1300}));
    same(&s, "a groove moved");
    run(
        &mut s,
        "family",
        json!({"name": "Joint", "category": "profile", "types": {"Small": {}, "Deep": {}, "Through": {}},
        "profile": [{"start": [0, 0], "end": [30, 0]}, {"start": [30, 0], "end": [0, 60]}, {"start": [0, 60], "end": [0, 0]}]}),
    );
    same(&s, "its profile redrawn");
    run(&mut s, "move", json!({"ids": [walls[2]], "by": [500, 300]}));
    same(&s, "a wall moved");
    run(&mut s, "wall_reveal_remove", json!({"wall": walls[0], "reveal": 1}));
    same(&s, "a groove taken off");
    run(&mut s, "undo", json!({}));
    same(&s, "undo");
}

#[test]
fn a_wall_is_cut_once_for_its_model_and_copies_and_again_when_what_it_is_cut_from_changes() {
    let kept = crate::derived::Derived::default();
    let tri = |z: f64| [[0.0, 0.0, z], [1.0, 0.0, z], [0.0, 1.0, z]];
    let cuts = std::cell::Cell::new(0);
    let ask = |d: &crate::derived::Derived, straight: bool, z: f64| {
        let cut = |_: &[Vec<[P3; 3]>]| {
            cuts.set(cuts.get() + 1);
            Some(Vec::new())
        };
        d.grooved(1, straight, &[], vec![vec![tri(z)]], cut);
        cuts.get()
    };
    assert_eq!((ask(&kept, true, 1.0), ask(&kept, true, 1.0), ask(&kept.clone(), true, 1.0)), (1, 1, 1));
    assert_eq!((ask(&kept, true, 2.0), ask(&kept, false, 2.0), ask(&kept, false, 2.0)), (2, 3, 3));
}

/// How long the grooves of a plain house's walls take the first time and after (not a check):
/// `cargo test -p bimcraft-core groove_timing -- --ignored --nocapture`.
#[test]
#[ignore]
fn groove_timing() {
    let mut s = Session::default();
    profiles(&mut s);
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000], [0, 0]], "height": 3000}));
    let walls: Vec<Id> = s.model.elements.iter().filter(|(_, e)| matches!(e, crate::model::Element::Wall(_))).map(|(id, _)| *id).collect();
    let time = |m: &Model| {
        let at = std::time::Instant::now();
        let _ = crate::view3d::solids(m);
        at.elapsed()
    };
    println!("no grooves: {:?}", time(&s.model));
    for k in 1..7 {
        run(&mut s, "wall_reveal", json!({"walls": walls, "profile": "Joint", "type": "Small", "height": 400 * k}));
    }
    s.model = {
        let mut m = Model::clone(&s.model);
        m.derived = Default::default();
        m
    }
    .into();
    println!("6 grooves on 4 walls, first: {:?}, then: {:?}, {:?}", time(&s.model), time(&s.model), time(&s.model));
}

/// A long wall of arched windows is cut a stretch at a time ([`crate::walls::between_voids`]), and its reveal is cut from those
/// stretches as one groove; in the phase before the windows it is one groove from end to end.
#[test]
fn a_reveal_runs_past_the_many_arched_windows_of_a_long_wall_in_each_phase() {
    let mut s = Session::new();
    profiles(&mut s);
    crate::host_void_tests::stepped_arch(&mut s);
    let (count, pitch) = (16, 2200.0);
    let long = pitch * f64::from(count);
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [long, 0]], "height": 3300}))["ids"][0].as_u64().unwrap() as Id;
    s.phase = Some("New Construction".into());
    for k in 0..count {
        run(&mut s, "window", json!({"at": [pitch * (f64::from(k) + 0.5), 0], "family": "Stepped"}));
    }
    s.phase = None;
    let views = ["Existing", "New Construction"].map(|phase| {
        let v = run(&mut s, "section", json!({"start": [0, -1500], "end": [long, -1500]}))["id"].as_u64().unwrap() as Id;
        run(&mut s, "graphics", json!({"view": v, "phase": phase}));
        v
    });
    let drawn = |m: &Model| {
        views.map(|v| {
            let own = crate::view3d::solids_phased(m, &crate::graphics::Phased::in_view(m, v));
            own.iter().filter(|x| x.owner() == w).map(|x| crate::ifc_geometry_tests::volume(&x.triangles())).sum::<f64>()
        })
    };
    let before = drawn(&s.model);
    assert!(before[0] > before[1] + 1e8, "the windows are in the second only: {before:?}");
    run(&mut s, "wall_reveal", json!({"walls": [w], "profile": "Joint", "type": "Small", "height": 1500, "face": "exterior"}));
    assert!(!crate::view3d::grooves_fail(&s.model, w, &s.model.wall_index()));
    let after = drawn(&s.model);
    // The windows are 1160 wide through the wall's outer part, straight up at the groove's height.
    for (k, gaps) in [(0, 0.0), (1, 1160.0 * f64::from(count))] {
        let (cut, groove) = (before[k] - after[k], (long - gaps) * 20.0 * 50.0);
        assert!((cut - groove).abs() < 100.0, "view {k}: {cut} cut, not {groove}");
    }
}
