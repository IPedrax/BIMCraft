use bimcraft_core::model::Element;
use serde_json::json;

use super::*;
use crate::app::App;

fn walls(m: &Model) -> Vec<Id> {
    m.elements.iter().filter_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).collect()
}

/// How many of the plan's drawn pieces belong to `ids` when the first level is drawn from `m`; with no ids, how many belong to anything.
fn drawn(app: &App, m: &Model, ids: &[Id]) -> usize {
    let kind = ViewKind::Plan(app.level.expect("a level"));
    let view = crate::views::fit(m, kind, 1280, 800).expect("a view");
    let d = crate::views::draw(m, kind, view).expect("a drawing");
    d.owners.iter().flatten().filter(|o| ids.is_empty() || ids.contains(o)).count()
}

fn plan(app: &App) -> ViewKind {
    ViewKind::Plan(app.level.expect("a level"))
}

#[test]
fn a_hidden_element_is_left_out_of_the_copy_the_plan_is_drawn_from_and_the_project_keeps_it() {
    let app = App::sample();
    let base = Arc::clone(&app.session.model);
    let all = walls(&base);
    let first = all[0];
    assert!(drawn(&app, &base, &[first]) > 0);
    let mut temp = Temp::default();
    assert!(!temp.active());
    temp.hide(&Picked::of(&base, &[first]), false);
    assert!(temp.hides() && temp.active());
    let copy = shadow(&base, plan(&app), &temp).expect("the copy");
    assert!(!Arc::ptr_eq(&copy, &base));
    assert_eq!(drawn(&app, &copy, &[first]), 0, "hidden in the copy");
    assert!(drawn(&app, &copy, &all[1..]) > 0, "the other walls are still drawn");
    assert!(base.elements.get(first).is_some() && drawn(&app, &base, &[first]) > 0, "the project is as it was");
}

#[test]
fn hiding_a_category_leaves_out_all_of_it_and_isolating_leaves_out_all_the_rest() {
    let app = App::sample();
    let base = Arc::clone(&app.session.model);
    let all = walls(&base);
    let picked = Picked::of(&base, &[all[0]]);
    assert!(!picked.categories.is_empty());

    let mut by_category = Temp::default();
    by_category.hide(&picked, true);
    let copy = shadow(&base, plan(&app), &by_category).expect("the copy");
    assert_eq!(drawn(&app, &copy, &all), 0, "every wall goes with the category");

    let mut one = Temp::default();
    one.isolate(&base, &picked, false);
    let copy = shadow(&base, plan(&app), &one).expect("the copy");
    assert!(drawn(&app, &copy, &[all[0]]) > 0, "what was isolated stays");
    assert_eq!(drawn(&app, &copy, &all[1..]), 0, "the other walls go");

    let mut kind = Temp::default();
    kind.isolate(&base, &picked, true);
    assert!(kind.elements.is_empty() && !kind.categories.is_empty(), "isolating a category hides the others, by category");
    let copy = shadow(&base, plan(&app), &kind).expect("the copy");
    assert!(drawn(&app, &copy, &all) > 0, "the walls stay");
    assert!(drawn(&app, &copy, &[]) < drawn(&app, &base, &[]), "and what else the plan draws goes");
}

#[test]
fn what_is_picked_is_what_the_view_draws_and_nothing_else() {
    let app = App::sample();
    let m = &app.session.model;
    assert!(Picked::of(m, &[]).is_empty());
    assert!(Picked::of(m, &[u64::MAX]).is_empty(), "an id the model does not have");
    assert!(!Picked::of(m, &[walls(m)[0]]).is_empty());
}

#[test]
fn nothing_hidden_or_no_graphics_is_drawn_from_the_project_itself() {
    let app = App::sample();
    let base = Arc::clone(&app.session.model);
    let mut temp = Temp::default();
    temp.hide(&Picked::of(&base, &[walls(&base)[0]]), false);
    assert!(Arc::ptr_eq(&shadow(&base, plan(&app), &Temp::default()).expect("copy"), &base), "nothing hidden");
    assert!(Arc::ptr_eq(&shadow(&base, ViewKind::Schedule("room"), &temp).expect("copy"), &base), "a schedule has no graphics");
    assert!(!has_graphics(ViewKind::Schedule("room")) && !has_graphics(ViewKind::Sheet(1)) && has_graphics(ViewKind::View3D(None)));
}

#[test]
fn reveal_draws_what_the_view_hides_for_good() {
    let mut app = App::sample();
    let first = walls(&app.session.model)[0];
    let level = app.level.expect("a level");
    app.session.execute("graphics", &json!({"view": level, "hide_elements": [first]})).expect("hidden for good");
    let base = Arc::clone(&app.session.model);
    assert_eq!(drawn(&app, &base, &[first]), 0, "the project's view hides it");
    let temp = Temp { reveal: true, ..Temp::default() };
    assert!(temp.active() && !temp.hides());
    let copy = shadow(&base, plan(&app), &temp).expect("the copy");
    assert!(drawn(&app, &copy, &[first]) > 0, "revealed in the copy");
}

#[test]
fn the_copy_is_made_once_for_a_setting_and_a_reset_goes_back_to_the_project() {
    let app = App::sample();
    let base = Arc::clone(&app.session.model);
    let kind = plan(&app);
    let mut views = Views::default();
    assert!(Arc::ptr_eq(&views.model(&base, kind).expect("model"), &base) && !views.active(kind));
    views.of(kind).hide(&Picked::of(&base, &[walls(&base)[0]]), false);
    assert!(views.active(kind) && !views.active(ViewKind::View3D(None)), "a setting is one view's");
    let (a, b) = (views.model(&base, kind).expect("model"), views.model(&base, kind).expect("model"));
    assert!(Arc::ptr_eq(&a, &b) && !Arc::ptr_eq(&a, &base), "the same copy while nothing changed");
    views.of(kind).reveal = true;
    assert!(!Arc::ptr_eq(&views.model(&base, kind).expect("model"), &a), "another setting, another copy");
    assert!(views.reset(kind) && !views.reset(kind), "a reset of what had no setting changes nothing");
    assert!(Arc::ptr_eq(&views.model(&base, kind).expect("model"), &base));
}
