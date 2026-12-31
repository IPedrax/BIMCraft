//! The 3D view's section box through the app, with no window: turned on through the engine, its grips found on the picture's camera and
//! dragged along their axes, and set when they are let go.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bimcraft_core::view3d::box_grips;
use serde_json::json;

use crate::app::App;
use crate::views::ViewKind;

fn open_3d(app: &mut App) {
    assert!(app.open_view(ViewKind::View3D(None)));
}

/// Waits until the picture of the 3D view has come in, so it has a camera.
fn wait(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while app.orbit.camera.is_none() || app.orbit.frame.is_none() {
        app.poll_views();
        assert!(Instant::now() < deadline, "the 3D view did not answer");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_section_box_is_turned_on_fitted_round_the_model_and_off_again_through_the_engine() {
    let mut app = App::sample();
    open_3d(&mut app);
    assert!(app.orbit_section_box().is_none() && app.orbit_box_extent().is_none());
    assert!(app.orbit_toggle_box(), "{:?}", app.message);
    let b = app.orbit_section_box().expect("the box");
    assert!(b.on && (0..3).all(|i| b.min[i] < b.max[i]), "{b:?}");
    assert_eq!(app.orbit_box_extent(), Some((b.min, b.max)));
    assert!(app.orbit_toggle_box());
    assert!(app.orbit_section_box().is_some_and(|b| !b.on), "off, its extents kept");
    assert!(app.orbit_box_extent().is_none(), "nothing is drawn while it is off");
}

#[test]
fn in_a_plan_there_is_no_box_to_turn_on_and_the_status_bar_says_so() {
    let mut app = App::sample();
    assert!(!app.orbit_toggle_box() && app.message.is_some());
    assert!(app.orbit_section_box().is_none() && !app.orbit_box_press((10.0, 10.0)) && !app.orbit_box_release((10.0, 10.0)));
}

#[test]
fn a_grip_is_found_under_the_pointer_dragged_along_its_axis_and_set_when_let_go() {
    let mut app = App::sample();
    open_3d(&mut app);
    assert!(app.orbit_toggle_box());
    wait(&mut app);
    let cam = app.orbit.camera.expect("a camera");
    let b = app.orbit_box_extent().expect("the box");
    let east = box_grips(b)[1];
    let (x, y, _) = cam.project(east);
    let at = (x as f32, y as f32);
    assert_eq!(app.orbit_box_grip(at), Some(1), "the east face's grip");
    assert_eq!(app.orbit_box_grip((at.0 + 200.0, at.1 + 200.0)), None, "far from any");
    assert!(!app.orbit_box_press((at.0 + 200.0, at.1 + 200.0)), "a press away from the grips is not theirs");
    assert!(app.orbit_box_press(at) && app.orbit.box_held.is_some());
    let moved = [east[0] + 1000.0, east[1], east[2]];
    let (mx, my, _) = cam.project(moved);
    assert!(app.orbit_box_drag((mx as f32, my as f32)));
    let (lo, hi) = app.orbit.box_now.expect("the box as dragged");
    assert!((hi[0] - (b.1[0] + 1000.0)).abs() <= 20.0, "the east face moved 1 m along x: {} for {}", hi[0], b.1[0]);
    assert_eq!((lo, hi[1], hi[2]), (b.0, b.1[1], b.1[2]), "nothing else moved");
    assert_eq!(app.orbit_section_box().map(|s| s.max), Some(b.1), "the project has it as it was until the grip is let go");
    assert!(app.orbit_box_release((mx as f32, my as f32)));
    assert!(app.orbit.box_held.is_none() && app.orbit.box_now.is_none());
    let set = app.orbit_section_box().expect("the box");
    assert!((set.max[0] - (b.1[0] + 1000.0)).abs() <= 20.0, "{set:?}");
}

#[test]
fn a_grip_let_go_where_it_was_picked_changes_nothing_and_escape_gives_it_back_and_a_hostile_point_is_ignored() {
    let mut app = App::sample();
    open_3d(&mut app);
    assert!(app.orbit_toggle_box());
    wait(&mut app);
    let (cam, b) = (app.orbit.camera.expect("a camera"), app.orbit_box_extent().expect("the box"));
    let (x, y, _) = cam.project(box_grips(b)[4]);
    let at = (x as f32, y as f32);
    assert!(app.orbit_box_press(at));
    app.orbit_box_drag((f32::NAN, 3.0));
    assert!(app.orbit.box_now.is_none(), "a point that is no number moves nothing");
    let before = app.orbit_section_box();
    assert!(app.orbit_box_release(at));
    assert_eq!(app.orbit_section_box(), before, "let go where it began");
    assert!(app.orbit_box_press(at));
    assert!(app.escape() && app.orbit.box_held.is_none(), "Escape lets it go");
    assert_eq!(app.orbit_section_box(), before);
}

/// Polls until the picture on screen is one `done` accepts.
fn wait_until(app: &mut App, what: &str, done: impl Fn(&crate::orbit::Frame) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while !app.orbit.frame.as_ref().is_some_and(&done) {
        app.poll_views();
        assert!(Instant::now() < deadline, "the 3D view did not answer: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_picture_is_cut_to_the_box_as_it_is_dragged_and_is_the_projects_again_when_the_grip_is_let_go() {
    let mut app = App::sample();
    open_3d(&mut app);
    assert!(app.orbit_toggle_box());
    wait(&mut app);
    let model = Arc::clone(&app.session.model);
    wait_until(&mut app, "the box on", |f| f.request.section.is_none() && Arc::ptr_eq(&f.request.model, &model));
    let (cam, b) = (app.orbit.camera.expect("a camera"), app.orbit_box_extent().expect("the box"));
    let whole = app.orbit.frame.as_ref().map(|f| f.image.rgba.clone()).expect("a picture");
    let east = box_grips(b)[1];
    let (x, y, _) = cam.project(east);
    assert!(app.orbit_box_press((x as f32, y as f32)));
    let (mx, my, _) = cam.project([east[0] - 6000.0, east[1], east[2]]);
    assert!(app.orbit_box_drag((mx as f32, my as f32)));
    let dragged = app.orbit.box_now.expect("the box as dragged");
    assert!(dragged.1[0] < b.1[0], "the east face moved in");
    wait_until(&mut app, "the box dragged", |f| f.request.section == Some(dragged));
    let cut = app.orbit.frame.as_ref().map(|f| f.image.rgba.clone()).expect("a picture");
    assert_ne!(cut, whole, "the picture shows the cut while the grip is held");
    assert_eq!(app.orbit_section_box().map(|s| s.max), Some(b.1), "and the project has the box it had");

    assert!(app.orbit_box_release((mx as f32, my as f32)));
    let model = Arc::clone(&app.session.model);
    wait_until(&mut app, "the box set", |f| f.request.section.is_none() && Arc::ptr_eq(&f.request.model, &model));
    let set = app.orbit.frame.as_ref().map(|f| f.image.rgba.clone()).expect("a picture");
    assert_ne!(set, whole, "the project's box is the new one");
}

#[test]
fn escape_while_a_grip_is_held_gives_the_picture_back_its_box() {
    let mut app = App::sample();
    open_3d(&mut app);
    assert!(app.orbit_toggle_box());
    wait(&mut app);
    let (cam, b) = (app.orbit.camera.expect("a camera"), app.orbit_box_extent().expect("the box"));
    let east = box_grips(b)[1];
    let (x, y, _) = cam.project(east);
    assert!(app.orbit_box_press((x as f32, y as f32)));
    let (mx, my, _) = cam.project([east[0] - 6000.0, east[1], east[2]]);
    app.orbit_box_drag((mx as f32, my as f32));
    let dragged = app.orbit.box_now.expect("the box as dragged");
    wait_until(&mut app, "the box dragged", |f| f.request.section == Some(dragged));
    assert!(app.escape());
    wait_until(&mut app, "the box given back", |f| f.request.section.is_none());
    assert_eq!(app.orbit_section_box().map(|s| s.max), Some(b.1));
}

#[test]
fn a_section_box_the_view_hides_has_no_frame_and_no_grips_and_reveal_hidden_elements_draws_it() {
    let mut app = App::sample();
    open_3d(&mut app);
    assert!(app.orbit_toggle_box());
    wait(&mut app);
    let b = app.orbit_box_extent().expect("the box");
    let (x, y, _) = app.orbit.camera.expect("a camera").project(box_grips(b)[1]);
    let at = (x as f32, y as f32);
    for hide in [json!({"view": "{3D}", "hide": ["sectionbox"]}), {
        let view = app.session.model.default_3d().expect("the view");
        json!({"view": view, "hide_elements": [view]})
    }] {
        assert!(app.run("graphics", &hide), "{:?}", app.message);
        assert!(app.orbit_box_extent().is_none(), "no frame: {hide}");
        assert!(!app.orbit_box_press(at) && app.orbit.box_held.is_none(), "and no grip where it was: {hide}");
        assert!(app.orbit_section_box().is_some_and(|b| b.on), "the box cuts all the same");
        // Reveal Hidden Elements draws what the view hides, the box among it.
        app.tempview_reveal();
        assert_eq!(app.orbit_box_extent(), Some(b), "revealed: {hide}");
        app.tempview_reveal();
        assert!(app.orbit_box_extent().is_none());
        assert!(app.run("undo", &json!({})), "{:?}", app.message);
        assert_eq!(app.orbit_box_extent(), Some(b));
    }
}
