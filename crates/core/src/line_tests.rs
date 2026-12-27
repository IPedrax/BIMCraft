//! Detail lines of every shape, driven through commands as a front end drives them: made, drawn, saved, moved, split,
//! joined into a polyline and taken apart again; and sketches of circles, ellipses and splines.

use serde_json::{Value, json};

use crate::curves::{Curve, FIT_TOL};
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, Model};
use crate::render::{Drawing, Prim, View};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn line(s: &mut Session, p: Value) -> Id {
    run(s, "detail_line", p)["id"].as_u64().unwrap_or_else(|| panic!("no id"))
}

fn curve(s: &Session, id: Id) -> Curve {
    match s.model.elements.get(id) {
        Some(Element::DetailLine(l)) => l.curve.clone(),
        e => panic!("{id} is {e:?}"),
    }
}

/// The furthest any point of `part` lies from `whole`.
fn strays(part: &Curve, whole: &Curve) -> f64 {
    part.points().iter().map(|p| whole.nearest(*p).1).fold(0.0, f64::max)
}

/// The pixels the lines of `id` pass through in a plan of the lowest level.
fn drawn(m: &Model, id: Id) -> Vec<(f32, f32)> {
    let level = m.levels().first().map(|(l, _)| *l).unwrap_or_default();
    let d: Drawing = crate::render::draw(m, level, View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 800, height: 800 });
    (d.prims.iter().zip(&d.owners))
        .filter(|(_, o)| **o == Some(id))
        .flat_map(|(p, _)| match p {
            Prim::Line { pts, .. } => pts.clone(),
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn a_detail_line_takes_every_shape_and_is_drawn_and_saved_as_that_shape() {
    let mut s = Session::new();
    let shapes = [
        (json!({"start": [0, 0], "end": [1000, 0]}), "line"),
        (json!({"start": [0, 0], "end": [2000, 0], "through": [1000, 1000]}), "arc"),
        (json!({"points": [[0, 0], [1000, 0], [1000, 1000]], "arcs": [0, 90], "closed": false}), "polyline"),
        (json!({"centre": [0, 0], "radius": 1500}), "circle"),
        (json!({"centre": [0, 0], "radii": [2000, 800], "angle": 30}), "ellipse"),
        (json!({"centre": [0, 0], "radii": [2000, 800], "span": [0, 180]}), "partial ellipse"),
        (json!({"control": [[0, 0], [1000, 2000], [3000, 2000], [4000, 0]]}), "spline"),
        (json!({"fit": [[0, 0], [1000, 1500], [3000, -500], [4000, 0]]}), "fitted spline"),
    ];
    for (p, kind) in &shapes {
        let id = line(&mut s, p.clone());
        let c = curve(&s, id);
        assert_eq!(c.kind(), *kind, "{p}");
        // What a front end reads of it: its shape and its length.
        let got = crate::commands::element_json(&s.model, id);
        assert_eq!(got["shape"], json!(kind), "{got}");
        assert!((got["length"].as_f64().unwrap_or_default() - c.length()).abs() < 0.01, "{got}");
        // Drawn through its own points.
        let px = drawn(&s.model, id);
        assert!(px.len() >= 2, "{kind} is drawn");
    }
    // A file holds each as it was made.
    let file = s.model.to_json().unwrap_or_default();
    let (back, left) = Model::read(&file).unwrap_or_else(|e| panic!("{e}"));
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(back.elements, s.model.elements);
    // What isn't a shape is refused, saying what one is, and changes nothing.
    let before = s.model.clone();
    for (p, says) in [
        (json!({"centre": [0, 0], "radius": 0.0005}), "radius"),
        (json!({"centre": [0, 0]}), "`centre` and `radius`"),
        (json!({"start": [0, 0], "end": [1000, 0], "radius": 500}), "doesn't go with"),
        (json!({"control": [[0, 0], [1000, 0]], "knots": [0, 1]}), "knots"),
        (json!({"fit": [[0, 0], [0, 0]]}), "same"),
        (json!({"points": [[0, 0], [1000, 0]], "arcs": [10, 10]}), "segments"),
    ] {
        let e = s.execute("detail_line", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    assert_eq!(s.model.elements, before.elements);
}

#[test]
fn moved_turned_and_mirrored_a_detail_line_keeps_its_shape() {
    let mut s = Session::new();
    let e = line(&mut s, json!({"centre": [1000, 0], "radii": [2000, 800], "angle": 30, "span": [10, 200]}));
    let f = line(&mut s, json!({"fit": [[0, 0], [1000, 1500], [3000, -500]], "start_tangent": [0, 1]}));
    let before = (curve(&s, e), curve(&s, f));
    run(&mut s, "mirror", json!({"ids": [e, f], "axis": [[0, -5000], [0, 5000]], "copy": false}));
    for (id, was) in [(e, &before.0), (f, &before.1)] {
        let now = curve(&s, id);
        assert_eq!(now.kind(), was.kind());
        let flip = |p: P2| P2(-p.0, p.1);
        assert!(now.start().dist(flip(was.start())) < 0.01, "{} starts where its start went", now.kind());
        for p in was.points().iter().step_by(5) {
            assert!(now.nearest(flip(*p)).1 < 0.5, "{} mirrored: {:?} is off it", now.kind(), flip(*p));
        }
    }
    run(&mut s, "rotate", json!({"ids": [e], "angle": 90, "about": [0, 0]}));
    let turned = curve(&s, e);
    let mirrored = before.0.map(|p| P2(-p.0, p.1));
    assert!(turned.start().dist(P2(-mirrored.start().1, mirrored.start().0)) < 0.01);
}

#[test]
fn split_cuts_a_detail_line_of_any_shape_and_opens_a_closed_one() {
    let mut s = Session::new();
    // A line: two lines, the first keeping its id.
    let l = line(&mut s, json!({"start": [0, 0], "end": [4000, 0]}));
    let r = run(&mut s, "split", json!({"id": l, "at": [1000, 30]}));
    let ids: Vec<Id> = r["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    assert_eq!((ids.len(), ids[0]), (2, l));
    assert!(curve(&s, ids[0]).end().dist(P2(1000.0, 0.0)) < 1e-3 && curve(&s, ids[1]).start().dist(P2(1000.0, 0.0)) < 1e-3);
    // A spline by its control points: exactly the same curve, in two.
    let sp = line(&mut s, json!({"control": [[0, 0], [1000, 2000], [2500, -1000], [4000, 1500], [5000, 0]], "style": "Wide Lines"}));
    let whole = curve(&s, sp);
    let at = whole.at(0.4);
    let r = run(&mut s, "split", json!({"id": sp, "at": [at.0, at.1]}));
    let ids: Vec<Id> = r["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    let (a, b) = (curve(&s, ids[0]), curve(&s, ids[1]));
    assert!(strays(&a, &whole) < 1e-6 && strays(&b, &whole) < 1e-6, "exact");
    assert_eq!(field(&s, ids[1], "style"), json!("Wide Lines"), "the new part in the style of the line it came from");
    // Through points: two that still pass through points, within FIT_TOL of it.
    let fit = line(&mut s, json!({"fit": [[0, 0], [1500, 1200], [3000, -800], [4200, 900], [6000, 0]]}));
    let whole = curve(&s, fit);
    let at = whole.at(whole.domain().1 * 0.37);
    let r = run(&mut s, "split", json!({"id": fit, "at": [at.0, at.1]}));
    let ids: Vec<Id> = r["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    for id in &ids {
        let part = curve(&s, *id);
        assert_eq!(part.kind(), "fitted spline");
        assert!(strays(&part, &whole) <= FIT_TOL + crate::curves::FLAT, "{}", strays(&part, &whole));
    }
    // A circle opens where it's cut, and then splits like any other.
    let c = line(&mut s, json!({"centre": [0, 0], "radius": 1000}));
    let r = run(&mut s, "split", json!({"id": c, "at": [0, 1000]}));
    assert_eq!((r["opened"].clone(), r["ids"].as_array().map(Vec::len)), (json!(true), Some(1)));
    let r = run(&mut s, "split", json!({"id": c, "at": [0, -1000]}));
    assert_eq!(r["ids"].as_array().map(Vec::len), Some(2));
    // Off the line, or at its end, nothing; and one undo step each.
    let before = s.model.elements.clone();
    for p in [json!({"id": l, "at": [9000, 9000]}), json!({"id": l, "at": [0, 0]})] {
        assert!(s.execute("split", &p).is_err(), "{p}");
    }
    assert_eq!(s.model.elements, before);
}

fn field(s: &Session, id: Id, key: &str) -> Value {
    serde_json::to_value(s.model.elements.get(id)).map(|v| v[key].clone()).unwrap_or_default()
}

#[test]
fn lines_and_arcs_join_into_one_polyline_and_explode_back_into_them() {
    let mut s = Session::new();
    let a = line(&mut s, json!({"start": [0, 0], "end": [1000, 0], "style": "Medium Lines"}));
    let b = line(&mut s, json!({"start": [1000, 1000], "end": [1000, 0]}));
    let c = line(&mut s, json!({"start": [1000, 1000], "end": [0, 1000], "arc": 90}));
    let total: f64 = [a, b, c].iter().map(|id| curve(&s, *id).length()).sum();
    let r = run(&mut s, "join_polyline", json!({"ids": [a, b, c]}));
    assert_eq!(r["id"], json!(a));
    assert!(s.model.elements.get(b).is_none() && s.model.elements.get(c).is_none(), "the rest are gone");
    let j = curve(&s, a);
    assert_eq!((j.kind(), field(&s, a, "style")), ("polyline", json!("Medium Lines")));
    assert!((j.length() - total).abs() < 1e-6);
    assert_eq!(s.history().last().copied(), Some("Join into Polyline"), "one undo step");
    // Taken apart: a line or an arc a segment.
    let r = run(&mut s, "explode", json!({"id": a}));
    let parts: Vec<Id> = r["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts.iter().map(|id| curve(&s, *id).kind()).collect::<Vec<_>>(), ["line", "line", "arc"]);
    // What doesn't join is refused, saying why.
    let far = line(&mut s, json!({"start": [5000, 0], "end": [6000, 0]}));
    let round = line(&mut s, json!({"centre": [0, 0], "radius": 300}));
    for (ids, says) in [(json!([parts[0], far]), "chain"), (json!([parts[0], round]), "circle"), (json!([parts[0]]), "two")] {
        let e = s.execute("join_polyline", &json!({"ids": ids})).unwrap_err();
        assert!(e.contains(says), "{e}");
    }
    assert!(s.execute("explode", &json!({"id": far})).unwrap_err().contains("one piece"));
}

#[test]
fn a_floor_and_a_filled_region_are_sketched_with_circles_ellipses_and_splines() {
    let mut s = Session::new();
    // A round floor: one circle, a loop on its own.
    let f = run(&mut s, "floor", json!({"sketch": [{"centre": [0, 0], "radius": 2000}]}));
    let area = f["area_m2"].as_f64().unwrap_or_default();
    assert!((area - std::f64::consts::PI * 4.0).abs() < 0.01, "{area}");
    // A region: a rectangle with an elliptical hole and a spline closing a loop with a line.
    let r = run(
        &mut s,
        "filled_region",
        json!({"sketch": [
            {"points": [[-5000, -5000], [5000, -5000], [5000, 5000], [-5000, 5000]], "closed": true},
            {"centre": [0, 0], "radii": [2000, 1000]},
            {"control": [[6000, 0], [7000, 2000], [9000, 2000], [10000, 0]]},
            {"start": [10000, 0], "end": [6000, 0]},
        ]}),
    );
    let area = r["area_m2"].as_f64().unwrap_or_default();
    // The square less the ellipse, and the spline's loop: this Bézier encloses 4.2 m² over its chord.
    let spline = 4.2;
    let want = 100.0 - std::f64::consts::PI * 2.0 + spline;
    assert!((area - want).abs() < 0.05, "{area} vs {want}");
    // A sketch line that isn't one is named.
    let e = s.execute("floor", &json!({"sketch": [{"fit": [[0, 0], [0, 0], [100, 0]]}]})).unwrap_err();
    assert!(e.contains("isn't a line it can draw"), "{e}");
}

#[test]
fn fillet_rounds_the_corner_of_two_detail_lines_and_cuts_them_back() {
    let mut s = Session::new();
    let a = line(&mut s, json!({"start": [-3000, 0], "end": [-100, 0], "style": "Wide Lines"}));
    let b = line(&mut s, json!({"start": [0, 3000], "end": [0, 200]}));
    let r = run(&mut s, "fillet", json!({"ids": [a, b], "radius": 1000}));
    let arc = r["id"].as_u64().unwrap_or_default();
    assert_eq!(curve(&s, a), Curve::line(P2(-3000.0, 0.0), P2(-1000.0, 0.0)));
    assert!(curve(&s, b).end().dist(P2(0.0, 1000.0)) < 1e-6);
    let c = curve(&s, arc);
    assert_eq!((c.kind(), field(&s, arc, "style")), ("arc", json!("Wide Lines")));
    assert!(c.points().iter().all(|p| (p.dist(P2(-1000.0, 1000.0)) - 1000.0).abs() < 1e-6));
    assert_eq!(s.history().last().copied(), Some("Fillet Arc"));
    for (p, says) in [
        (json!({"ids": [a, b], "radius": 99999}), "fit"),
        (json!({"ids": [a, b]}), "radius"),
        (json!({"ids": [a, arc], "radius": 100}), "straight"),
        (json!({"ids": [a], "radius": 100}), "two"),
    ] {
        let e = s.execute("fillet", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
}

#[test]
fn detail_lines_trim_and_extend_to_a_corner_or_to_a_boundary() {
    let mut s = Session::new();
    let a = line(&mut s, json!({"start": [0, 0], "end": [800, 0]}));
    let b = line(&mut s, json!({"start": [1000, 200], "end": [1000, 1000]}));
    run(&mut s, "corner", json!({"ids": [a, b], "keep": [[100, 0], [1000, 900]]}));
    assert_eq!(
        (curve(&s, a), curve(&s, b)),
        (Curve::line(P2(0.0, 0.0), P2(1000.0, 0.0)), Curve::line(P2(1000.0, 0.0), P2(1000.0, 1000.0)))
    );
    // Several, to one boundary: a wall's location line.
    let w = run(&mut s, "wall", json!({"points": [[0, 3000], [5000, 3000]]}))["ids"][0].as_u64().unwrap_or_default();
    let c1 = line(&mut s, json!({"start": [2000, 1500], "end": [2000, 2500]}));
    let c2 = line(&mut s, json!({"start": [3000, 4000], "end": [3000, 2000], "style": "Wide Lines"}));
    run(&mut s, "trim_extend", json!({"boundary": w, "ids": [c1, c2], "keep": [[2000, 1600], [3000, 2100]]}));
    assert_eq!(curve(&s, c1), Curve::line(P2(2000.0, 1500.0), P2(2000.0, 3000.0)), "extended to the wall");
    assert_eq!(curve(&s, c2), Curve::line(P2(3000.0, 3000.0), P2(3000.0, 2000.0)), "trimmed back to it, keeping the part picked");
    for (p, says) in [
        (json!({"boundary": w, "ids": [c1], "keep": []}), "keep"),
        (json!({"ids": [c1], "keep": [[0, 0]]}), "boundary"),
        (json!({"boundary": w, "ids": [w], "keep": [[0, 0]]}), "never meets"),
    ] {
        let e = s.execute("trim_extend", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
}

/// Door or window `id`.
fn opening(m: &Model, id: Id) -> &crate::model::Opening {
    match m.elements.get(id) {
        Some(Element::Door(o) | Element::Window(o)) => o,
        e => panic!("{id} is {e:?}"),
    }
}

#[test]
fn trim_extend_brings_walls_to_a_boundary_and_leaves_the_walls_round_them_be() {
    let ends = |s: &Session, id: Id| s.model.wall(id).map(|w| (w.start, w.end)).unwrap();
    let wall = |s: &mut Session, a: [i32; 2], b: [i32; 2]| run(s, "wall", json!({"points": [a, b]}))["ids"][0].as_u64().unwrap();
    // A small box in the corner of a big one: the big one's bottom wall trimmed to the small one's right wall.
    let mut s = Session::new();
    let big = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0], [6000, 6000], [0, 6000]], "closed": true}))["ids"].clone();
    let [bottom, right, _, left] = [0, 1, 2, 3].map(|k| big[k].as_u64().unwrap());
    let small = wall(&mut s, [500, 500], [500, 0]);
    let door = run(&mut s, "door", json!({"at": [3000, 0]}))["id"].as_u64().unwrap();
    let place = |s: &Session| s.model.opening_middle(opening(&s.model, door)).0 + ends(s, bottom).0.0;
    run(&mut s, "trim_extend", json!({"boundary": small, "ids": [bottom], "keep": [[4000, 0]]}));
    assert_eq!(ends(&s, bottom), (P2(500.0, 0.0), P2(6000.0, 0.0)));
    assert_eq!(place(&s), 3000.0, "its door stays where it is");
    assert_eq!(ends(&s, left), (P2(0.0, 6000.0), P2(0.0, 0.0)), "the wall it met at the corner stays");
    assert_eq!(ends(&s, right), (P2(6000.0, 0.0), P2(6000.0, 6000.0)));
    assert_eq!(ends(&s, small), (P2(500.0, 500.0), P2(500.0, 0.0)), "the boundary stays");
    // A door in the part cut away: refused, and nothing changes.
    let e = s.execute("trim_extend", &json!({"boundary": small, "ids": [bottom], "keep": [[100, 0]]})).unwrap_err();
    assert!(e.contains("nothing would be left"), "{e}");
    let across = wall(&mut s, [4000, 1000], [4000, 2000]);
    let e = s.execute("trim_extend", &json!({"boundary": across, "ids": [bottom], "keep": [[5000, 0]]})).unwrap_err();
    assert!(e.contains(&format!("door {door}")), "{e}");
    assert_eq!(ends(&s, bottom), (P2(500.0, 0.0), P2(6000.0, 0.0)));
    // Extended, several at once with a detail line, to a grid; one along it never meets it.
    let mut s = Session::new();
    let grid = run(&mut s, "grid", json!({"start": [0, 5000], "end": [9000, 5000]}))["id"].as_u64().unwrap();
    let (a, b) = (wall(&mut s, [1000, 0], [1000, 3000]), wall(&mut s, [2000, 7000], [2000, 0]));
    let l = line(&mut s, json!({"start": [3000, 0], "end": [3000, 1000]}));
    run(&mut s, "trim_extend", json!({"boundary": grid, "ids": [a, b, l], "keep": [[1000, 100], [2000, 100], [3000, 100]]}));
    assert_eq!(ends(&s, a), (P2(1000.0, 0.0), P2(1000.0, 5000.0)));
    assert_eq!(ends(&s, b), (P2(2000.0, 5000.0), P2(2000.0, 0.0)));
    assert_eq!(curve(&s, l), Curve::line(P2(3000.0, 0.0), P2(3000.0, 5000.0)));
    let along = wall(&mut s, [0, 6000], [900, 6000]);
    assert!(s.execute("trim_extend", &json!({"boundary": grid, "ids": [along], "keep": [[0, 6000]]})).unwrap_err().contains("never meets"));
    // A curved wall, a pinned one, and a line drawn in a section: each says why not.
    let round = run(&mut s, "wall", json!({"points": [[4000, 0], [6000, 0]], "arc": 90}))["ids"][0].as_u64().unwrap();
    assert!(s.execute("trim_extend", &json!({"boundary": grid, "ids": [round], "keep": [[4000, 0]]})).unwrap_err().contains("straight"));
    run(&mut s, "pin", json!({"ids": [a]}));
    assert!(s.execute("trim_extend", &json!({"boundary": grid, "ids": [a], "keep": [[1000, 0]]})).unwrap_err().contains("pinned"));
    let section = run(&mut s, "section", json!({"start": [0, 1000], "end": [5000, 1000]}))["id"].clone();
    let cut = line(&mut s, json!({"start": [0, 500], "end": [5000, 500], "view": section}));
    let e = s.execute("trim_extend", &json!({"boundary": cut, "ids": [b], "keep": [[2000, 0]]})).unwrap_err();
    assert!(e.contains("another view"), "{e}");
}

#[test]
fn what_is_on_a_wall_stays_in_place_as_trim_extend_moves_its_start() {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]}))["ids"][0].as_u64().unwrap();
    let to = run(&mut s, "wall", json!({"points": [[1000, -500], [1000, 500]]}))["ids"][0].as_u64().unwrap();
    let window = run(&mut s, "window", json!({"at": [4000, 0]}))["id"].as_u64().unwrap();
    let before = s.model.clone();
    run(&mut s, "trim_extend", json!({"boundary": to, "ids": [w], "keep": [[5000, 0]]}));
    let at = |m: &Model| m.opening_frame(opening(m, window)).unwrap().0;
    assert!(at(&before).dist(at(&s.model)) < 1e-3);
    // Back out again, past where it began.
    let far = run(&mut s, "wall", json!({"points": [[-2000, -500], [-2000, 500]]}))["ids"][0].as_u64().unwrap();
    run(&mut s, "trim_extend", json!({"boundary": far, "ids": [w], "keep": [[5000, 0]]}));
    assert_eq!(s.model.wall(w).unwrap().start, P2(-2000.0, 0.0));
    assert!(at(&before).dist(at(&s.model)) < 1e-3);
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.wall(w).unwrap().start, P2(1000.0, 0.0), "one step back");
}

#[test]
fn a_wall_with_an_edited_profile_is_not_trimmed_and_the_error_says_what_to_do() {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": w, "profile": [[[0, 0], [6000, 0], [6000, 2000], [0, 3000]]]}));
    let near = run(&mut s, "wall", json!({"points": [[1000, -500], [1000, 500]]}))["ids"][0].as_u64().unwrap();
    let far = run(&mut s, "wall", json!({"points": [[8000, -500], [8000, 500]]}))["ids"][0].as_u64().unwrap();
    for to in [near, far] {
        let e = s.execute("trim_extend", &json!({"boundary": to, "ids": [w], "keep": [[5000, 0]]})).unwrap_err().to_string();
        assert!(e.contains("edited profile") && e.contains("reset"), "{e}");
    }
}

#[test]
fn offset_draws_a_detail_line_again_beside_itself_arcs_round_their_centres() {
    let mut s = Session::new();
    let a = line(&mut s, json!({"start": [0, 0], "end": [2000, 0], "arc": -180}));
    let r = run(&mut s, "offset", json!({"id": a, "distance": 200, "toward": [1000, 0]}));
    let copy = curve(&s, r["id"].as_u64().unwrap_or_default());
    assert!(copy.points().iter().all(|p| (p.dist(P2(1000.0, 0.0)) - 800.0).abs() < 1e-3), "inside, round the same centre");
    assert_eq!(curve(&s, a).kind(), "arc", "the original stays");
    let l = line(&mut s, json!({"start": [0, 5000], "end": [1000, 5000]}));
    run(&mut s, "offset", json!({"id": l, "distance": 300, "toward": [500, 4000], "copy": false}));
    assert_eq!(curve(&s, l), Curve::line(P2(0.0, 4700.0), P2(1000.0, 4700.0)), "moved");
    let e = line(&mut s, json!({"centre": [0, 0], "radii": [500, 300]}));
    let r = run(&mut s, "offset", json!({"id": e, "distance": 10, "toward": [0, 0]}));
    let inside = curve(&s, r["id"].as_u64().unwrap_or_default());
    assert_eq!(inside.kind(), "fitted spline", "an ellipse, offset, is a spline through points");
    assert!((inside.nearest(P2(490.0, 0.0)).1) < 2.0 * FIT_TOL && (inside.nearest(P2(0.0, 290.0)).1) < 2.0 * FIT_TOL);
    assert!(s.execute("offset", &json!({"id": e, "distance": 400, "toward": [0, 0]})).is_err(), "folded over itself");
}

#[test]
fn points_snap_to_detail_lines_ends_centres_quadrants_tangents_and_their_nearest_point() {
    use crate::snap::{Kind, Reach, Snaps, snap};
    let mut s = Session::new();
    line(&mut s, json!({"centre": [0, 0], "radius": 1000}));
    line(&mut s, json!({"start": [3000, 0], "end": [5000, 0], "arc": 90}));
    line(&mut s, json!({"fit": [[0, 3000], [1000, 3500], [2000, 3000]]}));
    let level = s.model.levels().first().map(|(l, _)| *l).unwrap_or_default();
    let reach = Reach { point: 150.0, line: 150.0 };
    let at = |p: P2, from: &[P2], o: &Snaps| snap(&s.model, level, p, reach, from, false, o);
    let all = Snaps::default();
    assert_eq!((at(P2(40.0, -30.0), &[], &all).at, at(P2(40.0, -30.0), &[], &all).kind), (P2(0.0, 0.0), Kind::Centre));
    assert_eq!(at(P2(20.0, 1060.0), &[], &all).kind, Kind::Quadrant);
    assert_eq!(at(P2(20.0, 1060.0), &[], &all).at, P2(0.0, 1000.0));
    let endpoint = at(P2(3050.0, 20.0), &[], &all);
    assert!(endpoint.at.dist(P2(3000.0, 0.0)) < 1e-9 && endpoint.kind == Kind::Endpoint, "{endpoint:?}");
    assert!(at(P2(1990.0, 2950.0), &[], &all).at.dist(P2(2000.0, 3000.0)) < 1e-9, "a spline's end");
    // From (2000, 0), a line touches the circle at 60° either side of the way back to its centre.
    let t = at(P2(500.0, 880.0), &[P2(2000.0, 0.0)], &all);
    assert_eq!(t.kind, Kind::Tangent);
    assert!(t.at.dist(P2(500.0, 866.025)) < 0.01, "{:?}", t.at);
    // Nothing else near: the nearest point of the line.
    let n = at(P2(707.0, -700.0), &[], &Snaps::only(Kind::Nearest));
    assert_eq!(n.kind, Kind::Nearest);
    assert!((n.at.dist(P2(0.0, 0.0)) - 1000.0).abs() < 0.01, "on the circle: {:?}", n.at);
}

#[test]
fn every_command_is_listed_once_and_every_shortcut_names_one_command_but_the_one_documented() {
    let mut ids = std::collections::BTreeSet::new();
    let mut keys: std::collections::BTreeMap<String, &str> = std::collections::BTreeMap::new();
    for c in crate::engine::commands() {
        assert!(ids.insert(c.id), "command `{}` is listed twice", c.id);
        for a in c.aliases {
            if let Some(other) = keys.insert(a.to_uppercase(), c.id) {
                // CL is Column's and Structural Column's by the help of both; the desktop's Structure tab takes it for its own.
                assert_eq!(a.to_uppercase(), "CL", "{a} is both `{other}`'s and `{}`'s", c.id);
            }
        }
    }
    // Explode Polyline kept clear of the Plumbing Fixture's PX, which the desktop tries first.
    assert!(!keys.contains_key("PX"));
    let mut s = Session::new();
    let pl = line(&mut s, json!({"points": [[0, 0], [1000, 0], [1000, 1000]]}));
    assert_eq!(run(&mut s, "EX", json!({"id": pl}))["ids"].as_array().map(Vec::len), Some(2));
}

#[test]
fn fillet_rounds_two_walls_with_an_arc_wall_of_the_first_ones_type() {
    let mut s = Session::new();
    let a = run(&mut s, "wall", json!({"points": [[-4000, 0], [0, 0]]}))["ids"][0].as_u64().unwrap_or_default();
    let b = run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000]]}))["ids"][0].as_u64().unwrap_or_default();
    let r = run(&mut s, "fillet", json!({"ids": [a, b], "radius": 1500}));
    let round = r["id"].as_u64().unwrap_or_default();
    let (wa, wb, wr) = (s.model.wall(a).cloned(), s.model.wall(b).cloned(), s.model.wall(round).cloned());
    let (Some(wa), Some(wb), Some(wr)) = (wa, wb, wr) else { panic!("three walls") };
    assert_eq!((wa.start, wa.end), (P2(-4000.0, 0.0), P2(-1500.0, 0.0)));
    assert_eq!((wb.start, wb.end), (P2(0.0, 1500.0), P2(0.0, 4000.0)));
    assert_eq!((wr.start, wr.end, wr.arc.abs(), wr.type_name.clone()), (P2(-1500.0, 0.0), P2(0.0, 1500.0), 90.0, wa.type_name));
}

