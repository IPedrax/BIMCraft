//! A ramp type's dialog, with no window: the type of the ramp selected, what the picks are and what is sent to the `type` command.

use bimcraft_core::model::Element;
use serde_json::json;

use super::*;
use crate::app::App;

/// A ramp of a type of its own on the sample's level, far from the house; its id.
fn ramp(app: &mut App) -> Id {
    let level = app.level.expect("a level");
    let made = app.session.execute("type", &json!({"category": "ramp", "name": "Test ramp", "thickness": 150.0}));
    assert!(made.is_ok(), "{made:?}");
    let made = app
        .session
        .execute("ramp", &json!({"start": [-30000.0, -30000.0], "end": [-24000.0, -30000.0], "level": level, "type": "Test ramp"}));
    assert!(made.is_ok(), "{made:?}");
    app.session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Ramp(_))).map(|(id, _)| *id).max().expect("a ramp")
}

#[test]
fn it_opens_on_the_type_of_the_ramp_selected_and_says_what_to_select_otherwise() {
    let mut app = App::sample();
    let id = ramp(&mut app);
    let m = &*app.session.model;
    assert!(RampType::open(m, &[]).err().unwrap_or_default().contains("Select one ramp"));
    let wall = m.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).expect("a wall");
    assert!(RampType::open(m, &[wall]).is_err());
    let d = RampType::open(m, &[id]).unwrap_or_else(|why| panic!("{why}"));
    assert!(d.title().contains("Test ramp") && !d.sections().is_empty() && d.foot().len() == 3);
}

#[test]
fn what_is_picked_is_what_the_type_command_gets_and_one_undo_step_takes_it_back() {
    let mut app = App::sample();
    let id = ramp(&mut app);
    let mut d = RampType::open(&app.session.model, &[id]).unwrap_or_else(|why| panic!("{why}"));
    let p = d.params();
    assert_eq!((&p["category"], &p["name"], &p["solid"]), (&json!("ramp"), &json!("Test ramp"), &json!(false)));
    d.press("check", SOLID, &mut app);
    d.press("check", WALK_ROUNDED, &mut app);
    d.choose(ARROW, 3, &mut app);
    d.choose(PLAN + 1, 1, &mut app);
    let p = d.params();
    assert_eq!(
        (&p["solid"], &p["walk_rounded"], &p["arrow"], &p["plan"]["same"]),
        (&json!(true), &json!(true), &json!("tick"), &json!("no_break_visible"))
    );
    assert_eq!(d.choice(ARROW).and_then(|c| c.current), Some(3));
    assert_eq!(d.press("ok", 0, &mut app), Outcome::Close, "{:?}", d.error());
    let kind = app.session.model.types.ramp.get("Test ramp").cloned().expect("the type");
    assert!(kind.solid && kind.walk_rounded);
    assert!(app.undo());
    assert_eq!(app.session.model.types.ramp.get("Test ramp").map(|k| k.solid), Some(false));
}
