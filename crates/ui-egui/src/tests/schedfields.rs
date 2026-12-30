//! Schedule Properties' fields from elsewhere, minimum and maximum, a column's own unit and what stands for nothing.

use super::*;

/// Two rooms with a door between them, and the door schedule on screen.
fn flat() -> Harness<'static, BimApp> {
    let mut h = app(&format!(
        "{BOX}\nwall {{\"points\": [[4000, 0], [4000, 6000]]}}\nroom {{\"point\": [2000, 3000], \"name\": \"Hall\"}}\n\
         room {{\"point\": [6000, 3000], \"name\": \"Bath\"}}\ndoor {{\"at\": [4000, 3000]}}\ndoor {{\"at\": [2000, 0]}}"
    ));
    let fields = json!(["Mark", "Comments", "Width"]);
    h.state_mut().session.execute("schedule", &json!({"name": "Doors", "category": "door", "fields": fields})).unwrap();
    h.run();
    browse(&mut h, "Doors");
    h
}

fn fields(h: &Harness<BimApp>) -> Vec<bimcraft_core::schedule::Field> {
    h.state().shown_schedule().expect("a schedule on screen").1.fields
}

/// Picks `item` in the list labelled `label`.
fn choose_in(h: &mut Harness<BimApp>, label: &str, item: &str) {
    h.get_by_role_and_label(Role::ComboBox, label).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, label).click();
    h.run();
    h.get_all_by_label(item).last().expect("the item").click();
    h.run();
}

#[test]
fn a_field_of_the_room_a_door_opens_into_is_added_from_its_own_list() {
    let mut h = flat();
    h.state_mut().open_schedule_properties(0, None, Default::default());
    h.run();
    h.get_by_label("Add Field…").click();
    h.run();
    choose_in(&mut h, "Fields from:", "To Room");
    h.get_by_role_and_label(Role::CheckBox, "To Room: Name").click();
    h.run();
    h.get_by_label("Done").click();
    h.run();
    assert_eq!(fields(&h).last().map(|f| f.name.as_str()), Some("To Room: Name"));
    assert!(h.query_all_by_label_contains("To Room: Name").next().is_some(), "its column is headed by its source and its name");
}

#[test]
fn formatting_gives_a_column_its_range_its_unit_and_a_word_for_nothing() {
    let mut h = flat();
    h.state_mut().open_schedule_properties(3, Some(2), Default::default());
    h.run();
    choose_in(&mut h, "Calculation", "Calculate minimum and maximum");
    choose_in(&mut h, "Unit", "m");
    choose_in(&mut h, "Show no value as", "–");
    let f = fields(&h)[2].clone();
    assert!(f.least && f.greatest && !f.total && !f.middle, "{f:?}");
    assert_eq!((f.format.and_then(|x| x.unit).as_deref(), f.empty.as_deref()), (Some("m"), Some("–")));
}
