//! Measure CPU UI frames after the initial view is ready; excludes GPU presentation.
use std::time::Instant;

use bimcraft_core::engine::Session;
use bimcraft_ui_egui::{BimApp, Sheet};
use egui_kittest::Harness;
use serde_json::json;

fn run() -> Result<(), String> {
    let mut s = Session::new();
    s.execute("highrise", &json!({}))?;
    let mut h = Harness::builder()
        .with_size([1280.0, 800.0])
        .with_max_steps(32)
        .build_ui_state(|ui, app: &mut BimApp| app.show(ui), BimApp::new(s));
    h.run();
    let mut report = json!({
        "fixture": "synthetic-highrise",
        "resolution": [1280, 800],
        "threads": std::thread::available_parallelism().map_or(1, |n| n.get()),
        "ms": {}
    });
    for (name, sheet) in [("plan", h.state().sheet), ("3d", Sheet::View3D)] {
        h.state_mut().sheet = sheet;
        h.run();
        for hover in [false, true] {
            let mut frames = Vec::new();
            for i in 0..51 {
                if hover {
                    h.hover_at(egui::pos2(600.0 + i as f32 * 3.0, 400.0));
                }
                h.ctx.request_repaint();
                let start = Instant::now();
                h.step();
                if i > 0 {
                    frames.push(start.elapsed().as_secs_f64() * 1000.0);
                }
            }
            frames.sort_by(f64::total_cmp);
            report["ms"][format!("{name}_{}_median", if hover { "hover" } else { "idle" })] = json!(frames[frames.len() / 2]);
            report["ms"][format!("{name}_{}_p95", if hover { "hover" } else { "idle" })] =
                json!(frames[(frames.len() * 95).div_ceil(100) - 1]);
            report["ms"][format!("{name}_{}_max", if hover { "hover" } else { "idle" })] = json!(frames[frames.len() - 1]);
        }
        // Crossing into another element, back and forth: the frames a change of tint makes, kept apart from those that move
        // within one element. Two points on the fixture's solids stand on different elements.
        let (a, b) = (egui::pos2(480.0, 320.0), egui::pos2(760.0, 500.0));
        let mut frames = Vec::new();
        for i in 0..=50 {
            h.hover_at(if i % 2 == 0 { a } else { b });
            h.ctx.request_repaint();
            let start = Instant::now();
            h.step();
            if i > 0 {
                frames.push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
        frames.sort_by(f64::total_cmp);
        report["ms"][format!("{name}_hover_change_median")] = json!(frames[frames.len() / 2]);
        report["ms"][format!("{name}_hover_change_p95")] = json!(frames[(frames.len() * 95).div_ceil(100) - 1]);
        report["ms"][format!("{name}_hover_change_max")] = json!(frames[frames.len() - 1]);
    }
    println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
