//! F6e: a sweep whose path follows other forms' edges, reference lines and lines on planes of their own (`sweep.path`), and a
//! swept blend that takes its two profiles from profile families. Each builds the solid worked out by hand, closed and turned
//! out, follows what it runs along as the types flex it, keeps following it in a copy and in a file, and refuses what can't be
//! followed, saying why.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::constraints::{Copying, MoveRefused, Moving, Stays};
use crate::family::faces::FormFace;
use crate::family::forms::FormKind;
use crate::family::route::{loop_of, turned_ref};
use crate::family::{Family, Form};
use crate::geom::P2;
use crate::ids::Guid;
use crate::model::Model;
use crate::view3d::{P3, cross, dot};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn err(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(r) => panic!("{id} {p} should have been refused, and did {r}"),
        Err(e) => e,
    }
}

fn line(a: Value, b: Value) -> Value {
    json!({"start": a, "end": b})
}

fn rect(x0: Value, y0: Value, x1: Value, y1: Value) -> Vec<Value> {
    vec![
        line(json!([x0, y0]), json!([x1, y0])),
        line(json!([x1, y0]), json!([x1, y1])),
        line(json!([x1, y1]), json!([x0, y1])),
        line(json!([x0, y1]), json!([x0, y0])),
    ]
}

/// A square profile of side 20 about its path: what it sweeps is 400 times the path's length, mitres and all.
fn square() -> Vec<Value> {
    rect(json!(-10), json!(-10), json!(10), json!(10))
}

/// A family "S", its form 1 the box `W` (1000; type B 600) by 500 by `H` (300; type B 400), front at y 0.
fn boxed() -> Session {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "S", "category": "generic", "parameters": [{"name": "W", "value": 1000}, {"name": "H", "value": 300}],
               "types": {"A": {}, "B": {"W": 600, "H": 400}},
               "forms": [{"sketch": rect(json!(0), json!(0), json!("W"), json!(500)), "from": 0, "to": "H"}]}),
    );
    s
}

fn family(s: &Session) -> &Family {
    &s.model.families["S"]
}

/// The key of the side form `i`'s sketch line `k` sweeps.
fn side(f: &Family, i: usize, k: usize) -> Value {
    json!({"side": f.forms[i].sketch[k].guid})
}

fn edge(f: &Family, i: usize, a: Value, b: Value) -> Value {
    json!({"edge": {"form": f.forms[i].guid, "between": [a, b]}})
}

/// `form` added after the family's own.
fn added(s: &mut Session, form: Value) -> Result<Value, String> {
    let mut forms = serde_json::to_value(&family(s).forms).unwrap();
    forms.as_array_mut().unwrap().push(form);
    s.execute("family", &json!({"name": "S", "forms": forms}))
}

fn add(s: &mut Session, form: Value) -> Value {
    added(s, form.clone()).unwrap_or_else(|e| panic!("{form}: {e}"))
}

/// Form `i`'s triangles for type `t`, checked closed, and the volume they enclose (positive: they face out).
fn solid(f: &Family, t: &str, i: usize) -> (Vec<[P3; 3]>, f64) {
    let values = f.values(t, &BTreeMap::new()).unwrap();
    let flexed = f.flexed(&values).unwrap();
    let piece = flexed.solid(i, &values, &mut HashMap::new()).unwrap().unwrap();
    let volume = piece.tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum();
    let key = |p: &P3| p.map(|x| (x * 1e3).round() as i64);
    let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
    for t in &piece.tris {
        for k in 0..3 {
            *edges.entry((key(&t[k]), key(&t[(k + 1) % 3]))).or_default() += 1;
        }
    }
    assert!(edges.iter().all(|((a, b), n)| edges.get(&(*b, *a)) == Some(n)), "closed, its triangles turned one way");
    (piece.tris, volume)
}

