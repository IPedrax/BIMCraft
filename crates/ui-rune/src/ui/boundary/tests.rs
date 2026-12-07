//! Sketch mode through the window, headless: the palette's tool, the bars over the plan, taps on the canvas, the error box.

use bimcraft_core::engine::Session;
use bimcraft_core::geom::P2;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::App;
use crate::ui::view;

/// An 8 by 6 m box of walls on the first level.
const BOX: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}"#;

fn window() -> Runtime<App> {
    let mut session = Session::new();
    session.script(BOX).expect("the test's project");
    let mut rt = Runtime::new(App::new(session), view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(crate::ui::on_key);
    rt.poll = Some(crate::ui::poll);
    frames(&mut rt);
    // Zoomed out, so the box stands clear of the bars at the plan's top left.
    rt.update(|s, _| s.zoom_by(0.5));
    frames(&mut rt);
    rt
}

fn frames(rt: &mut Runtime<App>) {
    for _ in 0..3 {
        rt.frame(0.0);
    }
}

fn tap_at(rt: &mut Runtime<App>, at: (f32, f32)) {
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    frames(rt);
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let at = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    tap_at(rt, at);
}

/// A tap on the plan at a model point.
fn click(rt: &mut Runtime<App>, p: P2) {
    let (ox, oy) = rt.presented("plan").map_or((0.0, 0.0), |(r, _)| (r[0], r[1]));
    let (w, h) = rt.state.size;
    let (x, y) = rt.state.camera.view(w, h).px(p);
    tap_at(rt, (ox + x, oy + y));
}

fn count(rt: &Runtime<App>, category: &str) -> usize {
    rt.state.session.model.elements.iter().filter(|(_, e)| e.category() == category).count()
}

fn there(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

#[test]
fn the_shaft_tool_shows_the_sketchs_bars_and_a_rectangle_and_finish_make_a_shaft() {
    let mut rt = window();
    tap(&mut rt, "tool-shaft");
    assert!(there(&rt, "boundary-bar") && there(&rt, "options-bar"), "{:?}", rt.state.message);
    tap(&mut rt, "boundary-shape-rectangle");
    click(&mut rt, P2(3000.0, 2000.0));
    click(&mut rt, P2(5000.0, 4000.0));
    assert!(there(&rt, "plan-sketch"));
    tap(&mut rt, "boundary-finish");
    assert_eq!(count(&rt, "shaft"), 1, "{:?}", rt.state.message);
    assert!(!there(&rt, "boundary-bar") && !there(&rt, "plan-sketch"));
}

#[test]
fn a_refused_finish_says_why_over_the_plan_and_cancel_leaves() {
    let mut rt = window();
    tap(&mut rt, "tool-floor");
    assert!(!there(&rt, "boundary-error"));
    tap(&mut rt, "boundary-finish");
    assert!(there(&rt, "boundary-error"), "{:?}", rt.state.message);
    tap(&mut rt, "boundary-cancel");
    assert!(!there(&rt, "boundary-bar") && count(&rt, "floor") == 0);
}

#[test]
fn a_selected_floor_offers_edit_boundary_and_the_keys_are_the_sketchs() {
    let mut rt = window();
    tap(&mut rt, "tool-floor");
    tap(&mut rt, "boundary-walls-outline");
    tap(&mut rt, "boundary-finish");
    assert_eq!(count(&rt, "floor"), 1, "{:?}", rt.state.message);
    assert!(there(&rt, "boundary-edit"), "the floor made is selected");
    tap(&mut rt, "boundary-edit");
    assert!(there(&rt, "boundary-bar"));
    // Delete with nothing picked, and Escape twice (the tool, then nothing), leave the floor and the sketch alone.
    for key in [Key::Delete, Key::Escape, Key::Escape] {
        rt.key(KeyEvent { key, mods: Mods::default() });
        frames(&mut rt);
    }
    assert!(there(&rt, "boundary-bar") && count(&rt, "floor") == 1);
    tap(&mut rt, "boundary-cancel");
    assert_eq!(rt.state.selection.len(), 1);
}

#[test]
fn the_ceiling_tools_bar_offers_to_sketch_it() {
    let mut rt = window();
    tap(&mut rt, "tool-ceiling");
    assert!(!there(&rt, "boundary-bar"), "a click in a room still makes one");
    tap(&mut rt, "bar-sketch-ceiling");
    assert!(there(&rt, "boundary-bar"));
}
