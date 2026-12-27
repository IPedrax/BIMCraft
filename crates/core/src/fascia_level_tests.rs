//! A fascia's level pieces along a gable: the foot of a rake board on a roof with a two cut, and the level return of a half
//! dormer, which takes the eave's fascia round the corner and back to the wall.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::fascia_tests::{all, eave, err, fascias, has, roof, run};
use crate::ids::Id;
use crate::view3d::{P3, Scene};

/// A 1x8's thickness and depth, mm.
const THICK: f64 = 19.05;
const DEEP: f64 = 184.15;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The corners of `a` that `b` has too, each once.
fn shared(a: &[[P3; 3]], b: &[[P3; 3]]) -> Vec<P3> {
    let mut out: Vec<P3> = Vec::new();
    for q in a.iter().flatten() {
        if has(b, *q) && !has(&out.iter().map(|p| [*p; 3]).collect::<Vec<_>>(), *q) {
            out.push(*q);
        }
    }
    out
}

/// Its triangles in an order of their own, to a thousandth of a millimetre.
fn sorted(tris: &[[P3; 3]]) -> Vec<String> {
    let mut out: Vec<String> = tris.iter().map(|t| format!("{:.3?}", t.map(|p| p.map(|v| v + 0.0)))).collect();
    out.sort();
    out
}

fn same_scene(now: &Scene, fresh: &Scene) {
    let cam = fresh.fit(20.0, -10.0, 500, 400);
    assert_eq!(now.render(&cam, &[]).png(), fresh.render(&cam, &[]).png());
}

/// An 8 x 6 m gable roof at 30°, cut `cut` with a Fascia Depth of 60: its eaves south (0) and north (2), its gables east and west.
fn gable(cut: &str) -> (Session, Id) {
    let mut s = Session::new();
    let id = run(
        &mut s,
        "roof",
        json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "gables": [1, 3], "rafter_cut": cut, "fascia_depth": 60}),
    )["id"]
        .as_u64()
        .unwrap() as Id;
    (s, id)
}

/// The height of the level underside of [`gable`]'s two plumb cut, `depth` under its top at the eave, and how far in it runs.
fn foot(s: &Session, id: Id, depth: f64) -> (f64, f64) {
    let thick = s.model.types.roof.get(&roof(&s.model, id).type_name).unwrap().thickness;
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let up = thick / cos - depth;
    (eave(&s.model, id) + up, up * cos / sin)
}

/// The pieces along the east gable's south half, the lowest first along it: the level piece, then the board.
fn east(s: &Session, id: Id) -> Vec<Vec<[P3; 3]>> {
    let least = |t: &Vec<[P3; 3]>, k: usize| t.iter().flatten().map(|q| q[k]).fold(f64::INFINITY, f64::min);
    let mut out: Vec<_> = fascias(&s.model, id).into_iter().filter(|t| least(t, 0) > 7000.0 && least(t, 1) < 2000.0).collect();
    out.sort_by(|a, b| least(a, 1).total_cmp(&least(b, 1)));
    out
}