fn extent(tris: &[[P3; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut out = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in tris.iter().flatten() {
        for (k, x) in p.iter().enumerate() {
            out.0[k] = out.0[k].min(*x);
            out.1[k] = out.1[k].max(*x);
        }
    }
    out
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6)
}

/// The four edges round the top of the box.
fn round_the_top(f: &Family) -> Vec<Value> {
    (0..4).map(|k| edge(f, 0, json!("end"), side(f, 0, k))).collect()
}

#[test]
fn a_mould_round_a_box_s_top_follows_it_from_type_to_type() {
    let mut s = boxed();
    let path = round_the_top(family(&s));
    // Its y out of the first face, the top, and its x out past the edge: 30 out and 10 up.
    add(&mut s, json!({"sweep": {"path": path, "profile": rect(json!(0), json!(0), json!(30), json!(10))}}));
    let f = family(&s);
    assert_eq!(f.forms[1].kind(), FormKind::Sweep);
    for (t, w, h) in [("A", 1000.0, 300.0), ("B", 600.0, 400.0)] {
        let (tris, volume) = solid(f, t, 1);
        assert!(close(volume, ((w + 60.0) * 560.0 - w * 500.0) * 10.0), "{t}: {volume}");
        let (lo, hi) = extent(&tris);
        assert!(near(lo, [-30.0, -30.0, h]) && near(hi, [w + 30.0, 530.0, h + 10.0]), "{t}: {lo:?} {hi:?}");
    }
    // On one plane it is what the same path sketched there makes.
    let level = f_top_plane(&s);
    add(
        &mut s,
        json!({"host": {"plane": level}, "sketch": rect(json!(0), json!(0), json!(1000), json!(500)),
               "sweep": {"profile": rect(json!(0), json!(0), json!(30), json!(10))}}),
    );
    let f = family(&s);
    assert!(close(solid(f, "A", 1).1, solid(f, "A", 2).1));
}

/// Ref. Level, for a sweep whose volume alone is looked at.
fn f_top_plane(s: &Session) -> Guid {
    family(s).planes[0].guid
}

#[test]
fn a_path_leaves_its_plane_and_mitres_where_it_turns() {
    let mut s = boxed();
    let f = family(&s);
    // Along the top's front, then down the front right corner, and back along the bottom's right.
    let path =
        vec![edge(f, 0, json!("end"), side(f, 0, 0)), edge(f, 0, side(f, 0, 0), side(f, 0, 1)), edge(f, 0, json!("start"), side(f, 0, 1))];
    let reply = add(&mut s, json!({"sweep": {"path": path, "profile": square()}}));
    assert_eq!(reply["warnings"], json!([]), "round square corners it lands on the faces");
    let f = family(&s);
    for (t, length) in [("A", 1000.0 + 300.0 + 500.0), ("B", 600.0 + 400.0 + 500.0)] {
        let (_, volume) = solid(f, t, 1);
        assert!(close(volume, 400.0 * length), "{t}: {volume}");
    }
    let (lo, hi) = extent(&solid(f, "A", 1).0);
    assert!(near(lo, [0.0, -10.0, -10.0]) && near(hi, [1010.0, 500.0, 310.0]), "{lo:?} {hi:?}");
}

#[test]
fn the_profile_stands_on_the_face_it_is_told() {
    let mut s = boxed();
    let leg = edge(family(&s), 0, json!("end"), side(family(&s), 0, 0));
    let front = side(family(&s), 0, 0);
    let profile = rect(json!(0), json!(0), json!(30), json!(10));
    add(&mut s, json!({"sweep": {"path": [leg], "profile": profile}}));
    add(&mut s, json!({"sweep": {"path": [leg], "on_face": front, "profile": profile}}));
    let f = family(&s);
    // On the top: 10 up and 30 out in front. On the front: 10 out in front and 30 up.
    let (lo, hi) = extent(&solid(f, "A", 1).0);
    assert!(near(lo, [0.0, -30.0, 300.0]) && near(hi, [1000.0, 0.0, 310.0]), "{lo:?} {hi:?}");
    let (lo, hi) = extent(&solid(f, "A", 2).0);
    assert!(near(lo, [0.0, -10.0, 300.0]) && near(hi, [1000.0, 0.0, 330.0]), "{lo:?} {hi:?}");
    // The order a leg names its faces in is only that: asked for, the face is the same.
    let turned = edge(f, 0, front.clone(), json!("end"));
    let id = f.forms[1].id;
    run(&mut s, "family", json!({"name": "S", "form": {"id": id, "sweep": {"path": [turned], "on_face": "end", "profile": profile}}}));
    let (lo, hi) = extent(&solid(family(&s), "A", 1).0);
    assert!(near(lo, [0.0, -30.0, 300.0]) && near(hi, [1000.0, 0.0, 310.0]), "{lo:?} {hi:?}");
    let e =
        err(&mut s, "family", json!({"name": "S", "form": {"id": id, "sweep": {"path": [leg], "on_face": "start", "profile": profile}}}));
    assert!(e.contains("on_face"), "{e}");
}

/// What form `i` covers seen from above in type A: its outline, and its holes.
fn above(f: &Family, i: usize) -> (Vec<P2>, Vec<Vec<P2>>) {
    let guid = f.forms[i].guid;
    let piece = f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap().into_iter().find(|p| p.form == guid).unwrap();
    (piece.outline, piece.holes)
}

#[test]
fn a_mould_along_edges_is_seen_from_above_as_the_band_it_covers() {
    let mut s = boxed();
    let sides: Vec<Value> = (0..4).map(|k| side(family(&s), 0, k)).collect();
    let top: Vec<Value> = sides.iter().map(|k| edge(family(&s), 0, json!("end"), k.clone())).collect();
    let (small, large) = (rect(json!(0), json!(0), json!(30), json!(10)), rect(json!(0), json!(0), json!(60), json!(10)));
    // Two edges that meet: 30 out in front of the box and right of it, standing on its top; 10 out, standing on its side.
    add(&mut s, json!({"sweep": {"path": [top[0], top[1]], "profile": small}}));
    add(&mut s, json!({"sweep": {"path": [top[0], top[1]], "on_face": sides[0], "profile": small}}));
    // A swept blend, 30 out at its start and 60 at its end.
    add(&mut s, json!({"sweep": {"path": [top[0], top[1]], "profile": small, "end": large}}));
    // Up a corner and along the top, square: the upright's square and the top's strip; then all round the top.
    let up = edge(family(&s), 0, sides[3].clone(), sides[0].clone());
    add(&mut s, json!({"sweep": {"path": [up, top[0], top[1]], "profile": square()}}));
    add(&mut s, json!({"sweep": {"path": top, "on_face": sides[0], "profile": small}}));
    let f = family(&s);
    let covers = |i: usize, want: f64| {
        let (outline, holes) = above(f, i);
        let got = crate::geom::area(&outline) + holes.iter().map(|h| crate::geom::area(h)).sum::<f64>();
        assert!((got - want).abs() < 1.0, "form {i} covers {got}, not {want}: {outline:?} {holes:?}");
        // The middle of the box is clear of it.
        assert!(!crate::geom::contains(&outline, P2(500.0, 250.0)) || holes.iter().any(|h| crate::geom::contains(h, P2(500.0, 250.0))));
    };
    covers(1, 30.0 * 1000.0 + 30.0 * 500.0 + 30.0 * 30.0);
    covers(2, 10.0 * 1000.0 + 10.0 * 500.0 + 10.0 * 10.0);
    // 50 out at the bend, two thirds of the way from 30 to 60: each run two triangles, met at the box's own corner.
    covers(3, (30.0 * 1000.0 + 1050.0 * 30.0 + 1000.0 * 20.0) / 2.0 + (60.0 * 500.0 + 50.0 * 500.0 + 50.0 * 60.0) / 2.0);
    covers(4, 20.0 * 1020.0 + 20.0 * 490.0);
    covers(5, 1020.0 * 520.0 - 1000.0 * 500.0);
}

/// A gable: a pentagon on Center (Front/Back), 800 wide, eaves at 300, ridge at 700, 1000 deep.
fn gable(rise: i32) -> Session {
    let mut s = Session::new();
    let p = [[-400, 0], [400, 0], [400, 300], [0, 300 + rise], [-400, 300]];
    let sketch: Vec<Value> = (0..5).map(|k| line(json!(p[k]), json!(p[(k + 1) % 5]))).collect();
    run(
        &mut s,
        "family",
        json!({"name": "S", "category": "generic", "types": {"Standard": {}}, "forms": [{"plane": "xz", "sketch": sketch, "from": 0, "to": 1000}]}),
    );
    s
}

#[test]
fn a_rake_is_mitred_and_said_to_be_rolled_by_the_pitch() {
    let mut s = gable(400);
    let f = family(&s);
    // An eave, then up the rake at its end: the eave is where the wall under it meets the slope.
    let path = [edge(f, 0, side(f, 0, 1), side(f, 0, 2)), edge(f, 0, json!("end"), side(f, 0, 2))];
    let reply = add(&mut s, json!({"sweep": {"path": path, "profile": square()}}));
    let (_, volume) = solid(family(&s), "Standard", 1);
    let rake = 400.0 * std::f64::consts::SQRT_2;
    assert!(close(volume, 400.0 * (1000.0 + rake)), "{volume}");
    let said = reply["warnings"][0].as_str().unwrap_or_default().to_string();
    assert!(said.contains("leg 2") && said.contains("45\u{b0}") && said.contains("lies flat all the way"), "{reply}");
    // On the slope, whose normal is square to the eave and the rake both, it isn't turned.
    let slope = side(family(&s), 0, 2);
    let path = [edge(family(&s), 0, side(family(&s), 0, 1), slope.clone()), edge(family(&s), 0, json!("end"), slope.clone())];
    let reply = add(&mut s, json!({"sweep": {"path": path, "on_face": slope, "profile": square()}}));
    let warned = reply["warnings"].as_array().map_or(0, |w| w.iter().filter(|w| w.as_str().unwrap_or_default().contains("form 3")).count());
    assert_eq!(warned, 0, "{reply}");
}

#[test]
fn a_closed_path_off_one_plane_is_taken_where_it_comes_back_as_it_started() {
    // The roof's edge: two eaves and four rakes. It comes back to nothing by symmetry, at any pitch.
    for rise in [400, 200] {
        closed_round_a_roof(rise);
    }
}

fn closed_round_a_roof(rise: i32) {
    let mut s = gable(rise);
    let f = family(&s);
    let (wall_r, slope_r, slope_l, wall_l) = (side(f, 0, 1), side(f, 0, 2), side(f, 0, 3), side(f, 0, 4));
    let path = [
        edge(f, 0, wall_r, slope_r.clone()),
        edge(f, 0, json!("end"), slope_r.clone()),
        edge(f, 0, json!("end"), slope_l.clone()),
        edge(f, 0, wall_l, slope_l.clone()),
        edge(f, 0, json!("start"), slope_l),
        edge(f, 0, json!("start"), slope_r),
    ];
    let reply = add(&mut s, json!({"sweep": {"path": path, "profile": square()}}));
    let said = reply["warnings"].as_array().unwrap();
    assert!(said.len() == 1 && said[0].as_str().unwrap().contains("legs 2, 3, 5 and 6"), "one line for the form: {reply}");
    let (_, volume) = solid(family(&s), "Standard", 1);
    assert!(close(volume, 400.0 * (2000.0 + 4.0 * f64::from(rise).hypot(400.0))), "{volume}");
}

#[test]
fn a_closed_path_that_comes_back_turned_is_refused_saying_how_far_and_where() {
    // Lines on three planes at no square angle to each other.
    let mut s = boxed();
    let lines = [[[0, 0, 0], [900, 0, 0]], [[900, 0, 0], [700, 0, 800]], [[700, 0, 800], [100, 600, 500]], [[100, 600, 500], [0, 0, 0]]];
    let points: Vec<[P3; 2]> = lines.iter().map(|l| l.map(|p| p.map(f64::from))).collect();
    let route = crate::family::route::through(&points);
    let e = route.and_then(|r| r.stations().map(|_| ())).unwrap_err();
    assert!(e.contains("turned") && e.contains("leave out an edge"), "{e}");
    // Round one face it closes with no turn.
    let path = round_the_top(family(&s));
    add(&mut s, json!({"sweep": {"path": path, "profile": square()}}));
}

/// A D standing 100 high: an arc closed by one line, whose two sides meet at two upright edges.
fn dee(s: &mut Session) {
    let arc = json!({"start": [200, 0], "end": [-200, 0], "turn": 180});
    run(
        s,
        "family",
        json!({"name": "S", "category": "generic", "parameters": [{"name": "H", "value": 100}], "types": {"A": {}, "B": {"H": 250}},
               "forms": [{"sketch": [line(json!([-200, 0]), json!([200, 0])), arc], "from": 0, "to": "H"}]}),
    );
}

#[test]
fn an_edge_two_faces_share_twice_is_named_by_what_comes_before_it() {
    let mut s = Session::new();
    dee(&mut s);
    let f = family(&s);
    let (flat, round) = (side(f, 0, 0), side(f, 0, 1));
    let bare = edge(f, 0, flat.clone(), round.clone());
    let e = added(&mut s, json!({"sweep": {"path": [bare], "profile": square()}})).unwrap_err();
    assert!(e.contains("more than one place") && e.contains("after"), "{e}");
    let at = |s: &mut Session, after: &str| {
        let mut leg = edge(family(s), 0, flat.clone(), round.clone());
        leg["edge"]["after"] = json!(after);
        add(s, json!({"sweep": {"path": [leg], "profile": square()}}));
        let i = family(s).forms.len() - 1;
        for (t, h) in [("A", 100.0), ("B", 250.0)] {
            assert!(close(solid(family(s), t, i).1, 400.0 * h), "{t}");
        }
        extent(&solid(family(s), "A", i).0)
    };
    // Seen from in front, the flat side's edges run bottom, right, top, left.
    let (lo, _) = at(&mut s, "start");
    assert!(lo[0] > 100.0, "{lo:?}");
    let (lo, _) = at(&mut s, "end");
    assert!(lo[0] < -100.0, "{lo:?}");
    // Its pickable edges are named so, each making the edge it was picked from.
    let f = family(&s);
    let values = f.values("A", &BTreeMap::new()).unwrap();
    let edges = f.followable(&values, None, [0.0, 0.0, 1.0]);
    let twice: Vec<_> = edges.iter().filter(|(r, _)| r.form == f.forms[0].guid && r.after.is_some()).collect();
    assert_eq!(twice.len(), 2);
    assert_ne!(twice[0].0, twice[1].0);
}

#[test]
fn an_arc_s_edge_is_one_leg_and_a_loop_is_taken_from_one_of_its_edges() {
    let mut s = Session::new();
    dee(&mut s);
    let f = family(&s);
    let values = f.values("A", &BTreeMap::new()).unwrap();
    let edges = f.followable(&values, None, [0.0, 0.0, 1.0]);
    assert_eq!(edges.len(), 6, "two uprights, and a line and an arc top and bottom");
    let top = edges.iter().find(|(r, _)| r.between[0] == FormFace::End).unwrap();
    let round = loop_of(&edges, &top.0);
    assert_eq!(round.len(), 2, "{round:?}");
    let path: Vec<Value> = round.iter().map(|r| json!({"edge": r})).collect();
    add(&mut s, json!({"sweep": {"path": path, "profile": square()}}));
    let (_, volume) = solid(family(&s), "A", 1);
    let length = 400.0 + 200.0 * std::f64::consts::PI;
    assert!((volume - 400.0 * length).abs() < 0.005 * 400.0 * length, "{volume}");
    // The other face of an edge: the same edge, run the other way.
    let (r, e) = turned_ref(&top.0, &top.1);
    assert_eq!(r.between[1], FormFace::End);
    assert_eq!(e.points.first(), top.1.points.last());
}

#[test]
fn a_guide_that_is_never_shown_carries_the_mould() {
    let mut s = boxed();
    let path = round_the_top(family(&s));
    add(&mut s, json!({"sweep": {"path": path, "profile": square()}}));
    let (guide, mould) = (family(&s).forms[0].id, family(&s).forms[1].id);
    run(&mut s, "family", json!({"name": "S", "form": {"id": guide, "visible": 0}}));
    let count = |s: &Session| {
        let f = family(s);
        f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap().len()
    };
    assert_eq!(count(&s), 1, "the mould alone");
    run(&mut s, "family", json!({"name": "S", "form": {"id": mould, "visible": 0}}));
    assert_eq!(count(&s), 0);
}

#[test]
fn a_path_runs_along_reference_lines_and_lines_on_planes_of_their_own() {
    let mut s = boxed();
    let front = json!({"plane": family(&s).planes[1].guid});
    let level = json!({"plane": family(&s).planes[0].guid});
    run(&mut s, "family", json!({"name": "S", "ref_lines": [{"host": level, "start": [0, 0, 0], "end": [0, 700, 0]}]}));
    let l = family(&s).lines[0].id;
    // Down the front plane, sized by `H`, then back along the reference line, named by its id.
    let path = [json!({"on": front, "start": [0, "H"], "end": [0, 0]}), json!({"line": l})];
    add(&mut s, json!({"sweep": {"path": path, "profile": square()}}));
    let f = family(&s);
    assert!(close(solid(f, "A", 1).1, 400.0 * 1000.0) && close(solid(f, "B", 1).1, 400.0 * 1100.0));
    // A parameter renamed is renamed in the path.
    run(&mut s, "family", json!({"name": "S", "parameter": {"name": "H", "rename": "Tall"}}));
    assert!(close(solid(family(&s), "B", 1).1, 400.0 * 1100.0));
    // The line and the plane can't go from under it.
    let e = err(&mut s, "family", json!({"name": "S", "delete_ref_line": [l]}));
    assert!(e.contains("form 2"), "{e}");
}

#[test]
fn what_cant_be_followed_is_refused_saying_why() {
    let mut s = boxed();
    let f = family(&s);
    let top = edge(f, 0, json!("end"), side(f, 0, 0));
    let refused = |s: &mut Session, sweep: Value, why: &str| {
        let e = added(s, json!({"sweep": sweep})).unwrap_err();
        assert!(e.contains(why), "{e}");
    };
    let opposite = edge(f, 0, side(f, 0, 0), side(f, 0, 2));
    let unknown = edge(f, 0, json!("end"), json!({"side": Guid::new()}));
    let nowhere = json!({"edge": {"form": Guid::new(), "between": ["end", "start"]}});
    let back = edge(f, 0, json!("end"), side(f, 0, 2));
    refused(&mut s, json!({"path": [opposite], "profile": square()}), "don't meet");
    refused(&mut s, json!({"path": [unknown], "profile": square()}), "has no face");
    refused(&mut s, json!({"path": [nowhere], "profile": square()}), "isn't one of the family's");
    refused(&mut s, json!({"path": [top, back], "profile": square()}), "in pieces");
    refused(&mut s, json!({"path": [top], "profile": []}), "profile has no lines");
    refused(&mut s, json!({"path": [{"edge": top["edge"], "start": [0, 0]}], "profile": square()}), "a path's leg is");
    let around = round_the_top(family(&s));
    refused(&mut s, json!({"path": around, "profile": rect(json!(-400), json!(0), json!(10), json!(10))}), "fold over itself");
    let both = json!({"sketch": rect(json!(0), json!(0), json!(9), json!(9)), "sweep": {"path": [top], "profile": square()}});
    assert!(added(&mut s, both).unwrap_err().contains("one of them"));
    // The form it follows can't be deleted from under it, nor follow it back.
    add(&mut s, json!({"sweep": {"path": [top], "profile": square()}}));
    let (one, two) = (family(&s).forms[0].id, family(&s).forms[1].clone());
    let e = err(&mut s, "family", json!({"name": "S", "delete_form": [one]}));
    assert!(e.contains("form 1 can't be deleted: form 2's path follows its edges"), "{e}");
    let swept = |f: &Form| {
        let w = f.sweep.as_ref().unwrap();
        json!({"edge": {"form": f.guid, "between": ["start", {"side": w.profile[0].guid, "along": w.path[0].guid}]}})
    };
    let mine = swept(&two);
    add(&mut s, json!({"sweep": {"path": [mine], "profile": rect(json!(0), json!(0), json!(2), json!(2))}}));
    let three = family(&s).forms[2].clone();
    let round = swept(&three);
    let e = err(&mut s, "family", json!({"name": "S", "form": {"id": two.id, "sweep": {"path": [round], "profile": square()}}}));
    assert!(e.contains("follows it back"), "{e}");
}

#[test]
fn a_copy_follows_its_own_forms_and_a_file_keeps_the_path() {
    let mut s = boxed();
    let path = round_the_top(family(&s));
    let front = side(family(&s), 0, 0);
    add(&mut s, json!({"sweep": {"path": path, "on_face": front, "profile": square()}}));
    let f = family(&s);
    let was = solid(f, "A", 1);
    // Saved and read again.
    let read = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(read.families["S"].forms, f.forms);
    // Every leg is a part, with an id and a GUID of its own.
    assert!(f.forms[1].legs().iter().all(|l| l.id >= 100_000 && !l.guid.is_nil()));
    // The definition given parts of its own, as a copy in the library is.
    let mut own = f.clone();
    own.canonicalize_part_ids();
    assert_ne!(own.forms[0].guid, f.forms[0].guid);
    assert_eq!(solid(&own, "A", 1).0.len(), was.0.len());
    // Copied with the box, it follows the copy; alone, the box still.
    let both = f.copies(&Copying { forms: vec![1, 0], ..Copying::default() }).unwrap();
    let at = |forms: &[crate::family::Form]| forms.iter().position(|x| x.routed()).unwrap();
    let sweep = &both.forms[at(&both.forms)];
    assert_eq!(sweep.followed().into_iter().next(), Some(both.forms[1 - at(&both.forms)].guid));
    let mut two = f.clone();
    two.forms.extend(both.forms.clone());
    assert!(two.problems(&|_| true).0.is_empty(), "{:?}", two.problems(&|_| true).0);
    let alone = f.copies(&Copying { forms: vec![1], ..Copying::default() }).unwrap();
    assert_eq!(alone.forms[0].followed().into_iter().next(), Some(f.forms[0].guid));
}

#[test]
fn it_moves_with_what_it_follows_and_not_without() {
    let mut s = boxed();
    let path = round_the_top(family(&s));
    add(&mut s, json!({"sweep": {"path": path, "profile": square()}}));
    let f = family(&s);
    let values = f.values("A", &BTreeMap::new()).unwrap();
    let alone = f.move_by(&values, &Moving { forms: vec![1], ..Moving::default() }, [100.0, 0.0, 0.0]);
    assert!(matches!(alone, Err(MoveRefused::Stays(Stays::Follows(_)))), "{alone:?}");
    assert!(f.move_by(&values, &Moving { forms: vec![0, 1], ..Moving::default() }, [0.0, 50.0, 0.0]).is_ok());
}

#[test]
fn a_void_follows_an_edge_and_cuts_it() {
    let mut s = boxed();
    let path = [edge(family(&s), 0, json!("end"), side(family(&s), 0, 0))];
    add(&mut s, json!({"void": true, "sweep": {"path": path, "profile": square()}}));
    let f = family(&s);
    let pieces = f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap();
    let volume: f64 = pieces.iter().flat_map(|p| &p.tris).map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum();
    assert!(close(volume, 1000.0 * 500.0 * 300.0 - 1000.0 * 100.0), "a quarter of the square is in the box: {volume}");
}

/// A profile family file: `Depth` by `Height` from its origin, one corner rounded (an arc cut finer the bigger it is).
fn ogee() -> Value {
    json!({"category": "profile",
           "parameters": [{"name": "D", "kind": "length", "value": 100}, {"name": "H", "kind": "length", "value": 200}, {"name": "R", "kind": "length", "value": 40}],
           "types": {"Small": {}, "Large": {"D": 300, "H": 600, "R": 280}},
           "profile": [line(json!([0, 0]), json!(["D", 0])), line(json!(["D", 0]), json!(["D", "H - R"])),
                       {"start": ["D", "H - R"], "end": ["D - R", "H"], "turn": 90},
                       line(json!(["D - R", "H"]), json!([0, "H"])), line(json!([0, "H"]), json!([0, 0]))]})
}

#[test]
fn a_swept_blend_takes_both_profiles_from_a_family_paired_line_to_line() {
    let mut s = boxed();
    run(&mut s, "family", json!({"name": "S", "nest": {"name": "Ogee", "definition": ogee()}}));
    let sketch = [line(json!([0, 0]), json!([1000, 0]))];
    let sweep = json!({"family": {"family": "Ogee", "type": "Small"}, "end_family": {"family": "Ogee", "type": "Large"}});
    add(&mut s, json!({"sketch": sketch, "sweep": sweep}));
    let f = family(&s);
    assert_eq!(f.forms[1].kind(), FormKind::SweptBlend, "told by its second profile, a family's");
    let (tris, volume) = solid(f, "A", 1);
    // Each line pairs with itself, so the section partway is the family's own shape in between: the arc's radius runs
    // from 40 to 280 as the sides run from 100 by 200 to 300 by 600 (Simpson's rule is exact for it).
    let area = |t: f64| (100.0 + 200.0 * t) * (200.0 + 400.0 * t) - (1.0 - std::f64::consts::FRAC_PI_4) * (40.0 + 240.0 * t).powi(2);
    let want = 1000.0 / 6.0 * (area(0.0) + 4.0 * area(0.5) + area(1.0));
    assert!((volume - want).abs() < 0.01 * want, "{volume} for {want}");
    let (lo, hi) = extent(&tris);
    assert!(near(lo, [0.0, -300.0, 0.0]) && near(hi, [1000.0, 0.0, 600.0]), "{lo:?} {hi:?}");
    // Along an edge of the box; and one end drawn, the other the family's.
    let path = [edge(family(&s), 0, json!("end"), side(family(&s), 0, 0))];
    let mut on = sweep.clone();
    on["path"] = json!(path);
    add(&mut s, json!({"sweep": on}));
    assert!(close(solid(family(&s), "A", 2).1, volume));
    add(&mut s, json!({"sketch": sketch, "sweep": {"profile": square(), "end_family": sweep["end_family"]}}));
    assert_eq!(family(&s).forms[3].kind(), FormKind::SweptBlend);
    solid(family(&s), "A", 3);
    // Two second profiles are refused.
    let e = added(&mut s, json!({"sketch": sketch, "sweep": {"profile": square(), "end": square(), "end_family": sweep["end_family"]}}));
    assert!(e.unwrap_err().contains("one of them"));
    // Along two edges round a corner of the box, small where the first starts and large where the last ends; all four close.
    let mut two = sweep.clone();
    two["path"] = json!(round_the_top(family(&s))[..2]);
    let before = family(&s).forms.len();
    add(&mut s, json!({"sweep": two}));
    assert!(solid(family(&s), "A", before).1 > 0.0);
    let mut four = sweep.clone();
    four["path"] = json!(round_the_top(family(&s)));
    assert!(added(&mut s, json!({"sweep": four})).unwrap_err().contains("needs two ends"));
    // The family it nests is held by both ends.
    let mut gone = sweep;
    gone["end_family"]["type"] = json!("Huge");
    assert!(added(&mut s, json!({"sketch": sketch, "sweep": gone})).unwrap_err().contains("no type `Huge`"));
}
