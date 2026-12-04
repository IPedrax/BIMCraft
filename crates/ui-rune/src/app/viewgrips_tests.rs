//! The grips of the elevation selected alone, through the app with no window: the press that takes its line, the drag that shows it
//! elsewhere, the `move` the release runs, and a drag that is cancelled.

use bimcraft_core::elevation;
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Section};

use crate::app::App;

/// The sample's elevation, selected alone, and the canvas point of a place on its line well off its mark.
fn elevation_selected() -> (App, Id, (f32, f32)) {
    let mut app = App::sample();
    let (id, v) = app
        .session
        .model
        .elements
        .iter()
        .find_map(|(id, e)| match e {
            Element::Elevation(v) => Some((*id, v.clone())),
            _ => None,
        })
        .expect("the sample has an elevation");
    app.select(vec![id]);
    let at = app.camera.view(app.size.0, app.size.1).px(v.start + (v.end - v.start) * 0.1);
    (app, id, at)
}

fn now(app: &App, id: Id) -> Section {
    app.session
        .model
        .elements
        .get(id)
        .and_then(|e| match e {
            Element::Elevation(v) => Some(v.clone()),
            _ => None,
        })
        .expect("the elevation is still there")
}

#[test]
fn a_press_on_the_line_of_the_elevation_selected_alone_takes_it_and_its_mark_and_the_far_away_are_not_grips() {
    let (mut app, id, at) = elevation_selected();
    assert!(app.view_gripped().is_some_and(|g| g.id == id));
    assert!(!app.gripping());
    assert!(app.grip_down(at.0, at.1), "off its mark, the line is taken");
    assert!(app.gripping() && app.tooling.view_grip.is_some_and(|h| h.part == elevation::Part::Line));
    app.grip_up(true);
    assert!(!app.gripping());
    let v = now(&app, id);
    let mark = app.camera.view(app.size.0, app.size.1).px(elevation::mark(&v));
    let took = app.grip_down(mark.0, mark.1);
    assert!(!took || app.tooling.view_grip.is_some_and(|h| h.part != elevation::Part::Line), "the mark is not the line's grip");
    app.grip_up(true);
    assert!(!app.grip_down(1.0, 1.0) && !app.grip_down(f32::NAN, 1.0));
    app.set_tool("wall");
    assert!(app.view_gripped().is_none() && !app.grip_down(at.0, at.1), "a tool in hand takes the press");
}

#[test]
fn dragging_the_line_shows_the_view_there_and_the_release_moves_it_the_way_it_looks_in_one_step() {
    let (mut app, id, at) = elevation_selected();
    let before = now(&app, id);
    let steps = app.session.history().len();
    assert!(app.grip_down(at.0, at.1));
    let view = app.camera.view(app.size.0, app.size.1);
    let look = before.looking();
    // Away from what it looks at, so the line cannot cross its reference.
    let to = view.px(view.mm(at) - look * 800.0);
    app.grip_move(to.0, to.1, false);
    let (shown, held) = app.view_extent_shown().expect("the extent");
    assert_eq!(held, Some(elevation::Part::Line));
    assert!(shown.start.dist(before.start) > 700.0, "shown where it would stand: {:?} from {:?}", shown.start, before.start);
    assert_eq!(now(&app, id), before, "the project has it as it was until the part is let go");
    app.grip_up(false);
    assert!(app.tooling.view_grip.is_none());
    let after = now(&app, id);
    assert!(after.start.dist(before.start) > 700.0 && after.start.dist(before.start) < 900.0, "moved by about 800 mm: {:?}", app.message);
    assert!((after.start - before.start).dot(look) < 0.0, "the way the hand took it");
    assert_eq!(app.session.history().len(), steps + 1, "one step to undo");
}

#[test]
fn a_press_that_never_moved_or_was_cancelled_changes_nothing() {
    let (mut app, id, at) = elevation_selected();
    let (before, steps) = (now(&app, id), app.session.history().len());
    assert!(app.grip_down(at.0, at.1));
    app.grip_up(false);
    assert_eq!((now(&app, id), app.session.history().len()), (before.clone(), steps), "it went nowhere");
    assert!(app.grip_down(at.0, at.1));
    let view = app.camera.view(app.size.0, app.size.1);
    let to = view.px(view.mm(at) - before.looking() * 800.0);
    app.grip_move(to.0, to.1, false);
    app.grip_move(f32::NAN, 2.0, false);
    app.grip_up(true);
    assert_eq!((now(&app, id), app.session.history().len()), (before, steps), "cancelled: as it was");
    assert!(app.tooling.view_grip.is_none());
}
