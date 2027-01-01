//! Auto-routing (WP16) driven through commands: `route` round obstacles with its clearance, through walls when allowed,
//! inside an elevation band, trading length for bends, falling at the code's slope; `generate_layout`'s solutions; the cell
//! cap and Cancel.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};
use crate::view3d::P3;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should be refused"));
    assert!(s.model == before, "a refused {id} changes nothing");
    e
}

fn points(v: &Value) -> Vec<P3> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let a = p.as_array().unwrap();
            [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap()]
        })
        .collect()
}

/// Whether segment `a`–`b` runs along one axis: two of its three coordinates the same.
fn square(a: P3, b: P3) -> bool {
    (0..3).filter(|&i| (a[i] - b[i]).abs() < 1e-6).count() >= 2
}

/// The nearest a segment comes to a box in plan, sampled every 5 mm.
fn plan_clearance(a: P3, b: P3, lo: [f64; 2], hi: [f64; 2]) -> f64 {
    let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
    let n = (len / 5.0).ceil().max(1.0) as usize;
    (0..=n)
        .map(|k| {
            let t = k as f64 / n as f64;
            let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
            let dx = (lo[0] - x).max(x - hi[0]).max(0.0);
            let dy = (lo[1] - y).max(y - hi[1]).max(0.0);
            (dx * dx + dy * dy).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// The column's box in plan.
fn plan_box(s: &Session, id: Id) -> ([f64; 2], [f64; 2]) {
    let crate::bounds::Bounds::Box([lo, hi]) = crate::bounds::primitive(&s.model, id) else { panic!("a box") };
    ([lo[0], lo[1]], [hi[0], hi[1]])
}

#[test]
fn a_route_goes_round_a_column_with_its_clearance() {
    let mut s = Session::new();
    let col = run(&mut s, "structural_column", json!({"at": [3000, 0]}))["id"].as_u64().unwrap();
    let (lo, hi) = plan_box(&s, col);
    let p = json!({"from": {"at": [0, 0, 1000]}, "to": {"at": [6000, 0, 1000]}, "carrier": "pipe", "type": "PVC Water",
        "size": 50, "clearance_mm": 50});
    let r = run(&mut s, "route", p.clone());
    let pts = points(&r["points"]);
    assert_eq!(pts.first(), Some(&[0.0, 0.0, 1000.0]));
    assert_eq!(pts.last(), Some(&[6000.0, 0.0, 1000.0]));
    assert!(r["bends"].as_u64().unwrap() >= 2, "it bends round the column: {r}");
    for w in pts.windows(2) {
        assert!(square(w[0], w[1]), "90° only: {w:?}");
        // Half the pipe's outside diameter (about 25 mm) and the clearance (50 mm).
        let c = plan_clearance(w[0], w[1], lo, hi);
        assert!(c >= 25.0 + 50.0 - 1.0, "{w:?} comes {c} mm from the column");
    }
    let len: f64 = pts.windows(2).map(|w| (0..3).map(|i| (w[1][i] - w[0][i]).abs()).sum::<f64>()).sum();
    assert!((r["length"].as_f64().unwrap() - len).abs() < 1e-6, "{r}");
    // Nothing is built unless asked.
    assert!(r.get("runs").is_none_or(Value::is_null));
    let pipes = |s: &Session| s.model.elements.values().filter(|e| e.category() == "pipe").count();
    assert_eq!(pipes(&s), 0);
    let mut built = p;
    built["apply"] = json!(true);
    let r = run(&mut s, "route", built);
    let runs = r["runs"].as_array().unwrap();
    assert_eq!(runs.len(), pts.len() - 1, "a pipe for each leg: {r}");
    assert_eq!(pipes(&s), runs.len());
    let elbows = s.model.elements.values().filter(|e| matches!(e, Element::Component(c) if c.fitting.is_some())).count();
    assert_eq!(elbows, runs.len() - 1, "the solver fits each bend with an elbow");
}

#[test]
fn a_route_crosses_a_wall_when_allowed_and_counts_it() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[3000, -6000], [3000, 6000]]}));
    let p = json!({"from": {"at": [0, 0, 1000]}, "to": {"at": [6000, 0, 1000]}, "carrier": "pipe", "type": "PVC Water",
        "size": 50});
    let r = run(&mut s, "route", p.clone());
    assert_eq!(r["walls"], json!(1), "{r}");
    assert_eq!(r["bends"], json!(0), "straight through: {r}");
    // Not allowed, it goes over or under the wall (no floor is there) and crosses none.
    let mut round = p;
    round["penetrate"] = json!([]);
    let r = run(&mut s, "route", round);
    assert_eq!(r["walls"], json!(0), "{r}");
    assert!(r["bends"].as_u64().unwrap() >= 2, "{r}");
    let (lo, hi) = points(&r["points"]).iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[2]), b.max(q[2])));
    assert!(hi > 3000.0 || lo < 0.0, "over or under the wall: {r}");
    let e = fails(
        &mut s,
        "route",
        json!({"from": {"at": [0, 0, 1000]}, "to": {"at": [6000, 0, 1000]}, "carrier": "pipe",
        "type": "PVC Water", "penetrate": ["ceilings"]}),
    );
    assert!(e.contains("walls") && e.contains("floors"), "{e}");
}

