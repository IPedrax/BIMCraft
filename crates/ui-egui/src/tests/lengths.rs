//! One box for every length (`length.rs`): feet, inches and fractions in a feet project, read on Enter or when it is left.

use super::*;

const FEET: &str = r#"units {"length": "ft-in"}"#;

/// A window of one field, `make`, over a value.
fn field(units: bimcraft_core::units::Units, v: f64, make: fn(&mut f64) -> egui::DragValue<'_>) -> Harness<'static, f64> {
    Harness::builder().with_size(vec2(300., 60.)).build_ui_state(
        move |ui, v: &mut f64| {
            crate::length::follow(units);
            let l = ui.label("Size");
            ui.add(make(v)).labelled_by(l.id);
            ui.button("Elsewhere").on_hover_text("");
        },
        v,
    )
}

fn type_in(h: &mut Harness<f64>, text: &str) {
    h.get_by_role_and_label(Role::SpinButton, "Size").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    for c in text.chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.run();
    }
}

#[test]
fn a_length_box_reads_feet_inches_and_fractions_once_it_is_left() {
    use bimcraft_core::units::Units::{FeetInches, Metres};
    let mut h = field(FeetInches, 304.8, |v| crate::length::model(v, 0.0..=1e6));
    type_in(&mut h, "3-1/2\"");
    assert_eq!(*h.state(), 304.8, "not key by key: a 3 on its way is no 3 feet");
    h.key_press(Key::Enter);
    h.run();
    assert!((h.state() - 88.9).abs() < 1e-3, "{}", h.state());
    // On paper a bare number is inches, and in a metric project millimetres, whatever the model is in.
    let paper: fn(&mut f64) -> egui::DragValue<'_> = |v| crate::length::paper(v, 0.0..=50.0);
    let mut h = field(FeetInches, 2.5, paper);
    type_in(&mut h, "3/32");
    h.key_press(Key::Enter);
    h.run();
    assert!((h.state() - 2.38125).abs() < 1e-3, "{}", h.state());
    let mut h = field(Metres, 2.5, paper);
    type_in(&mut h, "3.5");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(*h.state(), 3.5);
    // Opened and left as it is, it keeps what it rounds.
    let mut h = field(FeetInches, 100.03, |v| crate::length::model(v, 0.0..=1e6));
    h.get_by_role_and_label(Role::SpinButton, "Size").click();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(*h.state(), 100.03);
}

/// The Family Editor's Offset and Radius while a form is sketched are the project's too: 1' was read as nothing.
#[test]
fn a_sketchs_offset_in_the_family_editor_is_typed_in_feet_and_inches() {
    let mut h = app(FEET);
    h.set_size(vec2(1700., 1000.));
    h.state_mut().run(
        "family",
        json!({"name": "Box", "types": {"A": {}}, "forms": [{"profile": [[0, 0], [100, 0], [100, 50], [0, 50]], "from": 0, "to": 60}]}),
    );
    h.state_mut().edit_family("Box");
    h.run();
    h.get_by_role_and_label(Role::Button, "Extrusion").click();
    h.run();
    h.get_by_role_and_label(Role::Button, "Pick Lines").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Offset").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::TextInput, "Offset").type_text("1' 3-1/2\"");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let options = h.state().active_family().unwrap().sketch.as_ref().unwrap().options();
    assert!((options.offset - 393.7).abs() < 1e-3, "{}", options.offset);
    assert_eq!(
        h.get_by_role_and_label(Role::TextInput, "Offset").value().as_deref(),
        Some("1'-3 1/2\""),
        "and written as the project does"
    );
}
