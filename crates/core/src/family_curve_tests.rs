//! Ellipses and splines as the lines of a form's sketch: solids made of them, how they follow the planes they are held to as a
//! type flexes, and what is refused (`family/sketch.rs`, `family/constraints.rs`).

use std::collections::BTreeMap;
use std::f64::consts::PI;

use serde_json::{Value, json};

use crate::curves::Curve;
use crate::engine::Session;
use crate::family::constraints::{self, Edit};
use crate::family::sketch::{FormCurve, stretched};
use crate::family::{Expr, Family, Spot, Val};
use crate::geom::P2;
use crate::ids::Guid;
use crate::model::Model;

const LEFT: &str = "11111111-1111-4111-8111-000000000001";
const RIGHT: &str = "11111111-1111-4111-8111-000000000002";
const FRONT: &str = "11111111-1111-4111-8111-000000000003";
const BACK: &str = "11111111-1111-4111-8111-000000000004";
const FORM: &str = "33333333-3333-4333-8333-000000000001";
const SILL: &str = "33333333-3333-4333-8333-000000000002";
const EAST: &str = "33333333-3333-4333-8333-000000000003";
const HEAD: &str = "33333333-3333-4333-8333-000000000004";
const WEST: &str = "33333333-3333-4333-8333-000000000005";

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn g(s: &str) -> Guid {
    serde_json::from_value(json!(s)).unwrap()
}

fn lock(a: &str, line: &str, point: Option<&str>) -> Value {
    let mut r = json!({"form": FORM, "line": line});
    if let Some(p) = point {
        r["point"] = json!(p);
    }
    json!({"view": "plan", "refs": [{"plane": a}, r], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 0}], "alignment": true})
}

/// Left and Right labelled Width, equal about the centre; Front and Back labelled Depth, equal too; a form of `sketch`, drawn
/// 1000 by 600, 50 thick, held by `locks`.
fn held(sketch: Value, locks: &[Value]) -> Value {
    let plane =
        |guid: &str, name: &str, a: [f64; 3], b: [f64; 3]| json!({"guid": guid, "name": name, "start": a, "end": b, "up": [0, 0, 1]});
    let centre = |n: &str| json!({"plane": n});
    let mut dims = vec![
        json!({"view": "plan", "refs": [{"plane": LEFT}, {"plane": RIGHT}], "at": [0, -800, 0], "label": "Width"}),
        json!({"view": "plan", "refs": [{"plane": LEFT}, centre(&crate::family::CENTER_LEFT_RIGHT.to_string()), {"plane": RIGHT}], "at": [0, -900, 0], "equal": true}),
        json!({"view": "plan", "refs": [{"plane": FRONT}, {"plane": BACK}], "at": [800, 0, 0], "label": "Depth"}),
        json!({"view": "plan", "refs": [{"plane": FRONT}, centre(&crate::family::CENTER_FRONT_BACK.to_string()), {"plane": BACK}], "at": [900, 0, 0], "equal": true}),
    ];
    dims.extend(locks.iter().cloned());
    json!({
        "name": "Held",
        "parameters": [{"name": "Width", "kind": "length", "value": 1000}, {"name": "Depth", "kind": "length", "value": 600}],
        "types": {"As drawn": {}, "Wide": {"Width": 1600}, "Deep": {"Depth": 900}, "Both": {"Width": 700, "Depth": 500}},
        "ref_planes": [
            plane(LEFT, "Left", [-500.0, -1000.0, 0.0], [-500.0, 1000.0, 0.0]),
            plane(RIGHT, "Right", [500.0, -1000.0, 0.0], [500.0, 1000.0, 0.0]),
            plane(FRONT, "Front", [-1000.0, -300.0, 0.0], [1000.0, -300.0, 0.0]),
            plane(BACK, "Back", [-1000.0, 300.0, 0.0], [1000.0, 300.0, 0.0])
        ],
        "forms": [{"guid": FORM, "sketch": sketch, "from": 0, "to": 50}],
        "dimensions": dims
    })
}

fn made(p: Value) -> Family {
    let mut s = Session::new();
    let name = p["name"].as_str().unwrap().to_string();
    run(&mut s, "family", p);
    s.model.families[&name].clone()
}

fn values(f: &Family, t: &str) -> BTreeMap<String, Val> {
    f.values(t, &BTreeMap::new()).unwrap()
}

/// The box and the volume of type `t`'s solids (a mesh's, by the divergence theorem).
fn built(f: &Family, t: &str) -> ([f64; 3], [f64; 3], f64) {
    let pieces = f.pieces(&values(f, t)).unwrap();
    let tris: Vec<[[f64; 3]; 3]> = pieces.iter().flat_map(|p| p.tris.iter().copied()).collect();
    let pick = |k: usize, up: bool| {
        let v = tris.iter().flatten().map(|p| p[k]);
        if up { v.fold(f64::MIN, f64::max) } else { v.fold(f64::MAX, f64::min) }
    };
    let volume: f64 = tris
        .iter()
        .map(|[a, b, c]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]))
        .sum::<f64>()
        / 6.0;
    (std::array::from_fn(|k| pick(k, false)), std::array::from_fn(|k| pick(k, true)), volume.abs())
}

fn near(a: f64, b: f64, within: f64) {
    assert!((a - b).abs() <= within, "{a} is not {b}");
}

fn oval() -> Value {
    json!([{"guid": HEAD, "centre": [0, 0], "radii": [500, 300]}])
}

/// Two jambs and a sill from y -300, half an ellipse of radii 500 and 200 over them springing at y 100: its crown on Back.
fn arch() -> Value {
    json!([
        {"guid": SILL, "start": [-500, -300], "end": [500, -300]},
        {"guid": EAST, "start": [500, -300], "end": [500, 100]},
        {"guid": HEAD, "centre": [0, 100], "radii": [500, 200], "span": [0, 180]},
        {"guid": WEST, "start": [-500, 100], "end": [-500, -300]}
    ])
}

fn arch_locks() -> Vec<Value> {
    vec![lock(LEFT, WEST, None), lock(RIGHT, EAST, None), lock(FRONT, SILL, None)]
}

