//! Fascias up a gable: rake boards. The profile is held square to the slope, the two boards meet at the peak, the lower ends are
//! cut vertical, horizontal or perpendicular, and a board covers the end of the eave's fascia unless it is cut horizontal.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::fascia::{FasciaAt, Kind, edge_kind, edge_line};
use crate::fascia_tests::{all, cornice, eave, err, fascias, has, roof, run, volume};
use crate::ids::Id;
use crate::view3d::{P3, dot};

/// A 1x8's thickness and depth, mm.
const THICK: f64 = 19.05;
const DEEP: f64 = 184.15;

/// An 8 x 6 m gable roof at 30°, no overhang: its eaves south (0) and north (2), its gables east (1) and west (3), its peak
/// at y 3000.
fn gable() -> (Session, Id) {
    gabled(json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "gables": [1, 3]}))
}

fn gabled(p: Value) -> (Session, Id) {
    let mut s = Session::new();
    let id = run(&mut s, "roof", p)["id"].as_u64().unwrap() as Id;
    (s, id)
}

/// The way up the south slope at `deg`, and square to it.
fn slope(deg: f64) -> (P3, P3) {
    let (s, c) = deg.to_radians().sin_cos();
    ([0.0, c, s], [0.0, -s, c])
}

fn board(s: &mut Session, id: Id, more: Value) -> Value {
    let mut p = json!({"roof": id, "edges": [1], "type": "1x8"});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    run(s, "fascia", p)
}

fn least(tris: &[[P3; 3]], k: usize) -> f64 {
    tris.iter().flatten().map(|q| q[k]).fold(f64::INFINITY, f64::min)
}

#[test]
fn a_board_runs_up_each_side_of_a_gable_square_to_the_slope_and_the_two_meet_at_the_peak() {
    let (mut s, id) = gable();
    let r = board(&mut s, id, json!({}));
    assert_eq!(r["edges"], json!([1]));
    let up = 30f64.to_radians();
    assert!((r["length"].as_f64().unwrap() - 6000.0 / up.cos()).abs() < 1e-6, "{r}: along the slope, both sides");
    let z = eave(&s.model, id);
    let pieces = fascias(&s.model, id);
    assert_eq!(pieces.len(), 2, "a board each side of the peak");
    // The south one: under the roof's line, a 1x8's depth square to the slope, standing out from the gable by its thickness.
    let (_, y) = slope(30.0);
    let depths: Vec<f64> = pieces[0].iter().flatten().map(|q| dot([0.0, q[1], q[2] - z], y)).collect();
    let (lo, hi) = depths.iter().fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    assert!((lo + DEEP).abs() < 1e-6 && hi.abs() < 1e-6, "{lo} {hi}");
    assert!(pieces.iter().flatten().flatten().all(|q| q[0] >= 8000.0 - 1e-6 && q[0] <= 8000.0 + THICK + 1e-6));
    // A plumb cut at the peak, the same four corners on both.
    let peak = z + 3000.0 * up.tan();
    for x in [8000.0, 8000.0 + THICK] {
        for p in [[x, 3000.0, peak], [x, 3000.0, peak - DEEP / up.cos()]] {
            assert!(pieces.iter().all(|t| has(t, p)), "both boards reach {p:?}");
        }
    }
    // Closed, turned out, and as much wood as a board of that section and length.
    let wood = THICK * DEEP * 6000.0 / up.cos();
    assert!((volume(&all(&s.model, id)) - wood).abs() < 1.0);
    // No fascia at the eave to cover: cut plumb at the roof's corner.
    assert!(least(&all(&s.model, id), 1).abs() < 1e-6);
    // What a plan draws of it: its outline over the gable, not a point or a box to the floor.
    let b = &crate::fascia::built(&s.model, id)[0];
    assert!((crate::geom::area(&b.footprint) - THICK * 3000.0).abs() < 1.0);
    assert!((b.top - peak).abs() < 1e-6 && (b.bottom - (z - DEEP / up.cos())).abs() < 1e-6);
}