#[test]
fn arcs_that_reach_past_the_model_and_polylines_that_would_take_millions_of_points_are_refused_at_once() {
    let mut s = Session::new();
    let before = s.model.clone();
    let wiggle = |n: usize, turn: f64| -> Value {
        let points: Vec<Value> = (0..n).map(|i| json!([i as f64 * 1.0e4, if i % 2 == 0 { 0.0 } else { 100.0 }])).collect();
        json!({"points": points, "arcs": vec![turn; n - 1]})
    };
    let hostile = [
        (json!({"start": [0, 0], "end": [1000, 0], "arc": 359.9999999999}), "reaches further"),
        (json!({"start": [0, 0], "end": [1000, 0], "arc": 359.99999999}), "reaches further"),
        (json!({"start": [0, 0], "end": [1000, 0], "through": [500, 1e-9]}), ""),
        (json!({"centre": [1e9, 1e9], "radius": 1e9}), "reaches further"),
        (json!({"centre": [9e8, 0], "radii": [2e8, 100]}), "reaches further"),
        (wiggle(10_000, 175.0), "points to draw within"),
        (wiggle(10_000, 350.0), "points to draw within"),
    ];
    for (p, says) in hostile {
        let t = std::time::Instant::now();
        let r = s.execute("detail_line", &p);
        assert!(t.elapsed().as_secs_f64() < 10.0, "{} s: a hang, not a slow machine", t.elapsed().as_secs_f64());
        if says.is_empty() {
            // Near-straight enough to be a line: made, as a line.
            assert!(r.is_ok(), "{r:?}");
            continue;
        }
        let e = r.unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    assert_eq!(s.model.elements.len(), before.elements.len() + 1, "only the near-straight one was made");
}

#[test]
fn what_is_drawn_is_kept_to_the_micron_and_an_arcs_turn_to_a_billionth_of_a_degree_vertices_too() {
    let mut s = Session::new();
    let noisy = 1000.0 + 6.1e-14;
    let a = line(&mut s, json!({"start": [0.0, 0.0], "end": [2000.0, 0.0], "through": [noisy, 1000.0 + 1.1e-13]}));
    let Curve::Poly { points, arcs, .. } = curve(&s, a) else { panic!("an arc") };
    assert_eq!(points, vec![P2(0.0, 0.0), P2(2000.0, 0.0)]);
    assert!(arcs.iter().all(|t| (t * 1e9).round() / 1e9 == *t), "{arcs:?}");
    let ring = line(&mut s, json!({"points": [[0.0, 3000.0], [1000.0 + 4e-14, 3000.0], [1000.0, 4000.0 + 3e-14]], "closed": true}));
    assert!(curve(&s, ring).vertices().iter().all(|p| (p.0 * 1e3).round() / 1e3 == p.0 && (p.1 * 1e3).round() / 1e3 == p.1));
    // A vertex added and a spline converted come out to the micron too.
    let v = line(&mut s, json!({"points": [[0, 6000], [3000, 6000], [3000, 9000]]}));
    run(&mut s, "vertex", json!({"id": v, "at": [1000.0 / 3.0, 6000.0]}));
    let added = curve(&s, v).vertices();
    assert_eq!(added.len(), 4);
    assert!(added.iter().all(|p| (p.0 * 1e3).round() / 1e3 == p.0), "{added:?}");
    let sp = line(&mut s, json!({"fit": [[0, 12000], [1000, 12700], [2000, 12000], [3100, 12300]]}));
    run(&mut s, "convert_spline", json!({"id": sp}));
    assert!(curve(&s, sp).vertices().iter().all(|p| (p.0 * 1e3).round() / 1e3 == p.0 && (p.1 * 1e3).round() / 1e3 == p.1));
}

#[test]
fn a_vertex_is_added_or_taken_only_near_the_line_and_fillet_names_a_line_that_is_not_straight() {
    let mut s = Session::new();
    let v = line(&mut s, json!({"points": [[0, 0], [3000, 0], [3000, 3000]]}));
    let before = s.model.clone();
    let e = s.execute("vertex", &json!({"id": v, "at": [1500, 5000]})).unwrap_err();
    assert!(e.contains("isn't on detail line") && e.contains("mm from it"), "{e}");
    let e = s.execute("vertex", &json!({"id": v, "at": [9000, 9000], "delete": true})).unwrap_err();
    assert!(e.contains("isn't on a vertex of detail line"), "{e}");
    assert_eq!(*s.model, *before);
    run(&mut s, "vertex", json!({"id": v, "at": [1500, 50]}));
    run(&mut s, "vertex", json!({"id": v, "at": [3030, 20], "delete": true}));
    // Fillet Arc rounds two straight lines: a circle or a spline is named, not told it "isn't straight".
    let c = line(&mut s, json!({"centre": [0, 5000], "radius": 800}));
    let l = line(&mut s, json!({"start": [0, 4000], "end": [3000, 4000]}));
    let e = s.execute("fillet", &json!({"ids": [c, l], "radius": 100})).unwrap_err();
    assert!(e.contains(&format!("detail line {c} is a circle")) && e.contains("straight lines"), "{e}");
    let sp = line(&mut s, json!({"control": [[0, 8000], [500, 9000], [1000, 8000]]}));
    let e = s.execute("fillet", &json!({"ids": [l, sp], "radius": 100})).unwrap_err();
    assert!(e.contains("is a spline"), "{e}");
}

#[test]
fn insert_from_file_brings_the_line_styles_and_patterns_a_detail_line_is_drawn_in() {
    let mut s = Session::new();
    run(&mut s, "line_pattern", json!({"name": "Fence", "segments": [{"dash": 4}, {"space": 1}, "dot", {"space": 1}]}));
    run(&mut s, "line_style", json!({"name": "Fence Line", "pen": 3, "color": [200, 0, 0], "pattern": "Fence"}));
    let l = line(&mut s, json!({"points": [[0, 0], [1000, 0]], "style": "Fence Line"}));
    let path = std::env::temp_dir().join(format!("bimcraft-insert-styles-{}.bimcraft", std::process::id()));
    std::fs::write(&path, s.model.to_json().unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
    let mut t = Session::new();
    let r = t.execute("insert", &json!({"path": path.to_string_lossy(), "ids": [l]}));
    std::fs::remove_file(&path).ok();
    let r = r.unwrap_or_else(|e| panic!("{e}"));
    assert!(t.model.line_styles.contains_key("Fence Line") && t.model.line_patterns.contains_key("Fence"));
    assert_eq!(t.model.line_styles["Fence Line"].pattern.as_deref(), Some("Fence"));
    let here = r["ids"][l.to_string()].as_u64().unwrap_or_default();
    assert!(matches!(t.model.elements.get(here), Some(Element::DetailLine(d)) if d.style == "Fence Line"), "{r}");
}

#[test]
fn fillet_leaves_a_wall_s_doors_where_they_are_in_the_plan_and_refuses_to_cut_one_off() {
    let mut s = Session::new();
    // Wall a starts at the corner, so a fillet moves its start along it by 1500.
    let a = run(&mut s, "wall", json!({"points": [[0, 0], [-6000, 0]]}))["ids"][0].as_u64().unwrap_or_default();
    let b = run(&mut s, "wall", json!({"points": [[0, 0], [0, 6000]]}))["ids"][0].as_u64().unwrap_or_default();
    let d = run(&mut s, "door", json!({"wall": a, "offset": 3000}))["id"].as_u64().unwrap_or_default();
    let near = run(&mut s, "door", json!({"wall": b, "offset": 500}))["id"].as_u64().unwrap_or_default();
    let before = s.model.clone();
    let e = s.execute("fillet", &json!({"ids": [a, b], "radius": 1500})).unwrap_err();
    assert!(e.contains(&format!("door {near}")) && e.contains("cuts away"), "{e}");
    assert_eq!(*s.model, *before, "refused, nothing changed");
    run(&mut s, "delete", json!({"ids": [near]}));
    run(&mut s, "fillet", json!({"ids": [a, b], "radius": 1500}));
    let (Some(Element::Door(o)), Some(w)) = (s.model.elements.get(d), s.model.wall(a)) else { panic!("the door and its wall") };
    assert_eq!(w.start, P2(-1500.0, 0.0), "the wall's start moved");
    let spot = crate::walls::Axis::of(w).at(o.offset, 0.0);
    assert!(spot.dist(P2(-3000.0, 0.0)) < 1e-6, "the door stands where it stood, not {spot:?}");
}

#[test]
fn joining_lines_takes_the_ones_joined_in_as_delete_does_a_dimension_measuring_one_goes_with_it() {
    let mut s = Session::new();
    let a = line(&mut s, json!({"start": [0, 0], "end": [1000, 0]}));
    let b = line(&mut s, json!({"start": [1000, 0], "end": [2000, 0]}));
    let c = line(&mut s, json!({"start": [0, 3000], "end": [2000, 3000]}));
    let d = run(&mut s, "dimension", json!({"refs": [{"id": b}, {"id": c}], "at": [1000, 1500]}))["id"].as_u64().unwrap_or_default();
    let reply = run(&mut s, "join_polyline", json!({"ids": [a, b]}));
    let joined = reply["id"].as_u64().unwrap_or_default();
    assert_eq!(joined, a);
    // It says that the dimension went with the line it measured.
    let said = reply["notes"].to_string();
    assert!(said.contains(&format!("dimension {d}")) && said.contains("deleted"), "{reply}");
    assert!(s.model.elements.get(b).is_none() && s.model.elements.get(d).is_none(), "the line and its dimension are gone");
    assert_eq!(curve(&s, a).kind(), "polyline");
    run(&mut s, "undo", json!({}));
    assert!(s.model.elements.get(b).is_some() && s.model.elements.get(d).is_some(), "one undo step puts them back");
}

#[test]
fn trimming_and_cornering_keep_to_one_view_and_say_what_is_wrong_with_keep() {
    let mut s = Session::new();
    run(&mut s, "section", json!({"start": [-1000, 2000], "end": [3000, 2000], "name": "S"}));
    let wall = run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 4000]]}))["ids"][0].as_u64().unwrap_or_default();
    let plan = line(&mut s, json!({"start": [0, 0], "end": [2000, 0]}));
    let cut = line(&mut s, json!({"view": "S", "start": [0, 500], "end": [2000, 500]}));
    let cut2 = line(&mut s, json!({"view": "S", "start": [3000, 0], "end": [3000, 3000]}));
    // A line of a section is not extended to a plan's wall at its plan coordinates; the plan's own is.
    let before = s.model.clone();
    let e = s.execute("trim_extend", &json!({"boundary": wall, "ids": [cut], "keep": [[100, 500]]})).unwrap_err();
    assert!(e.contains("another view"), "{e}");
    assert_eq!(*s.model, *before);
    run(&mut s, "trim_extend", json!({"boundary": wall, "ids": [plan], "keep": [[100, 0]]}));
    assert!(curve(&s, plan).end().dist(P2(5000.0, 0.0)) < 1e-6);
    // Lines of two views are not cornered, and a line of the section is trimmed to a line of the section.
    let e = s.execute("corner", &json!({"ids": [plan, cut]})).unwrap_err();
    assert!(e.contains("different views"), "{e}");
    let e = s.execute("trim_extend", &json!({"boundary": cut2, "ids": [plan], "keep": [[100, 0]]})).unwrap_err();
    assert!(e.contains("another view"), "{e}");
    run(&mut s, "trim_extend", json!({"boundary": cut2, "ids": [cut], "keep": [[100, 500]]}));
    assert!(curve(&s, cut).end().dist(P2(3000.0, 500.0)) < 1e-6);
    // `keep` given wrong is said, not dropped: nonsense, or three points.
    let (x, y) = (
        line(&mut s, json!({"start": [0, 10000], "end": [800, 10000]})),
        line(&mut s, json!({"start": [1000, 10200], "end": [1000, 11000]})),
    );
    for keep in [json!("nonsense"), json!([[0, 0], [1, 1], [2, 2]])] {
        let e = s.execute("corner", &json!({"ids": [x, y], "keep": keep})).unwrap_err();
        assert!(e.contains("keep"), "{e}");
    }
    run(&mut s, "corner", json!({"ids": [x, y], "keep": [[100, 10000], [1000, 10900]]}));
    assert!(curve(&s, x).end().dist(P2(1000.0, 10000.0)) < 1e-6);
}