#[test]
fn an_oval_held_at_the_ends_of_its_axes_fills_its_planes_in_every_type() {
    let locks = [(RIGHT, "q0"), (BACK, "q90"), (LEFT, "q180"), (FRONT, "q270")].map(|(p, q)| lock(p, HEAD, Some(q)));
    let f = made(held(oval(), &locks));
    for (t, w, d) in [("As drawn", 1000.0, 600.0), ("Wide", 1600.0, 600.0), ("Deep", 1000.0, 900.0), ("Both", 700.0, 500.0)] {
        let (lo, hi, v) = built(&f, t);
        near(hi[0] - lo[0], w, 1e-6);
        near(hi[1] - lo[1], d, 1e-6);
        near(lo[0], -w / 2.0, 1e-6);
        let exact = PI * w * d / 4.0 * 50.0;
        assert!(v < exact && v > exact * 0.985, "{t}: {v} of {exact}");
    }
}

#[test]
fn an_oval_held_on_one_side_moves_and_keeps_its_size() {
    let f = made(held(oval(), &[lock(RIGHT, HEAD, Some("q0"))]));
    let (lo, hi, _) = built(&f, "Wide");
    near(hi[0], 800.0, 1e-6);
    near(lo[0], -200.0, 1e-6);
    near(hi[1] - lo[1], 600.0, 1e-6);
}

#[test]
fn an_elliptical_arch_widens_with_its_jambs_and_keeps_its_rise() {
    let f = made(held(arch(), &arch_locks()));
    for (t, w, d) in [("As drawn", 1000.0, 600.0), ("Wide", 1600.0, 600.0), ("Both", 700.0, 500.0)] {
        let (lo, hi, v) = built(&f, t);
        near(hi[0] - lo[0], w, 1e-6);
        // The sill goes with Front; the springing and the rise stay as drawn.
        near(hi[1], 300.0, 1e-6);
        let exact = (w * (100.0 + d / 2.0) + PI * w / 2.0 * 200.0 / 2.0) * 50.0;
        assert!(v < exact && v > exact * 0.99, "{t}: {v} of {exact}");
    }
}

#[test]
fn an_arch_held_by_its_crown_rises_with_it() {
    let mut locks = arch_locks();
    locks.push(lock(BACK, HEAD, Some("q90")));
    let f = made(held(arch(), &locks));
    let (lo, hi, _) = built(&f, "Deep");
    near(hi[1], 450.0, 1e-6);
    near(lo[1], -450.0, 1e-6);
    near(hi[0] - lo[0], 1000.0, 1e-6);
    // By its crown alone, its springing not held.
    let f = made(held(arch(), &[lock(BACK, HEAD, Some("q90"))]));
    let (lo, hi, _) = built(&f, "Deep");
    near(hi[1], 450.0, 1e-6);
    near(lo[1], -300.0, 1e-6);
}

#[test]
fn half_an_ellipse_goes_with_one_springing_point_or_its_centre() {
    // One springing point held to Back 200 over it: the other comes up level, and the jambs with them.
    let held_by = |point: &str, plane: &str, off: f64, t: &str| {
        let mut l = lock(plane, HEAD, Some(point));
        l["locked"][0]["length"] = json!(off);
        l["alignment"] = json!(false);
        let f = made(held(arch(), &[l]));
        built(&f, t)
    };
    let (lo, hi, _) = held_by("start", BACK, 200.0, "Deep");
    near(hi[1], 450.0, 1e-6);
    near(lo[1], -300.0, 1e-6);
    near(hi[0] - lo[0], 1000.0, 1e-6);
    // Its centre: carried whole, its size kept.
    let (lo, hi, _) = held_by("centre", BACK, 200.0, "Deep");
    near(hi[1], 450.0, 1e-6);
    near(hi[0] - lo[0], 1000.0, 1e-6);
}

#[test]
fn an_arch_whose_ends_can_t_stay_level_is_refused_and_says_so() {
    let mut s = Session::new();
    let e = s.execute("family", &held(arch(), &[lock(BACK, HEAD, Some("start")), lock(FRONT, HEAD, Some("end"))])).unwrap_err().to_string();
    assert!(e.contains("level"), "{e}");
    assert!(s.model.families.get("Held").is_none());
}

/// A bracket: a straight back on Left, a straight top on Back, and a scroll from the top's end down to the back's foot.
fn bracket(scroll: Value) -> Value {
    let mut scroll = scroll;
    scroll["guid"] = json!(HEAD);
    json!([
        {"guid": SILL, "start": [500, 300], "end": [-500, 300]},
        {"guid": WEST, "start": [-500, 300], "end": [-500, -300]},
        scroll
    ])
}

#[test]
fn a_scrolled_brackets_spline_stretches_with_its_ends() {
    let through = json!({"fit": [[-500, -300], [-200, -180], [-100, 50], [150, 60], [500, 300]]});
    let control = json!({"control": [[-500, -300], [-100, -300], [-300, 100], [300, 0], [500, 300]]});
    for scroll in [through, control] {
        let locks = [lock(LEFT, WEST, None), lock(RIGHT, SILL, Some("start")), lock(BACK, SILL, None), lock(FRONT, WEST, Some("end"))];
        let f = made(held(bracket(scroll), &locks));
        let (_, _, drawn) = built(&f, "As drawn");
        let (lo, hi, wide) = built(&f, "Wide");
        near(hi[0] - lo[0], 1600.0, 1e-6);
        near(hi[1] - lo[1], 600.0, 1e-6);
        // Stretched along x alone, the area with it (its chords are cut anew).
        near(wide / drawn, 1.6, 0.01);
        let (_, _, both) = built(&f, "Both");
        near(both / drawn, 0.7 * 500.0 / 600.0, 0.01);
    }
}

#[test]
fn a_drag_of_a_plane_writes_the_curve_it_takes_along() {
    let f = made(held(arch(), &arch_locks()));
    let v = values(&f, "As drawn");
    // Width let go: a labelled dimension's plane drags the label.
    let mut free = f.clone();
    free.dimensions.drain(0..4);
    let edits = free.drag_plane(&v, g(RIGHT), 700.0).unwrap();
    // Left stays where it is: the arch widens, it isn't carried.
    assert!(!edits.iter().any(|e| matches!(e, Edit::Plane(p, at) if *p == g(LEFT) && (at + 500.0).abs() > 1e-6)), "{edits:?}");
    let curve = edits.iter().find_map(|e| if let Edit::Curve(0, 2, c) = e { Some(c.clone()) } else { None }).unwrap();
    let Curve::Ellipse { centre, radii, .. } = &curve else { panic!("{curve:?}") };
    assert!(centre.dist(P2(100.0, 100.0)) < 1e-6 && (radii[0] - 600.0).abs() < 1e-6 && (radii[1] - 200.0).abs() < 1e-6, "{curve:?}");
    let mut line = free.forms[0].sketch[2].clone();
    line.follow(&curve, &mut |e| if let Expr::Number(x) = e { Ok(*x) } else { Err("a formula".into()) }).unwrap();
    assert!(matches!(&line.curve, FormCurve::Ellipse { radii: [Expr::Number(r), _], .. } if (*r - 600.0).abs() < 1e-6));
    assert_eq!(line.guid, g(HEAD));
}

