//! Ceilings of several slopes (`ceilings.rs`): what each arrangement of slopes measures, where it is level, what goes with it
//! when it is edited, and what the plans, sections, the 3D view, IFC and the elements on it make of it.

use serde_json::{Value, json};

use crate::ceilings::SOLVED;
use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Id;
use crate::model::{Ceiling, Element, Model};
use crate::render::{ceiling_plan, plan};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    match s.execute(cmd, &p) {
        Ok(v) => v,
        Err(e) => panic!("{cmd} {p}: {e}"),
    }
}

fn err(s: &mut Session, cmd: &str, p: Value) -> String {
    s.execute(cmd, &p).err().unwrap_or_else(|| panic!("{cmd} {p} was accepted"))
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_default()
}

fn get(m: &Model, id: Id) -> &Ceiling {
    match m.elements.get(id) {
        Some(Element::Ceiling(c)) => c,
        e => panic!("{id} is {e:?}"),
    }
}

/// How high ceiling `id`'s underside is over plan point `(x, y)`, over its level.
fn under(m: &Model, id: Id, x: f64, y: f64) -> f64 {
    let c = get(m, id);
    let q = P2(x, y);
    m.ceiling_under(c, q).map_or(f64::NAN, |p| p.at(q)) - m.elevation(c.level)
}

fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a}, not {b}");
}

/// tan 30°, and how much longer a 30° slope is than its plan.
const T: f64 = 0.577_350_269_189_625_8;
const S: f64 = 1.154_700_538_379_251_5;

/// A room 8 by 6 m, and a ceiling over it with `more`.
fn room(more: Value) -> (Session, Id, Value) {
    over(json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]), more)
}

fn over(boundary: Value, more: Value) -> (Session, Id, Value) {
    let mut s = Session::new();
    let mut p = json!({"boundary": boundary, "offset": 2400});
    for (k, v) in more.as_object().into_iter().flatten() {
        p[k] = v.clone();
    }
    let r = run(&mut s, "ceiling", p);
    let c = id(&r);
    (s, c, r)
}

/// The pieces cover the outline once, and stand under tops over their undersides.
fn whole(m: &Model, id: Id, plan_mm2: f64) {
    let prisms = m.ceiling_prisms(get(m, id));
    near(prisms.iter().map(|(r, ..)| crate::geom::area(r).abs()).sum(), plan_mm2, 100.0);
    for (ring, bottom, top) in &prisms {
        assert!(ring.iter().all(|q| top.at(*q) > bottom.at(*q)), "{ring:?}");
    }
}

#[test]
fn a_vault_rises_from_its_two_long_walls_to_a_ridge() {
    let (s, c, r) = room(json!({"slopes": [30, 0, 30, 0]}));
    near(r["peak"].as_f64().unwrap_or_default(), 2400.0 + 3000.0 * T, 0.01);
    near(r["area_m2"].as_f64().unwrap_or_default(), 48.0 * S, 0.01);
    near(under(&s.model, c, 4000.0, 0.0), 2400.0, 0.01);
    near(under(&s.model, c, 4000.0, 3000.0), 2400.0 + 3000.0 * T, 0.01);
    near(under(&s.model, c, 0.0, 1000.0), 2400.0 + 1000.0 * T, 0.01);
    whole(&s.model, c, 48e6);
    // Its thickness square to the slope.
    let t = s.model.ceiling_thickness(get(&s.model, c));
    for (ring, bottom, top) in s.model.ceiling_prisms(get(&s.model, c)) {
        near(top.at(ring[0]) - bottom.at(ring[0]), t * S, 0.01);
    }
    let q = s.model.quantities(c).unwrap_or_else(|| panic!("no quantities"));
    near(q.volume, 48e6 * S * t, 1e4);
}

