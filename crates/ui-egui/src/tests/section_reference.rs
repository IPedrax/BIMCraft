//! Reference sections in the window: the Section tool's option, the double click that opens the section a mark refers to, and the
//! Reference group in Properties.

use super::*;

/// The house of [`BOX`] cut twice across, looking north: `Cut` at y 1500 and `Other` at y 3000, and a mark at y 4500 that opens
/// `Cut`.
fn cut_house() -> (Harness<'static, BimApp>, [Id; 3]) {
    let script = [
        BOX,
        r#"section {"start": [-1000, 1500], "end": [9000, 1500], "name": "Cut", "number": "1"}"#,
        r#"section {"start": [-1000, 3000], "end": [9000, 3000], "name": "Other", "number": "2"}"#,
        r#"section {"start": [-1000, 4500], "end": [9000, 4500], "target": "Cut"}"#,
    ]
    .join("\n");
    let h = app_at(&script, 0.05);
    let at = |y: f64| find(&h, |e| matches!(e, Element::Section(v) if v.start.1 == y));
    let marks = [at(1500.0), at(3000.0), at(4500.0)];
    (h, marks)
}

#[test]
fn a_double_click_on_a_reference_section_opens_the_section_it_refers_to() {
    let (mut h, [cut, _, _]) = cut_house();
    double_click(&mut h, P2(-500.0, 4500.0));
    assert_eq!(h.state().sheet, Sheet::Section(cut));
}

#[test]
fn the_section_tool_makes_a_reference_section_when_told() {
    let (mut h, [cut, ..]) = cut_house();
    press(&mut h, "View");
    press(&mut h, "Section");
    // Off, it draws a section as before.
    assert!(h.query_by_role_and_label(Role::ComboBox, "Section:").is_none());
    press(&mut h, "Reference another section");
    assert!(h.query_by_role_and_label(Role::ComboBox, "Section:").is_some());
    click(&mut h, P2(-1000.0, 5200.0));
    click(&mut h, P2(9000.0, 5200.0));
    let mark = find(&h, |e| matches!(e, Element::Section(v) if v.start.1 == 5200.0));
    // The first section by name, until another is picked; a mark, which the Project Browser doesn't list.
    assert_eq!((field(&h, mark, "target"), field(&h, mark, "number")), (json!(cut), json!("1")));
    assert!(h.query_all_by_label("Section 1").next().is_none());
    assert!(h.state().status.text.contains("its mark opens `Cut`"), "{}", h.state().status.text);
}

#[test]
fn with_no_section_to_refer_to_the_tool_says_so_and_draws_nothing() {
    let mut h = app_at(BOX, 0.05);
    press(&mut h, "View");
    press(&mut h, "Section");
    press(&mut h, "Reference another section");
    assert!(h.query_by_label("No sections yet: draw the one to refer to first.").is_some());
    click(&mut h, P2(-1000.0, 3000.0));
    click(&mut h, P2(9000.0, 3000.0));
    assert!(ids(&h, "section").is_empty());
    assert!(h.state().status.error, "{}", h.state().status.text);
}

#[test]
fn properties_turn_a_reference_section_into_a_view_of_its_own_and_back() {
    let (mut h, [cut, _, mark]) = cut_house();
    click(&mut h, P2(-500.0, 4500.0));
    assert_eq!(h.state().selection, [mark]);
    // The two lists stay inside the palette.
    let edge = panel_rect(&h, "left").right();
    for list in ["Shows:", "Section:"] {
        let right = h.get_by_role_and_label(Role::ComboBox, list).rect().right();
        assert!(right <= edge, "`{list}` ends at {right}, past the palette's {edge}");
    }
    choose(&mut h, "Shows:", "Its Own View");
    assert_eq!((field(&h, mark, "target"), field(&h, mark, "name")), (json!(null), json!("Section 1")));
    assert!(browser_row_in(&h, "Section 1").is_some());
    assert!(h.query_by_role_and_label(Role::ComboBox, "Section:").is_none());
    choose(&mut h, "Shows:", "Another Section");
    assert_eq!((field(&h, mark, "target"), field(&h, mark, "name")), (json!(cut), json!("Cut")));
    assert!(h.query_all_by_label("Section 1").next().is_none());
}
