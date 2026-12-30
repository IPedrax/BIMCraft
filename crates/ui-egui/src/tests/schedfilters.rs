//! Schedule Properties' filters of several values, a sort field's blank lines and first values, and chosen elements alone.

use super::*;

/// Four doors marked D-1 to D-4, their schedule on screen, and Schedule Properties at `tab`.
fn doors(tab: usize) -> Harness<'static, BimApp> {
    let mut script = BOX.to_string();
    for i in 0..4 {
        script += &format!("\ndoor {{\"at\": [{}, 0], \"mark\": \"D-{}\"}}", 1000 + i * 1900, i + 1);
    }
    script +=
        "\nschedule {\"name\": \"Doors\", \"category\": \"door\", \"fields\": [\"Mark\", \"Width\", \"Height\"], \"sort\": [\"Mark\"],";
    script += " \"filters\": [{\"field\": \"Width\", \"op\": \"greater\", \"value\": 100}]}";
    let mut h = app(&script);
    browse(&mut h, "Doors");
    h.state_mut().open_schedule_properties(tab, None, Default::default());
    h.run();
    h
}

fn schedule(h: &Harness<BimApp>) -> bimcraft_core::model::Schedule {
    h.state().shown_schedule().expect("a schedule on screen").1
}

/// The filter's comparison picked, down a list longer than its window.
fn compare(h: &mut Harness<BimApp>, op: &str) {
    h.get_by_role_and_label(Role::ComboBox, "Comparison").click();
    h.run();
    h.get_all_by_label(op).last().expect("the item").scroll_to_me();
    h.run();
    h.get_all_by_label(op).last().expect("the item").click();
    h.run();
}

#[test]
fn a_filter_becomes_one_between_two_values_and_one_against_a_field() {
    let mut h = doors(1);
    compare(&mut h, "is between");
    assert_eq!(schedule(&h).filters[0].value, json!([100, 100]), "its value at both ends");
    compare(&mut h, "is less than");
    h.get_by_role_and_label(Role::CheckBox, "Field").click();
    h.run();
    let f = schedule(&h).filters[0].clone();
    assert!(f.to.is_some() && f.value.is_null(), "{f:?}");
}

#[test]
fn a_sort_field_takes_a_blank_line_and_the_selection_is_listed_alone() {
    let mut h = doors(2);
    h.get_all_by_role_and_label(Role::CheckBox, "Blank line").next().expect("the first field's").click();
    h.run();
    assert!(schedule(&h).sort[0].blank);
    let one = ids(&h, "door")[1];
    let mut h = doors(1);
    h.state_mut().selection = vec![one];
    h.run();
    h.get_by_label("Use Selection").click();
    h.run();
    assert_eq!(schedule(&h).only, [h.state().session.model.guid(one)]);
    h.get_by_label("Every Element").click();
    h.run();
    assert!(schedule(&h).only.is_empty());
}