#[test]
fn a_route_keeps_inside_the_ceiling_void_band() {
    let mut s = Session::new();
    run(&mut s, "structural_column", json!({"at": [3000, 2000]}));
    let p = json!({"from": {"at": [0, 0, 2900]}, "to": {"at": [6000, 4000, 2900]}, "carrier": "pipe", "type": "PVC Water",
        "size": 25, "elevation": {"min": 2750, "max": 3000}});
    let r = run(&mut s, "route", p);
    for q in points(&r["points"]) {
        assert!((2750.0..=3000.0).contains(&q[2]), "{q:?} leaves the band: {r}");
    }
    // The ceiling void: from the top of the level's ceiling to the underside of the floor over it.
    let level2 = s.model.levels()[1].1.elevation;
    run(&mut s, "ceiling", json!({"boundary": [[-1000, -1000], [8000, -1000], [8000, 6000], [-1000, 6000]], "offset": 2500}));
    let r = run(
        &mut s,
        "route",
        json!({"from": {"at": [0, 0, 2800]}, "to": {"at": [6000, 4000, 2800]}, "carrier": "pipe",
        "type": "PVC Water", "size": 25, "elevation": "ceiling_void"}),
    );
    let band = &r["band"];
    let (lo, hi) = (band[0].as_f64().unwrap(), band[1].as_f64().unwrap());
    assert!(lo > 2500.0 && hi <= level2 + 1e-6, "{band}");
    for q in points(&r["points"]) {
        assert!((lo..=hi).contains(&q[2]), "{q:?} leaves the void {band}");
    }
    let mut bare = Session::new();
    let e = fails(
        &mut bare,
        "route",
        json!({"from": {"at": [0, 0, 2800]}, "to": {"at": [6000, 4000, 2800]}, "carrier": "pipe",
        "type": "PVC Water", "elevation": "ceiling_void"}),
    );
    assert!(e.contains("ceiling"), "{e}");
}

#[test]
fn the_void_over_a_sloped_ceiling_starts_over_the_highest_it_gets() {
    let mut s = Session::new();
    run(
        &mut s,
        "ceiling",
        json!({"boundary": [[-1000, -1000], [8000, -1000], [8000, 6000], [-1000, 6000]], "offset": 2300, "slopes": 30, "flat_at": 2600}),
    );
    let r = run(
        &mut s,
        "route",
        json!({"from": {"at": [0, 0, 2800]}, "to": {"at": [6000, 4000, 2800]}, "carrier": "pipe",
        "type": "PVC Water", "size": 25, "elevation": "ceiling_void"}),
    );
    let low = r["band"][0].as_f64().unwrap();
    assert!(low > 2600.0 && low < 2700.0, "{}", r["band"]);
}