#[test]
fn every_edge_sloped_is_a_hip_and_slopes_may_differ() {
    let (s, c, _) = room(json!({"slopes": 30}));
    near(under(&s.model, c, 4000.0, 3000.0), 2400.0 + 3000.0 * T, 0.01);
    near(under(&s.model, c, 1000.0, 3000.0), 2400.0 + 1000.0 * T, 0.01);
    near(s.model.quantities(c).map_or(0.0, |q| q.areas.net), 48e6 * S, 100.0);
    // 45° from the south, 30° from the north: they meet where y = (6000 - y) tan 30°.
    let (s, c, r) = room(json!({"slopes": [45, 0, 30, 0]}));
    let y = 6000.0 * T / (1.0 + T);
    near(r["peak"].as_f64().unwrap_or_default(), 2400.0 + y, 0.01);
    near(under(&s.model, c, 4000.0, y), 2400.0 + y, 0.01);
    whole(&s.model, c, 48e6);
    // Its two tops meet over the ridge with no step between them.
    let tops: Vec<f64> = s
        .model
        .ceiling_prisms(get(&s.model, c))
        .iter()
        .flat_map(|(ring, _, top)| ring.iter().map(|q| top.at(*q)).collect::<Vec<_>>())
        .collect();
    let t = s.model.ceiling_thickness(get(&s.model, c));
    let highest = tops.iter().copied().fold(0.0, f64::max);
    // The planes raised t√2 and t·S: they cross where y + t√2 = (6000 - y) T + t S.
    let at = (6000.0 * T + t * S - t * 2f64.sqrt()) / (1.0 + T);
    near(highest, 2400.0 + at + t * 2f64.sqrt(), 0.05);
}

#[test]
fn one_slope_is_a_plane_even_where_a_room_turns_back_behind_it() {
    let (s, c, r) = room(json!({"slopes": [30, 0, 0, 0]}));
    near(r["peak"].as_f64().unwrap_or_default(), 2400.0 + 6000.0 * T, 0.01);
    near(r["area_m2"].as_f64().unwrap_or_default(), 48.0 * S, 0.01);
    whole(&s.model, c, 48e6);
    // An L: 8 by 6 m less its north-east 4 by 3. Sloped from the edge at y = 3000, it is level south of it.
    let l = json!([[0, 0], [8000, 0], [8000, 3000], [4000, 3000], [4000, 6000], [0, 6000]]);
    let (s, c, _) = over(l.clone(), json!({"slopes": [30, 0, 0, 0, 0, 0]}));
    near(s.model.quantities(c).map_or(0.0, |q| q.areas.net), 36e6 * S, 100.0);
    // From the edge on the west wall it goes all the way across; from the reflex corner's edge x = 4000, up to the west.
    let (s, c, _) = over(l, json!({"slopes": [0, 0, 0, 30, 0, 0]}));
    near(under(&s.model, c, 6000.0, 1000.0), 2400.0, 0.01);
    near(under(&s.model, c, 1000.0, 1000.0), 2400.0 + 3000.0 * T, 0.01);
    near(s.model.quantities(c).map_or(0.0, |q| q.areas.net), 12e6 + 24e6 * S, 100.0);
    whole(&s.model, c, 36e6);
    let shape = s.model.ceiling_shape(get(&s.model, c)).ok().flatten().unwrap_or_else(|| panic!("no shape"));
    assert!(
        shape.creases.iter().any(|(a, b)| (a.0 - 4000.0).abs() < 0.1 && (b.0 - 4000.0).abs() < 0.1 && a.1.min(b.1) < 1.0),
        "{:?}",
        shape.creases
    );
}

#[test]
fn slopes_stop_where_it_goes_flat() {
    // Sloped 1000 mm up: over 1000 / tan 30° = 1732 mm from each long wall, level between.
    let (s, c, r) = room(json!({"slopes": [30, 0, 30, 0], "flat_at": 3400}));
    let run_in = 1000.0 / T;
    near(r["peak"].as_f64().unwrap_or_default(), 3400.0, 0.01);
    near(under(&s.model, c, 4000.0, 3000.0), 3400.0, 0.01);
    near(under(&s.model, c, 4000.0, 1000.0), 2400.0 + 1000.0 * T, 0.01);
    near(s.model.quantities(c).map_or(0.0, |q| q.areas.net), 8000.0 * (2.0 * run_in * S + 6000.0 - 2.0 * run_in), 100.0);
    whole(&s.model, c, 48e6);
    let creases = &s.model.ceiling_shape(get(&s.model, c)).ok().flatten().unwrap_or_else(|| panic!("no shape")).creases;
    assert_eq!(creases.len(), 2, "{creases:?}");
    assert!(creases.iter().all(|(a, b)| (a.dist(*b) - 8000.0).abs() < 0.1), "{creases:?}");
    // A tray: every edge sloped, a flat rectangle in the middle, four hips and four edges.
    let (s, c, _) = room(json!({"slopes": 45, "flat_at": 2900}));
    let creases = &s.model.ceiling_shape(get(&s.model, c)).ok().flatten().unwrap_or_else(|| panic!("no shape")).creases;
    assert_eq!(creases.len(), 8, "{creases:?}");
    near(s.model.quantities(c).map_or(0.0, |q| q.areas.net), 35e6 + 13e6 * 2f64.sqrt(), 100.0);
    whole(&s.model, c, 48e6);
    // Four slopes, one flat slab, and the four thin strips where the top has turned flat and the underside not yet: not the
    // pieces they were found in.
    assert_eq!(s.model.ceiling_prisms(get(&s.model, c)).len(), 9);
    // Higher than its ridge, it changes nothing.
    let (s, c, _) = room(json!({"slopes": [30, 0, 30, 0], "flat_at": 9000}));
    near(under(&s.model, c, 4000.0, 3000.0), 2400.0 + 3000.0 * T, 0.01);
}

