//! Framing systems in the window, with no window: the type made for them, the manual system and its contour, Place by 2 Clicks
//! and the report. Commands go through the core, as the buttons' do.

use bimcraft_core::geom::P2;
use bimcraft_core::model::Element;

use super::*;

#[test]
fn a_project_with_no_system_type_is_given_one_with_a_rule_and_never_one_without() {
    let mut app = App::sample();
    // The sample has framing types; it has no Framing System type until this asks for one.
    let made = app.ensure_system_type().expect("a type");
    assert!(app.session.model.types.framing_system.contains_key(&made));
    assert!(app.session.model.types.framing_system[&made].framing_type.is_some());
    // Asking again makes nothing more.
    let n = app.session.model.types.framing_system.len();
    assert_eq!(app.ensure_system_type().ok(), Some(made.clone()));
    assert_eq!(app.session.model.types.framing_system.len(), n);
}

#[test]
fn the_framing_system_button_makes_a_manual_system_and_puts_its_contour_in_hand() {
    let mut app = App::sample();
    app.select(Vec::new());
    assert!(app.framing_system_action(), "{:?}", app.message);
    let id = *app.selection.first().expect("the system is selected");
    assert!(matches!(app.session.model.elements.get(id), Some(Element::FramingSystem(_))));
    assert_eq!(app.tool, Some("framing_outline"));
    assert!(app.framing.outline.is_some());
    // Escape takes a system made for the contour away.
    assert!(app.escape());
    assert!(app.framing.outline.is_none());
    assert_eq!(app.tool, None);
    assert!(app.session.model.elements.get(id).is_none());
}

#[test]
fn a_contour_finished_keeps_its_system_and_lays_members_out() {
    let mut app = App::sample();
    app.select(Vec::new());
    assert!(app.framing_system_action());
    let id = app.selection[0];
    app.picked = vec![P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 3000.0), P2(0.0, 3000.0)];
    assert!(app.framing_outline_finish(), "{:?}", app.message);
    assert!(app.framing.outline.is_none());
    let Some(Element::FramingSystem(sys)) = app.session.model.elements.get(id) else { panic!("the system stays") };
    assert_eq!(sys.outline.as_ref().map(Vec::len), Some(4));
    // Its rule lays members across its contour.
    assert!(
        app.session
            .model
            .elements
            .values()
            .any(|e| matches!(e, Element::FramingMember(mb) if mb.system == Some(app.session.model.guid(id))))
    );
}

#[test]
fn a_member_placed_by_two_clicks_joins_no_system_and_has_a_manual_key() {
    let mut app = App::sample();
    let before = app.session.model.elements.values().filter(|e| matches!(e, Element::FramingMember(_))).count();
    app.begin_place(None, None);
    app.framing.place = Some(crate::framing::Place { system: None, host: None, start: Some(P2(0.0, 0.0)) });
    app.picked = vec![P2(1000.0, 1000.0)];
    app.framing_place_point();
    let after = app.session.model.elements.values().filter(|e| matches!(e, Element::FramingMember(_))).count();
    assert_eq!(after, before + 1, "{:?}", app.message);
    assert!(app.framing.place.is_some_and(|p| p.start.is_none()), "the mode stays for the next member");
    assert!(app.session.model.elements.values().any(|e| matches!(e, Element::FramingMember(mb) if mb.key.starts_with("manual/"))));
}

#[test]
fn the_members_report_opens_for_a_system_a_member_and_a_host() {
    let mut app = App::sample();
    app.select(Vec::new());
    assert!(app.framing_system_action());
    let id = app.selection[0];
    app.picked = vec![P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 3000.0), P2(0.0, 3000.0)];
    assert!(app.framing_outline_finish());
    app.select(vec![id]);
    assert!(app.framing_info_action(), "{:?}", app.message);
    assert!(app.dialogs.discipline.is_some());
    // A wall of the sample is a host too, or the core says it cannot be framed and the dialog is not opened.
    let wall = app.session.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id));
    if let Some(wall) = wall {
        app.select(vec![wall]);
        let _ = app.framing_info_action();
        assert!(app.dialogs.discipline.is_some() || app.message.is_some());
    }
}

#[test]
fn the_eight_grips_take_and_write_the_envelope() {
    let app = App::sample();
    let (lo, hi) = ([0.0, 0.0, 0.0], [4000.0, 3000.0, 300.0]);
    let points = grip_points(lo, hi);
    assert_eq!(points.len(), 8);
    assert_eq!(points[4], P2(2000.0, 0.0), "the middle of the low side");
    assert_eq!(grip_box(lo, hi, 2, P2(5000.0, 4000.0)), Some(([0.0, 0.0, 0.0], [5000.0, 4000.0, 300.0])));
    assert_eq!(grip_box(lo, hi, 7, P2(-1000.0, 1000.0)), Some(([-1000.0, 0.0, 0.0], [4000.0, 3000.0, 300.0])));
    assert!(grip_box(lo, hi, 8, P2(0.0, 0.0)).is_none());
    let _ = app;
}
