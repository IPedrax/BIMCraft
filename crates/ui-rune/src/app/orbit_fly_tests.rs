//! Fly mode of the 3D view through the app, with no window: FY begins it over the picture's camera, the keys held fly it frame by frame,
//! the drag looks round, and Escape, FY or a dialog end it.

use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods};

use crate::app::App;
use crate::views::ViewKind;

fn key(text: &str) -> KeyEvent {
    KeyEvent { key: Key::Text(text.to_string()), mods: Mods::default() }
}

fn escape() -> KeyEvent {
    KeyEvent { key: Key::Escape, mods: Mods::default() }
}

fn type_letters(app: &mut App, letters: &str, from: f64) {
    for (i, c) in letters.chars().enumerate() {
        app.tick(from + 0.1 * i as f64);
        app.type_key(c);
    }
}

/// A 3D view that has its picture, so it has a camera, and is flown.
fn flying() -> App {
    let mut app = App::sample();
    assert!(app.open_view(ViewKind::View3D(None)));
    let deadline = Instant::now() + Duration::from_secs(120);
    while app.orbit.camera.is_none() || app.orbit.frame.is_none() {
        app.poll_views();
        assert!(Instant::now() < deadline, "the 3D view did not answer");
        std::thread::sleep(Duration::from_millis(2));
    }
    type_letters(&mut app, "FY", 0.0);
    app
}

/// Frames of 16 ms from `from`, each flying what is held.
fn fly_for(app: &mut App, from: f64, frames: usize) {
    for i in 0..frames {
        app.tick(from + 0.016 * i as f64);
        app.orbit_fly_tick();
    }
}

#[test]
fn fy_turns_a_parallel_view_to_perspective_and_the_keys_fly_it_until_they_come_up() {
    let mut app = App::sample();
    assert!(app.open_view(ViewKind::View3D(None)));
    assert!(!app.orbit_perspective_on() && !app.orbit_flying());
    type_letters(&mut app, "FY", 0.0);
    assert!(app.orbit_flying() && app.orbit_perspective_on(), "a parallel view has no eye to fly: {:?}", app.message);
    assert!(app.message.as_deref().is_some_and(|m| m.contains("W A S D")), "the status bar says how: {:?}", app.message);
}

#[test]
fn w_flies_forward_and_stops_when_it_comes_up_and_escape_lands() {
    let mut app = flying();
    let before = app.orbit.camera.expect("a camera");
    assert!(app.orbit_fly_key(&key("w")) && app.orbit_fly_moving());
    fly_for(&mut app, 10.0, 6);
    let moved = app.orbit.camera.expect("a camera");
    assert_ne!(moved.target, before.target, "it flew");
    assert_eq!((moved.azimuth, moved.elevation), (before.azimuth, before.elevation), "straight ahead: the view did not turn");
    assert!(app.orbit_fly_key_up(&key("w")) && !app.orbit_fly_moving());
    fly_for(&mut app, 11.0, 3);
    assert_eq!(app.orbit.camera, Some(moved), "no key is down: it stays");
    assert!(app.orbit_fly_key(&escape()) && !app.orbit_flying(), "Escape leaves it");
    assert!(!app.orbit_fly_key(&key("w")), "and the keys are the window's again");
}

#[test]
fn ctrl_and_a_key_that_is_not_a_fly_key_are_not_the_flights() {
    let mut app = flying();
    assert!(!app.orbit_fly_key(&KeyEvent { key: Key::Text("w".into()), mods: Mods { ctrl: true, ..Mods::default() } }));
    assert!(!app.orbit_fly_key(&key("x")) && !app.orbit_fly_key(&KeyEvent { key: Key::Tab, mods: Mods::default() }));
    assert!(!app.orbit_fly_moving(), "nothing is held");
}

#[test]
fn a_drag_looks_round_the_eye_standing_still_and_the_wheel_sets_the_speed() {
    let mut app = flying();
    let before = app.orbit.camera.expect("a camera");
    let eye = before.eye().expect("an eye");
    assert!(app.orbit_fly_begin() && app.orbit_fly_look((40.0, 0.0)) && app.orbit_fly_look((80.0, 0.0)));
    fly_for(&mut app, 10.0, 1);
    let turned = app.orbit.camera.expect("a camera");
    assert_ne!(turned.azimuth, before.azimuth, "it looks round");
    assert!(turned.eye().expect("an eye").iter().zip(eye).all(|(a, b)| (a - b).abs() < 1e-6), "the eye stood still");
    assert!(app.orbit_fly_look((f32::NAN, 0.0)), "a point that is no number turns nothing");
    let speed = app.orbit.fly.expect("flying").speed;
    assert!(app.orbit_fly_wheel((0.002f32 * 100.0).exp()));
    assert!(app.orbit.fly.expect("flying").speed > speed, "the wheel forward flies faster");
}

#[test]
fn fy_again_or_a_dialog_ends_it_and_a_plan_says_the_3d_view_flies() {
    let mut app = flying();
    type_letters(&mut app, "FY", 20.0);
    assert!(!app.orbit_flying(), "FY again lands");
    type_letters(&mut app, "FY", 30.0);
    assert!(app.orbit_flying());
    app.toggle_find();
    assert!(app.orbit_fly_tick() && !app.orbit_flying(), "a dialog takes the keys: the flight ends");

    let mut plan = App::sample();
    type_letters(&mut plan, "FY", 0.0);
    assert!(!plan.orbit_flying() && plan.message.as_deref().is_some_and(|m| m.contains("3D view")), "{:?}", plan.message);
}
