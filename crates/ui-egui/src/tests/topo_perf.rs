//! A big ground worked on through the window, every step timed ([big grounds](../../../../docs/areas/site.md#big-grounds)).
//! By hand, in release: `TOPO_N` points, `TOPO_SUBS` sub-divisions (for `TOPO_BUDGET` seconds at most), and `TOPO_DUMP`, a
//! folder for its pictures.

use super::*;
use std::time::{Duration, Instant};

fn env(k: &str, d: usize) -> usize {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}
fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
/// The memory it holds, GB; 0 where there is no `ps` to ask.
fn rss() -> f64 {
    let Ok(out) = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output() else { return 0.0 };
    String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().unwrap_or(0.0) / 1048576.0
}
fn say(what: &str, d: Duration) {
    eprintln!("[{:>6.1} GB] {what}: {:.1} ms", rss(), ms(d));
}
fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let c = Instant::now();
    let r = f();
    say(what, c.elapsed());
    r
}
/// Frames, one for each cursor place: the median and the worst.
fn hover(h: &mut Harness<BimApp>, what: &str, at: &[Pos2]) {
    let mut all: Vec<f64> = Vec::new();
    let begun = Instant::now();
    for p in at {
        h.event(Event::PointerMoved(*p));
        let c = Instant::now();
        h.step();
        all.push(ms(c.elapsed()));
        if begun.elapsed() > Duration::from_secs(90) {
            break;
        }
    }
    let first = all[0];
    if all.iter().any(|t| *t > 300.0) {
        eprintln!("    frame by frame: {}", all.iter().map(|t| format!("{t:.0}")).collect::<Vec<_>>().join(" "));
    }
    all.sort_by(f64::total_cmp);
    eprintln!(
        "[{:>6.1} GB] {what}: a frame {:.1} ms median, {:.1} worst, {first:.1} first ({} frames)",
        rss(),
        all[all.len() / 2],
        all[all.len() - 1],
        all.len()
    );
}
fn around(c: Pos2, n: usize) -> Vec<Pos2> {
    (0..n).map(|k| c + vec2(7.3 * k as f32 - 40.0, 3.1 * k as f32 - 20.0)).collect()
}
fn shot(h: &mut Harness<BimApp>, name: &str) {
    let Ok(folder) = std::env::var("TOPO_DUMP") else { return };
    let c = Instant::now();
    match h.render() {
        Ok(i) => i.save(std::path::Path::new(&folder).join(format!("{name}.png"))).unwrap(),
        Err(e) => eprintln!("no picture {name}: {e}"),
    }
    say(&format!("(picture {name})"), c.elapsed());
}
fn wheel(h: &mut Harness<BimApp>, at: Pos2, up: f32) {
    h.hover_at(at);
    h.step();
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, up),
        modifiers: Modifiers::NONE,
        phase: TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    h.step();
}
/// The shape point nearest plan place `q`.
fn nearest(h: &Harness<BimApp>, id: Id, q: P2) -> P2 {
    let Some(Element::Toposolid(t)) = h.state().session.model.elements.get(id) else { panic!("no ground") };
    t.shape.points.iter().map(|p| p.at).min_by(|a, b| a.dist(q).total_cmp(&b.dist(q))).unwrap()
}
/// A drag held and let go, each part timed.
fn timed_drag(h: &mut Harness<BimApp>, what: &str, a: Pos2, b: Pos2) {
    h.hover_at(a);
    h.step();
    h.event(button(a, true));
    timed(&format!("{what}: press"), || h.step());
    let path: Vec<Pos2> = (1..=10).map(|k| a + (b - a) * (k as f32 / 10.0)).collect();
    hover(h, &format!("{what}: held, moving"), &path);
    let steps = h.state().session.history().len();
    h.event(button(b, false));
    timed(&format!("{what}: let go (the edit)"), || h.step());
    timed(&format!("{what}: the frame after"), || h.step());
    timed(&format!("{what}: settled"), || h.run_ok());
    eprintln!("    commands made: {}; status: {}", h.state().session.history().len() - steps, h.state().status.text);
}