#[test]
fn dimensions_measure_to_straight_detail_lines_and_radial_ones_to_their_circles_and_arcs() {
    let mut s = Session::new();
    let a = line(&mut s, json!({"start": [0, 0], "end": [0, 3000]}));
    let b = line(&mut s, json!({"start": [2500, 0], "end": [2500, 3000]}));
    let d = run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [1000, 4000]}));
    let id = d["id"].as_u64().unwrap_or_default();
    let shown = crate::commands::element_json(&s.model, id);
    assert!(shown.to_string().contains("2500"), "{shown}");
    // Its ends too: from the end of one to the end of the other, across.
    let c = line(&mut s, json!({"start": [0, 5000], "end": [1000, 5000]}));
    let e = line(&mut s, json!({"start": [4000, 5000], "end": [4000, 6000]}));
    run(&mut s, "dimension", json!({"refs": [{"id": c, "face": "end"}, {"id": e}], "at": [2000, 5500]}));
    let round = line(&mut s, json!({"centre": [8000, 0], "radius": 1200}));
    run(&mut s, "dimension", json!({"refs": [{"id": round}], "at": [9500, 0], "kind": "radial"}));
    let spline = line(&mut s, json!({"control": [[0, 9000], [1000, 9500], [2000, 9000]]}));
    let err = s.execute("dimension", &json!({"refs": [{"id": spline}, {"id": a}], "at": [0, 0]})).unwrap_err();
    assert!(err.contains("spline"), "{err}");
}

