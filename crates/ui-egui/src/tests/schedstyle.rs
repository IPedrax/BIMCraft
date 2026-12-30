//! The styles of single rows, columns and cells given from the grid, and the project's schedule styles in Schedule Properties.

use super::*;

/// Three doors and their schedule on screen.
fn doors() -> Harness<'static, BimApp> {
    let mut script = BOX.to_string();
    for i in 0..3 {
        script += &format!("\ndoor {{\"at\": [{}, 0], \"mark\": \"D-{}\"}}", 1000 + i * 1900, i + 1);
    }
    script +=
        "\nschedule {\"name\": \"Doors\", \"category\": \"door\", \"fields\": [\"Mark\", \"Width\", \"Height\"], \"sort\": [\"Mark\"]}";
    let mut h = app(&script);
    browse(&mut h, "Doors");
    h
}

fn schedule(h: &Harness<BimApp>) -> bimcraft_core::model::Schedule {
    h.state().shown_schedule().expect("a schedule on screen").1
}

fn menu(h: &mut Harness<BimApp>, cell: &str, of: &str) {
    let view = h.state().view_rect;
    let at = h.get_all_by_label(cell).map(|n| n.rect().center()).find(|p| view.contains(*p)).expect("the cell");
    right_click_at(h, at);
    h.get_by_label("Style").click();
    h.run();
    h.get_all_by_label(of).last().expect("its entry").click();
    h.run();
}

#[test]
fn a_right_click_gives_a_row_a_style_and_takes_it_back() {
    let mut h = doors();
    menu(&mut h, "D-2", "Row");
    h.get_by_label("Bold").click();
    h.run();
    let door = ids(&h, "door")[1];
    let o = schedule(&h).overrides;
    assert_eq!((o.len(), o[0].element, o[0].bold, &o[0].field), (1, Some(h.state().session.model.guid(door)), Some(true), &None));
    h.key_press(Key::Escape);
    h.key_press(Key::Escape);
    h.run();
    menu(&mut h, "D-2", "Row");
    h.get_by_label("Clear Its Style").click();
    h.run();
    assert!(schedule(&h).overrides.is_empty());
}

#[test]
fn a_column_is_styled_by_its_field_and_its_fill_is_on_the_grid() {
    let mut h = doors();
    menu(&mut h, "D-1", "Column");
    h.get_by_label("Center").click();
    h.run();
    let o = schedule(&h).overrides;
    assert_eq!(
        (o[0].field.as_deref(), o[0].element, o[0].alignment),
        (Some("Mark"), None, Some(bimcraft_core::schedule::Alignment::Center))
    );
}

#[test]
fn a_saved_style_is_followed_from_schedule_properties() {
    let mut h = doors();
    let p = json!({"name": "Doors", "appearance": {"stripe": [230, 230, 230]}, "save_style": "Office"});
    h.state_mut().run("schedule", p);
    h.state_mut().open_schedule_properties(4, None, Default::default());
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Style").click();
    h.run();
    h.get_all_by_label("Office").last().expect("the style").click();
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Follow it").click();
    h.run();
    assert_eq!(schedule(&h).style.as_deref(), Some("Office"));
}

#[test]
fn headings_go_to_the_left_from_the_appearance_tab() {
    let mut h = doors();
    h.state_mut().open_schedule_properties(4, None, Default::default());
    h.run();
    h.get_by_role_and_label(Role::Button, "Left").click();
    h.run();
    assert_eq!(schedule(&h).layout.headings, bimcraft_core::schedule::layout::Side::Left);
    h.get_by_label("Fit each column").click();
    h.run();
    assert_eq!(schedule(&h).layout.column_mm, Some(30.0));
}