#[test]
fn openings_are_holes_through_the_slopes() {
    let hole = json!([[[3000, 2000], [5000, 2000], [5000, 4000], [3000, 4000]]]);
    for more in [json!({"slopes": [30, 0, 30, 0]}), json!({"slopes": 30, "flat_at": 3400})] {
        let mut p = more.clone();
        p["openings"] = hole.clone();
        let (s, c, _) = room(p);
        whole(&s.model, c, 44e6);
        assert!(under(&s.model, c, 4000.0, 3000.0).is_nan());
        let q = s.model.quantities(c).unwrap_or_else(|| panic!("no quantities"));
        let (full, f, _) = room(more);
        near(q.areas.net + q.areas.openings, full.model.quantities(f).map_or(0.0, |q| q.areas.net), 200.0);
    }
}

#[test]
fn an_l_shaped_room_takes_valleys_and_hips() {
    let l = json!([[0, 0], [10000, 0], [10000, 4000], [4000, 4000], [4000, 9000], [0, 9000]]);
    let (s, c, r) = over(l, json!({"slopes": 30}));
    near(r["area_m2"].as_f64().unwrap_or_default(), 60.0 * S, 0.01);
    near(under(&s.model, c, 2000.0, 6000.0), 2400.0 + 2000.0 * T, 0.01);
    whole(&s.model, c, 60e6);
}

#[test]
fn a_boundary_given_clockwise_keeps_each_slope_on_its_edge() {
    let back = json!([[0, 0], [0, 6000], [8000, 6000], [8000, 0]]);
    // Its edges: west, north, east, south. The west one slopes.
    let (s, c, _) = over(back, json!({"slopes": [30, 0, 0, 0]}));
    near(under(&s.model, c, 0.0, 3000.0), 2400.0, 0.01);
    near(under(&s.model, c, 8000.0, 3000.0), 2400.0 + 8000.0 * T, 0.01);
}

#[test]
fn what_cannot_be_is_refused_with_what_to_do() {
    let mut s = Session::new();
    let square = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
    for (more, says) in [
        (json!({"slopes": [30, 0, 30]}), "4 edges"),
        (json!({"slopes": [90, 0, 0, 0]}), "75"),
        (json!({"slopes": [-5, 0, 0, 0]}), "0°"),
        (json!({"slopes": "steep"}), "slopes"),
        (json!({"slopes": 1e300}), "75"),
        (json!({"flat_at": 3000}), "slopes"),
        (json!({"slopes": 30, "flat_at": 2400}), "flat_at"),
        (json!({"slopes": 30, "flat_at": 1e300}), "flat_at"),
    ] {
        let mut p = json!({"boundary": square, "offset": 2400});
        for (k, v) in more.as_object().into_iter().flatten() {
            p[k] = v.clone();
        }
        let e = err(&mut s, "ceiling", p);
        assert!(e.contains(says), "{more}: {e}");
    }
    assert!(!s.model.elements.values().any(|e| matches!(e, Element::Ceiling(_))));
    // Two slopes at one end of a U can't reach the far arm: said, and nothing made.
    let u = json!([[0, 0], [9000, 0], [9000, 6000], [6000, 6000], [6000, 2000], [3000, 2000], [3000, 6000], [0, 6000]]);
    if let Err(e) = s.execute("ceiling", &json!({"boundary": u, "slopes": [0, 0, 0, 0, 0, 0, 30, 30]})) {
        assert!(e.contains("slope"), "{e}");
    }
}

