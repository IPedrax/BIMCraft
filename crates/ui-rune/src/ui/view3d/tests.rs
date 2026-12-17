//! A 3D view opened in the window, driven headless: its canvas, the picture the thread makes coming in through the poll, the wheel.

use std::time::{Duration, Instant};

use rune::{Env, Runtime, WheelEvent};

use crate::app::App;
use crate::ui::{poll, view};
use crate::views::ViewKind;

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn until_made(rt: &mut Runtime<App>) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while rt.state.orbit.frame.is_none() || rt.state.views_busy() {
        assert!(Instant::now() < deadline, "the 3D view was not made");
        rt.frame(0.016);
        std::thread::sleep(Duration::from_millis(2));
    }
    for _ in 0..2 {
        rt.frame(0.016);
    }
}

#[test]
fn a_3d_view_has_a_canvas_of_its_own_and_its_picture_comes_in_through_the_poll() {
    let mut rt = window();
    rt.update(|s, _| {
        s.open_view(ViewKind::View3D(None));
    });
    rt.frame(0.0);
    assert!(rt.find("view3d").is_some() && rt.find("plan").is_none() && rt.find("view-pending").is_none());
    until_made(&mut rt);
    assert!(rt.find("view3d-picture").is_some() && rt.find("view3d-world").is_some() && rt.find("view3d-note").is_none());
    assert!(rt.state.orbit.revision >= 1 && rt.state.orbit.error.is_none());
}

#[test]
fn the_wheel_zooms_the_3d_view_and_the_exact_picture_follows() {
    let mut rt = window();
    rt.update(|s, _| {
        s.open_view(ViewKind::View3D(None));
    });
    until_made(&mut rt);
    let (rect, _) = rt.presented("view3d").expect("the canvas");
    let before = rt.state.orbit.camera.map_or(0.0, |c| c.scale);
    rt.wheel_event(WheelEvent::new(0.0, 200.0).at(rect[0] + 300.0, rect[1] + 200.0));
    rt.frame(0.0);
    assert!(rt.state.orbit.camera.map_or(0.0, |c| c.scale) > before, "wheel forward zooms in");
    until_made(&mut rt);
    assert!((rt.state.orbit.live_scale.get() - 1.0).abs() < 1e-6, "the exact picture came in for the camera");
}

#[test]
fn the_top_bar_has_a_projection_button_in_a_3d_view_only_and_a_press_turns_the_view_to_perspective() {
    let mut rt = window();
    assert!(rt.find("projection").is_none(), "a plan has no projection");
    rt.update(|s, _| {
        s.open_view(ViewKind::View3D(None));
    });
    // A mount fades in over 0.3 s, and presses are taken once it has: let the time pass first.
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    let at = rt.find("projection").expect("the top bar's Projection button");
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(rt.state.orbit_perspective_on(), "{:?}", rt.state.message);
}

#[test]
fn the_section_box_has_a_frame_over_the_picture_while_it_is_on_and_a_button_in_the_top_bar() {
    let mut rt = window();
    rt.update(|s, _| {
        s.open_view(ViewKind::View3D(None));
    });
    rt.frame(0.0);
    until_made(&mut rt);
    assert!(rt.find("view3d-box").is_none(), "no box, no frame");
    let at = rt.find("section-box").expect("the top bar's Section Box button");
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(rt.state.orbit_section_box().is_some_and(|b| b.on), "{:?}", rt.state.message);
    assert!(rt.find("view3d-box").is_some(), "its frame is drawn over the picture");
}

#[test]
fn the_wall_selected_alone_has_a_layer_of_handles_over_the_picture() {
    let mut rt = window();
    let wall = rt.state.session.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).expect("a wall");
    rt.update(move |s, _| {
        s.select(vec![wall]);
        s.open_view(ViewKind::View3D(None));
    });
    rt.frame(0.0);
    until_made(&mut rt);
    assert!(rt.find("view3d-handles").is_some(), "{:?}", rt.state.orbit_handles());
    rt.update(|s, _| s.select(Vec::new()));
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(rt.find("view3d-handles").is_none(), "none selected, none drawn");
}

#[test]
fn a_right_click_on_the_3d_view_opens_the_menu_of_the_selection_as_the_plan_has_it() {
    let mut rt = window();
    rt.update(|s, _| {
        s.open_view(ViewKind::View3D(None));
    });
    rt.frame(0.0);
    until_made(&mut rt);
    let at = rt.find("view3d").expect("the canvas");
    rt.secondary_down(at.0, at.1);
    rt.secondary_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    assert!(rt.state.tooling.menu.is_some(), "the menu opens over the 3D view too");
}

#[test]
fn flying_the_keys_are_the_flights_not_a_shortcuts_and_the_window_sees_them_come_up() {
    use rune::{Key, KeyEvent, Mods};
    let mut rt = window();
    rt.on_key = Some(crate::ui::on_key);
    rt.update(|s, _| {
        s.open_view(ViewKind::View3D(None));
    });
    rt.frame(0.0);
    until_made(&mut rt);
    rt.update(|s, _| {
        s.orbit_fly_toggle();
    });
    assert!(rt.state.orbit_flying());
    rt.key(KeyEvent { key: Key::Text("w".into()), mods: Mods::default() });
    rt.frame(0.0);
    assert!(rt.state.orbit_fly_moving() && rt.state.letters.is_empty(), "W flies: it begins no shortcut");
    assert!(rt.key_up(KeyEvent { key: Key::Text("w".into()), mods: Mods::default() }), "the window's root takes the release");
    rt.frame(0.0);
    assert!(!rt.state.orbit_fly_moving());
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.0);
    assert!(!rt.state.orbit_flying(), "Escape lands");
    assert!(rt.find("fly-mode").is_some(), "the top bar has its button");
}
