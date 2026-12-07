//! The drag of the selection through the app, with no window: the press on an element, the drag, the release that runs `move`, the
//! click that never was a drag, and Escape.

use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::Element;

use crate::app::App;
use crate::select::How;

/// A point of the canvas over a wall, and which wall; a wall far from the house would be off the screen.
fn on_a_wall(app: &App) -> ((f32, f32), Id) {
    let (w, h) = app.size;
    (0..h as u32)
        .step_by(3)
        .flat_map(|y| (0..w as u32).step_by(3).map(move |x| (x as f32, y as f32)))
        .find_map(|at| {
            let id = app.pick(at.0, at.1)?;
            matches!(app.session.model.elements.get(id), Some(Element::Wall(_))).then_some((at, id))
        })
        .expect("a wall is drawn somewhere on the canvas")
}

/// A point over something else than `not`, and which element.
fn on_another(app: &App, not: Id) -> ((f32, f32), Id) {
    let (w, h) = app.size;
    (0..h as u32)
        .step_by(3)
        .flat_map(|y| (0..w as u32).step_by(3).map(move |x| (x as f32, y as f32)))
        .find_map(|at| app.pick(at.0, at.1).filter(|id| *id != not).map(|id| (at, id)))
        .expect("another element is drawn")
}

fn ends(app: &App, id: Id) -> (P2, P2) {
    app.session.model.wall(id).map(|w| (w.start, w.end)).expect("a wall")
}

fn steps(app: &App) -> usize {
    app.session.history().len()
}

#[test]
fn a_drag_from_an_unselected_element_takes_it_and_the_release_moves_it_by_the_travel() {
    let mut app = App::sample();
    let (at, wall) = on_a_wall(&app);
    let (before, n) = (ends(&app, wall), steps(&app));
    assert!(app.selection.is_empty());
    app.drag_move_press(at);
    assert!(app.drag_move_by().is_none(), "a press alone moves nothing");
    let to = (at.0 + 40.0, at.1 + 25.0);
    app.sweep(at, to);
    assert!(app.rubber.is_none(), "a drag from an element is no box");
    assert_eq!(app.selection, vec![wall], "the element it began on is taken");
    let by = app.drag_move_by().expect("the ghost's distance");
    assert!(by.0 > 0.0 && by.1 < 0.0, "right and down on the screen: {by:?}");
    app.release(at, to, How::Replace);
    assert!(app.moving.is_none() && app.rubber.is_none());
    let after = ends(&app, wall);
    // Joined walls slide their ends along their neighbours, so only the way square to the wall is the drag's.
    let normal = (before.1 - before.0).unit().perp();
    let square = |a: P2, b: P2| ((a - b).dot(normal) - by.dot(normal)).abs() < 0.01;
    assert!(
        square(after.0, before.0) && square(after.1, before.1),
        "the wall's line went by the ghost's distance {by:?}: {before:?} to {after:?}: {:?}",
        app.message
    );
    assert_eq!(steps(&app), n + 1, "one step to undo");
    assert_eq!(app.selection, vec![wall]);
}

#[test]
fn a_press_that_never_goes_past_a_click_is_a_click_and_a_drag_that_comes_back_is_one_with_the_selection_put_back() {
    let mut app = App::sample();
    let (at, wall) = on_a_wall(&app);
    let (other, n) = (on_another(&app, wall).1, steps(&app));
    app.select(vec![other]);
    app.drag_move_press(at);
    app.sweep(at, at);
    app.release(at, at, How::Add);
    assert_eq!(app.selection, vec![other, wall], "a click adds to what was selected, which a press must not have replaced");
    assert_eq!(steps(&app), n);

    // Out and back: the selection the drag's start replaced is back for the click to pick from.
    app.select(Vec::new());
    app.drag_move_press(at);
    app.sweep(at, (at.0 + 60.0, at.1));
    assert_eq!(app.selection, vec![wall]);
    app.sweep(at, at);
    app.release(at, at, How::Add);
    assert_eq!(app.selection, vec![wall], "put back empty, then the click took the wall");
    assert_eq!(steps(&app), n, "nothing moved");
}

#[test]
fn escape_gives_the_drag_up_with_the_selection_as_it_was_and_the_rest_of_the_press_does_nothing() {
    let mut app = App::sample();
    let (at, wall) = on_a_wall(&app);
    let (before, n) = (ends(&app, wall), steps(&app));
    app.drag_move_press(at);
    let to = (at.0 + 60.0, at.1);
    app.sweep(at, to);
    assert_eq!(app.selection, vec![wall]);
    assert!(app.escape(), "Escape had a drag to give up");
    assert!(app.selection.is_empty() && app.drag_move_by().is_none(), "the selection the drag replaced is back, and no ghost");
    app.sweep(at, (at.0 + 90.0, at.1 + 30.0));
    assert!(app.rubber.is_none(), "what is left of the press is no box");
    app.release(at, to, How::Replace);
    assert!(app.selection.is_empty() && app.moving.is_none());
    assert_eq!((ends(&app, wall), steps(&app)), (before, n), "nothing moved");

    // A press the window cancels (the pointer taken away) is given up the same way.
    app.drag_move_press(at);
    app.sweep(at, to);
    app.cancel_press();
    assert!(app.selection.is_empty() && app.moving.is_none());
    assert_eq!((ends(&app, wall), steps(&app)), (before, n));
}

#[test]
fn a_press_on_empty_floor_drags_a_box_a_tool_in_hand_takes_no_move_and_a_point_that_is_no_number_starts_none() {
    let mut app = App::sample();
    let (at, _) = on_a_wall(&app);
    app.drag_move_press((1.0, 1.0));
    assert!(app.moving.is_none(), "nothing under the press");
    app.sweep((1.0, 1.0), (80.0, 60.0));
    assert!(app.rubber.is_some(), "so the drag is the box it always was");
    app.release((1.0, 1.0), (80.0, 60.0), How::Replace);

    app.set_tool("wall");
    app.drag_move_press(at);
    assert!(app.moving.is_none(), "a tool in hand takes the press");
    app.set_tool("wall");
    app.region = true;
    app.drag_move_press(at);
    assert!(app.moving.is_none(), "Zoom In Region takes it too");
    app.region = false;
    for hostile in [(f32::NAN, 3.0), (3.0, f32::INFINITY)] {
        app.drag_move_press(hostile);
        assert!(app.moving.is_none(), "{hostile:?}");
    }
    app.drag_move_press(at);
    app.drag_move_sweep(at, (f32::NAN, 0.0));
    assert!(app.drag_move_by().is_none(), "a pointer that is no number starts no drag");
}