#[test]
fn on_a_two_cut_one_profile_runs_from_the_eave_level_round_the_corner_and_up_the_slope() {
    let (mut s, id) = gable("two_cut_plumb");
    let r = run(&mut s, "fascia", json!({"roof": id, "edges": "all", "type": "1x8"}));
    let (z, long) = foot(&s, id, 60.0);
    assert!(long > 100.0, "the roof has a level foot: {long}");
    // Two eaves, and four boards with a level piece each.
    assert_eq!(fascias(&s.model, id).len(), 10, "{r}");
    let boards = 4.0 * (3000.0 - long) / 30f64.to_radians().cos();
    assert!(near(r["length"].as_f64().unwrap(), 16000.0 + 4.0 * long + boards), "{r}");
    let e = east(&s, id);
    let [level, rake] = &e[..] else { panic!("{} pieces", e.len()) };
    // Mitred with the eave's: the same four corners, out past the roof's corner by the board's thickness both ways.
    let south = fascias(&s.model, id).into_iter().find(|t| has(t, [-THICK, -THICK, z])).expect("the south eave's");
    let cap = shared(level, &south);
    assert_eq!(cap.len(), 4, "{cap:?}");
    for p in [[8000.0, 0.0, z], [8000.0 + THICK, -THICK, z], [8000.0 + THICK, -THICK, z - DEEP]] {
        assert!(has(level, p) && has(&south, p), "{p:?}");
    }
    // The bend: the same four corners, on the plane halfway between level and the slope.
    let bend = shared(level, rake);
    assert_eq!(bend.len(), 4, "{bend:?}");
    assert!(has(level, [8000.0, long, z]) && has(rake, [8000.0, long, z]));
    let lean = 15f64.to_radians().tan();
    assert!(has(level, [8000.0 + THICK, long + DEEP * lean, z - DEEP]), "{bend:?}");
    // Fascia Depth changed, it follows.
    run(&mut s, "modify", json!({"id": id, "fascia_depth": 100}));
    let (z, long) = foot(&s, id, 100.0);
    assert!(has(&east(&s, id)[0], [8000.0, long, z]), "it follows the cut");
    // As deep as the roof there is no level foot: the board alone.
    run(&mut s, "modify", json!({"id": id, "fascia_depth": 5000}));
    assert_eq!(east(&s, id).len(), 1);
    assert_eq!(fascias(&s.model, id).len(), 6);
}

#[test]
fn a_level_foot_is_left_out_where_the_roof_or_the_profile_has_no_room_for_it() {
    // At the roof's top, whose edge has no level part, and cut horizontal: the board alone.
    let (mut s, id) = gable("two_cut_plumb");
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "1x8", "at": "top"}));
    assert_eq!(east(&s, id).len(), 1);
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "at": "bottom", "rake_cut": "horizontal"}));
    let (z, _) = foot(&s, id, 60.0);
    let e = east(&s, id);
    assert_eq!(e.len(), 1);
    let low = e[0].iter().flatten().map(|q| q[2]).fold(f64::INFINITY, f64::min);
    assert!(near(low, z), "cut level with the roof's real corner, the foot of its cut: {low} {z}");
    // With nothing on the eave, the level piece ends square at the corner.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "rake_cut": "vertical"}));
    let e = east(&s, id);
    assert_eq!(e.len(), 2);
    assert!(has(&e[0], [8000.0, 0.0, z]) && has(&e[0], [8000.0 + THICK, 0.0, z - DEEP]));
    // Another fascia on the eave is no mitre: it is run on over its end.
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "1x6"}));
    assert!(has(&east(&s, id)[0], [8000.0 + THICK, -THICK, z - DEEP]));
    // A cut so deep that the level foot is shorter than the bend needs: left out, and the reply says so.
    let thick = s.model.types.roof.get(&roof(&s.model, id).type_name).unwrap().thickness;
    run(&mut s, "modify", json!({"id": id, "fascia_depth": thick / 30f64.to_radians().cos() - 3.0}));
    let (_, long) = foot(&s, id, thick / 30f64.to_radians().cos() - 3.0);
    assert!(long > 1.0 && long < 10.0);
    // The bend leans outwards below: a 1x8 has room there, one turned over (above the line) hasn't.
    run(&mut s, "fascia_remove", json!({"roof": id, "fascia": 1}));
    let r = run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "upside_down": true}));
    assert!(r["note"].as_str().is_some_and(|n| n.contains("too short")), "{r}");
    assert_eq!(east(&s, id).len(), 1);
}

#[test]
fn on_a_square_cut_the_rake_ends_on_the_face_of_the_turned_eave_board() {
    let (mut s, id) = gable("two_cut_square");
    // As deep as the roof: square all the way, no level foot.
    run(&mut s, "modify", json!({"id": id, "fascia_depth": 5000}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [0, 2], "type": "1x8"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "1x8", "rake_cut": "perpendicular"}));
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let down = |t: &[[P3; 3]]| t.iter().flatten().map(|q| -(q[1] * cos + q[2] * sin)).fold(f64::NEG_INFINITY, f64::max);
    let south = fascias(&s.model, id).into_iter().find(|t| t.iter().flatten().all(|q| q[1] < 1000.0) && has_x(t, 0.0)).unwrap();
    let rake = &east(&s, id).into_iter().find(|t| !has_x(t, 0.0) && t.iter().flatten().all(|q| q[0] > 7999.0)).unwrap();
    assert!((down(rake) - down(&south)).abs() < 1e-6, "{} {}", down(rake), down(&south));
    // Edge for edge: the eave board's outer corners at that end are the rake's.
    let face = down(&south);
    let ends: Vec<P3> = south.iter().flatten().copied().filter(|q| near(q[0], 8000.0) && near(-(q[1] * cos + q[2] * sin), face)).collect();
    assert!(!ends.is_empty() && ends.iter().all(|q| has(rake, *q)), "{ends:?}");
}