#[test]
fn modify_gives_and_takes_its_slopes() {
    let (mut s, c, _) = room(json!({}));
    let r = run(&mut s, "modify", json!({"id": c, "slopes": 30, "flat_at": 3000}));
    assert_eq!(r["slopes"], json!([30.0, 30.0, 30.0, 30.0]));
    near(r["peak"].as_f64().unwrap_or_default(), 3000.0, 0.01);
    run(&mut s, "modify", json!({"id": c, "flat_at": null}));
    near(under(&s.model, c, 4000.0, 3000.0), 2400.0 + 3000.0 * T, 0.01);
    run(&mut s, "modify", json!({"id": c, "slopes": [45, 0, 0, 0], "flat_at": 3000}));
    // No slopes left: level, and nothing kept of where they stopped.
    for none in [json!([]), json!([0, 0, 0, 0]), json!(0)] {
        run(&mut s, "modify", json!({"id": c, "slopes": none}));
        assert_eq!((get(&s.model, c).slopes.len(), get(&s.model, c).flat_at), (0, None));
        run(&mut s, "modify", json!({"id": c, "slopes": [45, 0, 0, 0], "flat_at": 3000}));
    }
    let e = err(&mut s, "modify", json!({"id": c, "slopes": [45, 0]}));
    assert!(e.contains("4 edges"), "{e}");
    // A boundary with a point more: each slope stays with its edge.
    run(&mut s, "modify", json!({"id": c, "boundary": [[0, 0], [8000, 0], [8000, 3000], [9000, 6000], [0, 6000]]}));
    assert_eq!(get(&s.model, c).slopes, [45.0, 0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn edit_boundary_keeps_the_slopes_of_the_edges_that_stay() {
    let (mut s, c, _) = room(json!({"slopes": [30, 0, 45, 0]}));
    // A bay out of the east wall: the long edges stay.
    let sketch = json!([
        [[0, 0], [8000, 0]],
        [[8000, 0], [8000, 2000]],
        [[8000, 2000], [9000, 2000]],
        [[9000, 2000], [9000, 4000]],
        [[9000, 4000], [8000, 4000]],
        [[8000, 4000], [8000, 6000]],
        [[8000, 6000], [0, 6000]],
        [[0, 6000], [0, 0]]
    ]);
    // What the sketch says of each edge's slope is there to edit.
    let now = run(&mut s, "edit_boundary", json!({"id": c}));
    let slopes: Vec<f64> = now["sketch"].as_array().into_iter().flatten().filter_map(|l| l["slope"].as_f64()).collect();
    assert_eq!(slopes, [30.0, 0.0, 45.0, 0.0]);
    run(&mut s, "edit_boundary", json!({"id": c, "sketch": sketch}));
    let of = |s: &Session, a: P2, b: P2| {
        let x = get(&s.model, c);
        crate::geom::ring_edges(&x.boundary)
            .zip(&x.slopes)
            .find(|((p, q), _)| (p.dist(a) < 1.0 && q.dist(b) < 1.0) || (p.dist(b) < 1.0 && q.dist(a) < 1.0))
            .map(|(_, v)| *v)
    };
    assert_eq!(of(&s, P2(0.0, 0.0), P2(8000.0, 0.0)), Some(30.0));
    assert_eq!(of(&s, P2(8000.0, 6000.0), P2(0.0, 6000.0)), Some(45.0));
    assert_eq!(of(&s, P2(9000.0, 2000.0), P2(9000.0, 4000.0)), Some(0.0));
}

#[test]
fn its_slopes_go_with_it() {
    let (mut s, c, _) = room(json!({"slopes": [30, 0, 0, 0], "flat_at": 4000}));
    run(&mut s, "move", json!({"ids": [c], "by": [1000, 500]}));
    near(under(&s.model, c, 5000.0, 500.0), 2400.0, 0.01);
    near(under(&s.model, c, 5000.0, 1500.0), 2400.0 + 1000.0 * T, 0.01);
    // Mirrored about an east-west line, its low side is north.
    run(&mut s, "mirror", json!({"ids": [c], "axis": [[0, 0], [1000, 0]]}));
    near(under(&s.model, c, 5000.0, -500.0), 2400.0, 0.01);
    near(under(&s.model, c, 5000.0, -1500.0), 2400.0 + 1000.0 * T, 0.01);
    near(under(&s.model, c, 5000.0, -6000.0), 4000.0, 0.01);
    // Turned a quarter, its low side is west.
    run(&mut s, "rotate", json!({"ids": [c], "about": [0, 0], "angle": 90}));
    near(under(&s.model, c, 500.0, 5000.0), 2400.0, 0.01);
    near(under(&s.model, c, 1500.0, 5000.0), 2400.0 + 1000.0 * T, 0.01);
}

#[test]
fn on_another_level_it_stands_where_it_stood() {
    let (mut s, c, _) = room(json!({"slopes": [30, 0, 30, 0], "flat_at": 3400}));
    let level = id(&run(&mut s, "level", json!({"name": "Mezzanine", "elevation": 1000})));
    run(&mut s, "change_level", json!({"ids": [c], "level": level}));
    let x = get(&s.model, c);
    assert_eq!((x.offset, x.flat_at), (1400.0, Some(2400.0)));
    let (lo, hi) = s.model.ceiling_heights(x);
    near(lo, 2400.0, 0.01);
    near(hi, 3400.0, 0.01);
}

#[test]
fn the_ceiling_plan_draws_its_ridge_and_the_floor_plan_does_not() {
    let level = 100_000;
    let lines = |s: &Session, c: Id| {
        let d = ceiling_plan(&s.model, level, 800, 600);
        d.prims.iter().zip(&d.owners).filter(|(p, o)| **o == Some(c) && matches!(p, crate::render::Prim::Line { .. })).count()
    };
    let (mut s, c, _) = room(json!({}));
    let flat = lines(&s, c);
    run(&mut s, "modify", json!({"id": c, "slopes": [30, 0, 30, 0]}));
    assert_eq!(lines(&s, c), flat + 1, "a ridge");
    run(&mut s, "modify", json!({"id": c, "slopes": 30}));
    assert_eq!(lines(&s, c), flat + 5, "a ridge and four hips");
    assert!(!plan(&s.model, level, 800, 600).owners.contains(&Some(c)));
    // An opening over the ridge cuts it in two.
    let hole = json!([[[3500, 2500], [4500, 2500], [4500, 3500], [3500, 3500]]]);
    run(&mut s, "modify", json!({"id": c, "slopes": [30, 0, 30, 0]}));
    let before = lines(&s, c);
    run(&mut s, "modify", json!({"id": c, "openings": hole}));
    assert_eq!(lines(&s, c), before + 2, "the opening and one more piece of ridge");
}

#[test]
fn a_low_knee_wall_does_not_hide_the_slope_over_the_cut() {
    let (mut s, c, _) = room(json!({"offset": 1000, "slopes": [45, 0, 45, 0]}));
    assert!(ceiling_plan(&s.model, 100_000, 800, 600).owners.contains(&Some(c)));
    run(&mut s, "modify", json!({"id": c, "slopes": []}));
    assert!(!ceiling_plan(&s.model, 100_000, 800, 600).owners.contains(&Some(c)), "level under the cut, it isn't seen");
}

#[test]
fn a_spot_slope_in_the_ceiling_plan_reads_its_underside() {
    let (mut s, c, _) = room(json!({"slopes": [45, 0, 30, 0]}));
    let r = run(&mut s, "spot_slope", json!({"at": [4000, 500], "ceiling": true}));
    assert_eq!(r["host"], json!(c));
    near(r["slope"].as_f64().unwrap_or_default(), 100.0, 0.01);
    assert_eq!(r["toward"], json!([0.0, -1.0]));
}

#[test]
fn the_3d_view_shows_it_sloped() {
    let (s, c, r) = room(json!({"slopes": [30, 0, 30, 0]}));
    let peak = r["peak"].as_f64().unwrap_or_default();
    let top = crate::view3d::tops_at(&s.model, P2(4000.0, 3000.0)).get(&c).copied().unwrap_or_default();
    let t = s.model.ceiling_thickness(get(&s.model, c));
    near(top, peak + t * S, 1.0);
}

#[test]
fn ifc_carries_its_shape_and_its_areas() {
    let (s, _, _) = room(json!({"slopes": [30, 0, 30, 0]}));
    let step = crate::ifc::export(&s.model);
    assert!(step.contains("IFCCOVERING(") && step.contains("IFCFACETEDBREP("), "a shape of its own");
    let gross = step.lines().find(|l| l.contains("'GrossArea'")).unwrap_or_default();
    assert!(gross.contains("55.4256"), "{gross}");
}

#[test]
fn ifc_brings_it_back() {
    let l = json!([[0, 0], [9000, 0], [9000, 4000], [4000, 4000], [4000, 8000], [0, 8000]]);
    let hole = json!([[[3000, 1000], [3500, 1000], [3500, 1500], [3000, 1500]]]);
    for more in [
        json!({"slopes": [30, 0, 30, 0]}),
        json!({"slopes": [20, 0, 50, 0]}),
        json!({"slopes": [15, 0, 0, 0]}),
        json!({"slopes": [18.4349, 0, 18.4349, 0], "flat_at": 3000}),
        json!({"slopes": 45, "flat_at": 2900}),
        json!({"slopes": 30, "boundary": l}),
        json!({"slopes": [30, 0, 30, 0], "openings": hole}),
    ] {
        let (s, c, _) = room(more.clone());
        let read = crate::import::ifc(crate::ifc::export(&s.model).as_bytes(), "x").unwrap_or_else(|e| panic!("{more}: {e}"));
        let back: Vec<(Id, &Ceiling)> =
            read.model.elements.iter().filter_map(|(id, e)| if let Element::Ceiling(c) = e { Some((*id, c)) } else { None }).collect();
        let [(id, b)] = back.as_slice() else { panic!("{more}: {} ceilings, {:?}", back.len(), read.skipped) };
        let was = get(&s.model, c);
        // Its corners may start elsewhere: the slope of each edge, by the edge.
        let edges = |c: &Ceiling| {
            let mut e: Vec<[i64; 5]> = crate::geom::ring_edges(&c.boundary)
                .zip(&c.slopes)
                .map(|((a, b), s)| [a.0, a.1, b.0, b.1, *s * 1000.0].map(|x| x.round() as i64))
                .collect();
            e.sort_unstable();
            e
        };
        assert_eq!(edges(b), edges(was), "{more}");
        near(b.offset, was.offset, 0.1);
        assert_eq!(b.flat_at.is_some(), was.flat_at.is_some(), "{more}");
        near(b.flat_at.unwrap_or_default(), was.flat_at.unwrap_or_default(), 0.1);
        near(read.model.ceiling_thickness(b), s.model.ceiling_thickness(was), 0.05);
        let area = |m: &Model, id: Id| m.quantities(id).map_or(0.0, |q| q.areas.net);
        near(area(&read.model, *id), area(&s.model, c), 2000.0);
    }
}

#[test]
fn it_is_worked_out_once_until_it_changes() {
    let (mut s, c, _) = room(json!({"slopes": 30, "flat_at": 3400}));
    let count = || SOLVED.with(std::cell::Cell::get);
    let was = count();
    for _ in 0..3 {
        ceiling_plan(&s.model, 100_000, 800, 600);
        s.model.quantities(c);
    }
    run(&mut s, "wall", json!({"points": [[0, -5000], [8000, -5000]]}));
    run(&mut s, "modify", json!({"id": c, "offset": 2500, "flat_at": 3500}));
    assert_eq!(count(), was, "raised as it is, and what isn't it changed: nothing worked out again");
    run(&mut s, "modify", json!({"id": c, "slopes": 25}));
    assert_eq!(count(), was + 1);
}

#[test]
fn a_file_keeps_it_and_a_level_ceiling_is_written_as_it_was() {
    let (s, c, _) = room(json!({"slopes": [30, 0, 30, 0], "flat_at": 3400}));
    let text = serde_json::to_string(&s.model).unwrap_or_else(|e| panic!("{e}"));
    let back = Model::read(&text).unwrap_or_else(|e| panic!("{e}")).0;
    assert_eq!(get(&back, c), get(&s.model, c));
    let (s, _, _) = room(json!({}));
    let text = serde_json::to_string(&s.model).unwrap_or_else(|e| panic!("{e}"));
    assert!(!text.contains("flat_at"));
}