#[test]
fn insulation_is_a_detail_line_drawn_as_batt_insulation_its_width_across() {
    let mut s = Session::new();
    let id = line(&mut s, json!({"start": [0, 0], "end": [3000, 0], "insulation": 200}));
    let Some(Element::DetailLine(l)) = s.model.elements.get(id).cloned() else { panic!("a line") };
    let drawn = l.drawn(&s.model);
    let (lo, hi) = drawn.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    assert!((lo + 100.0).abs() < 1.0 && (hi - 100.0).abs() < 1.0, "the whole width across: {lo}..{hi}");
    assert!(drawn.len() > 100, "loop after loop");
    // Drawn in the plan as its loops, not its line.
    assert!(drawn_px_rows(&s.model, id) > 3);
    let (back, _) = Model::read(&s.model.to_json().unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.elements, s.model.elements, "saved with its width");
    for w in [0.0, -5.0, 1.0e9] {
        assert!(s.execute("detail_line", &json!({"start": [0, 0], "end": [1000, 0], "insulation": w})).is_err(), "{w}");
    }
}

#[test]
fn a_centre_mark_crosses_the_centre_of_an_arc_or_a_circle_when_asked() {
    let mut s = Session::new();
    let arc = line(&mut s, json!({"start": [-1000, 0], "end": [1000, 0], "through": [0, 1000], "centre_mark": true}));
    let plain = line(&mut s, json!({"centre": [3000, 0], "radius": 500}));
    let at_centre = |m: &Model, id: Id| {
        let view = View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 800, height: 800 };
        let c = view.px(P2(0.0, 0.0));
        drawn(m, id).iter().any(|p| (p.0 - c.0).abs() < 20.0 && (p.1 - c.1).abs() < 20.0)
    };
    assert!(at_centre(&s.model, arc), "a cross at the arc's centre, though the arc is 100 px away");
    assert!(!drawn(&s.model, plain).is_empty());
    let (back, _) = Model::read(&s.model.to_json().unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.elements, s.model.elements, "saved with it");
    run(&mut s, "modify", json!({"id": arc, "centre_mark": false}));
    assert!(!at_centre(&s.model, arc), "taken off");
    assert_eq!(Curve::Circle { centre: P2(1.0, 2.0), radius: 3.0 }.centres(), [P2(1.0, 2.0)]);
}