fn has_x(t: &[[P3; 3]], x: f64) -> bool {
    t.iter().flatten().any(|q| near(q[0], x))
}

/// A half dormer: an 8 x 6 m gable roof whose south eave is broken from x 3000 to 5000, back to a wall whose finished face
/// stands 1000 mm behind it. Edges: 0 and 4 the eave, 1 and 3 the short edges back, 2 the dormer's wall line, 6 the north eave.
fn dormer(more: Value) -> (Session, Id, Id) {
    let mut s = Session::new();
    let mut p = json!({"boundary": [[0, 0], [3000, 0], [3000, 1000], [5000, 1000], [5000, 0], [8000, 0], [8000, 6000], [0, 6000]],
        "slope": 30, "gables": [1, 2, 3, 5, 7], "offset": 2500});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let id = run(&mut s, "roof", p)["id"].as_u64().unwrap() as Id;
    let w = run(&mut s, "wall", json!({"points": [[2000, 1500], [6000, 1500]], "height": 8000}))["ids"][0].as_u64().unwrap() as Id;
    let face = south_face(&s, w);
    run(&mut s, "modify", json!({"id": w, "start": [2000, 2500.0 - face], "end": [6000, 2500.0 - face]}));
    assert!(near(south_face(&s, w), 1000.0));
    (s, id, w)
}

fn south_face(s: &Session, w: Id) -> f64 {
    let solids = crate::view3d::own_meshes(&s.model, w, None);
    solids.iter().flatten().flatten().map(|q| q[1]).fold(f64::INFINITY, f64::min)
}

/// The returns: the pieces between x 2900 and 5100.
fn back(s: &Session, id: Id) -> Vec<Vec<[P3; 3]>> {
    fascias(&s.model, id).into_iter().filter(|t| t.iter().flatten().all(|q| q[0] > 2900.0 && q[0] < 5100.0)).collect()
}

fn deepest(t: &[[P3; 3]]) -> f64 {
    t.iter().flatten().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max)
}

#[test]
fn a_level_return_turns_the_eaves_corner_and_dies_on_the_wall_and_follows_it() {
    for cut in ["plumb", "two_cut_plumb"] {
        let (mut s, id, w) = dormer(json!({"rafter_cut": cut, "fascia_depth": 60}));
        let r = run(&mut s, "fascia", json!({"roof": id, "edges": [0, 1, 3, 4], "type": "1x8", "gable": "return"}));
        assert!(r.get("note").is_none(), "{cut}: {r}");
        assert!(near(r["length"].as_f64().unwrap(), 8000.0), "{cut}: {r}");
        let z = crate::fascia::eave_line(&s.model, id, 0, crate::fascia::FasciaAt::Bottom).unwrap()[0][2];
        let pieces = back(&s, id);
        assert_eq!(pieces.len(), 2, "{cut}");
        for t in &pieces {
            // Level, at the eave's height, and on to the wall's face with its whole end.
            assert!(t.iter().flatten().all(|q| q[2] <= z + 1e-6 && q[2] >= z - DEEP - 1e-6), "{cut}");
            assert!(near(deepest(t), 1000.0), "{cut}: {}", deepest(t));
            let eaves = fascias(&s.model, id);
            let joined = eaves.iter().filter(|e| !std::ptr::eq(*e, t) && *e != t).map(|e| shared(t, e).len()).max();
            assert_eq!(joined, Some(4), "{cut}: mitred with the eave's, the same four corners");
        }
        // The wall moved, turned and gone: the scene brought up to date is the one made afresh.
        let step = |s: &mut Session, c: &str, p: Value| {
            let before = s.model.clone();
            let scene = Scene::new(&before);
            run(s, c, p);
            same_scene(&scene.update(&before, &s.model), &Scene::new(&s.model));
        };
        let thick = 2.0 * (wall_y(&s, w) - 1000.0);
        step(&mut s, "modify", json!({"id": w, "start": [2000, 1200.0 + thick / 2.0], "end": [6000, 1200.0 + thick / 2.0]}));
        assert!(back(&s, id).iter().all(|t| near(deepest(t), 1200.0)), "{cut}: it follows");
        step(&mut s, "modify", json!({"id": w, "start": [2000, 4000], "end": [6000, 4000]}));
        assert!(back(&s, id).iter().all(|t| near(deepest(t), 1000.0)), "{cut}: out of reach, the edge's end");
        step(&mut s, "modify", json!({"id": w, "start": [2000, 1100.0 + thick / 2.0], "end": [6000, 1100.0 + thick / 2.0]}));
        assert!(back(&s, id).iter().all(|t| near(deepest(t), 1100.0)), "{cut}: back in reach");
        step(&mut s, "delete", json!({"ids": [w]}));
        assert!(back(&s, id).iter().all(|t| near(deepest(t), 1000.0)), "{cut}: gone, the edge's end");
    }
}

