//! View Range, with no window: the planes of a plan as lists and offsets, a range typed becoming the plan's, and the refusals in words.

use bimcraft_core::model::Id;

use super::*;
use crate::app::App;

fn level(app: &App) -> Id {
    app.level.expect("a level")
}

fn open(app: &App) -> ViewRangeDialog {
    ViewRangeDialog::open(&app.session.model, &[level(app)]).unwrap_or_else(|why| panic!("{why}"))
}

fn type_in(d: &mut ViewRangeDialog, i: usize, text: &str) {
    if let Some(e) = d.edit_mut(i) {
        *e = TextEdit::new(text);
    }
}

#[test]
fn it_opens_on_one_plan_with_its_four_planes_and_says_why_it_will_not_on_none_or_several() {
    let app = App::sample();
    let m = &*app.session.model;
    let d = open(&app);
    assert_eq!(d.sections()[0].rows.len(), 4, "Top, Cut Plane, Bottom and View Depth");
    let cut = d.choice(1).expect("the cut plane's list");
    assert_eq!(cut.options.len(), 1, "the cut plane is measured from the plan's own level alone");
    let top = d.choice(0).expect("the top's list");
    assert_eq!(top.options.len(), m.levels().len() + 1, "every level by name, and Unlimited");
    assert!(top.options.last().is_some_and(|o| o == "Unlimited"));
    assert!(d.title().starts_with("View Range"), "{}", d.title());
    assert!(ViewRangeDialog::open(m, &[]).err().unwrap_or_default().contains("one plan"));
    let all: Vec<Id> = m.levels().into_iter().map(|(id, _)| id).collect();
    assert!(all.len() > 1 && ViewRangeDialog::open(m, &all).is_err(), "two plans at once are not edited here");
}

#[test]
fn ok_puts_the_range_typed_on_the_plan_and_a_refusal_stays_in_the_dialog() {
    let mut app = App::sample();
    let id = level(&app);
    let mut d = open(&app);
    type_in(&mut d, 1, "1250");
    assert_eq!(d.press("apply", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_none(), "{:?}", d.error());
    let cut = app.session.model.view_range_of(id).plane(Plane::Cut);
    assert_eq!(
        cut,
        (Base::Associated, app.session.model.units.parse("1250").unwrap_or_default()),
        "the cut plane, over the plan's own level"
    );

    type_in(&mut d, 1, "far");
    assert_eq!(d.press("ok", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_some_and(|e| e.contains("Cut Plane") && e.contains("length")), "{:?}", d.error());
    // A bottom over the cut plane is the core's to refuse, in its words.
    type_in(&mut d, 1, "1250");
    type_in(&mut d, 2, "5000");
    assert_eq!(d.press("ok", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_some(), "the planes out of order");
    type_in(&mut d, 2, "0");
    assert_eq!(d.press("ok", 0, &mut app), Outcome::Close, "{:?}", d.error());
    assert_eq!(app.session.model.view_range_of(id).plane(Plane::Bottom).1, 0.0);
}

#[test]
fn a_plane_measured_from_another_level_is_that_level_by_name_and_unlimited_has_no_offset() {
    let mut app = App::sample();
    let id = level(&app);
    let mut d = open(&app);
    let last = d.choice(2).map_or(0, |c| c.options.len().saturating_sub(1));
    // Nothing is above Unlimited, so the view depth under it is Unlimited too.
    d.choose(2, last, &mut app);
    d.choose(3, last, &mut app);
    type_in(&mut d, 2, "999999");
    assert_eq!(d.press("ok", 0, &mut app), Outcome::Close, "an Unlimited bottom ignores its offset: {:?}", d.error());
    assert_eq!(app.session.model.view_range_of(id).plane(Plane::Bottom).0, Base::Unlimited);
    let reopened = open(&app);
    assert_eq!(reopened.choice(2).and_then(|c| c.current), Some(last), "Unlimited is what the plan holds, so it is the one shown");
    d.choose(2, 99, &mut app);
    assert_eq!(d.choice(2).and_then(|c| c.current), Some(last), "a choice that is not there changes nothing");
}

#[test]
fn the_palettes_view_range_row_opens_it() {
    let mut app = App::sample();
    app.select(Vec::new());
    assert!(app.open_view_range(), "{:?}", app.message);
    assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.title().starts_with("View Range")));
    app.seam("View Range");
    assert!(app.dialogs.discipline.is_some() && app.palette.refusal.is_none(), "the seam is the dialog now");
}
