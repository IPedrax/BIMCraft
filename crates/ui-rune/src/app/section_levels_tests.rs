//! The grips of the level selected alone in a section, through the app with no window: found on the picture's camera, dragged along the
//! line, and set when they are let go, as one `modify`.

use std::time::{Duration, Instant};

use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::render::View;

use crate::app::App;
use crate::views::ViewKind;

/// The sample's first section, opened, its picture taken in once the thread has made it, and a level it shows selected alone.
fn section_with_a_level_selected() -> (App, Id) {
    let mut app = App::sample();
    let kind = app
        .views
        .groups
        .iter()
        .find(|g| g.label == "Sections (Building Section)")
        .and_then(|g| g.entries.first())
        .map(|e| e.kind)
        .expect("the sample has a section");
    assert!(app.open_view(kind));
    let deadline = Instant::now() + Duration::from_secs(120);
    while app.cut.frame.is_none() {
        app.poll_views();
        assert!(Instant::now() < deadline && app.cut.error.is_none(), "no picture: {:?}", app.cut.error);
        std::thread::sleep(Duration::from_millis(1));
    }
    let level = *app.cut.frame.as_ref().and_then(|f| f.levels.keys().next()).expect("the section shows a level");
    app.select(vec![level]);
    (app, level)
}

fn view(app: &App) -> View {
    app.cut.camera.view(app.cut.size.0, app.cut.size.1)
}

#[test]
fn a_level_selected_alone_in_a_section_has_a_grip_at_each_end_of_its_line_and_nothing_else_has() {
    let (mut app, level) = section_with_a_level_selected();
    let g = app.section_level_grips().expect("grips");
    assert_eq!(g.level, level);
    assert!(g.ends.0 < g.ends.1 && g.held.is_none(), "{g:?}");
    assert!((g.z - app.session.model.level(level).expect("a level").elevation).abs() < 1e-9, "at the level's height");
    let (near, far) = (view(&app).px(P2(g.ends.0, g.z)), view(&app).px(P2(g.ends.1, g.z)));
    assert_eq!(app.section_level_grip_at(near), Some(false));
    assert_eq!(app.section_level_grip_at(far), Some(true));
    assert_eq!(app.section_level_grip_at((near.0, near.1 + 100.0)), None, "a press away from them is not theirs");
    assert_eq!(app.section_level_grip_at((f32::NAN, 3.0)), None);

    app.set_tool("wall");
    assert!(app.section_level_grips().is_none(), "with a tool in hand the level has no grips");
    app.set_tool("wall");
    assert!(app.section_level_grips().is_some());
    let other = app.session.model.elements.iter().map(|(id, _)| *id).find(|id| *id != level).expect("another element");
    app.select(vec![level, other]);
    assert!(app.section_level_grips().is_none(), "two selected: none");

    let mut plan = App::sample();
    plan.select(vec![level]);
    assert!(plan.section_level_grips().is_none(), "a plan has none: they are a section's");
}

#[test]
fn a_grip_dragged_along_the_line_moves_that_end_and_the_level_is_set_when_it_is_let_go() {
    let (mut app, level) = section_with_a_level_selected();
    let g = app.section_level_grips().expect("grips");
    let near = view(&app).px(P2(g.ends.0, g.z));
    let before = app.session.model.level_extent(level).expect("an extent");
    let steps = app.session.history().len();
    assert!(app.section_level_press(near) && app.cut.level_hold == Some((level, false)));
    let to = (near.0 - 60.0, near.1);
    assert!(app.section_level_drag(to));
    let held = app.section_level_grips().expect("grips");
    assert_eq!(held.held, Some(false));
    assert!(held.ends.0 < g.ends.0 && held.ends.1 == g.ends.1, "the end held follows the pointer and the other stays: {held:?}");
    assert_eq!(app.session.model.level_extent(level), Some(before), "the project has it as it was until the grip is let go");
    assert!(app.section_level_release(near, to));
    assert!(app.cut.level_hold.is_none() && app.cut.level_now.is_none());
    assert_ne!(app.session.model.level_extent(level), Some(before), "the level reaches farther at that end: {:?}", app.message);
    assert!(app.session.model.level(level).is_some_and(|l| l.extent.is_some()), "it has an extent of its own now");
    assert_eq!(app.session.history().len(), steps + 1, "one step to undo");
}

#[test]
fn a_press_that_hardly_moved_sets_nothing_and_escape_lets_the_grip_go_as_it_was_and_a_hostile_point_is_ignored() {
    let (mut app, level) = section_with_a_level_selected();
    let g = app.section_level_grips().expect("grips");
    let far = view(&app).px(P2(g.ends.1, g.z));
    let (before, steps) = (app.session.model.level_extent(level), app.session.history().len());
    assert!(app.section_level_press(far) && app.section_level_release(far, far), "a click on a grip is the grip's");
    assert_eq!((app.session.model.level_extent(level), app.session.history().len()), (before, steps), "nothing was set");

    assert!(app.section_level_press(far));
    assert!(app.section_level_drag((f32::NAN, 1.0)) && app.cut.level_now.is_none(), "a point that is no number moves nothing");
    let to = (far.0 + 60.0, far.1);
    assert!(app.section_level_drag(to) && app.cut.level_now.is_some());
    assert!(app.escape() && app.cut.level_hold.is_none() && app.cut.level_now.is_none(), "Escape lets it go");
    assert_eq!((app.session.model.level_extent(level), app.session.history().len()), (before, steps), "the level as it was");
    assert!(!app.section_level_drag(to) && !app.section_level_release(far, to), "none is held now");
    assert!(matches!(app.view, ViewKind::Section(_)));
}