#[test]
#[ignore = "a timing, by hand in release"]
fn a_big_ground_worked_on_in_the_window() {
    let (n, subs) = (env("TOPO_N", 19_000), env("TOPO_SUBS", 50));
    let side = (n as f64).sqrt().floor() as usize;
    let mut seed = 7u64;
    let mut unit = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    // A point every 2 m or so, on rolling ground, in metres.
    let mut csv = String::new();
    for i in 0..side {
        for j in 0..side {
            let (x, y) = (i as f64 * 2.0 + unit() * 0.6, j as f64 * 2.0 + unit() * 0.6);
            let z = 10.0 + 4.0 * (x / 60.0).sin() + 3.0 * (y / 45.0).cos() + unit() * 0.12;
            csv.push_str(&format!("{x:.3},{y:.3},{z:.3}\n"));
        }
    }
    let file = std::env::temp_dir().join(format!("topo-{n}-{}.csv", std::process::id()));
    std::fs::write(&file, &csv).unwrap();
    eprintln!("== {} points, {:.1} MB of CSV, {} m square, {subs} sub-divisions", side * side, csv.len() as f64 / 1e6, side * 2);
    let mut h = app_wide("");
    press(&mut h, "Site");
    press(&mut h, "Create from Import");
    type_into(&mut h, "Points file", file.to_str().unwrap());
    type_into(&mut h, "Simplify within", "0");
    pick(&mut h, Role::CheckBox, "Drop outliers");
    timed("import (OK in the box, to the plan drawn)", || press(&mut h, "OK"));
    std::fs::remove_file(&file).ok();
    eprintln!("    status: {}", h.state().status.text);
    let ground = ids(&h, "toposolid")[0];
    let Some(Element::Toposolid(t)) = h.state().session.model.elements.get(ground) else { panic!() };
    eprintln!("    the toposolid holds {} points", t.shape.points.len());
    timed("Zoom to Fit", || {
        h.get_by_label("Zoom to Fit").click();
        h.run_ok();
    });
    let middle = h.state().screen(P2(0.0, 0.0));
    hover(&mut h, "plan, plain Modify, cursor over it", &around(middle, 12));
    shot(&mut h, &format!("{n}-plan"));

    // Sub-divisions, each sketched and finished: 5 m squares on a grid over the middle of it.
    let across = (subs as f64).sqrt().ceil() as usize;
    let pitch = (side as f64 * 2000.0 * 0.8 / across as f64).min(40_000.0);
    let size = (pitch * 0.5).min(12_000.0);
    let (mut made, begun, mut finishes) = (0, Instant::now(), Vec::new());
    for k in 0..subs {
        let c = Instant::now();
        h.state_mut().selection = vec![ground];
        h.step();
        press(&mut h, "Site");
        press(&mut h, "Sub-Divide");
        press(&mut h, "Rectangle");
        let at =
            P2(((k % across) as f64 - across as f64 / 2.0) * pitch + 1000.0, ((k / across) as f64 - across as f64 / 2.0) * pitch + 1000.0);
        click(&mut h, at);
        click(&mut h, at + P2(size, size));
        let sketched = c.elapsed();
        let c = Instant::now();
        press(&mut h, "Finish Edit Mode");
        finishes.push(ms(c.elapsed()));
        if h.state().sketch.is_some() {
            eprintln!("    refused: {}", h.state().status.text);
            press(&mut h, "Cancel Edit Mode");
        } else {
            made += 1;
        }
        if k < 3 || (k + 1) % 25 == 0 {
            eprintln!("[{:>6.1} GB] sub-division {}: sketched {:.0} ms, finished {:.0} ms", rss(), k + 1, ms(sketched), finishes[k]);
        }
        if begun.elapsed() > Duration::from_secs(env("TOPO_BUDGET", 600) as u64) {
            eprintln!("    out of time for more sub-divisions");
            break;
        }
    }
    eprintln!("    {made} sub-divisions in {:.1} s; status: {}", begun.elapsed().as_secs_f64(), h.state().status.text);
    hover(&mut h, "plan with sub-divisions, plain Modify", &around(middle, 12));
    shot(&mut h, &format!("{n}-subs"));

    // Modify Sub Elements in the plan, whole and near.
    h.state_mut().selection = vec![ground];
    timed("select the ground", || h.run_ok());
    topmost(&mut h, "Modify | Toposolids");
    timed("Modify Sub Elements on", || press(&mut h, "Modify Sub Elements"));
    hover(&mut h, "plan, Modify Sub Elements, whole", &around(middle, 12));
    for _ in 0..60 {
        let q = P2(0.0, 0.0);
        let px = h.state().screen(q + P2(2000.0, 0.0)).distance(h.state().screen(q));
        if px > 60.0 {
            break;
        }
        let at = h.state().screen(q);
        wheel(&mut h, at, 120.0);
    }
    h.run_ok();
    let middle = h.state().screen(P2(0.0, 0.0));
    hover(&mut h, "plan, Modify Sub Elements, near", &around(middle, 12));
    shot(&mut h, &format!("{n}-near"));
    // A point clear of the squares, and one under a square.
    for (what, q) in [
        ("a point of the ground", P2(-3000.0, -3000.0)),
        ("the same place again", P2(-5000.0, -3500.0)),
        ("a point under a sub-division", P2(3000.0, 3000.0)),
    ] {
        let p = nearest(&h, ground, q);
        let (a, b) = (h.state().screen(p), h.state().screen(p + P2(700.0, 500.0)));
        timed_drag(&mut h, &format!("plan, {what}"), a, b);
    }
    timed("Undo", || {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_ok();
    });
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);

    // The same in 3D, on the graphics card.
    match crate::gpu::headless() {
        Some(gpu) => h.state_mut().card = crate::gpu::Card::with(gpu),
        None => eprintln!("no graphics card"),
    }
    timed("Default 3D View, first drawn", || press(&mut h, "Default 3D View"));
    eprintln!("    on the card: {} {:?}", h.state().orbit.on_card, h.state().card.note);
    let centre = h.state().orbit.rect.center();
    hover(&mut h, "3D, plain Modify", &around(centre, 12));
    shot(&mut h, &format!("{n}-3d"));
    h.state_mut().selection = vec![ground];
    h.run_ok();
    topmost(&mut h, "Modify | Toposolids");
    timed("3D, Modify Sub Elements on", || press(&mut h, "Modify Sub Elements"));
    hover(&mut h, "3D, Modify Sub Elements, whole", &around(centre, 12));
    for _ in 0..60 {
        let c = [0.0, 0.0, 10_000.0];
        let px = h.state().screen3([2000.0, 0.0, 10_000.0]).distance(h.state().screen3(c));
        if px > 60.0 {
            break;
        }
        let at = h.state().screen3(c);
        wheel(&mut h, at, 120.0);
    }
    h.run_ok();
    hover(&mut h, "3D, Modify Sub Elements, near", &around(centre, 12));
    shot(&mut h, &format!("{n}-3d-near"));
    let p = nearest(&h, ground, P2(-3000.0, -3000.0));
    let m = &h.state().session.model;
    let f = m.shapeable(ground).unwrap();
    let z = m.shape_tops(&f)(p);
    let a = h.state().screen3([p.0, p.1, z]);
    timed_drag(&mut h, "3D, a point raised", a, a - vec2(0.0, 40.0));
    timed_drag(&mut h, "3D, and again", a - vec2(0.0, 40.0), a);
    shot(&mut h, &format!("{n}-3d-after"));
    eprintln!("== done, {:.1} GB", rss());
}
