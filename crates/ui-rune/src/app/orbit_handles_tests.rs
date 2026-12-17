//! The handles of the wall selected alone in a 3D view through the app, with no window: found on the picture's camera, dragged, and let
//! go as the core's command.

use std::time::{Duration, Instant};

use bimcraft_core::handles::Handle;
use serde_json::json;

use crate::app::App;
use crate::views::ViewKind;

/// A wall of its own, away from the house, selected alone and shown in a 3D view whose picture has come in.
fn with_a_wall_in_3d() -> (App, u64) {
    let mut app = App::sample();
    let made = app.session.execute("wall", &json!({"points": [[0, -9000], [4000, -9000]]}));
    let wall = made.expect("a wall")["ids"][0].as_u64().expect("its id");
    app.settle();
    app.select(vec![wall]);
    assert!(app.open_view(ViewKind::View3D(None)));
    let deadline = Instant::now() + Duration::from_secs(120);
    while app.orbit.camera.is_none() || app.orbit.frame.is_none() {
        app.poll_views();
        assert!(Instant::now() < deadline, "the 3D view did not answer");
        std::thread::sleep(Duration::from_millis(2));
    }
    (app, wall)
}

fn at(app: &App, p: [f64; 3]) -> (f32, f32) {
    let (x, y, _) = app.orbit.camera.expect("a camera").project(p);
    (x as f32, y as f32)
}

fn stand(app: &App, h: Handle) -> [f64; 3] {
    app.orbit_handles().into_iter().find(|(k, _)| *k == h).map(|(_, p)| p).expect("the handle")
}

#[test]
fn a_wall_selected_alone_has_its_ends_and_its_top_and_base_in_a_3d_view_and_nothing_in_a_plan() {
    let (mut app, wall) = with_a_wall_in_3d();
    let kinds: Vec<Handle> = app.orbit_handles().into_iter().map(|(h, _)| h).collect();
    for h in [Handle::Start, Handle::End, Handle::Top, Handle::Base] {
        assert!(kinds.contains(&h), "{h:?} in {kinds:?}");
    }
    let other = app.session.model.elements.iter().map(|(id, _)| *id).find(|id| *id != wall).expect("another element");
    app.select(vec![wall, other]);
    assert!(app.orbit_handles().is_empty(), "two selected have none");
    app.select(vec![wall]);
    assert!(app.open_view(ViewKind::Plan(app.level.expect("a level"))));
    assert!(app.orbit_handles().is_empty(), "a plan has the plan's grips instead");
}

#[test]
fn the_handle_under_the_pointer_is_found_and_hot_and_one_far_off_is_not() {
    let (mut app, _) = with_a_wall_in_3d();
    let end = stand(&app, Handle::End);
    let p = at(&app, end);
    assert_eq!(app.orbit_handle_at(p).map(|(h, _)| h), Some(Handle::End));
    assert_eq!(app.orbit_handle_at((p.0 + 300.0, p.1 + 300.0)), None);
    assert_eq!(app.orbit_handle_at((f32::NAN, 1.0)), None);
    app.orbit_hover(p.0, p.1);
    assert_eq!(app.orbit.handle_hot, Some(Handle::End));
    app.orbit_leave();
    assert_eq!(app.orbit.handle_hot, None);
}

#[test]
fn dragging_a_wall_s_end_shows_the_wall_as_it_would_stand_and_letting_go_moves_that_end_through_the_engine() {
    let (mut app, wall) = with_a_wall_in_3d();
    let end = stand(&app, Handle::End);
    let from = at(&app, end);
    assert!(app.orbit_grip_press(from) && app.orbit.handle_held.is_some());
    let to = at(&app, [end[0] + 1000.0, end[1], end[2]]);
    assert!(app.orbit_grip_drag(to));
    let (place, z) = app.orbit.handle_now.expect("where it would go");
    assert!((place.0 - (end[0] + 1000.0)).abs() <= 20.0 && (place.1 - end[1]).abs() <= 20.0 && z == end[2], "{place:?} {z}");
    assert!(!app.orbit_handle_preview().is_empty(), "the wall as it would stand");
    let before = app.session.model.wall(wall).map(|w| w.end).expect("the wall");
    assert!((before.0 - end[0]).abs() < 1.0, "the project is as it was until it is let go");
    assert!(app.orbit_grip_release(to));
    assert!(app.orbit.handle_held.is_none() && app.orbit.handle_now.is_none());
    let moved = app.session.model.wall(wall).map(|w| w.end).expect("the wall");
    assert!((moved.0 - (end[0] + 1000.0)).abs() <= 20.0, "{moved:?}");
}

#[test]
fn dragging_a_wall_s_top_up_raises_it_and_a_drag_that_goes_nowhere_or_is_given_up_changes_nothing() {
    let (mut app, wall) = with_a_wall_in_3d();
    let top = stand(&app, Handle::Top);
    let from = at(&app, top);
    let snap = |app: &App| serde_json::to_value(app.session.model.wall(wall)).expect("the wall as json");
    let before = snap(&app);
    assert!(app.orbit_grip_press(from));
    let to = at(&app, [top[0], top[1], top[2] + 800.0]);
    assert!(app.orbit_grip_drag(to));
    assert!(app.orbit_grip_release(to));
    assert_ne!(snap(&app), before, "the wall's top moved: {:?}", app.message);
    assert!(stand(&app, Handle::Top)[2] > top[2], "and its top handle stands higher");
    // Let go where it began: no command, so no undo step either.
    let top = stand(&app, Handle::Top);
    let from = at(&app, top);
    let before = snap(&app);
    assert!(app.orbit_grip_press(from) && app.orbit_grip_release(from));
    assert_eq!(snap(&app), before, "let go where it began: no command");
    // Escape lets a held handle go, and a point that is no number is ignored.
    assert!(app.orbit_grip_press(from));
    assert!(app.orbit_grip_drag((f32::NAN, 2.0)));
    assert!(app.orbit.handle_now.is_none());
    assert!(app.escape() && app.orbit.handle_held.is_none());
    assert!(!app.orbit_grip_press((5.0, 5.0)) && !app.orbit_grip_release((5.0, 5.0)));
}