#[test]
fn a_vertical_or_perpendicular_cut_covers_the_eaves_fascia_as_far_out_as_it_stands() {
    let (mut s, id) = gable();
    let t = 30f64.to_radians().tan();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "1x8"}));
    board(&mut s, id, json!({}));
    let z = eave(&s.model, id);
    let south = |s: &Session| fascias(&s.model, id).into_iter().find(|p| least(p, 0) > 7999.0 && least(p, 1) < 1000.0).unwrap();
    // On to the face of the eave's board, plumb.
    let on = |s: &Session, out: f64| {
        let b = south(s);
        assert!((least(&b, 1) + out).abs() < 1e-6, "{out}: {}", least(&b, 1));
        assert!(has(&b, [8000.0, -out, z - out * t]), "{out}: its line carried on");
    };
    on(&s, THICK);
    // The eave's board is behind it whole: its end at the gable's line, inside the rake's outline.
    let end_low = z - DEEP;
    assert!(least(&south(&s), 2) < end_low, "it hangs lower than the eave's board, whose end it covers");
    // It follows the eave's fascia moved out, and taken off.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "horizontal": 30}));
    on(&s, THICK + 30.0);
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 1, "rake_cut": "perpendicular"}));
    let (d, _) = slope(30.0);
    let ends: Vec<f64> = south(&s).iter().flatten().map(|q| dot([0.0, q[1], q[2] - z], d)).collect();
    let first = ends.iter().copied().fold(f64::INFINITY, f64::min);
    assert!((first + (THICK + 30.0) / 30f64.to_radians().cos()).abs() < 1e-6, "cut through the same point: {first}");
    assert!(ends.iter().filter(|e| (**e - first).abs() < 1e-6).count() >= 6, "square to the slope: a whole cap there");
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 1, "rake_cut": "vertical"}));
    run(&mut s, "fascia_remove", json!({"roof": id, "fascia": 0}));
    on(&s, 0.0);
    // One fascia of eaves and gables, as a farmhouse has: the same.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "edges": "all"}));
    assert_eq!(roof(&s.model, id).fascias[0].edges, vec![0, 1, 2, 3]);
    assert_eq!(fascias(&s.model, id).len(), 6, "two eaves and four boards");
    on(&s, THICK);
}

#[test]
fn a_horizontal_cut_stops_level_with_the_roofs_corner_or_its_offset_over_it() {
    let (mut s, id) = gable();
    cornice(&mut s);
    run(&mut s, "fascia", json!({"roof": id, "edges": [0, 2], "type": "Large"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "Large", "rake_cut": "horizontal"}));
    let z = eave(&s.model, id);
    let rake = |s: &Session| fascias(&s.model, id).into_iter().filter(|p| least(p, 0) > 7999.0).flatten().collect::<Vec<_>>();
    let up = 30f64.to_radians();
    // Level at the corner's height, whatever the eave has: its line ends at the corner, its foot well up the slope.
    assert!((least(&rake(&s), 2) - z).abs() < 1e-6);
    assert!(least(&rake(&s), 1).abs() < 1e-6, "it covers nothing");
    assert!(has(&rake(&s), [8150.0, 0.0, z]) && has(&rake(&s), [8150.0, 300.0 / up.sin(), z]), "a level cut through the whole depth");
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 1, "rake_cut_offset": 100}));
    assert!((least(&rake(&s), 2) - z - 100.0).abs() < 1e-6);
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 1, "rake_cut_offset": -50}));
    assert!((least(&rake(&s), 2) - z + 50.0).abs() < 1e-6);
    // The offset is only a horizontal cut's.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 1, "rake_cut": "vertical"}));
    assert!((least(&rake(&s), 1) + 150.0).abs() < 1e-6);
}

