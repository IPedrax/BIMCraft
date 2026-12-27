//! Arc, circle and revolve sampling at different plan scales, including cache reuse and budget limits.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::{Family, Fineness, Piece, Val};
use crate::geom::P2;
use crate::render::{self, Prim, View};

fn session(forms: Vec<Value>) -> Session {
    let mut s = Session::new();
    s.execute(
        "family",
        &json!({"name": "Round", "category": "generic", "parameters": [{"name": "R", "value": 600, "instance": true}],
                "types": {"T": {}}, "forms": forms}),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    s
}

fn family(forms: Vec<Value>) -> (Family, BTreeMap<String, Val>) {
    let s = session(forms);
    let f = s.model.families["Round"].clone();
    let values = f.values("T", &BTreeMap::new()).unwrap_or_else(|e| panic!("{e}"));
    (f, values)
}

/// A disc, an arched slab (two arcs and two lines) and a turned knob: every way a family chords a curve.
fn curved() -> Vec<Value> {
    vec![
        json!({"sketch": [{"centre": [0, 0], "radius": "R"}], "from": 0, "to": 100}),
        json!({"sketch": [
            {"start": [1000, 0], "end": [3000, 0], "turn": 180},
            {"start": [3000, 0], "end": [2800, 0]},
            {"start": [2800, 0], "end": [1200, 0], "turn": -180},
            {"start": [1200, 0], "end": [1000, 0]}], "from": 0, "to": 200}),
        json!({"sketch": [
            {"start": [0, 0], "end": [300, 0]}, {"start": [300, 0], "end": [300, 400]},
            {"start": [300, 400], "end": [0, 400]}, {"start": [0, 400], "end": [0, 0]},
            {"start": [0, 0], "end": [0, 100], "axis": true}],
            "host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, "from": 0, "to": 360}),
    ]
}

fn tris(p: &[Piece]) -> usize {
    p.iter().map(|x| x.tris.len()).sum()
}

fn volume(p: &[Piece]) -> f64 {
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    p.iter().flat_map(|x| x.tris.iter()).map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum()
}

#[test]
fn the_default_and_a_coarse_view_build_bit_for_bit_as_before() {
    let (f, v) = family(curved());
    let before = f.pieces(&v).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(f.pieces_fine(&v, Fineness::DEFAULT).unwrap_or_else(|e| panic!("{e}")), before);
    // Far out, the default's 32 chords a turn are already finer than a pixel: nothing changes.
    for scale in [0.001, 0.01, 0.05] {
        assert_eq!(f.pieces_fine(&v, Fineness::for_view(scale)).unwrap_or_else(|e| panic!("{e}")), before, "at {scale} px/mm");
    }
}

#[test]
fn a_finer_view_draws_more_chords_nearer_the_curve() {
    let (f, v) = family(curved());
    let exact = std::f64::consts::PI * 600.0 * 600.0 * 100.0
        + std::f64::consts::PI / 2.0 * (1000.0 * 1000.0 - 800.0 * 800.0) * 200.0
        + std::f64::consts::PI * 300.0 * 300.0 * 400.0;
    let default = (volume(&f.pieces(&v).unwrap_or_else(|e| panic!("{e}"))) - exact).abs();
    let mut last = (0, f64::INFINITY);
    for scale in [0.05, 0.5, 2.0, 8.0] {
        let p = f.pieces_fine(&v, Fineness::for_view(scale)).unwrap_or_else(|e| panic!("{e}"));
        let (n, off) = (tris(&p), (volume(&p) - exact).abs());
        assert!(n >= last.0 && off <= last.1, "at {scale} px/mm: {n} triangles {off} off, after {last:?}");
        last = (n, off);
    }
    // Within 1/16 mm of each curve (some 200 chords a turn for the disc, against 32), the volume is some 40 times nearer.
    assert!(last.1 < default / 30.0 && last.1 < exact * 2e-4, "{last:?}, the default {default} off");
    // Each band builds the same every time: what a cache keys on.
    assert_eq!(f.pieces_fine(&v, Fineness::for_view(1.5)), f.pieces_fine(&v, Fineness::for_view(1.9)));
}

#[test]
fn however_near_a_view_comes_a_chord_count_is_capped() {
    let (f, v) = family(vec![json!({"sketch": [{"centre": [0, 0], "radius": 1e6}], "from": 0, "to": 100})]);
    let p = f.pieces_fine(&v, Fineness::for_view(1e9)).unwrap_or_else(|e| panic!("{e}"));
    let ring = p.iter().map(|x| x.outline.len()).max().unwrap_or(0);
    assert!((32..=Fineness::MOST).contains(&ring), "{ring}");
    for hostile in [f64::NAN, f64::INFINITY, -1.0, 0.0] {
        assert_eq!(Fineness::for_view(hostile), Fineness::DEFAULT);
    }
}

/// A 20 m round column 3 m tall, in plan: the drawn edges' midpoints within a pixel of its circle, over the part of it in
/// view, fitted and at 50 times that.
#[test]
fn a_twenty_metre_arc_in_plan_is_within_a_pixel_fitted_and_at_fifty_times() {
    let r = 20_000.0;
    let mut s = session(vec![json!({"sketch": [{"centre": [0, 0], "radius": r}], "from": 0, "to": 3000})]);
    let c = s.execute("component", &json!({"family": "Round", "at": [0, 0]})).unwrap_or_else(|e| panic!("{e}"));
    let c = c["id"].as_u64().unwrap_or_else(|| panic!("{c}"));
    let fitted = 1000.0 / (2.2 * r);
    for (scale, cx) in [(fitted, 0.0), (fitted * 50.0, r)] {
        let view = View { angle: 0.0, scale, cx, cy: 0.0, width: 1000, height: 800 };
        let placed = render::draw(&s.model, 100000, view);
        let preview = render::sketch(&s.model, view, c, s.model.elements.get(c).unwrap());
        for d in [placed, preview] {
            let model = |(x, y): (f32, f32)| P2(cx + (f64::from(x) - 500.0) / scale, -(f64::from(y) - 400.0) / scale);
            let inside = |(x, y): (f32, f32)| (0.0..=1000.0).contains(&x) && (0.0..=800.0).contains(&y);
            let mut worst: f64 = 0.0;
            let mut seen = 0;
            for (p, _) in d.prims.iter().zip(&d.owners).filter(|(_, o)| o.is_some_and(|o| o == c)) {
                let rings: Vec<Vec<(f32, f32)>> = match p {
                    Prim::Fill { rings, .. } => rings.clone(),
                    Prim::Line { pts, .. } => vec![pts.clone()],
                    _ => continue,
                };
                for ring in rings {
                    for w in ring.windows(2).filter(|w| inside(w[0]) && inside(w[1])) {
                        let (a, b) = (model(w[0]), model(w[1]));
                        let mid = P2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                        worst = worst.max((r - mid.dist(P2(0.0, 0.0))).abs() * scale);
                        seen += 1;
                    }
                }
            }
            assert!(seen > 0, "nothing of it in view at {scale} px/mm");
            assert!(worst < 1.0, "a chord {worst} px off the circle at {scale} px/mm");
        }
    }
}

/// Two 20 m columns, one in view and one a kilometre off it: the plan's cache builds the first finer, the second as always.
#[test]
fn a_plan_builds_finer_only_what_it_may_show() {
    let mut s = session(vec![json!({"sketch": [{"centre": [0, 0], "radius": 20000}], "from": 0, "to": 3000})]);
    let near = s.execute("component", &json!({"family": "Round", "at": [0, 0]})).unwrap_or_else(|e| panic!("{e}"));
    let far = s.execute("component", &json!({"family": "Round", "at": [1e6, 0], "params": {"R": 601}})).unwrap_or_else(|e| panic!("{e}"));
    let component = |v: &Value| match s.model.elements.get(v["id"].as_u64().unwrap_or_else(|| panic!("{v}"))) {
        Some(crate::model::Element::Component(c)) => c.clone(),
        _ => panic!("{v}"),
    };
    let (near, far) = (component(&near), component(&far));
    let view = View { angle: 0.0, scale: 1.0, cx: 20_000.0, cy: 0.0, width: 1000, height: 800 };
    let mut cache = crate::component_geometry::Components::for_view(&s.model, &view);
    assert!(tris(&cache.pieces(&near)) > tris(&s.model.component_pieces(&near)), "in view: finer");
    assert_eq!(cache.pieces(&far), s.model.component_pieces(&far), "off it: as always");
    // Its heights, which say whether a plan shows it, are the default's.
    let mut plain = crate::component_geometry::Components::new(&s.model);
    assert_eq!(cache.heights(&near), plain.heights(&near));
}

/// A 20 m disc with two 6 m round voids: within the cutting's limits at the default, past them however little finer.
fn holed() -> Vec<Value> {
    let mut forms = vec![json!({"sketch": [{"centre": [0, 0], "radius": 20000}], "from": 0, "to": 3000})];
    for x in [-10000, 10000] {
        forms.push(json!({"sketch": [{"centre": [x, 0], "radius": 6000}], "from": 1000, "to": 4000, "void": true}));
    }
    forms
}

#[test]
fn a_build_too_fine_to_cut_falls_back_to_the_default() {
    let (f, v) = family(holed());
    let before = f.pieces(&v).unwrap_or_else(|e| panic!("{e}"));
    let fine = Fineness::for_view(8.0);
    assert!(fine.scoped(|| f.pieces(&v)).is_err(), "too much to cut that finely");
    assert_eq!(f.pieces_fine(&v, fine).unwrap_or_else(|e| panic!("{e}")), before, "built as always");
    assert_eq!(fine.scoped(|| f.pieces_fine(&v, fine)).unwrap_or_else(|e| panic!("{e}")), before, "fallback in a fine scope");
    // In a plan at 50 times, the component is drawn as always: never an error, never nothing.
    let mut s = session(holed());
    let c = s.execute("component", &json!({"family": "Round", "at": [0, 0]})).unwrap_or_else(|e| panic!("{e}"));
    let id = c["id"].as_u64().unwrap_or_else(|| panic!("{c}"));
    let Some(crate::model::Element::Component(c)) = s.model.elements.get(id) else { panic!("{c}") };
    let view = View { angle: 0.0, scale: 50.0 * 1000.0 / 44_000.0, cx: 20_000.0, cy: 0.0, width: 1000, height: 800 };
    let mut cache = crate::component_geometry::Components::for_view(&s.model, &view);
    assert_eq!(cache.pieces(c), s.model.component_pieces(c));
    assert!(render::draw(&s.model, 100000, view).owners.contains(&Some(id)), "drawn");
}

#[test]
fn a_refined_void_can_consume_a_form_the_default_build_leaves() {
    // This small extrusion sits beyond the middle of a default chord of the round void,
    // but far enough inside the circle to be completely cut by the refined void.
    let mut s = session(vec![
        json!({"profile": [[991.8,96.8],[993.8,96.8],[993.8,98.8],[991.8,98.8]], "to": 100}),
        json!({"circle": {"centre": [0, 0], "radius": 1000}, "from": -20, "to": 120, "void": true}),
    ]);
    let owner = s.execute("component", &json!({"family": "Round", "at": [0, 0]})).unwrap()["id"].as_u64().unwrap();
    let Some(crate::model::Element::Component(c)) = s.model.elements.get(owner) else { panic!("component") };
    assert!(!s.model.component_pieces(c).is_empty());
    let view = View { angle: 0.0, scale: 8.0, cx: 992.8, cy: 97.8, width: 80, height: 80 };
    let fine = Fineness::for_view(view.scale);
    assert!(fine.scoped(|| s.model.try_component_family_pieces(c)).unwrap().is_empty());
    let mut components = crate::component_geometry::Components::for_view(&s.model, &view);
    assert_eq!(components.fineness(c), fine);
    assert!(components.pieces(c).is_empty());
    assert!(!render::draw(&s.model, 100000, view).owners.contains(&Some(owner)));
}

/// Under a fineness, every curve a build chords is chorded at it: a nested family's, a void's and a revolve's.
#[test]
fn a_fineness_reaches_every_curve_a_build_chords() {
    let mut s = session(vec![json!({"profile": [[0, 0], [10, 0], [10, 10], [0, 10]], "to": 10})]);
    let disc = json!({"category": "generic", "types": {"T": {}},
        "forms": [{"sketch": [{"centre": [0, 0], "radius": 2000}], "from": 0, "to": 100}]});
    for (k, p) in [
        ("nest", json!({"definition": disc, "name": "Disc"})),
        ("nested_instance", json!({"family": "Disc", "type": "T", "at": [5000, 0]})),
    ] {
        s.execute("family", &json!({"name": "Round", k: p})).unwrap_or_else(|e| panic!("{e}"));
    }
    let f = s.model.families["Round"].clone();
    let v = f.values("T", &BTreeMap::new()).unwrap_or_else(|e| panic!("{e}"));
    let nested = |p: Vec<Piece>| p.into_iter().filter(|p| p.tris.len() > 12).map(|p| p.tris.len()).sum::<usize>();
    let (coarse, fine) = (nested(f.pieces(&v).unwrap()), nested(f.pieces_fine(&v, Fineness::for_view(2.0)).unwrap()));
    assert!(coarse > 0 && fine > 2 * coarse, "the nested disc: {coarse} triangles, then {fine}");
    // A round void through a disc: its hole too.
    let (f, v) = family(vec![
        json!({"sketch": [{"centre": [0, 0], "radius": 2000}], "from": 0, "to": 100}),
        json!({"sketch": [{"centre": [0, 0], "radius": 1000}], "from": -10, "to": 110, "void": true}),
    ]);
    let ring = |p: &[Piece]| p[0].tris.iter().flatten().filter(|q| ((q[0] * q[0] + q[1] * q[1]).sqrt() - 1000.0).abs() < 1.0).count();
    let (coarse, fine) = (ring(&f.pieces(&v).unwrap()), ring(&f.pieces_fine(&v, Fineness::for_view(2.0)).unwrap()));
    assert!(coarse > 0 && fine > 2 * coarse, "the hole: {coarse} corners on it, then {fine}");
    // And a revolve: the knob of `curved`, alone.
    let (f, v) = family(curved().split_off(2));
    assert!(tris(&f.pieces_fine(&v, Fineness::for_view(2.0)).unwrap()) > 2 * tris(&f.pieces(&v).unwrap()));
}

/// A zoomed plan drawn again with nothing changed builds nothing finer: what it built finely is kept across drawings, for as
/// long as the families are what they were. An edit of one component builds that one again; an edit of the family, all of it.
#[test]
fn a_zoomed_plan_drawn_again_builds_nothing_finer() {
    let mut s = session(vec![json!({"sketch": [{"centre": [0, 0], "radius": "R"}], "from": 0, "to": 3000})]);
    let ids: Vec<u64> = [0.0, 2000.0, 4000.0]
        .iter()
        .enumerate()
        .map(|(k, x)| {
            let v = s
                .execute("component", &json!({"family": "Round", "at": [x, 0], "params": {"R": 600 + 10 * k}}))
                .unwrap_or_else(|e| panic!("{e}"));
            v["id"].as_u64().unwrap_or_else(|| panic!("{v}"))
        })
        .collect();
    let view = View { angle: 0.0, scale: 0.4, cx: 2000.0, cy: 0.0, width: 2000, height: 800 };
    let built = |s: &Session| {
        let before = crate::component_geometry::fine_builds();
        render::draw(&s.model, 100000, view);
        crate::component_geometry::fine_builds() - before
    };
    assert_eq!(built(&s), 3, "the first drawing builds each finer");
    assert_eq!(built(&s), 0, "drawn again, none");
    s.execute("modify", &json!({"id": ids[1], "params": {"R": 650}})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(built(&s), 1, "the one changed");
    s.execute("family", &json!({"name": "Round", "forms": [{"sketch": [{"centre": [0, 0], "radius": "R"}], "from": 0, "to": 2000}]}))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(built(&s), 3, "the family changed: all of them");
    // A shape too fine to cut is remembered as such: drawn again, it isn't tried again.
    let mut s = session(holed());
    s.execute("component", &json!({"family": "Round", "at": [0, 0]})).unwrap_or_else(|e| panic!("{e}"));
    let view = View { angle: 0.0, scale: 2.0, cx: 20_000.0, cy: 0.0, width: 1000, height: 800 };
    let tried = |s: &Session| {
        let before = crate::component_geometry::fine_builds();
        render::draw(&s.model, 100000, view);
        crate::component_geometry::fine_builds() - before
    };
    assert_eq!((tried(&s), tried(&s)), (1, 0));
}

/// A model gone (closed, or a family editor's drag making a family a step at a time) leaves nothing kept: its
/// generation goes at the next keep, so dead shapes neither hold the budget nor push out a live model's. And the kept bytes are
/// counted as they go, never summed again under the lock.
#[test]
fn a_model_gone_keeps_nothing_and_the_bytes_kept_are_counted_as_they_go() {
    let view = View { angle: 0.0, scale: 0.4, cx: 0.0, cy: 0.0, width: 2000, height: 800 };
    let gone = {
        let mut s = session(vec![json!({"sketch": [{"centre": [0, 0], "radius": "R"}], "from": 0, "to": 3000})]);
        s.execute("component", &json!({"family": "Round", "at": [0, 0], "params": {"R": 611}})).unwrap_or_else(|e| panic!("{e}"));
        render::draw(&s.model, 100000, view);
        let id = s.model.families.identity();
        assert!(crate::component_geometry::keeps(&id), "drawn finer, kept");
        id
    };
    let mut s = session(vec![json!({"sketch": [{"centre": [0, 0], "radius": "R"}], "from": 0, "to": 3000})]);
    s.execute("component", &json!({"family": "Round", "at": [0, 0], "params": {"R": 612}})).unwrap_or_else(|e| panic!("{e}"));
    render::draw(&s.model, 100000, view);
    assert!(!crate::component_geometry::keeps(&gone), "the model gone, its shapes are");
    assert!(crate::component_geometry::keeps(&s.model.families.identity()));
    let (counted, summed) = crate::component_geometry::kept_bytes();
    assert_eq!(counted, summed, "the running total is what is kept");
}

/// A grid of family instances, with varying parameters to exercise distinct shape keys.
fn facade(n: usize) -> (Session, usize) {
    let line = |a: Value, b: Value| json!({"start": a, "end": b});
    let l = vec![
        line(json!([0, 0]), json!(["W", 0])),
        line(json!(["W", 0]), json!(["W", 150])),
        line(json!(["W", 150]), json!([150, 150])),
        line(json!([150, 150]), json!([150, "H"])),
        line(json!([150, "H"]), json!([0, "H"])),
        line(json!([0, "H"]), json!([0, 0])),
    ];
    let knob = vec![
        line(json!(["W / 2 - R", 0]), json!(["W / 2 - R / 2", 0])),
        line(json!(["W / 2 - R / 2", 0]), json!(["W / 2 - R / 2", 80])),
        line(json!(["W / 2 - R / 2", 80]), json!(["W / 2 - R", 80])),
        line(json!(["W / 2 - R", 80]), json!(["W / 2 - R", 0])),
        json!({"start": ["W / 2", 0], "end": ["W / 2", 100], "axis": true}),
    ];
    let square: Vec<Value> = [(-60, -60, 60, -60), (60, -60, 60, 60), (60, 60, -60, 60), (-60, 60, -60, -60)]
        .iter()
        .map(|(a, b, c, d)| line(json!([a, b]), json!([c, d])))
        .collect();
    let mut s = Session::new();
    s.execute(
        "family",
        &json!({"name": "Panel", "category": "generic",
            "parameters": [{"name": "W", "value": 1200, "instance": true}, {"name": "H", "value": 900, "instance": true},
                           {"name": "D", "value": 300, "instance": true}, {"name": "R", "value": 120, "instance": true}],
            "types": {"T": {}}, "forms": [
                {"sketch": l, "from": 0, "to": "D"},
                {"sketch": knob, "host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, "from": 0, "to": 360},
                {"sketch": square, "top": [{"centre": [0, 0], "radius": 30}], "from": "D", "to": "D + 200"},
                {"sketch": [{"centre": [75, "H / 2"], "radius": "R / 3"}], "from": -10, "to": "D + 10", "void": true}]}),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let t = std::time::Instant::now();
    let side = (n as f64).sqrt().ceil() as usize;
    // One placed by the command, the rest copies of it put straight in (the command checks the whole model each time).
    let first = s.execute("component", &json!({"family": "Panel", "at": [0, 0]})).unwrap_or_else(|e| panic!("{e}"));
    let Some(crate::model::Element::Component(first)) =
        s.model.elements.get(first["id"].as_u64().unwrap_or_else(|| panic!("{first}"))).cloned()
    else {
        panic!("{first}")
    };
    let model = std::sync::Arc::make_mut(&mut s.model);
    for i in 1..n {
        let k = i as f64;
        let mut c = first.clone();
        let params = [
            ("W", 1000.0 + (k % 97.0) * 3.1),
            ("H", 800.0 + (k % 89.0) * 2.3),
            ("D", 250.0 + (k % 13.0) * 7.0),
            ("R", 100.0 + (k % 11.0) * 4.0),
        ];
        c.params = params.iter().map(|(n, v)| (n.to_string(), json!(v))).collect();
        c.at = P2((i % side) as f64 * 1500.0, (i / side) as f64 * 1500.0);
        model.insert(crate::model::Element::Component(c));
    }
    eprintln!("Plan with {n} panels placed in {:.1} s", t.elapsed().as_secs_f64());
    (s, side)
}

/// Measures fine builds while repeating a zoomed plan and panning to another set of components.
#[test]
#[ignore]
fn zoomed_plan_bench() {
    let n = std::env::var("GEO_PANELS").ok().and_then(|v| v.parse().ok()).unwrap_or(10_000);
    let (s, side) = facade(n);
    // The wide view fits about 20 by 8 panels. The close view needs finer chords for the knob.
    let middle = (side / 2) as f64 * 1500.0;
    let view = |cx: f64| View { angle: 0.0, scale: 0.065, cx, cy: middle, width: 2000, height: 800 };
    let time = |what: &str, v: View| {
        let (before, t) = (crate::component_geometry::fine_builds(), std::time::Instant::now());
        let d = render::draw(&s.model, 100000, v);
        let built = crate::component_geometry::fine_builds() - before;
        eprintln!("Plan {what}: {:.2} s, {built} built finer, {} primitives", t.elapsed().as_secs_f64(), d.prims.len());
        built
    };
    eprintln!("Plan tolerance {:?}", Fineness::for_view(0.065));
    crate::component_geometry::without_fineness(|| time("the same view at the default tolerance", view(middle)));
    time("wide view", view(middle));
    time("drawn again", view(middle));
    time("panned half a screen", view(middle + 1000.0 / 0.065));
    let close = View { scale: 1.5, cy: 75.0, ..view(600.0) };
    assert!(time("close view", close) > 0, "the first close view refines the knob");
    assert_eq!(time("close view again", close), 0, "the repeated view reuses the fine geometry");
    time("close view panned half a screen", View { cx: close.cx + 1000.0 / close.scale, ..close });
}

/// The process's peak memory and what it holds now, from `/proc/self/status` (none where there is no such file).
fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| status.lines().find(|l| l.starts_with(name)).map_or(String::from("?"), |l| l[name.len()..].trim().to_string());
    format!("peak {}, now {}", field("VmHWM:"), field("VmRSS:"))
}

/// Measure elevation rendering on a facade with `GEO_PANELS` panels (default 10,000). Compare a fit view,
/// repeated zooms and pans, recording geometry builds and peak process memory.
/// `cargo test --release -p bimcraft-core section_fineness_bench -- --ignored --nocapture`.
#[test]
#[ignore]
fn section_fineness_bench() {
    let n: usize = std::env::var("GEO_PANELS").ok().and_then(|v| v.parse().ok()).unwrap_or(10_000);
    let cg = crate::component_geometry::builds;
    render::without_twins(|| {
        let (mut s, side) = facade(n);
        eprintln!("Elevation with {n} panels made: {}", memory());
        let width = side as f64 * 1500.0;
        let id = s
            .execute("section", &json!({"start": [-1000, -1000], "end": [width + 1000.0, -1000], "depth": 2000}))
            .unwrap_or_else(|e| panic!("{e}"))["id"]
            .as_u64()
            .unwrap_or_else(|| panic!("a section"));
        let t = std::time::Instant::now();
        let work = render::SectionWork::new_deferred(&s.model);
        eprintln!("Elevation, the model's work: {:.1} ms, {}", t.elapsed().as_secs_f64() * 1000.0, memory());
        let fit = render::section_fit_with(&s.model, &work, id, 2000, 800);
        let time = |what: &str, v: View| {
            let (before, t) = (cg(), std::time::Instant::now());
            let (picture, d) = render::section_picture_and_over_with(&s.model, &work, id, v, v, &[]);
            eprintln!(
                "Elevation, {what} ({:.3} px/mm): {:.1} ms, {} built, {} primitives{}, {}",
                v.scale,
                t.elapsed().as_secs_f64() * 1000.0,
                cg() - before,
                d.prims.len(),
                if picture.is_some() { "" } else { " (no picture)" },
                memory()
            );
        };
        time("fitted, first", fit);
        time("fitted, again", fit);
        // A panel or two in the middle of the front row, its knob's chords finer than the default's from 1 px a mm.
        let cx = 1000.0 + (side / 2) as f64 * 1500.0 + 600.0;
        let near = |scale: f64, cx: f64| View { angle: 0.0, scale, cx, cy: 250.0, width: 2000, height: 800 };
        time("zoomed in, first", near(1.5, cx));
        time("zoomed in, again", near(1.5, cx));
        time("zoomed in, panned half a screen", near(1.5, cx + 1000.0 / 1.5));
        time("zoomed in within the band", near(1.9, cx));
        time("zoomed into the next band", near(3.0, cx));
        time("zoomed into the next band, again", near(3.0, cx));
        let (bytes, _) = crate::component_geometry::kept_bytes();
        eprintln!("Elevation: kept {:.1} MB finer; {}", bytes as f64 / 1e6, memory());
    });
}

/// A finer build reaches past its default build's box by no more than
/// [`crate::family::fineness::STRAY`] of the box's diagonal ([`crate::family::fineness::finer_reach`]), at the finest a view
/// may ask for: an arc of one default chord (the most a default chord turns, a 32nd of a turn: the most a curve strays for the
/// box it makes), a ring curved two ways (an arc turned, its widest midway between the default's corners both ways), an arc
/// swept along an arc, and a blend between circles. And the premise: no default chord turns more than a 32nd of a turn,
/// whatever its curve turns.
#[test]
fn a_finer_build_reaches_past_the_default_box_by_no_more_than_its_stray() {
    use crate::family::fineness::{STRAY, finer_reach, steps};
    for turn in [1e-6, 1.0, 11.25, 11.250_001, 30.0, 33.75, 90.0, 100.0, 359.0, 360.0, 1e4] {
        let n = steps(turn, 1000.0);
        assert!(turn / n as f64 <= 360.0 / 32.0 + 1e-9, "{turn}° in {n} chords");
    }
    assert!((std::f64::consts::PI / 64.0).tan() <= STRAY, "two strays of a 32nd of a turn's chord");
    let line = |a: [f64; 2], b: [f64; 2]| json!({"start": a, "end": b});
    let cases: Vec<(&str, Value)> = vec![
        (
            "an arc of one chord",
            json!({"sketch": [{"start": [0, 0], "end": [1000, 0], "turn": 11.25}, line([1000.0, 0.0], [500.0, 10.0]),
                              line([500.0, 10.0], [0.0, 0.0])], "to": 1}),
        ),
        (
            "a ring curved two ways",
            json!({"sketch": [{"start": [2800, 100], "end": [2800, 1100], "turn": 30}, line([2800.0, 1100.0], [2600.0, 1100.0]),
                              line([2600.0, 1100.0], [2600.0, 100.0]), line([2600.0, 100.0], [2800.0, 100.0]),
                              {"start": [0, 0], "end": [0, 100], "axis": true}],
                   "host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, "from": -16.875, "to": 16.875}),
        ),
        (
            "an arc swept along an arc",
            json!({"sketch": [{"start": [1000, 0], "end": [0, 1000], "turn": 90}],
                   "sweep": {"profile": [{"start": [50, 0], "end": [-50, 0], "turn": 180}, line([-50.0, 0.0], [50.0, 0.0])]}}),
        ),
        (
            "a blend between circles",
            json!({"sketch": [{"centre": [0, 0], "radius": 500}], "top": [{"centre": [0, 0], "radius": 300}], "from": 0, "to": 800}),
        ),
    ];
    let corners = |p: &[Piece]| p.iter().flat_map(|x| x.tris.iter().flatten().copied()).collect::<Vec<[f64; 3]>>();
    for (what, form) in cases {
        let (f, v) = family(vec![form]);
        let default = f.pieces_fine(&v, Fineness::DEFAULT).unwrap_or_else(|e| panic!("{what}: {e}"));
        let fine = f.pieces_fine(&v, Fineness::for_view(1e9)).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(tris(&fine) > tris(&default), "{what}: finer at the finest");
        let [lo, hi] = corners(&default).iter().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[lo, hi], p| {
            [std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i]))]
        });
        let diagonal = (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f64>().sqrt();
        let [rlo, rhi] = finer_reach([lo, hi]);
        let mut most: f64 = 0.0;
        for p in corners(&fine) {
            assert!((0..3).all(|i| rlo[i] <= p[i] && p[i] <= rhi[i]), "{what}: {p:?} past {:?}", [rlo, rhi]);
            most = (0..3).map(|i| (lo[i] - p[i]).max(p[i] - hi[i])).fold(most, f64::max);
        }
        // The arc of one chord is the worst the bound is for: a 32nd of a turn's stray, half of it.
        if what == "an arc of one chord" {
            assert!(most / diagonal > 0.024, "{what}: {:.4} of its diagonal", most / diagonal);
        }
        eprintln!("{what}: past the default box by {most:.2} mm, {:.4} of its diagonal", most / diagonal);
    }
}

/// Conservative envelopes for supported profiles enclose the finer mesh, including after a rotated,
/// mirrored placement. Unknown bounds keep the corresponding shapes eligible for rendering.
#[test]
fn a_familys_envelope_holds_every_finer_build_of_it() {
    let line = |a: [f64; 2], b: [f64; 2]| json!({"start": a, "end": b});
    let mut cases: Vec<(&str, Value)> = vec![
        ("a disc", json!({"sketch": [{"centre": [100, -50], "radius": 777}], "from": 0, "to": 100})),
        (
            "an arc of one chord",
            json!({"sketch": [{"start": [0, 0], "end": [1000, 0], "turn": 11.25}, line([1000.0, 0.0], [500.0, 10.0]),
                              line([500.0, 10.0], [0.0, 0.0])], "to": 1}),
        ),
        (
            "a blend between circles",
            json!({"sketch": [{"centre": [0, 0], "radius": 500}], "top": [{"centre": [0, 0], "radius": 300}], "from": 0, "to": 800}),
        ),
    ];
    cases.extend(["a disc of R", "an arched slab"].into_iter().zip(curved()));
    for (what, form) in cases {
        let (f, v) = family(vec![form]);
        let Some([lo, hi]) = f.conservative_bounds(&v) else { panic!("{what}: no envelope") };
        for fineness in [Fineness::DEFAULT, Fineness::for_view(2.0), Fineness::for_view(1e9)] {
            let p = f.pieces_fine(&v, fineness).unwrap_or_else(|e| panic!("{what}: {e}"));
            for q in p.iter().flat_map(|x| x.tris.iter().flatten()) {
                assert!((0..3).all(|i| lo[i] <= q[i] && q[i] <= hi[i]), "{what} at {fineness:?}: {q:?} past {:?}", [lo, hi]);
            }
        }
    }
    let swept = json!({"sketch": [{"start": [1000, 0], "end": [0, 1000], "turn": 90}],
                       "sweep": {"profile": [{"start": [50, 0], "end": [-50, 0], "turn": 180}, line([-50.0, 0.0], [50.0, 0.0])]}});
    let (f, v) = family(vec![swept]);
    assert_eq!(f.conservative_bounds(&v), None, "a sweep's isn't known");
    // Placed: an arc extruded, turned and mirrored, in a plan zoomed in on it.
    let mut s = session(vec![curved().remove(1)]);
    let c = s.execute("component", &json!({"family": "Round", "at": [4000, -3000], "angle": 37, "mirrored": true}));
    let id = c.unwrap_or_else(|e| panic!("{e}"))["id"].as_u64().unwrap_or_else(|| panic!("an id"));
    let Some(crate::model::Element::Component(c)) = s.model.elements.get(id) else { panic!("{id}") };
    let f = &s.model.families[&c.family];
    let values = f.values(&c.type_name, &c.params).unwrap();
    let local = f.conservative_bounds(&values).unwrap_or_else(|| panic!("its envelope"));
    let crate::bounds::Bounds::Box([lo, hi]) = crate::bounds::place_component(&s.model, c, local) else { panic!("placed") };
    let view = View { angle: 0.0, scale: 2.0, cx: 4000.0, cy: -3000.0, width: 8000, height: 8000 };
    let fine = crate::component_geometry::Components::for_view(&s.model, &view).pieces(c);
    assert!(tris(&fine) > tris(&s.model.component_pieces(c)), "built finer");
    for q in fine.iter().flat_map(|x| x.tris.iter().flatten()) {
        assert!((0..3).all(|i| lo[i] <= q[i] && q[i] <= hi[i]), "placed: {q:?} past {:?}", [lo, hi]);
    }
}