#[test]
fn bend_cost_trades_length_for_fewer_bends() {
    let mut s = Session::new();
    // Two walls across the way, each with a gap, the gaps a way apart: through them is short and bends four times;
    // round the walls' north ends is longer and bends twice.
    for pts in [
        json!([[2000, -6000], [2000, 700]]),
        json!([[2000, 1300], [2000, 2700]]),
        json!([[4000, -6000], [4000, -1300]]),
        json!([[4000, -700], [4000, 2700]]),
    ] {
        run(&mut s, "wall", json!({"points": pts}));
    }
    let p = |bend: f64| {
        json!({"from": {"at": [0, 0, 1000]}, "to": {"at": [6000, 0, 1000]}, "carrier": "pipe", "type": "PVC Water",
            "size": 25, "penetrate": [], "elevation": {"min": 900, "max": 1100}, "costs": {"bend": bend}})
    };
    let cheap = run(&mut s, "route", p(0.0));
    let dear = run(&mut s, "route", p(5000.0));
    let (lc, ld) = (cheap["length"].as_f64().unwrap(), dear["length"].as_f64().unwrap());
    let (bc, bd) = (cheap["bends"].as_u64().unwrap(), dear["bends"].as_u64().unwrap());
    assert!(bc >= 4 && bd == 2, "{bc} bends, then {bd}");
    assert!(ld > lc + 500.0, "fewer bends cost length: {lc} then {ld}");
    assert!(cheap["cost"].as_f64().unwrap() >= lc - 1e-6);
}

#[test]
fn a_drain_route_falls_at_the_codes_slope_or_says_by_how_much_it_misses() {
    let mut s = Session::new();
    let p = |z: f64| {
        json!({"from": {"at": [0, 0, 0]}, "to": {"at": [5000, 2000, z]}, "carrier": "pipe", "type": "PVC Sewer",
            "size": 100, "system": "Sanitary"})
    };
    let r = run(&mut s, "route", p(-400.0));
    let least = r["slope"].as_f64().unwrap();
    assert!(least > 0.0, "{r}");
    let pts = points(&r["points"]);
    assert_eq!(pts.last(), Some(&[5000.0, 2000.0, -400.0]));
    for w in pts.windows(2) {
        let plan = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
        assert!(w[1][2] <= w[0][2] + 1e-6, "it never climbs: {w:?}");
        if plan > 1.0 {
            let fall = (w[0][2] - w[1][2]) / plan * 100.0;
            assert!(fall >= least - 1e-6, "{w:?} falls {fall} % under {least} %");
        }
    }
    // Too shallow a fall to reach: refused, saying by how much.
    let e = fails(&mut s, "route", p(-10.0));
    assert!(e.contains("misses") && e.contains("mm"), "{e}");
}

/// Four washbasins in a row along y = 1500, facing south.
fn basins(s: &mut Session) -> Vec<Id> {
    (0..4).map(|k| run(s, "component", json!({"family": "Washbasin", "at": [1000 + 1500 * k, 1500]}))["id"].as_u64().unwrap()).collect()
}