#[test]
fn formulas_drive_an_ellipse_with_no_constraint() {
    let p = json!({
        "name": "Oval", "parameters": [{"name": "Width", "kind": "length", "value": 800}, {"name": "Tilt", "kind": "angle", "value": 90}],
        "types": {"A": {}, "B": {"Width": 400, "Tilt": 0}},
        "forms": [{"sketch": [{"centre": ["Width / 4", 0], "radii": ["Width / 2", 100], "angle": "Tilt"}], "from": 0, "to": 10}]
    });
    let f = made(p);
    let (lo, hi, _) = built(&f, "A");
    near(hi[0] - lo[0], 200.0, 1e-6);
    near(hi[1] - lo[1], 800.0, 1e-6);
    let (lo, hi, _) = built(&f, "B");
    near(hi[0] - lo[0], 400.0, 1e-6);
    near((hi[0] + lo[0]) / 2.0, 100.0, 1e-6);
}

#[test]
fn every_kind_of_form_takes_them() {
    let ring = json!([{"centre": [0, 0], "radii": [500, 300]}]);
    let c = [[-10, -10], [10, -10], [10, 10], [-10, 10]];
    let small: Vec<Value> = (0..4).map(|k| json!({"start": c[k], "end": c[(k + 1) % 4]})).collect();
    let made = |form: Value| made(json!({"name": "K", "types": {"T": {}}, "forms": [form]}));
    // A sweep round a whole ellipse, and along a spline.
    let round = made(json!({"sketch": ring, "sweep": {"profile": small}}));
    let (lo, hi, v) = built(&round, "T");
    near(hi[0] - lo[0], 1020.0, 3.0);
    // Ramanujan's length of the ellipse, by the profile's area.
    let (a, b) = (500.0f64, 300.0f64);
    let around = PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt());
    near(v / (around * 400.0), 1.0, 0.01);
    let along = made(json!({"sketch": [{"fit": [[0, 0], [300, 100], [600, -100], [900, 0]]}], "sweep": {"profile": small}}));
    assert!(built(&along, "T").2 > 900.0 * 400.0);
    // A blend from a square to an oval, and an oval turned about an axis (a ring: Pappus).
    made(json!({"sketch": [{"start": [-300, -300], "end": [300, -300]}, {"start": [300, -300], "end": [300, 300]},
        {"start": [300, 300], "end": [-300, 300]}, {"start": [-300, 300], "end": [-300, -300]}], "top": ring, "from": 0, "to": 400}));
    let turned = made(json!({"sketch": [{"centre": [500, 0], "radii": [100, 50]}, {"start": [0, -100], "end": [0, 100], "axis": true}],
        "from": 0, "to": 360}));
    near(built(&turned, "T").2 / (2.0 * PI * 500.0 * PI * 100.0 * 50.0), 1.0, 0.02);
    // A void cut through a block.
    let f = self::made(json!({"name": "Hole", "types": {"T": {}}, "forms": [
        {"profile": [[-600, -400], [600, -400], [600, 400], [-600, 400]], "from": 0, "to": 50},
        {"sketch": ring, "from": -10, "to": 60, "void": true}]}));
    near(built(&f, "T").2 / ((1200.0 * 800.0 - PI * 500.0 * 300.0) * 50.0), 1.0, 0.02);
}

#[test]
fn chords_turn_no_more_than_an_arcs_and_a_finer_view_takes_more() {
    let turns = |c: &Curve| {
        let p = crate::family::fineness::chorded(c);
        let ways: Vec<P2> = p.windows(2).map(|w| w[1] - w[0]).collect();
        (p.len(), ways.windows(2).map(|w| w[0].cross(w[1]).atan2(w[0].dot(w[1])).to_degrees().abs()).fold(0.0, f64::max))
    };
    let circle = Curve::Ellipse { centre: P2(0.0, 0.0), radii: [100.0, 100.0], angle: 0.0, span: None };
    assert_eq!(turns(&circle).0, 33, "as a circle's");
    let flat = Curve::Ellipse { centre: P2(0.0, 0.0), radii: [1000.0, 50.0], angle: 20.0, span: None };
    let scroll = Curve::Fit { points: vec![P2(0.0, 0.0), P2(100.0, 200.0), P2(150.0, -50.0), P2(400.0, 0.0)], tangents: [None, None] };
    for c in [&flat, &scroll] {
        let (n, most) = turns(c);
        assert!(most < 16.0 && n < 200, "{n} chords, {most} at most");
    }
    // A cusp, points on points and a spline of the most points end, and in a number that can be drawn.
    let many: Vec<P2> = (0..256).map(|k| P2(f64::from(k % 2) * 100.0, f64::from(k % 3) * 100.0)).collect();
    for c in [
        Curve::Spline { control: vec![P2(0.0, 0.0), P2(100.0, 100.0), P2(0.0, 100.0), P2(100.0, 0.0)], knots: None },
        Curve::Spline { control: vec![P2(0.0, 0.0), P2(100.0, 0.0), P2(-50.0, 0.0), P2(100.0, 1.0)], knots: None },
        Curve::Spline { control: many, knots: None },
        Curve::Ellipse { centre: P2(0.0, 0.0), radii: [1e6, 0.5], angle: 0.0, span: None },
    ] {
        assert!(turns(&c).0 <= 2049);
    }
}

#[test]
fn stretched_curves_go_where_their_ends_do() {
    let quarter = Curve::Ellipse { centre: P2(0.0, 0.0), radii: [400.0, 300.0], angle: 30.0, span: Some([0.0, 90.0]) };
    let to = [quarter.start() + P2(50.0, 10.0), quarter.end() + P2(-20.0, 70.0)];
    let now = stretched(&quarter, to).unwrap();
    assert!(now.start().dist(to[0]) < 1e-6 && now.end().dist(to[1]) < 1e-6, "{now:?}");
    // A scroll whose ends are nearly level: they part by their height, it keeps its own along the line between them.
    let wave = Curve::Fit { points: vec![P2(0.0, 0.0), P2(100.0, 200.0), P2(300.0, 1.0)], tangents: [Some(P2(0.0, 1.0)), None] };
    let to = [P2(0.0, 0.0), P2(300.0, 40.0)];
    let now = stretched(&wave, to).unwrap();
    assert!(now.end().dist(to[1]) < 1e-9 && now.vertices()[1].1 < 230.0, "{now:?}");
    // Both ends moved alike: carried whole. An end moved past the other: refused.
    let now = stretched(&wave, [P2(10.0, 5.0), P2(310.0, 6.0)]).unwrap();
    assert!(now.vertices()[1].dist(P2(110.0, 205.0)) < 1e-9);
    let line = Curve::Spline { control: vec![P2(0.0, 0.0), P2(10.0, 50.0), P2(100.0, 100.0)], knots: None };
    assert!(stretched(&line, [P2(0.0, 0.0), P2(-50.0, 100.0)]).is_none());
}

