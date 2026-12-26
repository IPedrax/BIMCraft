//! What an edit costs an open schedule: the tower's door, window, wall and structural column schedules asked again after one
//! element of theirs changed, after its undo, and after a change that reaches none of them. Release builds only
//! (docs/performance.md): `cargo run --release -p bimcraft-core --example schedules -- 100`.
use std::hint::black_box;
use std::time::Instant;

use bimcraft_core::{engine::Session, model::Id, schedule};
use serde_json::json;

const REPEATS: usize = 5;

fn ms(f: impl FnOnce() -> Result<(), String>) -> Result<f64, String> {
    let start = Instant::now();
    f()?;
    Ok(start.elapsed().as_secs_f64() * 1000.0)
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples.get(samples.len() / 2).copied().unwrap_or(f64::NAN)
}

fn asked(s: &Session, category: &str) -> Result<usize, String> {
    let (view, sc) = schedule::standard(&s.model, category);
    Ok(black_box(schedule::table_kept(&s.model, view, &sc)?).rows.len())
}

fn first(s: &Session, category: &str) -> Option<Id> {
    s.model.elements.iter().find(|(_, e)| e.category() == category).map(|(id, _)| *id)
}

fn main() -> Result<(), String> {
    let storeys: u32 = std::env::args().nth(1).map_or(Ok(100), |a| a.parse().map_err(|e| format!("storeys: {e}")))?;
    let mut s = Session::new();
    s.execute("tower", &json!({"storeys": storeys}))?;
    println!("{storeys} storeys, {} elements", s.model.elements.len());
    println!("| Schedule | Rows | First, ms | After an edit of one of its elements | After the undo | After a pipe is moved |");
    println!("|---|---|---|---|---|---|");
    let other = first(&s, "pipe").or_else(|| first(&s, "beam")).ok_or("nothing else to move")?;
    for category in ["door", "window", "wall", "structuralcolumn"] {
        let id = first(&s, category).ok_or_else(|| format!("no {category}"))?;
        let mut rows = 0;
        let whole = ms(|| {
            rows = asked(&s, category)?;
            Ok(())
        })?;
        let (mut edits, mut undos, mut others) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..REPEATS {
            s.execute("move", &json!({"ids": [id], "by": [10, 0]}))?;
            edits.push(ms(|| asked(&s, category).map(|_| ()))?);
            s.execute("undo", &json!({}))?;
            undos.push(ms(|| asked(&s, category).map(|_| ()))?);
            s.execute("move", &json!({"ids": [other], "by": [10, 0]}))?;
            others.push(ms(|| asked(&s, category).map(|_| ()))?);
            s.execute("undo", &json!({}))?;
            asked(&s, category)?;
        }
        println!("| {category} | {rows} | {whole:.1} | {:.1} | {:.1} | {:.1} |", median(edits), median(undos), median(others));
    }
    Ok(())
}
