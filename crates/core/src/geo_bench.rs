//! Mesh performance for a facade of individually sized panels. Each panel has an L-shaped extrusion, a revolve and a blend.
//! Run with `cargo test --release -p bimcraft-core geo_bench -- --ignored --nocapture`. Set `GEO_PANELS` to change the
//! default of 1,000 panels. The parallel times are scaled to 10,000 panels.

use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;

use rayon::prelude::*;
use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::{CENTER_FRONT_BACK, Family, with_drill_budget};

fn line(a: [Value; 2], b: [Value; 2]) -> Value {
    json!({"start": a, "end": b})
}

/// The panel: `void`, with its round hole through the L.
fn panel(void: bool) -> Family {
    let n = |x: f64| json!(x);
    let l = vec![
        line([n(0.0), n(0.0)], [json!("W"), n(0.0)]),
        line([json!("W"), n(0.0)], [json!("W"), n(150.0)]),
        line([json!("W"), n(150.0)], [n(150.0), n(150.0)]),
        line([n(150.0), n(150.0)], [n(150.0), json!("H")]),
        line([n(150.0), json!("H")], [n(0.0), json!("H")]),
        line([n(0.0), json!("H")], [n(0.0), n(0.0)]),
    ];
    let knob = vec![
        line([json!("W / 2 - R"), n(0.0)], [json!("W / 2 - R / 2"), n(0.0)]),
        line([json!("W / 2 - R / 2"), n(0.0)], [json!("W / 2 - R / 2"), n(80.0)]),
        line([json!("W / 2 - R / 2"), n(80.0)], [json!("W / 2 - R"), n(80.0)]),
        line([json!("W / 2 - R"), n(80.0)], [json!("W / 2 - R"), n(0.0)]),
        json!({"start": [json!("W / 2"), 0], "end": [json!("W / 2"), 100], "axis": true}),
    ];
    let square = |h: f64| {
        vec![
            line([n(-h), n(-h)], [n(h), n(-h)]),
            line([n(h), n(-h)], [n(h), n(h)]),
            line([n(h), n(h)], [n(-h), n(h)]),
            line([n(-h), n(h)], [n(-h), n(-h)]),
        ]
    };
    let mut forms = vec![
        json!({"sketch": l, "from": 0, "to": "D"}),
        json!({"sketch": knob, "host": {"plane": CENTER_FRONT_BACK.to_string()}, "from": 0, "to": 360}),
        json!({"sketch": square(60.0), "top": [{"centre": [0, 0], "radius": 30}], "from": "D", "to": "D + 200"}),
    ];
    if void {
        forms.push(json!({"sketch": [{"centre": [75, "H / 2"], "radius": "R / 3"}], "from": -10, "to": "D + 10", "void": true}));
    }
    let mut s = Session::new();
    s.execute(
        "family",
        &json!({"name": "Panel", "category": "generic",
            "parameters": [{"name": "W", "value": 1200, "instance": true}, {"name": "H", "value": 900, "instance": true},
                           {"name": "D", "value": 300, "instance": true}, {"name": "R", "value": 120, "instance": true}],
            "types": {"T": {}}, "forms": forms}),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    s.model.families["Panel"].clone()
}

/// Panel `i`'s own values: no two alike.
fn values(f: &Family, i: usize) -> BTreeMap<String, crate::family::Val> {
    let k = i as f64;
    let instance: BTreeMap<String, Value> = [
        ("W", json!(1000.0 + (k % 97.0) * 3.1)),
        ("H", json!(800.0 + (k % 89.0) * 2.3)),
        ("D", json!(250.0 + (k % 13.0) * 7.0)),
        ("R", json!(100.0 + (k % 11.0) * 4.0)),
    ]
    .into_iter()
    .map(|(n, v)| (n.to_string(), v))
    .collect();
    f.values("T", &instance).unwrap_or_else(|e| panic!("{e}"))
}

fn triangles(f: &Family, i: usize, mesh_cut: bool) -> usize {
    let values = values(f, i);
    let pieces = if mesh_cut { with_drill_budget(0, || f.pieces(&values)) } else { f.pieces(&values) }.unwrap();
    black_box(pieces).iter().map(|p| p.tris.len()).sum()
}

/// Builds `n` panels of `f` on all cores (`parallel`) or one: seconds, and triangles made.
fn build(f: &Family, n: usize, parallel: bool, mesh_cut: bool) -> (f64, usize) {
    let t = Instant::now();
    let count = |i: usize| triangles(f, i, mesh_cut);
    let tris = if parallel { (0..n).into_par_iter().map(count).sum() } else { (0..n).map(count).sum() };
    (t.elapsed().as_secs_f64(), tris)
}

#[test]
#[ignore = "timing comparison; run in release with --nocapture"]
fn geo_bench() {
    let n: usize = std::env::var("GEO_PANELS").ok().and_then(|v| v.parse().ok()).unwrap_or(1000);
    assert!(n > 0);
    let scale = 10_000.0 / n as f64;
    let bare = panel(false);
    let holed = panel(true);
    assert!(triangles(&holed, 0, false) < triangles(&holed, 0, true));
    eprintln!("{n} unique panels, {} threads, parallel times scaled to 10,000", rayon::current_num_threads());
    for (name, f, mesh_cut) in [("no void", &bare, false), ("mesh subtraction", &holed, true), ("profile hole", &holed, false)] {
        let (all, tris) = build(f, n, true, mesh_cut);
        let sample = n.min(200);
        let (one, _) = build(f, sample, false, mesh_cut);
        let change = Instant::now();
        for i in n..n + 10 {
            black_box(triangles(f, i, mesh_cut));
        }
        let ten = change.elapsed().as_secs_f64();
        eprintln!(
            "{name}: all cores {:.2} s, one core {:.2} ms/panel, 10 changed {:.2} ms, {} triangles/panel",
            all * scale,
            one / sample as f64 * 1e3,
            ten * 1e3,
            tris / n
        );
    }
}