#[test]
fn they_survive_a_save_a_mirror_and_an_undo_and_keep_their_guids() {
    let mut s = Session::new();
    run(&mut s, "family", held(arch(), &arch_locks()));
    let was = s.model.families["Held"].clone();
    let text = serde_json::to_string(&s.model).unwrap();
    let back: Model = serde_json::from_str(&text).unwrap();
    assert_eq!(serde_json::to_value(&back.families["Held"]).unwrap(), serde_json::to_value(&was).unwrap());
    assert_eq!(was.forms[0].sketch[2].guid, g(HEAD));
    run(&mut s, "family", held(oval(), &[]));
    run(&mut s, "undo", json!({}));
    assert_eq!(serde_json::to_value(&s.model.families["Held"]).unwrap(), serde_json::to_value(&was).unwrap());
    // Mirrored across x: the same arch upside down, its line running the other way round.
    let mut line = was.forms[0].sketch[2].clone();
    line.map_points(|[x, y]| [x.clone(), y.negated()], true);
    let num = &mut |e: &Expr| if let Expr::Number(x) = e { Ok(*x) } else { Err("a formula".to_string()) };
    let c = line.curve(num).unwrap().curve;
    let (t0, t1) = c.domain();
    assert!(c.at((t0 + t1) / 2.0).dist(P2(0.0, -300.0)) < 1e-6 && c.start().dist(P2(500.0, -100.0)) < 1e-6, "{c:?}");
}

#[test]
fn what_is_no_curve_is_refused_and_says_why() {
    let mut s = Session::new();
    let many: Vec<[f64; 2]> = (0..300).map(|k| [f64::from(k), 0.0]).collect();
    for (line, said) in [
        (json!({"centre": [0, 0], "radii": [0, 100]}), "radii"),
        (json!({"centre": [0, 0], "radii": [100, 100], "span": [0, 360]}), "span"),
        (json!({"centre": [0, 0], "radii": [100, 100], "radius": 5}), "takes"),
        (json!({"centre": [0, 0], "radii": [100, 100], "turn": 5}), "takes"),
        (json!({"control": [[0, 0]]}), "point"),
        (json!({"control": many}), "at most"),
        (json!({"control": [[0, 0], [1, 1], [2, 0]], "knots": [0, 1]}), "knot"),
        (json!({"fit": [[0, 0], [1e12, 0], [5, 5]]}), "T"),
        (json!({"fit": [[0, 0], [100, 0]], "axis": true}), "axis"),
        (json!({"centre": [0, 0], "radii": [100, 100], "angle": 1e9}), "degrees"),
    ] {
        let e = s
            .execute("family", &json!({"name": "Bad", "types": {"T": {}}, "forms": [{"sketch": [line.clone()], "from": 0, "to": 10}]}))
            .unwrap_err()
            .to_string();
        assert!(e.contains(said), "{line}: {e}");
    }
    // An end of the ellipse where there is none, and what only an ellipse has.
    for (sketch, line, point, said) in
        [(oval(), HEAD, "start", "no start"), (arch(), HEAD, "q270", "drawn"), (arch(), EAST, "q0", "only an ellipse")]
    {
        let e = s.execute("family", &held(sketch, &[lock(RIGHT, line, Some(point))])).unwrap_err().to_string();
        assert!(e.contains(said), "{point}: {e}");
    }
}

#[test]
fn a_straight_side_beside_an_ellipse_drags_and_the_ellipse_follows() {
    let f = made(held(arch(), &[]));
    let num = &mut |e: &Expr| if let Expr::Number(x) = e { Ok(*x) } else { Err("a formula".to_string()) };
    let lines = &f.forms[0].sketch;
    let handles = crate::family::handles::edge_handles(lines, num);
    assert_eq!(handles.iter().map(|h| h.line).collect::<Vec<_>>(), [0, 1, 2, 3]);
    let new = crate::family::handles::offset_edge(lines, 1, handles[1].out, 200.0, num).unwrap();
    let c = new[2].curve(num).unwrap().curve;
    assert!(matches!(c, Curve::Ellipse { centre, radii, .. } if centre.dist(P2(100.0, 100.0)) < 1e-6 && (radii[0] - 600.0).abs() < 1e-6));
}