#[test]
fn a_revision_cloud_is_a_detail_line_drawn_as_scallops_bulging_out_of_its_loop() {
    let mut s = Session::new();
    let square = json!({"points": [[0, 0], [4000, 0], [4000, 2000], [0, 2000]], "closed": true, "cloud": 500, "revision": "Rev 2"});
    let id = line(&mut s, square);
    let Some(Element::DetailLine(l)) = s.model.elements.get(id).cloned() else { panic!("a line") };
    let drawn = l.drawn(&s.model);
    // Every point is on or outside the square, the furthest about a scallop's rise out.
    let out = |p: &P2| (-p.0).max(p.0 - 4000.0).max(-p.1).max(p.1 - 2000.0);
    assert!(drawn.iter().all(|p| out(p) > -1e-6), "none inside");
    let rise = drawn.iter().map(out).fold(0.0, f64::max);
    assert!(rise > 100.0 && rise < 400.0, "{rise}");
    assert!(drawn.first().zip(drawn.last()).is_some_and(|(a, b)| a.dist(*b) < 1e-6), "round to where it began");
    // The same drawn the other way round still bulges out.
    let back = line(&mut s, json!({"points": [[0, 0], [0, 2000], [4000, 2000], [4000, 0]], "closed": true, "cloud": 500}));
    let Some(Element::DetailLine(b)) = s.model.elements.get(back).cloned() else { panic!("a line") };
    assert!(b.drawn(&s.model).iter().all(|p| out(p) > -1e-6));
    assert!(drawn_px_rows(&s.model, id) > 3);
    let (again, _) = Model::read(&s.model.to_json().unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.elements, s.model.elements, "saved with its arcs and revision");
    for a in [0.0, -1.0] {
        assert!(s.execute("detail_line", &json!({"start": [0, 0], "end": [1000, 0], "cloud": a})).is_err(), "{a}");
    }
}

