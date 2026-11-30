//! The Reinforcement Detail dialog, with no window: which members it opens on, what the fields make of the command's parameters, and the details made
//! with a sheet as one undo step.

use serde_json::json;

use super::*;
use crate::app::App;

/// A beam far from the house, with bars (a cover is the command's to ask for); its id.
fn reinforced_beam(app: &mut App) -> Id {
    let level = app.level.expect("a level");
    let made = app.session.execute("beam", &json!({"points": [[-30000.0, -30000.0], [-26000.0, -30000.0]], "level": level}));
    assert!(made.is_ok(), "{made:?}");
    let id = app.session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Beam(_))).map(|(id, _)| *id).max().expect("a beam");
    let bars = json!({"hosts": [id], "bottom": {"count": 2, "diameter": 16.0}, "top": {"count": 2, "diameter": 12.5},
        "stirrup": {"diameter": 8.0, "spacing": 200.0}, "cover": 25.0});
    let made = app.session.execute("reinforce", &bars);
    assert!(made.is_ok(), "{made:?}");
    id
}

fn type_in(d: &mut RebarDetail, i: usize, text: &str) {
    if let Some(e) = d.edit_mut(i) {
        *e = TextEdit::new(text);
    }
}

#[test]
fn it_opens_on_beams_columns_footings_or_floors_and_says_what_to_select_otherwise() {
    let mut app = App::sample();
    let id = reinforced_beam(&mut app);
    let m = &*app.session.model;
    assert!(RebarDetail::open(m, &[]).err().unwrap_or_default().contains("Select the reinforced"));
    let wall = m.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).expect("a wall");
    assert!(RebarDetail::open(m, &[id, wall]).is_err(), "a wall is no member to detail");
    let d = RebarDetail::open(m, &[id]).unwrap_or_else(|why| panic!("{why}"));
    assert!(d.sections()[0].title.contains(&id.to_string()));
    let onto = d.choice(ONTO).expect("the sheets list");
    assert_eq!((onto.options[0].as_str(), onto.options[1].as_str(), onto.current), ("No sheet", "A new sheet", Some(0)));
}

#[test]
fn the_stations_and_the_scale_are_read_in_the_projects_units_and_refused_with_what_was_typed() {
    let mut app = App::sample();
    let id = reinforced_beam(&mut app);
    let mut d = RebarDetail::open(&app.session.model, &[id]).unwrap_or_else(|why| panic!("{why}"));
    let p = d.params().unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(
        (&p["hosts"], &p["list"], p.get("stations").is_none(), p["scale"].as_f64().is_some()),
        (&json!([id]), &json!(true), true, true)
    );
    type_in(&mut d, STATIONS, "1000; 2000, 3000");
    let want: Vec<f64> = ["1000", "2000", "3000"].iter().filter_map(|s| app.session.model.units.parse(s)).collect();
    assert_eq!(d.params().map(|p| p["stations"].clone()), Ok(json!(want)));
    type_in(&mut d, STATIONS, "far");
    assert!(d.params().err().unwrap_or_default().contains("far"));
    type_in(&mut d, STATIONS, "");
    type_in(&mut d, SCALE, "abc");
    assert!(d.params().err().unwrap_or_default().contains("abc"));
    d.press("list", 0, &mut app);
    type_in(&mut d, SCALE, "20");
    assert_eq!(d.params().map(|p| p["list"].clone()), Ok(json!(false)));
}

#[test]
fn make_makes_the_detail_and_a_new_sheet_for_it_as_one_undo_step_and_a_refusal_stays_in_the_dialog() {
    let mut app = App::sample();
    let id = reinforced_beam(&mut app);
    let mut d = RebarDetail::open(&app.session.model, &[id]).unwrap_or_else(|why| panic!("{why}"));
    type_in(&mut d, STATIONS, "x");
    assert_eq!(d.press("make", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_some_and(|e| e.contains("x")), "{:?}", d.error());
    type_in(&mut d, STATIONS, "");
    d.choose(ONTO, 1, &mut app);
    let details = |app: &App| app.session.model.elements.iter().filter(|(_, e)| matches!(e, Element::RebarDetail(_))).count();
    let (sheets, before) = (app.session.model.sheets().len(), details(&app));
    assert_eq!(d.press("make", 0, &mut app), Outcome::Close, "{:?}", d.error());
    assert_eq!((details(&app), app.session.model.sheets().len()), (before + 1, sheets + 1), "a detail, and the sheet made with it");
    assert!(app.message.as_deref().is_some_and(|m| m.contains("Reinforcement Detail")), "{:?}", app.message);
    assert!(app.undo());
    assert_eq!((details(&app), app.session.model.sheets().len()), (before, sheets), "one undo step");
}

#[test]
fn make_shows_the_sheet_the_detail_went_on_and_with_no_sheet_the_detail_itself() {
    use crate::views::ViewKind;
    let mut app = App::sample();
    let id = reinforced_beam(&mut app);
    let before: Vec<Id> = app.session.model.sheets().into_iter().collect();
    let mut d = RebarDetail::open(&app.session.model, &[id]).unwrap_or_else(|why| panic!("{why}"));
    d.choose(ONTO, 1, &mut app);
    assert_eq!(d.press("make", 0, &mut app), Outcome::Close, "{:?}", d.error());
    let made: Vec<Id> = app.session.model.sheets().into_iter().filter(|s| !before.contains(s)).collect();
    assert_eq!(made.len(), 1, "a sheet was made");
    assert_eq!(app.view, ViewKind::Sheet(made[0]), "the detail is seen where it prints");
    assert!(app.message.as_deref().is_some_and(|m| m.contains("Reinforcement Detail")), "{:?}", app.message);

    let mut app = App::sample();
    let id = reinforced_beam(&mut app);
    let mut d = RebarDetail::open(&app.session.model, &[id]).unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(d.press("make", 0, &mut app), Outcome::Close, "{:?}", d.error());
    let detail =
        app.session.model.elements.iter().filter(|(_, e)| matches!(e, Element::RebarDetail(_))).map(|(id, _)| *id).max().expect("a detail");
    assert_eq!(app.view, ViewKind::Table(detail), "with no sheet it is the detail that shows");
}