#[test]
fn an_arch_an_oval_and_a_spline_have_handles_of_their_own() {
    use crate::family::handles::{Refused, edge_handles, offset_edge};
    let num = &mut |e: &Expr| if let Expr::Number(x) = e { Ok(*x) } else { Err("a formula".to_string()) };
    let curve = |l: &crate::family::sketch::FormLine| {
        l.curve(&mut |e: &Expr| if let Expr::Number(x) = e { Ok(*x) } else { Err(String::new()) }).unwrap().curve
    };
    // An arch: one handle at its crown, which goes up while its springing points and the jambs stay.
    let lines = &made(held(arch(), &[])).forms[0].sketch;
    let head: Vec<_> = edge_handles(lines, num).into_iter().filter(|h| h.line == 2).collect();
    assert_eq!(head.len(), 1);
    assert!(head[0].at.dist(P2(0.0, 300.0)) < 1e-6 && head[0].out.dist(P2(0.0, 1.0)) < 1e-9 && head[0].round, "{head:?}");
    let new = offset_edge(lines, head[0].side(), head[0].out, 50.0, num).unwrap();
    assert!(matches!(curve(&new[2]), Curve::Ellipse { centre, radii: [500.0, 250.0], .. } if centre == P2(0.0, 100.0)), "{:?}", new[2]);
    assert_eq!((&new[0], &new[1], &new[3]), (&lines[0], &lines[1], &lines[3]));
    assert_eq!(offset_edge(lines, head[0].side(), head[0].out, -200.0, num), Err(Refused::Invalid), "no rise left");
    // A flatter one, less than half its ellipse: its ends stay, the centre and the radius give.
    let mut low = arch();
    low[2] = json!({"centre": [0, -100], "radii": [500.0 / (30f64).to_radians().cos(), 400], "span": [30, 150], "guid": HEAD});
    let lines = &made(held(low, &[])).forms[0].sketch;
    let h = edge_handles(lines, num).into_iter().find(|h| h.line == 2).unwrap();
    let (was, now) = (curve(&lines[2]), curve(&offset_edge(lines, h.side(), h.out, 40.0, num).unwrap()[2]));
    assert!(was.start().dist(now.start()) < 1e-6 && was.end().dist(now.end()) < 1e-6, "{now:?}");
    near(now.at(90.0).1, 340.0, 1e-6);
    // An oval: the four ends of its axes, each pointing out, its centre staying.
    let lines = &made(held(oval(), &[])).forms[0].sketch;
    let hs = edge_handles(lines, num);
    assert_eq!(hs.iter().map(|h| h.spot).collect::<Vec<_>>(), [Some(0), Some(1), Some(2), Some(3)]);
    assert!(hs.iter().all(|h| h.out.dist(h.at.unit()) < 1e-9), "{hs:?}");
    let new = offset_edge(lines, hs[2].side(), hs[2].out, 25.0, num).unwrap();
    assert!(matches!(curve(&new[0]), Curve::Ellipse { centre, radii, .. } if centre == P2(0.0, 0.0) && radii[0] == 525.0));
    // A spline: each point between its ends, square to the curve.
    let top = json!([
        {"start": [-500, -300], "end": [500, -300]},
        {"start": [500, -300], "end": [500, 100]},
        {"fit": [[500, 100], [200, 250], [-200, 250], [-500, 100]], "guid": HEAD},
        {"start": [-500, 100], "end": [-500, -300]}
    ]);
    let lines = &made(held(top, &[])).forms[0].sketch;
    let hs: Vec<_> = edge_handles(lines, num).into_iter().filter(|h| h.line == 2).collect();
    assert_eq!(hs.iter().map(|h| (h.spot, h.at)).collect::<Vec<_>>(), [(Some(1), P2(200.0, 250.0)), (Some(2), P2(-200.0, 250.0))]);
    assert!(hs.iter().all(|h| h.out.1 > 0.9), "out of the solid: {hs:?}");
    let new = offset_edge(lines, hs[0].side(), hs[0].out, 60.0, num).unwrap();
    let c = curve(&new[2]);
    assert!(c.vertices()[1].dist(P2(200.0, 250.0) + hs[0].out * 60.0) < 1e-6, "{c:?}");
    assert_eq!((c.vertices()[0], c.vertices()[2], c.vertices()[3]), (P2(500.0, 100.0), P2(-200.0, 250.0), P2(-500.0, 100.0)));
}

#[test]
fn a_dimension_holds_the_quarter_of_an_ellipse_it_measures_to_and_leaves_the_others() {
    let mut locks = arch_locks();
    locks.push(lock(BACK, HEAD, Some("q90")));
    let f = made(held(arch(), &locks));
    let head = f.forms[0].sketch.iter().find(|l| l.guid == g(HEAD)).unwrap();
    assert_eq!(f.side_held(g(FORM), head, Some(1)), Some(crate::family::handles::Held::Locked), "its crown is locked to Back");
    let f = made(held(arch(), &[lock(RIGHT, HEAD, Some("start"))]));
    let head = f.forms[0].sketch.iter().find(|l| l.guid == g(HEAD)).unwrap();
    assert_eq!(f.side_held(g(FORM), head, Some(1)), None);
}

#[test]
fn a_symbolic_line_is_an_ellipse_or_a_spline_and_follows_its_formulas() {
    use crate::family::Mark;
    let symbols = json!([
        {"curve": {"centre": [0, 0], "radii": ["Width / 2", 100], "span": [0, 180]}},
        {"curve": {"fit": [[-200, 0], [0, 80], ["Width / 4", 0]]}},
        {"curve": {"control": [[0, 0], [50, 90], [100, 0]]}}
    ]);
    let mut p = held(arch(), &[]);
    p["symbols"] = symbols.clone();
    let f = made(p);
    // As written, and drawn through points on the curve, turning a few degrees at a time.
    assert_eq!(
        serde_json::to_value(&f.symbols[0]).unwrap()["curve"],
        json!({"centre": [0.0, 0.0], "radii": ["Width / 2", 100.0], "span": [0.0, 180.0]})
    );
    let v = f.values("Wide", &BTreeMap::new()).unwrap();
    let marks = f.marks(&v).unwrap();
    let ends: Vec<(P2, P2)> = marks
        .iter()
        .map(|m| match m {
            Mark::Line { pts, .. } => (pts[0], *pts.last().unwrap()),
            m => panic!("{m:?}"),
        })
        .collect();
    assert!(ends[0].0.dist(P2(800.0, 0.0)) < 1e-6 && ends[0].1.dist(P2(-800.0, 0.0)) < 1e-6, "{ends:?}");
    assert_eq!((ends[1], ends[2]), ((P2(-200.0, 0.0), P2(400.0, 0.0)), (P2(0.0, 0.0), P2(100.0, 0.0))));
    let Mark::Line { pts, .. } = &marks[0] else { panic!() };
    assert!(pts.len() > 40 && pts.iter().all(|p| ((p.0 / 800.0).powi(2) + (p.1 / 100.0).powi(2) - 1.0).abs() < 1e-9));
    // An annotation family's the same.
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Mark", "category": "annotation", "types": {"T": {}}, "symbols": [{"curve": {"centre": [0, 0], "radii": [6, 3]}}]}),
    );
    let paper = crate::family::annotation::marks(&s.model.families["Mark"], &BTreeMap::new()).unwrap();
    let crate::family::annotation::PaperMark::Line { pts, .. } = &paper[0] else { panic!("{paper:?}") };
    assert!(pts.len() > 60 && pts.iter().all(|p| ((p.0 / 6.0).powi(2) + (p.1 / 3.0).powi(2) - 1.0).abs() < 1e-9));
    // Renaming the parameter renames it there; what isn't one curve is refused, saying why.
    run(
        &mut s,
        "family",
        json!({"name": "R", "types": {"T": {}}, "parameters": [{"name": "W", "kind": "length", "value": 10}], "symbols": [{"curve": {"centre": [0, 0], "radii": ["W", 3]}}]}),
    );
    run(&mut s, "family", json!({"name": "R", "parameter": {"name": "W", "rename": "Wide"}}));
    assert_eq!(serde_json::to_value(&s.model.families["R"].symbols[0]).unwrap()["curve"]["radii"], json!(["Wide", 3.0]));
    for (symbol, said) in [
        (json!({"curve": {"start": [0, 0], "end": [1, 0]}}), "an ellipse or a spline"),
        (json!({"curve": {"centre": [0, 0], "radii": [5, 0]}}), "radii"),
        (json!({"curve": {"centre": [0, 0], "radii": [5, 5]}, "line": [[0, 0], [1, 1]]}), "one of them"),
        (json!({"curve": {"centre": [0, 0], "radii": ["Nope", 5]}}), "Nope"),
        (json!({"curve": {"control": [[0, 0]]}}), "two"),
    ] {
        let e = s.execute("family", &json!({"name": "Bad", "types": {"T": {}}, "symbols": [symbol]})).unwrap_err().to_string();
        assert!(e.contains(said) && e.lines().all(|l| l.matches("symbol 1").count() < 2), "{symbol}: {e}");
    }
}