/// How many pixel rows the lines of `id` reach in a plan of the lowest level.
fn drawn_px_rows(m: &Model, id: Id) -> usize {
    let mut rows: Vec<i64> = drawn(m, id).iter().map(|p| p.1.round() as i64).collect();
    rows.sort_unstable();
    rows.dedup();
    rows.len()
}

#[test]
fn a_filled_regions_boundary_lines_each_take_a_line_style_or_none() {
    let mut s = Session::new();
    let r = run(
        &mut s,
        "filled_region",
        json!({"sketch": [
            {"start": [0, 0], "end": [2000, 0], "style": "Wide Lines"},
            {"start": [2000, 0], "end": [2000, 2000], "invisible": true},
            {"start": [2000, 2000], "end": [0, 2000]},
            {"start": [0, 2000], "end": [0, 0]},
        ], "line_style": "Thin Lines"}),
    );
    let id = r["id"].as_u64().unwrap_or_default();
    // Its lines' pens: one Wide, two Thin, and none for the invisible one.
    let level = s.model.levels().first().map(|(l, _)| *l).unwrap_or_default();
    let d = crate::render::draw(&s.model, level, View { angle: 0.0, scale: 0.1, cx: 1000.0, cy: 1000.0, width: 800, height: 800 });
    let pens: Vec<u8> = (d.prims.iter().zip(&d.owners).zip(&d.pens))
        .filter(|((p, o), _)| **o == Some(id) && matches!(p, Prim::Line { .. }))
        .filter_map(|(_, pen)| pen.map(|p| p.0))
        .collect();
    let wide = s.model.line_styles.get("Wide Lines").map(|st| st.pen.0).unwrap_or_default();
    assert_eq!(pens.iter().filter(|p| **p == wide).count(), 1, "{pens:?}");
    assert_eq!(pens.len(), 3, "the invisible one isn't drawn: {pens:?}");
    // A rename follows into the line that names it, and a file holds it by GUID.
    run(&mut s, "line_style", json!({"name": "Wide Lines", "rename": "Heavy"}));
    let file = s.model.to_json().unwrap_or_default();
    assert!(!file.contains("\"style\":\"Heavy\""), "by GUID");
    let (back, _) = Model::read(&file).unwrap_or_else(|e| panic!("{e}"));
    let Some(Element::FilledRegion(fr)) = back.elements.get(id) else { panic!("region") };
    assert_eq!((fr.sketch[0].style.as_deref(), fr.sketch[1].invisible), (Some("Heavy"), true));
    let e = s.execute("filled_region", &json!({"sketch": [{"centre": [0, 0], "radius": 500, "style": "Nope"}]})).unwrap_err();
    assert!(e.contains("Nope"), "{e}");
}

