//! Schedule Properties' phase, linked elements and the schedule within a schedule.

use super::*;

/// A room of two doors, its schedule on screen, and Schedule Properties at Filter.
fn rooms() -> Harness<'static, BimApp> {
    let mut h = app(&format!(
        "{BOX}\nroom {{\"point\": [2000, 3000], \"name\": \"Hall\"}}\ndoor {{\"at\": [2000, 0], \"mark\": \"D-1\"}}\n\
         door {{\"at\": [5000, 0], \"mark\": \"D-2\"}}\nschedule {{\"name\": \"Rooms\", \"category\": \"room\", \"fields\": [\"Name\", \"Area\"]}}"
    ));
    browse(&mut h, "Rooms");
    h.state_mut().open_schedule_properties(1, None, Default::default());
    h.run();
    h
}

fn schedule(h: &Harness<BimApp>) -> bimcraft_core::model::Schedule {
    h.state().shown_schedule().expect("a schedule on screen").1
}

fn choose_in(h: &mut Harness<BimApp>, label: &str, item: &str) {
    h.get_by_role_and_label(Role::ComboBox, label).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, label).click();
    h.run();
    h.get_all_by_label(item).last().expect("the item").click();
    h.run();
}

#[test]
fn a_phase_is_chosen_and_links_are_listed() {
    let mut h = rooms();
    let phase = h.state().session.model.phases[0].clone();
    choose_in(&mut h, "Phase", &phase);
    assert_eq!(schedule(&h).phase, Some(phase));
    choose_in(&mut h, "Phase", "Every phase");
    assert_eq!(schedule(&h).phase, None);
    h.get_by_role_and_label(Role::CheckBox, "Include elements in links").click();
    h.run();
    assert!(schedule(&h).linked);
}

#[test]
fn doors_are_listed_within_the_rooms_and_the_grid_shows_them() {
    let mut h = rooms();
    choose_in(&mut h, "Under each row", "Doors");
    let within = schedule(&h).embed.expect("a schedule within");
    assert_eq!(within.of, "door");
    h.state_mut().run("schedule", json!({"name": "Rooms", "embed": {"of": "door", "fields": ["Mark", "Width"]}}));
    h.run();
    assert!(h.query_all_by_label("D-2").next().is_some(), "its doors stand under the room");
    choose_in(&mut h, "Under each row", "Nothing");
    assert!(schedule(&h).embed.is_none());
}