#[test]
fn boards_of_two_pitches_meet_whole_on_the_line_that_halves_their_angle() {
    let (mut s, id) =
        gabled(json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 45, "gables": [1, 3], "slopes": [45, 0, 25, 0]}));
    for at in ["bottom", "top"] {
        board(&mut s, id, json!({"at": at}));
        let [a, b] = &fascias(&s.model, id)[..] else { panic!("two boards") };
        let mut shared: Vec<P3> = Vec::new();
        for q in a.iter().flatten().filter(|q| has(b, **q)) {
            if !shared.iter().any(|p| has(&[[*p; 3]], *q)) {
                shared.push(*q);
            }
        }
        assert_eq!(shared.len(), 4, "{at}: the four corners of the one cut: {shared:?}");
        run(&mut s, "fascia_remove", json!({"roof": id, "fascia": 0}));
    }
    // The top line is over the bottom one everywhere, and starts over the roof's corner.
    let line = |at| edge_line(&s.model, id, 1, at);
    let (under, over) = (line(FasciaAt::Bottom), line(FasciaAt::Top));
    assert_eq!((under.len(), over.len()), (2, 2));
    assert!(over[0][0][1].abs() < 1e-6 && over[0][0][2] > under[0][0][2], "{over:?}");
}

#[test]
fn a_shed_has_a_board_up_each_side_and_a_level_one_along_its_high_side() {
    let (mut s, id) = gabled(json!({"boundary": [[0, 0], [8000, 0], [8000, 3000], [0, 3000]], "slope": 20, "gables": [1, 2, 3]}));
    let r = roof(&s.model, id).clone();
    let kinds: Vec<_> = (0..4).map(|k| edge_kind(&s.model, &r, k).unwrap()).collect();
    assert_eq!(kinds, vec![Kind::Eave, Kind::Rake, Kind::High, Kind::Rake]);
    let e = run(&mut s, "fascia", json!({"roof": id, "edges": "rakes", "type": "1x8"}));
    assert_eq!(e["edges"], json!([1, 3]));
    let most = |s: &Session| all(&s.model, id).iter().flatten().map(|q| q[1]).fold(f64::MIN, f64::max);
    assert!((most(&s) - 3000.0).abs() < 1e-6);
    // With a board on the high side, the ones up the sides cover its ends.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "edges": "all"}));
    let boards = fascias(&s.model, id);
    assert_eq!(boards.len(), 4);
    let high = eave(&s.model, id) + 3000.0 * 20f64.to_radians().tan();
    let level = boards.iter().find(|b| least(b, 1) > 2999.0).expect("the high side's");
    assert!(level.iter().flatten().all(|q| q[2] <= high + 1e-6 && q[2] >= high - DEEP - 1e-6));
    assert!(boards.iter().filter(|b| b.iter().flatten().any(|q| (q[1] - 3000.0 - THICK).abs() < 1e-6)).count() == 3);
}

#[test]
fn a_gable_hidden_by_the_roof_its_roof_joins_takes_no_fascia() {
    let (mut s, main) = gabled(json!({"boundary": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]], "slope": 40, "gables": [1, 3]}));
    // A dormer running back into the south slope: its face at y 1000, its back gable inside the main roof.
    let d = run(
        &mut s,
        "roof",
        json!({"boundary": [[4000, 1000], [6000, 1000], [6000, 3900], [4000, 3900]], "slope": 30, "gables": [0, 2], "offset": 1000, "join": main}),
    )["id"]
        .as_u64()
        .unwrap() as Id;
    let r = roof(&s.model, d).clone();
    assert_eq!(edge_kind(&s.model, &r, 0), Ok(Kind::Rake));
    let e = err(&mut s, "fascia", json!({"roof": d, "edges": [2], "type": "1x8"}));
    assert!(e.contains("hidden"), "{e}");
    let e = run(&mut s, "fascia", json!({"roof": d, "edges": "rakes", "type": "1x8"}));
    assert_eq!(e["edges"], json!([0]));
    assert_eq!(fascias(&s.model, d).len(), 2);
}

#[test]
fn a_gable_drawn_as_two_edges_in_line_has_one_board_from_each_corner_to_the_peak() {
    // A point on the gable's line, off the peak: no joint shows there but the two boards meeting.
    let (mut s, id) =
        gabled(json!({"boundary": [[0, 0], [8000, 0], [8000, 1000], [8000, 6000], [0, 6000]], "slope": 30, "gables": [1, 2, 4]}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [1, 2], "type": "1x8"}));
    let boards = fascias(&s.model, id);
    assert_eq!(boards.len(), 3);
    let wood = THICK * DEEP * 6000.0 / 30f64.to_radians().cos();
    assert!((volume(&all(&s.model, id)) - wood).abs() < 1.0, "no gap and no overlap");
}