#[test]
fn generate_layout_network_offers_up_to_six_solutions_at_90_degrees() {
    let mut s = Session::new();
    let ids = basins(&mut s);
    let p = json!({"ids": ids, "carrier": "pipe", "type": "PVC Sewer", "solution": "network"});
    let r = run(&mut s, "generate_layout", p.clone());
    let sols = r["solutions"].as_array().unwrap();
    assert!((1..=6).contains(&sols.len()), "{r}");
    for sol in sols {
        assert!(sol["length"].as_f64().unwrap() > 0.0);
        for line in sol["segments"].as_array().unwrap() {
            for w in points(line).windows(2) {
                assert!(square(w[0], w[1]), "90° only: {w:?}");
            }
        }
    }
    for (solution, most) in [("perimeter", 5), ("intersections", 8)] {
        let r = run(&mut s, "generate_layout", json!({"ids": ids, "carrier": "pipe", "type": "PVC Sewer", "solution": solution}));
        let n = r["solutions"].as_array().unwrap().len();
        assert!((1..=most).contains(&n), "{solution}: {n}");
    }
    // `apply` builds the one chosen, and the solver fits it.
    let mut built = p;
    built["index"] = json!(1.min(sols.len() - 1));
    built["apply"] = json!(true);
    let r = run(&mut s, "generate_layout", built);
    assert!(!r["runs"].as_array().unwrap().is_empty(), "{r}");
    assert!(s.model.elements.values().any(|e| matches!(e, Element::Component(c) if c.fitting.is_some())));
    // A drain's system joins the washbasins' wastes.
    let r = run(
        &mut s,
        "generate_layout",
        json!({"ids": ids, "carrier": "pipe", "type": "PVC Sewer", "system": "Sanitary",
        "solution": "intersections"}),
    );
    let wastes: Vec<P3> = ids
        .iter()
        .map(|id| {
            let Some(Element::Component(c)) = s.model.elements.get(*id) else { panic!() };
            s.model
                .component_connectors(c)
                .into_iter()
                .find_map(|(v, at, _)| at.filter(|_| v.domain.map(|d| d.word()) == Some("waste")))
                .unwrap()
        })
        .collect();
    let all: Vec<P3> = r["solutions"][0]["segments"].as_array().unwrap().iter().flat_map(points).collect();
    for w in &wastes {
        assert!(all.iter().any(|q| super::fitting::dist(*q, *w) < 1e-6), "{w:?} joined: {r}");
    }
    let e = fails(
        &mut s,
        "generate_layout",
        json!({"ids": ids, "carrier": "pipe", "type": "PVC Sewer", "solution": "network",
        "index": 99}),
    );
    assert!(e.contains("index"), "{e}");
}

/// The least L1 distance from `q` to segment `a`–`b`, which runs along one axis.
fn l1_to(q: P3, a: P3, b: P3) -> f64 {
    (0..3).map(|i| (q[i] - q[i].clamp(a[i].min(b[i]), a[i].max(b[i]))).abs()).sum()
}

#[test]
fn an_avoid_layout_joins_each_fixture_to_the_tree_at_its_nearest_point() {
    let mut s = Session::new();
    let ids = basins(&mut s);
    let r = run(
        &mut s,
        "generate_layout",
        json!({"ids": ids, "to": {"at": [0, -1000, -400]}, "carrier": "pipe",
        "type": "PVC Sewer", "solution": "avoid", "costs": {"bend": 1}}),
    );
    let sols = r["solutions"].as_array().unwrap();
    assert_eq!(sols.len(), 1, "{r}");
    let lines: Vec<Vec<P3>> = sols[0]["segments"].as_array().unwrap().iter().map(points).collect();
    assert_eq!(lines.len(), ids.len(), "one branch for each washbasin: {r}");
    // Grown one at a time: each branch is as long as the way from its washbasin to the nearest point of what was there (a
    // bend costing next to nothing, so no length is traded for fewer), give or take the way round the washbasin that stands
    // over the point it lands on (its body grown by the pipe's half size and clearance).
    let mut tree: Vec<(P3, P3)> = Vec::new();
    let root = [0.0, -1000.0, -400.0];
    for line in &lines {
        let start = line[0];
        let nearest = tree.iter().map(|(a, b)| l1_to(start, *a, *b)).fold(l1_to(start, root, root), f64::min);
        let len: f64 = line.windows(2).map(|w| (0..3).map(|i| (w[1][i] - w[0][i]).abs()).sum::<f64>()).sum();
        assert!(len <= nearest + 300.0, "{len} against {nearest}");
        let end = line[line.len() - 1];
        let on = tree.iter().any(|(a, b)| l1_to(end, *a, *b) < 1e-6) || l1_to(end, root, root) < 1e-6;
        assert!(on, "{end:?} lands on the tree");
        tree.extend(line.windows(2).map(|w| (w[0], w[1])));
    }
}

#[test]
fn a_route_past_the_cell_cap_is_refused_asking_for_a_band() {
    let mut s = Session::new();
    let e = fails(
        &mut s,
        "route",
        json!({"from": {"at": [0, 0, 0]}, "to": {"at": [200000, 150000, 0]}, "carrier": "pipe",
        "type": "PVC Water", "size": 20}),
    );
    assert!(e.contains("elevation") && e.contains("cells"), "{e}");
}