#[test]
fn vertices_are_added_and_deleted_and_splines_converted_by_command() {
    let mut s = Session::new();
    let pl = line(&mut s, json!({"points": [[0, 0], [2000, 0], [2000, 2000]]}));
    run(&mut s, "vertex", json!({"id": pl, "at": [1000, 20]}));
    assert_eq!(curve(&s, pl).vertices().len(), 4);
    run(&mut s, "vertex", json!({"id": pl, "at": [2000, 0], "delete": true}));
    assert_eq!(curve(&s, pl).vertices(), vec![P2(0.0, 0.0), P2(1000.0, 0.0), P2(2000.0, 2000.0)]);
    let fit = line(&mut s, json!({"fit": [[0, 0], [1000, 800], [2500, -300], [4000, 500]]}));
    let before = curve(&s, fit);
    let r = run(&mut s, "convert_spline", json!({"id": fit}));
    assert_eq!(r["shape"], json!("spline"));
    let after = curve(&s, fit);
    assert!(before.points().iter().all(|p| after.nearest(*p).1 < 1e-3), "the same curve");
    let circle = line(&mut s, json!({"centre": [0, 0], "radius": 500}));
    for (cmd, p, says) in [
        ("vertex", json!({"id": circle, "at": [500, 0]}), "only polylines and splines"),
        ("convert_spline", json!({"id": circle}), "not a spline"),
        ("vertex", json!({"id": pl, "at": [0, 0], "delete": true}), ""),
    ] {
        let e = s.execute(cmd, &p);
        if !says.is_empty() {
            assert!(e.unwrap_err().contains(says));
        }
    }
}

