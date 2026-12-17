//! A camera view keeps where it was left: written back once the camera has been still, one step each time.

use std::time::{Duration, Instant};

use bimcraft_core::model::Element;
use serde_json::json;

use crate::app::App;
use crate::views::ViewKind;

/// A project with a camera view, shown, with its picture in.
fn camera_view() -> (App, u64) {
    let mut app = App::sample();
    let made = app
        .session
        .execute("camera", &json!({"eye": [12000, -9000, 1600], "target": [4000, 3000, 1200], "lens": 35}))
        .expect("a camera view");
    let id = made["id"].as_u64().expect("its id");
    assert!(app.open_view(ViewKind::View3D(Some(id))));
    let deadline = Instant::now() + Duration::from_secs(120);
    while app.orbit.camera.is_none() || app.orbit.frame.is_none() {
        app.poll_views();
        assert!(Instant::now() < deadline, "the 3D view did not answer");
        std::thread::sleep(Duration::from_millis(2));
    }
    (app, id)
}

fn stored(app: &App, id: u64) -> bimcraft_core::model::ViewCamera {
    match app.session.model.elements.get(id) {
        Some(Element::View3D(v)) => v.camera.expect("a camera"),
        other => panic!("a 3D view: {other:?}"),
    }
}

/// Frames from `from` for `seconds`: the camera settles, or is written back.
fn settle(app: &mut App, from: f64, seconds: f64) -> bool {
    let mut wrote = false;
    let mut t = from;
    while t < from + seconds {
        app.tick(t);
        wrote |= app.orbit_camera_settle().0;
        t += 0.1;
    }
    wrote
}

#[test]
fn a_camera_view_that_stands_where_its_camera_is_writes_nothing() {
    let (mut app, _) = camera_view();
    let steps = app.session.history().len();
    assert!(!settle(&mut app, 0.0, 3.0));
    assert_eq!(app.session.history().len(), steps, "no step to undo");
}

#[test]
fn a_camera_moved_by_the_hand_is_kept_once_it_has_been_still_and_as_one_step() {
    let (mut app, id) = camera_view();
    let before = stored(&app, id);
    app.orbit_zoom(400.0, 300.0, 1.5);
    let steps = app.session.history().len();
    assert!(!settle(&mut app, 0.0, 0.3), "not before it has been still for a moment");
    assert!(settle(&mut app, 0.3, 2.0), "then it is written back");
    assert_eq!(app.session.history().len(), steps + 1, "one step to undo");
    let now = stored(&app, id);
    assert_ne!((now.eye, now.target), (before.eye, before.target), "the model has the camera where the hand left it");
    assert!(!settle(&mut app, 3.0, 3.0), "and a camera that has not moved since is not written again");
    assert_eq!(app.session.history().len(), steps + 1);
}

#[test]
fn nothing_is_written_while_a_press_moves_the_camera_or_a_flight_is_on_and_the_default_3d_keeps_none() {
    let (mut app, id) = camera_view();
    let before = stored(&app, id);
    app.orbit_grab((100.0, 100.0), false);
    app.orbit_drag(40.0, 10.0);
    assert!(!settle(&mut app, 0.0, 3.0), "the press is still moving it");
    app.orbit_release();
    app.orbit.fly = Some(crate::orbit::Fly::over(None));
    assert!(!settle(&mut app, 4.0, 3.0), "a flight writes when it is over");
    app.orbit.fly = None;
    assert!(settle(&mut app, 8.0, 2.0), "then the camera is kept, once");
    let now = stored(&app, id);
    assert_ne!((now.eye, now.target), (before.eye, before.target));

    let mut other = App::sample();
    assert!(other.open_view(ViewKind::View3D(None)));
    assert!(!settle(&mut other, 0.0, 3.0), "the default 3D view has no camera of its own to keep");
}

#[test]
fn the_default_3d_view_keeps_no_camera_even_when_it_is_shown_by_its_id_in_perspective() {
    let mut app = App::sample();
    assert!(app.open_view(ViewKind::View3D(None)));
    assert!(app.orbit_toggle_perspective(), "{:?}", app.message);
    let default = app.session.model.default_3d().expect("the default 3D view exists once it is made");
    assert!(app.open_view(ViewKind::View3D(Some(default))));
    app.orbit_zoom(400.0, 300.0, 1.5);
    let steps = app.session.history().len();
    assert!(!settle(&mut app, 0.0, 3.0));
    assert_eq!(app.session.history().len(), steps, "navigating {{3D}} is not a step of the project");
}

#[test]
fn the_camera_kept_is_not_a_change_that_joining_would_put_aside() {
    let (mut app, _) = camera_view();
    app.cowork_unchanged();
    assert!(!app.cowork_changed(), "the project as it stands");
    app.orbit_zoom(400.0, 300.0, 1.5);
    let steps = app.session.history().len();
    assert!(settle(&mut app, 0.0, 3.0), "the camera is written back");
    assert_eq!(app.session.history().len(), steps + 1, "as a step of the history");
    assert!(!app.cowork_changed(), "that is the view's own camera, not an edit of the project");
    assert!(app.run("wall", &json!({"points": [[20000, 0], [22000, 0]]})));
    assert!(app.cowork_changed(), "an edit is");
}