fn wall_y(s: &Session, w: Id) -> f64 {
    s.model.wall(w).unwrap().start.1
}

#[test]
fn a_level_return_is_cut_on_the_slant_of_a_wall_at_an_angle() {
    let (mut s, id, w) = dormer(json!({}));
    // Turned 20 degrees about the middle.
    let y = wall_y(&s, w) + 200.0;
    let t = 20f64.to_radians().tan();
    run(&mut s, "modify", json!({"id": w, "start": [2000, y - 2000.0 * t], "end": [6000, y + 2000.0 * t]}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [0, 1, 3, 4], "type": "1x8", "gable": "return"}));
    let half = s.model.types.wall.get(&s.model.wall(w).unwrap().type_name).unwrap().thickness / 2.0;
    let face = |x: f64| y + (x - 4000.0) * t - half / 20f64.to_radians().cos();
    for t in back(&s, id) {
        let far: Vec<P3> = t.iter().flatten().copied().filter(|q| q[1] > 300.0).collect();
        assert!(!far.is_empty() && far.iter().all(|q| (q[1] - face(q[0])).abs() < 1e-5), "every far corner on the face: {far:?}");
    }
}

#[test]
fn the_order_of_the_clicks_and_a_short_return_first_change_nothing() {
    let made = |steps: &[Value]| {
        let (mut s, id, _) = dormer(json!({}));
        run(&mut s, "fascia", json!({"roof": id, "edges": steps[0], "type": "1x8", "gable": "return"}));
        for e in &steps[1..] {
            run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "edges": e}));
        }
        sorted(&all(&s.model, id))
    };
    let whole = made(&[json!([0, 1, 3, 4])]);
    assert_eq!(made(&[json!([0]), json!([0, 1]), json!([0, 1, 3]), json!([0, 1, 3, 4])]), whole);
    assert_eq!(made(&[json!([3]), json!([1, 3]), json!([0, 1, 3]), json!([0, 1, 3, 4])]), whole);
    // Two of them on their own edges meet the same.
    let (mut s, id, _) = dormer(json!({}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [1, 3], "type": "1x8", "gable": "return", "return_length": 10}));
    let r = run(&mut s, "fascia", json!({"roof": id, "edges": [0, 4], "type": "1x8"}));
    assert!(r.get("note").is_none(), "{r}");
    // Short, and built all the same: nothing of a board standing outwards is lost to the mitre.
    assert!(back(&s, id).iter().all(|t| near(deepest(t), 10.0)) && back(&s, id).len() == 2);
    // Turned inwards its mitre needs more than that: left out with a note, never an error. Then lengthened to the wall.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 1, "flip": true}));
    let r = run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "flip": true}));
    assert!(r["note"].as_str().is_some_and(|n| n.contains("too short")), "{r}");
    assert!(back(&s, id).is_empty());
    for n in [0, 1] {
        run(&mut s, "fascia_modify", json!({"roof": id, "fascia": n, "flip": false}));
    }
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "return_length": null}));
    assert_eq!(sorted(&all(&s.model, id)), whole);
    // Past its own edge and the wall, as far as asked.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "return_length": 1500}));
    assert!(back(&s, id).iter().all(|t| near(deepest(t), 1500.0)));
}