#[test]
fn a_symbolic_curve_drags_by_its_handles() {
    let mut f = made({
        let mut p = held(arch(), &[]);
        p["symbols"] = json!([{"curve": {"centre": [0, 0], "radii": ["Width / 2", 100], "span": [0, 180]}}]);
        p
    });
    let v = f.values("As drawn", &BTreeMap::new()).unwrap();
    let mut num = |e: &Expr| match e {
        Expr::Number(x) => Ok(*x),
        Expr::Formula(_) => Ok(500.0),
    };
    let c = f.symbols[0].curve.as_mut().unwrap();
    assert!(c.drag(P2(0.0, 100.0), P2(0.0, 160.0), &mut num));
    let Expr::Number(r) = c.exprs()[3] else { panic!("{c:?}") };
    near(*r, 160.0, 1e-9);
    assert!(c.drag(P2(500.0, 0.0), P2(600.0, 0.0), &mut num));
    assert!(matches!(c.exprs()[2], Expr::Formula(f) if f.contains("Width / 2")), "{c:?}");
    let _ = v;
}

#[test]
fn the_points_a_dimension_measures_to_are_listed() {
    let half = Curve::Ellipse { centre: P2(0.0, 0.0), radii: [100.0, 50.0], angle: 0.0, span: Some([0.0, 180.0]) };
    let spots: Vec<Spot> = constraints::spots(&half).into_iter().map(|(s, _)| s).collect();
    assert_eq!(spots, [Spot::Start, Spot::End, Spot::Q90, Spot::Centre]);
}

#[test]
fn solving_a_type_lists_them_by_their_own_numbers() {
    let mut s = Session::new();
    run(&mut s, "family", held(arch(), &arch_locks()));
    let out = run(&mut s, "family", json!({"name": "Held", "solve": "Wide"}));
    let sketch = out["forms"][0]["sketch"].as_array().unwrap_or_else(|| panic!("{out}")).clone();
    let head = sketch.iter().find(|l| l["guid"] == HEAD).unwrap();
    near(head["radii"][0].as_f64().unwrap(), 800.0, 1e-6);
    near(head["radii"][1].as_f64().unwrap(), 200.0, 1e-6);
    assert_eq!(head["span"], json!([0.0, 180.0]));
}

#[test]
fn a_profile_familys_outline_takes_them_and_runs_along_a_wall() {
    let mut s = Session::new();
    // A crown of a flat back and a spline face, and a rail that's an oval.
    let face = json!([{"start": [0, 0], "end": [20, 0]}, {"fit": [[20, 0], [35, 40], [60, 60], [80, 100]]},
        {"start": [80, 100], "end": [0, 100]}, {"start": [0, 100], "end": [0, 0]}]);
    run(&mut s, "family", json!({"name": "Crown", "category": "profile", "types": {"A": {}}, "profile": face}));
    run(
        &mut s,
        "family",
        json!({"name": "Rail", "category": "profile", "types": {"A": {}}, "profile": [{"centre": [30, 0], "radii": [30, 20]}]}),
    );
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}));
    let id = wall["ids"][0].as_u64().or_else(|| wall["id"].as_u64()).unwrap_or_else(|| panic!("{wall}"));
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Crown", "type": "A", "height": 2000}));
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Rail", "type": "A", "height": 900}));
}

#[test]
fn a_painted_side_of_a_curve_is_one_face_and_ifc_writes_its_solid() {
    use crate::family::FormFace;
    let mut p = held(oval(), &[lock(LEFT, HEAD, Some("q180")), lock(RIGHT, HEAD, Some("q0"))]);
    p["forms"][0]["paint"] = json!([{"face": {"side": HEAD}, "material": "Steel"}]);
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Steel", "color": [180, 140, 80]}));
    run(&mut s, "family", p);
    let f = s.model.families["Held"].clone();
    for t in ["As drawn", "Wide"] {
        let pieces = f.pieces(&values(&f, t)).unwrap();
        let side = FormFace::side(g(HEAD));
        let painted = pieces.iter().flat_map(|p| p.faces.iter().map(move |k| (p, *k as usize)));
        let sides: Vec<&str> =
            painted.filter(|(p, k)| p.keys[*k] == side).map(|(p, k)| p.paint.get(k).map_or("", String::as_str)).collect();
        assert!(sides.len() > 30 && sides.iter().all(|m| *m == "Steel"), "{t}: {sides:?}");
    }
    run(&mut s, "component", json!({"family": "Held", "type": "Wide", "at": [1000, 2000]}));
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.contains("'Held:Wide'") && ifc.contains("IFCTRIANGULATEDFACESET("), "the component and its solid are written");
}