#[test]
fn routing_can_be_cancelled() {
    let mut s = Session::new();
    run(&mut s, "structural_column", json!({"at": [3000, 0]}));
    let progress = Arc::new(crate::progress::Progress::new());
    progress.cancel();
    s.progress = Some(Arc::clone(&progress));
    let e = fails(
        &mut s,
        "route",
        json!({"from": {"at": [0, 0, 1000]}, "to": {"at": [6000, 0, 1000]}, "carrier": "pipe",
        "type": "PVC Water", "apply": true}),
    );
    assert_eq!(e, format!("route: {}", crate::progress::CANCELLED));
}

#[test]
fn a_route_starts_from_a_connector_and_lands_on_a_runs_side() {
    let mut s = Session::new();
    let basin = run(&mut s, "component", json!({"family": "Washbasin", "at": [2000, 1500]}))["id"].as_u64().unwrap();
    let drain = run(&mut s, "pipe", json!({"points": [[0, -500], [6000, -500]], "type": "PVC Sewer", "size": 100, "offset": -400}))["ids"]
        [0]
    .as_u64()
    .unwrap();
    let r = run(
        &mut s,
        "route",
        json!({"from": {"id": basin}, "to": {"id": drain}, "carrier": "pipe", "type": "PVC Sewer",
        "size": 40, "system": "Sanitary", "apply": true}),
    );
    let pts = points(&r["points"]);
    let Some(Element::Component(c)) = s.model.elements.get(basin) else { panic!() };
    let waste = s.model.component_connectors(c).into_iter().find_map(|(v, at, _)| at.filter(|_| v.kind.carrier().is_some())).unwrap();
    assert!(super::fitting::dist(pts[0], waste) < 1e-6, "{pts:?} from {waste:?}");
    let end = pts[pts.len() - 1];
    assert!((end[1] + 500.0).abs() < 1e-6, "it lands on the drain's line: {end:?}");
    // The drain split at the tee.
    let pipes = s.model.elements.values().filter(|e| e.category() == "pipe").count();
    assert_eq!(pipes, r["runs"].as_array().unwrap().len() + 2, "{r}");
}

#[test]
fn hostile_routes_are_refused_cheaply() {
    let mut s = Session::new();
    for p in [
        json!({"from": {"at": [0, 0, 0]}, "to": {"at": [f64::MAX, 0, 0]}, "carrier": "pipe", "type": "PVC Water"}),
        json!({"from": {"at": [0, 0, 0]}, "to": {"at": [1000, 0, 0]}, "carrier": "pipe", "type": "PVC Water", "clearance_mm": -5}),
        json!({"from": {"at": [0, 0, 0]}, "to": {"at": [1000, 0, 0]}, "carrier": "pipe", "type": "PVC Water", "angles": [30]}),
        json!({"from": {"at": [0, 0, 0]}, "to": {"at": [1000, 0, 0]}, "carrier": "wire", "type": "PVC Water"}),
        json!({"from": {"id": 999999}, "to": {"at": [1000, 0, 0]}, "carrier": "pipe", "type": "PVC Water"}),
        json!({"from": {"at": [0, 0, 0]}, "to": {"at": [1000, 0, 0]}, "carrier": "pipe", "type": "PVC Water", "costs": {"bend": 1e300}}),
    ] {
        fails(&mut s, "route", p);
    }
    let e = fails(&mut s, "generate_layout", json!({"ids": [], "carrier": "pipe", "type": "PVC Water", "solution": "network"}));
    assert!(e.contains("ids"), "{e}");
}

#[test]
fn a_tool_starts_wastes_on_the_drain_type_and_water_on_another() {
    let s = Session::new();
    let pipe = crate::routing::Carrier::Pipe;
    assert_eq!(super::tools::type_for(&s.model, pipe, Some("waste")).as_deref(), Some("PVC Sewer"));
    let water = super::tools::type_for(&s.model, pipe, Some("cold")).unwrap();
    assert_ne!(water, "PVC Sewer");
    assert!(s.model.types.runs["pipe"][&water].routing.is_some());
}