#[test]
fn a_rake_that_cant_have_its_cut_is_built_all_the_same_and_what_isnt_a_cut_is_refused() {
    // Too flat for a level cut: plumb, and the reply says so.
    let (mut s, id) = gabled(json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 2, "gables": [1, 3]}));
    let r = board(&mut s, id, json!({"rake_cut": "horizontal"}));
    assert!(r["note"].as_str().is_some_and(|n| n.contains("too flat")), "{r}");
    assert!(least(&all(&s.model, id), 1).abs() < 1e-6);
    // A gable lower than the board is deep: the cuts would cross, so it is cut square, and is still a board.
    let (mut s, id) = gabled(json!({"boundary": [[0, 0], [8000, 0], [8000, 300], [0, 300]], "slope": 30, "gables": [1, 3]}));
    let r = board(&mut s, id, json!({"rake_cut": "horizontal"}));
    assert!(r["note"].as_str().is_some_and(|n| n.contains("too short")), "{r}: the peak isn't mitred then");
    assert_eq!(fascias(&s.model, id).len(), 2);
    assert!(volume(&all(&s.model, id)) > 1.0);
    let e = err(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "rake_cut": "level"}));
    assert!(e.contains("horizontal"), "{e}");
    let e = err(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "rake_cut_offset": 1e9}));
    assert!(e.contains("rake_cut_offset"), "{e}");
    let e = err(&mut s, "fascia", json!({"roof": id, "edges": "gables", "type": "1x8"}));
    assert!(e.contains("rakes"), "{e}");
    // One board on a gable's edge, however it is cut.
    let e = err(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "1x8", "rake_cut": "vertical"}));
    assert!(e.contains("has this fascia already"), "{e}");
    // The cut is written only where it isn't the plain one, and read again.
    let text = serde_json::to_string(&roof(&s.model, id).fascias[0]).unwrap();
    assert!(text.contains("\"rake_cut\":\"horizontal\"") && !text.contains("rake_cut_offset"), "{text}");
    let back: crate::fascia::Fascia = serde_json::from_str(&text).unwrap();
    assert_eq!(back, roof(&s.model, id).fascias[0]);
}

#[test]
fn a_level_cut_at_or_over_the_peak_leaves_no_board_and_says_so() {
    // A gable 800 mm high at 45 degrees: its boards are 800 x sqrt 2 long each side.
    let (mut s, id) = gabled(json!({"boundary": [[0, 0], [8000, 0], [8000, 1600], [0, 1600]], "slope": 45, "gables": [1, 3]}));
    let r = board(&mut s, id, json!({"rake_cut": "horizontal", "rake_cut_offset": 700}));
    assert!((r["length"].as_f64().unwrap() - 200.0 * 2f64.sqrt()).abs() < 1e-6, "{r}");
    for offset in [800, 900, 3000] {
        let r = run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "rake_cut_offset": offset}));
        assert_eq!(r["length"], json!(0.0), "{offset}: {r}");
        assert!(r["note"].as_str().is_some_and(|n| n.contains("over the top") && n.contains('2')), "{offset}: {r}");
        assert!(fascias(&s.model, id).is_empty(), "{offset}");
    }
    // Two pitches on each side: the plane over the first is carried on to the second.
    let mut s = Session::new();
    let id = run(
        &mut s,
        "roof",
        json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "slopes": [60, 0, 20, 0],
                                        "gables": [1, 3]}),
    )["id"]
        .as_u64()
        .unwrap() as Id;
    let r = board(&mut s, id, json!({"rake_cut": "horizontal", "rake_cut_offset": 1000}));
    assert!(r.get("note").is_none(), "{r}");
    let z = eave(&s.model, id);
    for piece in fascias(&s.model, id) {
        assert!((least(&piece, 2) - (z + 1000.0)).abs() < 1e-6, "both sides end on the plane");
    }
}