#[test]
fn curves_the_size_of_a_moulding_build_and_so_do_low_arches() {
    let area = |sketch: Value| {
        let f = made(json!({"name": "K", "types": {"T": {}}, "forms": [{"sketch": sketch, "from": 0, "to": 50}]}));
        built(&f, "T").2 / 50.0
    };
    // Whole ovals, alone and as holes; a circle beside them, and a small arc, as main refused them.
    let plate = area(json!([{"centre": [0, 0], "radii": [50, 40]}]));
    for [a, b] in [[1.5, 1.5], [6.0, 3.0], [10.0, 2.5]] {
        near(area(json!([{"centre": [0, 0], "radii": [a, b]}])) / (PI * a * b), 1.0, 0.02);
        let holed = area(json!([{"centre": [0, 0], "radii": [50, 40]}, {"centre": [3, 2], "radii": [a, b]}]));
        near((plate - holed) / (PI * a * b), 1.0, 0.15);
    }
    near(area(json!([{"centre": [0, 0], "radii": [50, 40]}, {"centre": [3, 2], "radius": 3}])) / (PI * 1991.0), 1.0, 0.01);
    let eased = |x: f64, y: f64, curve: Value| json!([{"start": [0, 0], "end": [x, 0]}, curve, {"start": [0, y], "end": [0, 0]}]);
    for [x, y] in [[19.0, 10.0], [19.0, 19.0], [6.0, 3.0]] {
        let got = area(eased(x, y, json!({"centre": [0, 0], "radii": [x, y], "span": [0, 90]})));
        near(got / (PI * x * y / 4.0), 1.0, 0.03);
    }
    near(area(eased(3.0, 3.0, json!({"start": [3, 0], "end": [0, 3], "turn": 90}))) / (PI * 9.0 / 4.0), 1.0, 0.03);
    // An ogee 20 across, both ways of drawing it.
    for ogee in [json!({"control": [[20, 0], [20, 10], [0, 10], [0, 20]]}), json!({"fit": [[20, 0], [15, 8], [5, 12], [0, 20]]})] {
        let shelf =
            json!([{"start": [-5, 0], "end": [20, 0]}, ogee, {"start": [0, 20], "end": [-5, 20]}, {"start": [-5, 20], "end": [-5, 0]}]);
        near(area(shelf), 300.0, 5.0);
    }
    // Low arches.
    for rise in [60.0, 20.0] {
        let got = area(json!([{"start": [-500, 0], "end": [500, 0]}, {"centre": [0, 0], "radii": [500, rise], "span": [0, 180]}]));
        near(got / (PI * 500.0 * rise / 2.0), 1.0, 0.01);
    }
    // As many points as a spline may have, round half an oval.
    let round: Vec<[f64; 2]> = (0..256).map(|k| f64::from(k) * PI / 255.0).map(|t| [500.0 * t.cos(), 300.0 * t.sin()]).collect();
    let got = area(json!([{"start": [-500, 0], "end": [500, 0]}, {"fit": round}]));
    near(got / (PI * 500.0 * 300.0 / 2.0), 1.0, 0.01);
}

#[test]
fn small_curves_keep_their_ends_and_their_painted_face_in_every_view() {
    use crate::family::{Fineness, FormFace};
    let f = made(json!({"name": "K", "types": {"T": {}}, "forms": [{"guid": FORM, "from": 0, "to": 5, "sketch": [
        {"start": [0, 0], "end": [19, 0]}, {"guid": HEAD, "centre": [0, 0], "radii": [19, 10], "span": [0, 90]},
        {"start": [0, 10], "end": [0, 0]}]}]}));
    for scale in [0.01, 1.0, 50.0] {
        let pieces = Fineness::for_view(scale).scoped(|| f.pieces(&values(&f, "T")).unwrap());
        let on: Vec<[f64; 3]> = pieces
            .iter()
            .flat_map(|p| p.tris.iter().zip(&p.faces).filter(|(_, k)| p.keys[**k as usize] == FormFace::side(g(HEAD))))
            .flat_map(|(t, _)| *t)
            .collect();
        assert!(on.len() > 30, "{scale}: {}", on.len());
        for end in [[19.0, 0.0], [0.0, 10.0]] {
            assert!(on.iter().any(|p| (p[0] - end[0]).hypot(p[1] - end[1]) < 1e-9), "{scale}: {end:?}");
        }
        // Each point near the ellipse.
        assert!(on.iter().all(|p| ((p[0] / 19.0).hypot(p[1] / 10.0) - 1.0).abs() < 0.02), "{scale}");
    }
}