#[test]
fn a_level_return_on_a_plain_gable_and_one_with_no_corner_to_turn() {
    let (mut s, id) = gable("plumb");
    // No wall: from corner to corner, one piece, square with nothing on the eaves.
    let r = run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "1x8", "gable": "return"}));
    assert!(near(r["length"].as_f64().unwrap(), 6000.0), "{r}");
    assert_eq!(fascias(&s.model, id).len(), 1);
    // A typed length: one from each corner, the cornice's short return.
    let r = run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "return_length": 300}));
    assert!(near(r["length"].as_f64().unwrap(), 600.0), "{r}");
    assert_eq!(fascias(&s.model, id).len(), 2);
    // The dormer's own line has no eave at either end.
    let (mut s, id, _) = dormer(json!({}));
    let e = err(&mut s, "fascia", json!({"roof": id, "edges": [2], "type": "1x8", "gable": "return"}));
    assert!(e.contains("edge 2") && e.contains("no corner"), "{e}");
    let r = run(&mut s, "fascia", json!({"roof": id, "edges": "all", "type": "1x8", "gable": "return"}));
    assert_eq!(r["edges"], json!([0, 1, 3, 4, 5, 6, 7]), "{r}");
    // What it may be, and what is written.
    let e = err(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "gable": "level"}));
    assert!(e.contains("return"), "{e}");
    for bad in [json!(0), json!(-5), json!(1e9), json!("wall")] {
        err(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "return_length": bad}));
    }
    let text = serde_json::to_string(&roof(&s.model, id).fascias[0]).unwrap();
    assert!(text.contains("\"gable\":\"return\"") && !text.contains("return_length"), "{text}");
    let back: crate::fascia::Fascia = serde_json::from_str(&text).unwrap();
    assert_eq!(back, roof(&s.model, id).fascias[0]);
}

#[test]
fn a_level_return_stays_on_its_edge_when_the_footprint_is_edited() {
    let (mut s, id, _) = dormer(json!({}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [0, 1, 3, 4], "type": "1x8", "gable": "return"}));
    let was = sorted(&back(&s, id).concat());
    // The north eave cut in two: the edges past it are numbered again, these hold.
    run(
        &mut s,
        "edit_boundary",
        json!({"id": id, "boundary": [[0, 3000], [0, 0], [3000, 0], [3000, 1000], [5000, 1000], [5000, 0], [8000, 0], [8000, 6000], [0, 6000]]}),
    );
    assert_eq!(roof(&s.model, id).fascias[0].edges.len(), 4);
    assert_eq!(sorted(&back(&s, id).concat()), was);
}

#[test]
fn a_level_cut_on_a_two_cut_lands_on_a_low_roof_over_its_real_corner_never_on_one_under_it() {
    let (mut s, id) = gable("two_cut_plumb");
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "1x8", "rake_cut": "horizontal"}));
    let (z, _) = foot(&s, id, 60.0);
    let low = run(&mut s, "roof", json!({"boundary": [[7800, 0], [8000, 0], [8000, 6000], [7800, 6000]], "slope": 0}))["id"]
        .as_u64()
        .unwrap() as Id;
    let top = |s: &Session| {
        let solids = crate::view3d::own_meshes(&s.model, low, None);
        solids.iter().flatten().flatten().map(|q| q[2]).fold(f64::MIN, f64::max)
    };
    let at = top(&s);
    let least = |s: &Session, k: usize| all(&s.model, id).iter().flatten().map(|q| q[k]).fold(f64::INFINITY, f64::min);
    for (over, lands) in [(100.0, true), (0.0, true), (-20.0, false), (-150.0, false)] {
        run(&mut s, "modify", json!({"id": low, "offset": z + over - at}));
        let r = run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "rake_cut": "horizontal"}));
        assert_eq!(r.get("lands_on").is_some(), lands, "{over}: {r}");
        assert!(near(least(&s, 2), z + f64::max(over, 0.0)), "{over}: {} {z}", least(&s, 2));
        assert!(least(&s, 1) > -1e-6, "{over}: it stays on its own gable");
    }
}

