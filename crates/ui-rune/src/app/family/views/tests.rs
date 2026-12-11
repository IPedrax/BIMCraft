//! The family window's view handlers with no window: a click, a box and a hover pick in the Front elevation of a new piece of furniture, the
//! wheel, Zoom to Fit and Previous Pan/Zoom reach the view shown, and with no document shown they do nothing.

use std::time::Duration;

use bimcraft_core::family::Category;
use bimcraft_core::family::select::Picked;
use bimcraft_core::family::views::{Side, Which};

use super::*;

/// Waits for the thread's answer to what was asked last, taken in.
fn wait(app: &mut App) {
    for _ in 0..1000 {
        app.ask_family_view();
        if app.families.active_doc_mut().is_some_and(|d| d.views.poll() && d.views.current().is_some()) {
            while app.families.active_doc_mut().is_some_and(|d| d.views.busy()) {
                std::thread::sleep(Duration::from_millis(1));
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no view was made");
}

/// A new family shown, its view `which` made on a canvas of 640 x 480.
fn shown(which: Which) -> App {
    let mut app = App::sample();
    assert!(app.new_family(Category::Furniture));
    app.family_resize(640.0, 480.0);
    app.family_show(which);
    wait(&mut app);
    app
}

fn views(app: &App) -> &crate::family::views::Views {
    &app.families.active_doc().expect("a document").views
}

fn selected(app: &App) -> Vec<Picked> {
    app.families.active_doc().map(|d| d.selection.items().to_vec()).unwrap_or_default()
}

/// Where the middle of the piece's front face is on the canvas, off the Center (Left/Right) plane the elevation draws through x = 0.
fn middle(app: &App) -> Pt {
    let m = views(app).current().expect("a view");
    m.lines.view.px(m.staged.to_view(m.which, [250.0, 0.0, 375.0]))
}

#[test]
fn a_click_picks_and_ctrl_adds_and_shift_takes_away() {
    let mut app = shown(Which::Elevation(Side::Front));
    let (at, nothing) = (middle(&app), (2.0, 2.0));
    app.family_release(at, at, How::Replace);
    assert_eq!(selected(&app), [Picked::Form(0)]);
    app.family_release(nothing, nothing, How::Add);
    assert_eq!(selected(&app), [Picked::Form(0)], "Ctrl on nothing adds nothing");
    app.family_release(nothing, nothing, How::Replace);
    assert!(selected(&app).is_empty(), "a plain click on nothing lets go");
    app.family_release(at, at, How::Add);
    assert_eq!(selected(&app), [Picked::Form(0)]);
    app.family_release(at, at, How::Remove);
    assert!(selected(&app).is_empty());
    app.family_release((f32::NAN, 0.0), at, How::Replace);
    assert!(selected(&app).is_empty(), "a point that is no number picks nothing");
}

#[test]
fn a_sweep_past_a_click_shows_a_box_and_its_release_takes_what_it_touches() {
    let mut app = shown(Which::Elevation(Side::Front));
    let at = middle(&app);
    app.family_sweep(at, (at.0 + 1.0, at.1));
    assert!(views(&app).rubber.is_none(), "a click's travel is no box");
    app.family_sweep((f32::NAN, 0.0), at);
    assert!(views(&app).rubber.is_none());
    let (from, to) = ((at.0 + 3.0, at.1 + 3.0), (at.0 - 4.0, at.1 - 4.0));
    app.family_sweep(from, to);
    assert!(views(&app).rubber.is_some_and(|r| r.crossing()));
    app.family_cancel();
    assert!(views(&app).rubber.is_none());
    app.family_sweep(from, to);
    app.family_release(from, to, How::Replace);
    assert!(views(&app).rubber.is_none(), "the box goes with the press");
    assert_eq!(selected(&app), [Picked::Form(0)], "right to left, it touches the form's face");
    // The same box left to right holds nothing of it.
    app.family_sweep(to, from);
    app.family_release(to, from, How::Replace);
    assert!(selected(&app).is_empty(), "a window that holds none of its edges takes nothing");
}

#[test]
fn the_pointer_lights_what_a_click_would_take() {
    let mut app = shown(Which::Elevation(Side::Front));
    let at = middle(&app);
    app.family_hover(at.0, at.1);
    assert_eq!(views(&app).hover, Some(Picked::Form(0)));
    app.family_hover(2.0, 2.0);
    assert_eq!(views(&app).hover, None);
    app.family_hover(at.0, at.1);
    app.family_leave();
    assert_eq!(views(&app).hover, None);
    app.family_hover(f32::NAN, 1.0);
    assert_eq!(views(&app).hover, None);
}

#[test]
fn the_wheel_zoom_to_fit_and_previous_pan_zoom_reach_the_view_shown() {
    let mut app = shown(Which::Plan);
    app.family_zoom(100.0, 100.0, 2.0);
    assert_eq!(views(&app).frame().0, 2.0);
    wait(&mut app);
    app.family_fit();
    assert_eq!(views(&app).frame().0, 1.0, "fitted afresh");
    wait(&mut app);
    assert!(app.family_previous_zoom());
    assert_eq!(views(&app).frame().0, 2.0, "back to the frame before the fit");
    assert!(!app.family_previous_zoom(), "that was the only one");
    app.family_pan(10.0, 5.0);
    assert_ne!(views(&app).frame().1, bimcraft_core::geom::P2(0.0, 0.0));
    // Another view has a frame of its own.
    app.family_show(Which::Ceiling);
    assert_eq!(views(&app).frame(), (1.0, bimcraft_core::geom::P2(0.0, 0.0)));
}

#[test]
fn with_no_document_shown_the_view_handlers_do_nothing() {
    let mut app = App::sample();
    app.family_show(Which::Plan);
    app.family_resize(640.0, 480.0);
    app.family_zoom(1.0, 1.0, 2.0);
    app.family_zoom_by(2.0);
    app.family_fit();
    app.family_pan(1.0, 1.0);
    app.family_hover(1.0, 1.0);
    app.family_leave();
    app.family_sweep((0.0, 0.0), (50.0, 50.0));
    app.family_release((0.0, 0.0), (50.0, 50.0), How::Replace);
    app.family_cancel();
    assert!(!app.family_previous_zoom() && app.families.active.is_none());
}