#[test]
fn a_familys_curves_turn_mirror_and_grow_with_their_group() {
    use crate::family::{SnapShape, Symbol, groups};
    let values = BTreeMap::from([("Width".to_string(), Val::Number(80.0))]);
    let of = |j: &str| serde_json::from_str::<Symbol>(j).unwrap();
    let ellipse = r#"{"centre": [10, 0], "radii": ["Width / 2", 20], "angle": 30, "span": [0, 90]}"#;
    let spline = r#"{"fit": [[0, 0], [30, 20], [60, 0]], "start_tangent": [0, 1]}"#;
    let region = format!(r#"{{"fill": {{"sketch": [{{"start": [0, 0], "end": [50, 0]}}, {ellipse}, {spline}]}}}}"#);
    let ellipse = format!(r#"{{"curve": {ellipse}}}"#);
    let spline = format!(r#"{{"curve": {spline}}}"#);
    let read = |e: &Expr| crate::family::worth(e, &values);
    let curves = |y: &Symbol| -> Vec<Curve> {
        let mut out: Vec<Curve> = y.curve.iter().map(|c| c.curve(&mut |e| read(e)).unwrap()).collect();
        out.extend(y.fill.iter().flat_map(|f| f.lines(&mut |e| read(e)).unwrap()).map(|l| l.curve));
        out
    };
    // Mirrored across x, turned a quarter and made twice as large: each point of each curve where the map takes it.
    let to = |p: P2| P2(p.1 * 2.0 + 5.0, p.0 * 2.0 - 7.0);
    for j in [&ellipse, &spline, &region] {
        let y = of(j);
        let made = groups::transformed(&y, &to, 0.0, 2.0, &values);
        for (a, b) in curves(&y).iter().zip(curves(&made)) {
            let ((a0, a1), (b0, b1)) = (a.domain(), b.domain());
            for k in 0..=8 {
                let (p, q) = (a.at(a0 + (a1 - a0) * f64::from(k) / 8.0), b.at(b0 + (b1 - b0) * f64::from(k) / 8.0));
                assert!(to(p).dist(q) < 1e-6, "{j}: {p:?} goes to {:?}, not {q:?}", to(p));
            }
        }
    }
    // The plan snaps to it as itself, an array's copies where they stand.
    let c = curves(&of(&ellipse)).remove(0);
    let r = crate::array::Rigid { about: P2(0.0, 0.0), rise: 0.0, turn: 90.0, by: P2(3.0, 4.0) };
    let SnapShape::Curve(m) = SnapShape::Curve(c.clone()).moved(|p| r.map(p)) else { panic!() };
    assert!(m.at(m.domain().0).dist(r.map(c.at(c.domain().0))) < 1e-6);
}

#[test]
fn a_sweeps_path_may_run_along_an_ellipse_or_a_spline_drawn_on_a_plane_of_its_own() {
    let square = json!([{"start": [-10, 0], "end": [10, 0]}, {"start": [10, 0], "end": [10, 20]}, {"start": [10, 20], "end": [-10, 20]}, {"start": [-10, 20], "end": [-10, 0]}]);
    let volume = |leg: Value| -> f64 {
        let f = made(json!({"name": "K", "types": {"T": {}}, "parameters": [{"name": "Rise", "kind": "length", "value": 300}],
            "forms": [{"guid": FORM, "sweep": {"path": [leg], "profile": square}}]}));
        // What a file keeps of the leg is what was given.
        let kept = serde_json::to_value(&f).unwrap();
        let back: Family = serde_json::from_value(kept.clone()).unwrap();
        assert_eq!(serde_json::to_value(&back).unwrap(), kept);
        let pieces = f.pieces(&values(&f, "T")).unwrap();
        pieces.iter().flat_map(|p| &p.tris).map(|[a, b, c]| crate::view3d::dot(*a, crate::view3d::cross(*b, *c)) / 6.0).sum()
    };
    let upright = json!({"plane": crate::family::CENTER_FRONT_BACK.to_string()});
    // Half an oval over an opening, a formula its rise; its length by Ramanujan's rule, halved.
    let (a, b): (f64, f64) = (500.0, 300.0);
    let long = PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt()) / 2.0;
    let got = volume(json!({"on": upright, "centre": [0, 0], "radii": [500, "Rise"], "span": [0, 180]})).abs();
    assert!((got / (400.0 * long) - 1.0).abs() < 0.05, "{got} for a path {long} long");
    // A whole one closes on itself.
    let got = volume(json!({"on": upright, "centre": [0, 0], "radii": [500, 300]})).abs();
    assert!((got / (800.0 * long) - 1.0).abs() < 0.05, "{got}");
    // A spline.
    let got = volume(json!({"on": upright, "fit": [[0, 0], [300, 100], [600, 0]]})).abs();
    assert!(got > 400.0 * 620.0 && got < 400.0 * 700.0, "{got}");
    // A leg is one thing.
    for leg in [json!({"on": upright, "centre": [0, 0], "radii": [5, 3], "radius": 4}), json!({"centre": [0, 0], "radii": [5, 3]})] {
        let e = Session::new()
            .execute("family", &json!({"name": "Bad", "types": {"T": {}}, "forms": [{"sweep": {"path": [leg], "profile": square}}]}))
            .unwrap_err()
            .to_string();
        assert!(e.contains("path's leg"), "{e}");
    }
}

#[test]
fn a_sweeps_ends_stand_square_to_the_curve_its_path_ends_on() {
    let square = json!([{"start": [-50, -50], "end": [50, -50]}, {"start": [50, -50], "end": [50, 50]}, {"start": [50, 50], "end": [-50, 50]}, {"start": [-50, 50], "end": [-50, -50]}]);
    // A quarter of an oval leaves each axis square to it; a fitted spline the way it was told; a spline towards its next point.
    for (line, corners) in [
        (json!({"centre": [0, 0], "radii": [2000, 1000], "span": [0, 90]}), [[1950.0, 0.0], [2050.0, 0.0], [0.0, 950.0], [0.0, 1050.0]]),
        (
            json!({"fit": [[0, 0], [1000, 800], [3000, 1000]], "start_tangent": [0, 1], "end_tangent": [1, 0]}),
            [[-50.0, 0.0], [50.0, 0.0], [3000.0, 950.0], [3000.0, 1050.0]],
        ),
        (
            json!({"control": [[0, 0], [0, 1000], [1000, 2000], [3000, 2000]]}),
            [[-50.0, 0.0], [50.0, 0.0], [3000.0, 1950.0], [3000.0, 2050.0]],
        ),
    ] {
        let f = made(json!({"name": "K", "types": {"T": {}}, "forms": [{"guid": FORM, "sketch": [line], "sweep": {"profile": square}}]}));
        let tris: Vec<_> = f.pieces(&values(&f, "T")).unwrap().into_iter().flat_map(|p| p.tris).collect();
        for [x, y] in corners {
            let off = tris.iter().flatten().map(|q| (q[0] - x).hypot(q[1] - y)).fold(f64::MAX, f64::min);
            assert!(off < 0.01, "{line}: its end is not square at ({x}, {y}), {off} off");
        }
    }
}

#[test]
fn a_symbolic_curve_may_be_drawn_on_an_upright_plane_for_elevations() {
    let f = made(json!({"name": "K", "category": "generic", "types": {"T": {}}, "symbols": [
        {"line": [[0, 0], [10, 0]]},
        {"curve": {"centre": [0, 1000], "radii": [500, 200], "span": [0, 180]}, "host": {"plane": crate::family::CENTER_FRONT_BACK.to_string()}, "seen_from": "front"}]}));
    let v = values(&f, "T");
    let lines = f.facing_lines(&v).unwrap();
    assert!(lines.len() > 20, "{}", lines.len());
    for p in lines.iter().flat_map(|l| l.ends) {
        assert!(p[1].abs() < 1e-9 && ((p[0] / 500.0).hypot((p[2] - 1000.0) / 200.0) - 1.0).abs() < 1e-9, "{p:?}");
    }
    assert_eq!(f.marks(&v).unwrap().len(), 1, "the plan has the line alone");
}

#[test]
fn a_profiles_curves_turn_symbolic_and_back() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Bead", "category": "profile", "parameters": [{"name": "W", "kind": "length", "value": 50}], "types": {"T": {}},
            "profile": [{"start": [0, 0], "end": ["W", 0]}, {"centre": [0, 0], "radii": ["W", 30], "span": [0, 90]}, {"start": [0, 30], "end": [0, 0]}]}),
    );
    let all = |s: &Session| -> Vec<String> {
        let f = &s.model.families["Bead"];
        f.profile.iter().map(|l| l.guid.to_string()).chain(f.symbols.iter().map(|y| y.guid.to_string())).collect()
    };
    let lines = all(&s);
    run(&mut s, "convert_lines", json!({"family": "Bead", "lines": lines}));
    let kept = json!({"centre": [0.0, 0.0], "radii": ["W", 30.0], "span": [0.0, 90.0]});
    assert_eq!(serde_json::to_value(&s.model.families["Bead"].symbols[1]).unwrap()["curve"], kept);
    let lines = all(&s);
    run(&mut s, "convert_lines", json!({"family": "Bead", "lines": lines}));
    let f = &s.model.families["Bead"];
    assert!(f.symbols.is_empty() && matches!(f.profile[1].curve, FormCurve::Ellipse { .. }), "{:?}", f.profile);
}