#[test]
fn a_return_longer_than_its_edge_allows_is_held_and_says_so() {
    let (mut s, id, _) = dormer(json!({}));
    let r = run(&mut s, "fascia", json!({"roof": id, "edges": [0, 1], "type": "1x8", "gable": "return", "return_length": 90000}));
    assert!(r["note"].as_str().is_some_and(|n| n.contains("held to 4000")), "{r}");
    assert!(near(r["length"].as_f64().unwrap(), 7000.0), "{r}");
}

/// What an edit of `s` makes again of the scene, held to the scene made afresh.
fn made_again(s: &mut Session, c: &str, p: Value) -> std::collections::BTreeSet<Id> {
    let before = s.model.clone();
    let scene = Scene::new(&before);
    run(s, c, p);
    same_scene(&scene.update(&before, &s.model), &Scene::new(&s.model));
    match scene.patch(&before, &s.model, &|| false) {
        crate::view3d::Patched::Some(patch) => patch.gone,
        _ => panic!("the whole scene made again"),
    }
}

#[test]
fn an_edit_makes_again_only_the_fascias_near_it() {
    // Two half dormers and two pediments 100 m apart on a street, with walls enough that one edit isn't most of it.
    let mut s = Session::new();
    for k in 0..60 {
        run(&mut s, "wall", json!({"points": [[k * 2000, -50_000], [k * 2000, -49_000]]}));
    }
    let mut dormers = Vec::new();
    let mut pediments = Vec::new();
    for x in [0, 100_000] {
        let at = |pts: &[[i64; 2]]| pts.iter().map(|p| json!([p[0] + x, p[1]])).collect::<Vec<_>>();
        let id = |v: Value| v["id"].as_u64().unwrap() as Id;
        let half = at(&[[0, 0], [3000, 0], [3000, 1000], [5000, 1000], [5000, 0], [8000, 0], [8000, 6000], [0, 6000]]);
        let roof = id(run(&mut s, "roof", json!({"boundary": half, "slope": 30, "gables": [1, 2, 3, 5, 7], "offset": 2500})));
        let wall =
            run(&mut s, "wall", json!({"points": at(&[[2000, 1200], [6000, 1200]]), "height": 8000}))["ids"][0].as_u64().unwrap() as Id;
        run(&mut s, "fascia", json!({"roof": roof, "edges": [0, 1, 3, 4], "type": "1x8", "gable": "return"}));
        dormers.push((roof, wall));
        let gable = at(&[[0, 20_000], [8000, 20_000], [8000, 26_000], [0, 26_000]]);
        let high = id(run(&mut s, "roof", json!({"boundary": gable, "slope": 30, "gables": [1, 3]})));
        let strip = at(&[[7800, 20_000], [8000, 20_000], [8000, 26_000], [7800, 26_000]]);
        let low = id(run(&mut s, "roof", json!({"boundary": strip, "slope": 2, "gables": [0, 2, 3], "offset": -150})));
        let r = run(&mut s, "fascia", json!({"roof": high, "edges": [1], "type": "1x8", "rake_cut": "horizontal"}));
        assert_eq!(r["lands_on"], json!([low]), "{r}");
        pediments.push((high, low));
    }
    let ((roof, wall), (far, _)) = (dormers[0], dormers[1]);
    let ((high, low), (other, _)) = (pediments[0], pediments[1]);
    let deep = deepest(&back(&s, roof)[0]);
    let gone = made_again(&mut s, "modify", json!({"id": wall, "start": [2000, 1300], "end": [6000, 1300]}));
    assert!(near(deepest(&back(&s, roof)[0]), deep + 100.0), "it follows its wall");
    assert!(gone.contains(&roof) && !gone.contains(&far), "only the roof by the wall: {gone:?}");
    assert!(!gone.contains(&high) && !gone.contains(&other), "no pediment, for a wall: {gone:?}");
    let gone = made_again(&mut s, "modify", json!({"id": low, "offset": -130}));
    assert!(gone.contains(&high) && !gone.contains(&other), "only the pediment on the low roof: {gone:?}");
    assert!(!gone.contains(&far), "{gone:?}");
}
