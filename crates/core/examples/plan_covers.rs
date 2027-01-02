//! Release-mode probe of a floor plan's draw where much lies under much: whole, and again after an edit, as the desktop draws
//! it. `cargo run --release -p bimcraft-core --example plan_covers [-- --repeat 15] [--save DIR] [CASE or FILE.bimc ...]`.
//!
//! Cases: `furnished`, a storey of 4,320 pieces of furniture on patterned floors; `bare`, as much furniture with nothing under
//! anything, no floor either; `meshes`, 240 pieces of six imported meshes of 20,000 triangles, a third of them on another; `small`, one
//! room. A file's lowest levels are drawn whole. Each line: the median and the slowest, ms. `--save` keeps
//! each case as a project, to draw it with another build.
use std::fmt::Write as _;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use bimcraft_core::{engine::Session, model::Element, render};
use serde_json::{Value, json};

type Built = (Session, Vec<(&'static str, u64)>);

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Value {
    json!([[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}

fn form(x0: f64, y0: f64, x1: f64, y1: f64, from: f64, to: f64) -> Value {
    json!({"profile": rect(x0, y0, x1, y1), "from": from, "to": to})
}

fn id(said: &Value) -> Result<u64, String> {
    said["id"].as_u64().or_else(|| said["ids"][0].as_u64()).ok_or_else(|| format!("no id in {said}"))
}

fn put(s: &mut Session, family: &str, x: f64, y: f64, angle: f64) -> Result<u64, String> {
    id(&s.execute("component", &json!({"family": family, "at": [x, y], "angle": angle}))?)
}

fn families(s: &mut Session) -> Result<(), String> {
    let leg = |x: f64, y: f64, to: f64| form(x, y, x + 50.0, y + 50.0, 0.0, to);
    let table = json!([
        form(-900.0, -450.0, 900.0, 450.0, 710.0, 750.0),
        leg(-880.0, -430.0, 710.0),
        leg(830.0, -430.0, 710.0),
        leg(-880.0, 380.0, 710.0),
        leg(830.0, 380.0, 710.0)
    ]);
    let chair = json!([
        form(-225.0, -225.0, 225.0, 225.0, 430.0, 460.0),
        form(-225.0, 195.0, 225.0, 225.0, 460.0, 900.0),
        leg(-225.0, -225.0, 430.0),
        leg(175.0, -225.0, 430.0),
        leg(-225.0, 175.0, 430.0),
        leg(175.0, 175.0, 430.0)
    ]);
    let cabinet = json!([form(-300.0, -290.0, 300.0, 290.0, 0.0, 870.0), form(-300.0, -310.0, 300.0, 310.0, 870.0, 900.0)]);
    for (name, forms) in [("Table", table), ("Chair", chair), ("Cabinet", cabinet)] {
        s.execute("family", &json!({"name": name, "types": {"A": {}}, "forms": forms}))?;
    }
    Ok(())
}

/// `across` by `down` rooms of 6 by 5 m, each with a table, its four chairs and four cabinets: on a floor of boards, the chairs pushed
/// under the table, or, `bare`, on none and clear of it.
fn rooms(across: u32, down: u32, bare: bool) -> Result<Built, String> {
    let mut s = Session::new();
    families(&mut s)?;
    s.execute("detail", &json!({"view": "Level 1", "detail": "fine"}))?;
    if !bare {
        s.execute("material", &json!({"name": "Boards", "color": [200, 170, 120], "surface": "horizontal"}))?;
        let layers = json!([{"function": "structure", "material": "Boards", "thickness": 100}]);
        s.execute("type", &json!({"category": "floor", "name": "Boards", "layers": layers}))?;
    }
    let (w, h) = (6000.0, 5000.0);
    let mut edits = Vec::new();
    for (i, j) in (0..across).flat_map(|i| (0..down).map(move |j| (i, j))) {
        let (x, y) = (f64::from(i) * w, f64::from(j) * h);
        let wall = s.execute("wall", &json!({"points": [[x, y], [x + w, y]], "type": "Interior - 100mm"}))?;
        s.execute("wall", &json!({"points": [[x, y], [x, y + h]], "type": "Interior - 100mm"}))?;
        if !bare {
            s.execute("floor", &json!({"boundary": rect(x, y, x + w, y + h), "type": "Boards"}))?;
        }
        let (cx, cy, out) = (x + 3000.0, y + 2200.0, if bare { 800.0 } else { 500.0 });
        let mut chair = 0;
        for (dx, side) in [(-450.0, 1.0), (450.0, 1.0), (-450.0, -1.0), (450.0, -1.0)] {
            chair = put(&mut s, "Chair", cx + dx, cy + side * out, if side > 0.0 { 0.0 } else { 180.0 })?;
        }
        let table = put(&mut s, "Table", cx, cy, 0.0)?;
        for k in 0..4 {
            put(&mut s, "Cabinet", x + 500.0 + f64::from(k) * 610.0, y + 4500.0, 0.0)?;
        }
        if (i, j) == (across / 2, down / 2) {
            edits = vec![("a chair", chair), ("a table", table), ("a wall", id(&wall)?)];
        }
    }
    Ok((s, edits))
}

/// A lumpy, closed ball `r` mm across as OBJ text, of about `2 n²` triangles, another for each `k`.
fn lump(n: u32, r: f64, k: u32) -> String {
    let mut out = format!("o Lump {k}\n");
    let k = f64::from(k + 2);
    let turn = std::f64::consts::TAU / f64::from(n);
    for (i, j) in (0..=n).flat_map(|i| (0..n).map(move |j| (i, j))) {
        let (a, b) = (f64::from(i) * turn / 2.0, f64::from(j) * turn);
        let q = r * (1.0 + 0.15 * (k * b).cos() * a.sin() + 0.05 * (3.0 * k * a).sin() * a.sin());
        let _ = writeln!(out, "v {:.3} {:.3} {:.3}", q * a.sin() * b.cos(), q * a.sin() * b.sin(), r + q * a.cos());
    }
    for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))) {
        let at = |i: u32, j: u32| i * n + j % n + 1;
        let _ = writeln!(out, "f {} {} {}", at(i, j), at(i + 1, j), at(i + 1, j + 1));
        let _ = writeln!(out, "f {} {} {}", at(i, j), at(i + 1, j + 1), at(i, j + 1));
    }
    out
}

fn meshes() -> Result<Built, String> {
    let (mut s, mut edits) = rooms(8, 5, false)?;
    for k in 0..6u32 {
        let path = std::env::temp_dir().join(format!("plan-covers-lump-{k}.obj"));
        let text = lump(100, 350.0 + 40.0 * f64::from(k), k);
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        let made = s.execute("import_mesh", &json!({"path": path, "units": "mm", "up": "z"}))?;
        // Only its family is wanted.
        s.execute("delete", &json!({"ids": made["components"]}))?;
    }
    let mut last = 0;
    for n in 0..240u32 {
        let (x, y) = (f64::from(n % 24) * 2000.0 + 600.0, f64::from(n / 24) * 2500.0 + 1200.0);
        // Every third one under its neighbour's edge.
        let near = if n % 3 == 2 { 1500.0 } else { 0.0 };
        last = put(&mut s, &format!("Lump {}", n % 6), x - near, y, f64::from(n * 17 % 360))?;
    }
    edits.push(("a mesh", last));
    Ok((s, edits))
}

/// The median and the slowest of `ms`.
fn told(ms: &mut [f64]) -> String {
    ms.sort_by(f64::total_cmp);
    format!("{:8.2} {:8.2}", ms.get(ms.len() / 2).copied().unwrap_or(0.0), ms.last().copied().unwrap_or(0.0))
}

fn probe(name: &str, repeat: usize, save: Option<&str>) -> Result<(), String> {
    let (mut s, edits) = match name {
        "small" => rooms(1, 1, false)?,
        "furnished" => rooms(24, 20, false)?,
        "bare" => rooms(24, 20, true)?,
        "meshes" => meshes()?,
        file => {
            let mut s = Session::new();
            s.execute("open", &json!({"path": file}))?;
            (s, Vec::new())
        }
    };
    if let Some(dir) = save.filter(|_| !edits.is_empty()) {
        s.execute("save", &json!({"path": format!("{dir}/{name}.bimc")}))?;
    }
    let pieces = s.model.elements.values().filter(|e| matches!(e, Element::Component(_))).count();
    let most = if edits.is_empty() { 4 } else { 1 };
    let levels: Vec<(u64, String)> = s.model.levels().into_iter().take(most).map(|(id, l)| (id, l.name.clone())).collect();
    for (level, called) in levels {
        let view = render::plan_fit(&s.model, level, 2400, 1600, false);
        let mut kept = None;
        let mut whole = Vec::new();
        let mut prims = 0;
        for i in 0..=repeat {
            let from = Instant::now();
            let (d, k) = render::draw_near_kept(&s.model, level, view, false, None);
            // The first finds what the model works out once.
            if i > 0 {
                whole.push(from.elapsed().as_secs_f64() * 1e3);
            }
            prims = black_box(&d).prims.len();
            kept = Some(k);
        }
        println!("{name} ({pieces} components), {called}: {prims} primitives\n  {:<22}{}", "whole", told(&mut whole));
        for (what, id) in &edits {
            let mut again = Vec::new();
            for i in 0..repeat * 2 {
                let by = if i % 2 == 0 { 60.0 } else { -60.0 };
                s.execute("move", &json!({"ids": [id], "by": [by, 0]}))?;
                let model = Arc::clone(&s.model);
                let from = Instant::now();
                let (d, k) = render::draw_near_kept(&model, level, view, false, kept.take());
                again.push(from.elapsed().as_secs_f64() * 1e3);
                black_box(&d);
                kept = Some(k);
            }
            println!("  {:<22}{}", format!("after {what} moves"), told(&mut again));
        }
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let mut repeat = 15;
    let mut save = None;
    let mut cases = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--repeat" {
            repeat = args.next().and_then(|n| n.parse().ok()).filter(|n| (1..=1000).contains(n)).ok_or("--repeat needs 1 to 1000")?;
        } else if a == "--save" {
            save = Some(args.next().ok_or("--save needs a folder")?);
        } else {
            cases.push(a);
        }
    }
    if cases.is_empty() {
        cases = ["small", "furnished", "bare", "meshes"].map(String::from).to_vec();
    }
    println!("{:<24}{:>8} {:>8}", "ms", "median", "slowest");
    cases.iter().try_for_each(|c| probe(c, repeat, save.as_deref()))
}
