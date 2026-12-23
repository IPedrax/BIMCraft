//! Rooms not placed yet: added in the room schedule, placed by the Room tool one after the other, and taken off the plan.

use super::*;

fn rows(h: &Harness<BimApp>) -> Vec<(String, bool)> {
    let m = &h.state().session.model;
    let mut out: Vec<(String, bool)> = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Room(r) => Some((r.number.clone(), true)),
            Element::UnplacedRoom(r) => Some((r.number.clone(), false)),
            _ => None,
        })
        .collect();
    out.sort();
    out
}

fn from_menu(h: &mut Harness<BimApp>, item: &str) {
    press(h, "Rooms");
    press(h, item);
}

#[test]
fn rooms_are_added_in_the_schedule_placed_in_turn_and_taken_off_the_plan() {
    let mut h = app(BOX);
    browse(&mut h, "Room Schedule");
    from_menu(&mut h, "Add Room");
    from_menu(&mut h, "Add Room");
    let said = |list: &[(&str, bool)]| list.iter().map(|(n, p)| (n.to_string(), *p)).collect::<Vec<_>>();
    let (a, b) = (rows(&h)[0].0.clone(), rows(&h)[1].0.clone());
    assert_eq!(rows(&h), said(&[(&a, false), (&b, false)]));
    // The one just added is picked: the tool takes it, on a plan.
    let picked = h.state().selection.clone();
    assert_eq!(picked.len(), 1);
    from_menu(&mut h, "Place Room");
    assert!(matches!(h.state().sheet, Sheet::Plan(_)) && h.state().tool == Tool::Room);
    assert_eq!(h.state().room_to_place, picked.iter().next().copied());
    assert!(h.query_by_label("Not placed: 2").is_some());
    let at = h.state().screen(bimcraft_core::geom::P2(4000.0, 3000.0));
    click_at(&mut h, at);
    assert_eq!(rows(&h), said(&[(&a, false), (&b, true)]), "the same room, now with a place");
    assert!(h.query_by_label("Not placed: 1").is_some(), "and the tool goes on to the next");
    assert_ne!(h.state().room_to_place, None);

    h.state_mut().set_tool(Tool::Modify);
    h.state_mut().selection = picked;
    browse(&mut h, "Room Schedule");
    from_menu(&mut h, "Unplace Room");
    assert_eq!(rows(&h), said(&[(&a, false), (&b, false)]));
}
