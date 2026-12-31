//! Release-mode probe of the routing solver's step after a command: one pipe moved among 5,000 joined by elbows, against
//! the same move among 5,000 pipes of a type without fittings. `cargo run --release -p bimcraft-core --example routing_bench`.
use std::time::Instant;

use bimcraft_core::engine::Session;
use serde_json::json;

/// 50 zigzags of 100 pipes each, of `kind`, and the id of a pipe in the middle of the first.
fn model(kind: &str) -> Result<(Session, u64), String> {
    let mut s = Session::new();
    let mut middle = 0;
    for row in 0..50 {
        let y0 = f64::from(row) * 10_000.0;
        let points: Vec<[f64; 2]> = (0..=100).map(|i| [f64::from(i) * 1000.0, y0 + if i % 2 == 0 { 0.0 } else { 1000.0 }]).collect();
        let mut p = json!({"points": points, "type": kind});
        if kind != "PVC 50" {
            p["size"] = json!(50);
        }
        let r = s.execute("pipe", &p)?;
        if row == 0 {
            middle = r["ids"][50].as_u64().ok_or("no ids")?;
        }
    }
    Ok((s, middle))
}

fn probe(kind: &str) -> Result<(usize, f64), String> {
    let (mut s, id) = model(kind)?;
    let fittings =
        s.model.elements.values().filter(|e| matches!(e, bimcraft_core::model::Element::Component(c) if c.fitting.is_some())).count();
    let mut times = Vec::new();
    for k in 0..20 {
        let dy = if k % 2 == 0 { 100.0 } else { -100.0 };
        let start = Instant::now();
        s.execute("move", &json!({"ids": [id], "by": [0, dy]}))?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    Ok((fittings, times[times.len() / 2]))
}

fn main() {
    for kind in ["PVC Water", "PVC 50"] {
        match probe(kind) {
            Ok((fittings, ms)) => println!("{kind}: 5000 pipes, {fittings} fittings: one move {ms:.2} ms (median of 20)"),
            Err(e) => println!("{kind}: {e}"),
        }
    }
}