#[test]
fn a_level_cut_lands_on_the_low_roof_under_it_and_follows_it() {
    // A pediment: a low roof across the gable's foot, its outer edge on the gable's.
    let (mut s, id) = gable();
    let low = run(
        &mut s,
        "roof",
        json!({"boundary": [[7800, 0], [8000, 0], [8000, 6000], [7800, 6000]], "slope": 2, "gables": [0, 2, 3], "offset": -150}),
    )["id"]
        .as_u64()
        .unwrap() as Id;
    let r = board(&mut s, id, json!({"rake_cut": "horizontal"}));
    assert_eq!(r["lands_on"], json!([low]), "{r}");
    let top = |s: &Session| {
        let solids = crate::view3d::own_meshes(&s.model, low, None);
        solids.iter().flatten().flatten().filter(|q| (q[0] - 8000.0).abs() < 1e-6).map(|q| q[2]).fold(f64::MIN, f64::max)
    };
    let foot = |s: &Session| least(&all(&s.model, id), 2);
    assert!((foot(&s) - top(&s)).abs() < 1e-6, "{} on {}", foot(&s), top(&s));
    // An offset is over that; the low roof raised, the boards end higher, in the scene brought up to date too.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "rake_cut_offset": 10}));
    assert!((foot(&s) - top(&s) - 10.0).abs() < 1e-6);
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "rake_cut_offset": 0}));
    let before = s.model.clone();
    let scene = crate::view3d::Scene::new(&before);
    run(&mut s, "modify", json!({"id": low, "offset": -130}));
    assert!((foot(&s) - top(&s)).abs() < 1e-6, "it follows");
    let (now, fresh) = (scene.update(&before, &s.model), crate::view3d::Scene::new(&s.model));
    let cam = fresh.fit(20.0, -10.0, 500, 400);
    assert_eq!(now.render(&cam, &[]).png(), fresh.render(&cam, &[]).png());
    // Under the corner it is no landing: the board would run on past the eave to reach it.
    run(&mut s, "modify", json!({"id": low, "offset": -400}));
    let r = run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "rake_cut": "horizontal"}));
    assert!(r.get("lands_on").is_none(), "{r}");
    assert!((foot(&s) - eave(&s.model, id)).abs() < 1e-6 && least(&all(&s.model, id), 1).abs() < 1e-6);
    // Gone, the corner's height again.
    run(&mut s, "delete", json!({"ids": [low]}));
    let r = run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "rake_cut": "horizontal"}));
    assert!(r.get("lands_on").is_none(), "{r}");
    assert!((foot(&s) - eave(&s.model, id)).abs() < 1e-6);
}

#[test]
fn pointing_at_roofs_with_gables_works_their_lines_out_once_until_an_edit() {
    use crate::fascia::{FasciaAt, LINES_MADE, eave_for, edge_line};
    let made = || LINES_MADE.with(std::cell::Cell::get);
    let (mut s, id) = gable();
    run(&mut s, "roof", json!({"boundary": [[20000, 0], [28000, 0], [28000, 6000], [20000, 6000]], "slope": 30, "gables": [1, 3]}));
    let cam = crate::view3d::Scene::new(&s.model).fit(-60.0, 20.0, 800, 600);
    let point = |m: &crate::model::Model| {
        let at = |i: i32| (f64::from(i % 40) * 20.0, f64::from(i / 40) * 60.0);
        (0..400).filter_map(|i| eave_for(m, &cam, at(i), 10.0, &|_| true, "1x8", None)).collect::<Vec<_>>()
    };
    let before = made();
    let found = point(&s.model);
    assert!(found.iter().any(|(_, k, _)| *k == 1) && found.iter().any(|(_, k, _)| *k == 0), "gables and eaves both: {found:?}");
    assert_eq!(made() - before, 2, "each roof's once, for 400 moves");
    assert_eq!(point(&s.model), found);
    // An edit is seen at once, and works them out once more.
    let low = edge_line(&s.model, id, 1, FasciaAt::Bottom);
    run(&mut s, "modify", json!({"id": id, "offset": 500}));
    let before = made();
    let high = edge_line(&s.model, id, 1, FasciaAt::Bottom);
    assert_eq!(high.len(), 2, "up both slopes");
    for (h, l) in high.iter().flatten().zip(low.iter().flatten()) {
        assert!((h[2] - l[2] - 500.0).abs() < 1e-6, "{h:?} over {l:?}");
    }
    point(&s.model);
    assert_eq!(made() - before, 2);
}