#[test]
fn linework_draws_one_edge_of_a_wall_in_a_style_of_the_views_own_or_hides_it() {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].as_u64().unwrap_or_default();
    let level = s.model.levels().first().map(|(l, _)| *l).unwrap_or_default();
    let view = View { angle: 0.0, scale: 0.1, cx: 2000.0, cy: 0.0, width: 800, height: 400 };
    // The wall's lines through the middle of its length, at each height on screen, with their pens.
    let crossing = |m: &Model| {
        let d = crate::render::draw(m, level, view);
        let x = view.px(P2(2000.0, 0.0)).0;
        let mut ys: Vec<(i64, Option<crate::pen::Pen>)> = (d.prims.iter().zip(&d.owners).zip(&d.pens))
            .filter(|((_, o), _)| **o == Some(w))
            .flat_map(|((p, _), pen)| match p {
                Prim::Line { pts, closed, .. } => {
                    let mut segs: Vec<((f32, f32), (f32, f32))> = pts.windows(2).map(|q| (q[0], q[1])).collect();
                    if *closed {
                        segs.extend(pts.last().copied().zip(pts.first().copied()));
                    }
                    segs.into_iter()
                        .filter(|(a, b)| (a.1 - b.1).abs() < 0.5 && a.0.min(b.0) < x && a.0.max(b.0) > x)
                        .map(|(a, _)| (a.1.round() as i64, *pen))
                        .collect::<Vec<_>>()
                }
                _ => Vec::new(),
            })
            .collect();
        ys.sort();
        ys
    };
    let before = crossing(&s.model);
    assert_eq!(before.len(), 2, "its two faces: {before:?}");
    let (top, bottom) = (before[0], before[1]);
    // Its north face, picked at x 1000, in Wide Lines in this view only.
    let r = run(&mut s, "linework", json!({"view": level, "id": w, "at": [1000, 150], "style": "Wide Lines"}));
    assert!(r["from"][1].as_f64().is_some_and(|y| y > 0.0), "{r}");
    let wide = s.model.line_styles["Wide Lines"].pen;
    let now = crossing(&s.model);
    assert!(now.contains(&(top.0, Some(wide))) && now.contains(&bottom), "{now:?}");
    assert!(s.execute("line_style", &json!({"name": "Wide Lines", "delete": true})).is_err(), "a view's linework uses it");
    // Invisible: that face isn't drawn; picked again, though unseen, it can be put back.
    run(&mut s, "linework", json!({"view": level, "id": w, "at": [1000, 150], "invisible": true}));
    assert_eq!(crossing(&s.model), [bottom]);
    let (again, _) = Model::read(&s.model.to_json().unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(crossing(&again), [bottom], "saved with the view");
    run(&mut s, "linework", json!({"view": level, "id": w, "at": [1000, 150], "remove": true}));
    assert_eq!(crossing(&s.model), before);
    assert!(s.execute("linework", &json!({"view": level, "id": w, "at": [1000, 3000], "invisible": true})).is_err(), "no edge there");
    // Deleted with its element.
    run(&mut s, "linework", json!({"view": level, "id": w, "at": [1000, 150], "invisible": true}));
    run(&mut s, "delete", json!({"ids": [w]}));
    assert!(crate::graphics::graphics_of(&s.model, level).is_none_or(|g| g.linework.is_empty()));
}

#[test]
fn a_detail_group_draws_its_members_wherever_it_is_placed_and_turned_and_comes_apart_again() {
    let mut s = Session::new();
    let a = line(&mut s, json!({"start": [0, 0], "end": [1000, 0], "style": "Wide Lines"}));
    let b = line(&mut s, json!({"start": [0, 0], "end": [0, 500]}));
    let lines = |s: &Session| s.model.elements.values().filter(|e| matches!(e, Element::DetailLine(_))).count();
    // Grouped: the lines stay, the group's members, its origin the middle of them.
    let r = run(&mut s, "create_group", json!({"ids": [a, b], "name": "Angle"}));
    let g = r["id"].as_u64().unwrap_or_default();
    assert_eq!((lines(&s), field(&s, g, "type"), field(&s, g, "at")), (2, json!("Angle"), json!([500.0, 250.0])));
    // What a group draws is its members': each line its own, picked as the group's.
    let drawn = |m: &Model, g: Id| -> Vec<(f32, f32)> { crate::groups::members(m, g).into_iter().flat_map(|id| drawn(m, id)).collect() };
    let near = |pts: &[(f32, f32)], at: (f32, f32)| pts.iter().any(|p| (p.0 - at.0).abs() < 1.5 && (p.1 - at.1).abs() < 1.5);
    let view = View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 800, height: 800 };
    assert!(near(&drawn(&s.model, g), view.px(P2(1000.0, 0.0))), "drawn where its lines were");
    // Another, turned a quarter, picks as itself.
    let g2 = run(&mut s, "detail_group", json!({"type": "Angle", "at": [2000, 0], "angle": 90}))["id"].as_u64().unwrap_or_default();
    // Its long line, from the middle (-500, -250) to (500, -250), turned: (250, -500) to (250, 500) about (2000, 0).
    let pts = drawn(&s.model, g2);
    assert!(near(&pts, view.px(P2(2250.0, -500.0))) && near(&pts, view.px(P2(2250.0, 500.0))), "{pts:?}");
    run(&mut s, "move", json!({"ids": [g2], "by": [1000, 0]}));
    assert_eq!(field(&s, g2, "at"), json!([3000.0, 0.0]));
    // A type is placed while one is: kept; Ungroup gives the lines back, where they're drawn, in their style.
    assert!(s.execute("group_type", &json!({"name": "Angle", "delete": true})).is_err(), "it's placed");
    let back = run(&mut s, "ungroup", json!({"id": g2}))["ids"].clone();
    let back: Vec<Id> = back.as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    assert_eq!(back.len(), 2);
    assert_eq!(lines(&s), 4, "the first group's two and these");
    let long = curve(&s, back[0]);
    assert!(long.points().iter().all(|p| (p.0 - 3250.0).abs() < 1e-6), "{long:?}");
    assert_eq!(field(&s, back[0], "style"), json!("Wide Lines"));
    assert!(s.model.elements.get(g2).is_none());
    // Saved and read back; renamed, its instance follows.
    let (again, _) = Model::read(&s.model.to_json().unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(drawn(&again, g), drawn(&s.model, g));
    run(&mut s, "group_type", json!({"name": "Angle", "rename": "Corner"}));
    assert_eq!(field(&s, g, "type"), json!("Corner"));
    // What a group can't hold: a wall.
    let w = run(&mut s, "wall", json!({"points": [[0, 3000], [5000, 3000]]}))["ids"][0].as_u64().unwrap_or_default();
    let c = line(&mut s, json!({"start": [0, 0], "end": [1000, 0]}));
    assert!(s.execute("create_group", &json!({"ids": [w, c]})).is_err());
    // A group nests no further, and a name is given when none is.
    let named = run(&mut s, "create_group", json!({"ids": [c]}));
    assert_eq!(named["name"], json!("Group 1"));
    run(&mut s, "delete", json!({"ids": [g]}));
    run(&mut s, "group_type", json!({"name": "Corner", "delete": true}));
}

#[test]
fn a_repeating_detail_places_a_group_along_its_line_every_spacing() {
    let mut s = Session::new();
    let tick = line(&mut s, json!({"start": [0, 0], "end": [0, 100]}));
    let g = run(&mut s, "create_group", json!({"ids": [tick], "name": "Tick"}))["id"].as_u64().unwrap_or_default();
    run(&mut s, "delete", json!({"ids": [g]}));
    let r = run(&mut s, "repeating_detail", json!({"type": "Tick", "start": [0, 0], "end": [1000, 0], "spacing": 250}));
    assert_eq!(r["count"], json!(5));
    let id = r["id"].as_u64().unwrap_or_default();
    let view = View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 800, height: 800 };
    let pts = drawn(&s.model, id);
    for x in [0.0, 250.0, 500.0, 750.0, 1000.0] {
        let (a, b) = (view.px(P2(x, -50.0)), view.px(P2(x, 50.0)));
        assert!(pts.contains(&a) && pts.contains(&b), "a tick at {x}: {pts:?} {:?}", s.model.detail_groups.get("Tick"));
    }
    // Along a line north, each turned to it.
    run(&mut s, "rotate", json!({"ids": [id], "about": [0, 0], "angle": 90}));
    assert!(drawn(&s.model, id).contains(&view.px(P2(50.0, 1000.0))));
    // Too close, too many, or of no group: refused.
    assert!(s.execute("repeating_detail", &json!({"type": "Tick", "start": [0, 0], "end": [1000, 0], "spacing": 0.5})).is_err());
    assert!(s.execute("repeating_detail", &json!({"type": "Tick", "start": [0, 0], "end": [100000, 0], "spacing": 1})).is_err());
    assert!(s.execute("repeating_detail", &json!({"type": "None", "start": [0, 0], "end": [1000, 0], "spacing": 100})).is_err());
    assert!(s.execute("group_type", &json!({"name": "Tick", "delete": true})).is_err(), "a repeating detail is of it");
}
