//! How long a profile locked to its planes costs where it is swept: a 1x board's profile, once drawn as numbers and once
//! locked to labelled planes (so every build of its sweeps solves its dimensions), swept along many walls, then the 3D
//! scene, a plan and a section of them made. Ignored: it times, it doesn't check; run it with `--ignored --nocapture`.

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use bimcraft_core::engine::Session;
    use bimcraft_core::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT};
    use bimcraft_core::render::{self, View};
    use bimcraft_core::view3d::Scene;
    use serde_json::{Value, json};

    const INCH: f64 = 25.4;
    const FACE: &str = "44444444-4444-4444-8444-000000000001";
    const TOP: &str = "44444444-4444-4444-8444-000000000002";
    const LINES: [&str; 4] = [
        "55555555-5555-4555-8555-000000000001",
        "55555555-5555-4555-8555-000000000002",
        "55555555-5555-4555-8555-000000000003",
        "55555555-5555-4555-8555-000000000004",
    ];

    fn run(s: &mut Session, c: &str, p: Value) -> Value {
        s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
    }

    /// The board, `locked` to its planes (Thickness and Width labelled) or drawn as numbers alone.
    fn board(name: &str, locked: bool) -> Value {
        let (t, w) = (0.75 * INCH, 3.5 * INCH);
        let plane = |g: &str, n: &str, a: [f64; 3], b: [f64; 3]| json!({"guid": g, "name": n, "start": a, "end": b, "up": [0, 0, 1]});
        let lock = |a: Value, l: &str| json!({"view": "plan", "refs": [a, {"profile": l}], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 0}], "alignment": true});
        let mut f = json!({
            "name": name, "category": "profile",
            "parameters": [{"name": "Thickness", "kind": "length", "value": t}, {"name": "Width", "kind": "length", "value": w}],
            "types": {"1x4": {}},
            "ref_planes": [plane(FACE, "Face", [t, -1000.0, 0.0], [t, 1000.0, 0.0]), plane(TOP, "Top", [-1000.0, w, 0.0], [1000.0, w, 0.0])],
            "profile": [
                {"guid": LINES[0], "start": [0, 0], "end": [t, 0]},
                {"guid": LINES[1], "start": [t, 0], "end": [t, w]},
                {"guid": LINES[2], "start": [t, w], "end": [0, w]},
                {"guid": LINES[3], "start": [0, w], "end": [0, 0]}
            ]
        });
        if locked {
            f["dimensions"] = json!([
                {"view": "plan", "refs": [{"plane": CENTER_LEFT_RIGHT}, {"plane": FACE}], "at": [0, -50, 0], "label": "Thickness"},
                {"view": "plan", "refs": [{"plane": CENTER_FRONT_BACK}, {"plane": TOP}], "at": [-50, 0, 0], "label": "Width"},
                lock(json!({"plane": CENTER_LEFT_RIGHT}), LINES[3]),
                lock(json!({"plane": CENTER_FRONT_BACK}), LINES[0]),
                lock(json!({"plane": FACE}), LINES[1]),
                lock(json!({"plane": TOP}), LINES[2])
            ]);
        }
        f
    }

    /// Seconds `f` takes.
    fn timed<T>(f: impl FnOnce() -> T) -> (T, f64) {
        let t = Instant::now();
        let r = f();
        (r, t.elapsed().as_secs_f64())
    }

    #[test]
    #[ignore = "times a locked profile's sweeps on many walls: run with --ignored --nocapture"]
    fn a_locked_profile_swept_along_many_walls_timed_against_one_drawn_as_numbers() {
        let walls = 200;
        for locked in [false, true] {
            let mut s = Session::new();
            run(&mut s, "family", board("Board", locked));
            let mut ids = Vec::new();
            for k in 0..walls {
                let (x, y) = ((k % 20) as f64 * 6000.0, (k / 20) as f64 * 6000.0);
                let r = run(&mut s, "wall", json!({"points": [[x, y], [x + 4000.0, y]], "height": 3000}));
                ids.push(r["ids"][0].as_u64().unwrap());
            }
            let (_, sweep) = timed(|| run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Board", "type": "1x4", "height": 2400})));
            let (_, scene) = timed(|| Scene::new(&s.model));
            let level = s.model.levels()[0].0;
            let view = View { angle: 0.0, scale: 0.01, cx: 57000.0, cy: 27000.0, width: 1600, height: 1000 };
            let (_, plan) = timed(|| render::draw(&s.model, level, view));
            let section = run(&mut s, "section", json!({"start": [2000, -1000], "end": [2000, 1000]}))["id"].as_u64().unwrap();
            let fit = render::section_fit(&s.model, section, 1600, 1000);
            let (_, cut) = timed(|| render::section(&s.model, section, fit));
            let edit = timed(|| run(&mut s, "family", json!({"name": "Board", "types": {"1x4": {"Width": 5.5 * INCH}}}))).1;
            println!(
                "{} board on {walls} walls: wall_sweep {sweep:.3} s, 3D scene {scene:.3} s, plan {plan:.3} s, section {cut:.3} s, a type's Width changed {edit:.3} s",
                if locked { "locked" } else { "numbers" }
            );
        }
    }
}
