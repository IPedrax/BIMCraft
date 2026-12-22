//! Manage > Technical Standards: configure drawing standards (NBR, ISO, ANSI, EU), adapting
//! line weights, sheet layouts, object styles, and dimensioning conventions.

use super::*;
use bimcraft_core::standards::TechnicalStandard;

#[test]
fn technical_standards_configure_and_adapt_program() {
    let mut h = app(BOX);
    press(&mut h, "Manage");
    press(&mut h, "Technical Standards");
    assert!(h.state().standards_dialog.is_some(), "Technical Standards button opens dialog");

    // Select NBR and press OK
    h.state_mut().standards_dialog.as_mut().unwrap().selected = TechnicalStandard::Nbr;
    press(&mut h, "OK");
    assert!(h.state().standards_dialog.is_none(), "OK closes dialog");

    let m = &h.state().session.model;
    assert_eq!(m.standard(), TechnicalStandard::Nbr);
    assert_eq!(m.object_style("wall").cut, bimcraft_core::pen::Pen(10));
    assert_eq!(m.object_style("column").cut, bimcraft_core::pen::Pen(12));

    // Verify NBR sheet margins
    let margins = m.standard().sheet_margins("A1");
    assert_eq!(margins.left, 25.0, "NBR 16752 25mm left margin");
    assert_eq!(margins.title_width, 178.0, "NBR 16752 max 178mm title block");
    assert!(margins.folding_marks, "NBR 17067 folding marks");

    // Open again, select ANSI, and press Apply
    press(&mut h, "Technical Standards");
    h.state_mut().standards_dialog.as_mut().unwrap().selected = TechnicalStandard::Ansi;
    press_near(&mut h, "Apply", "Cancel");
    assert!(h.state().standards_dialog.is_some(), "Apply keeps dialog open");
    assert_eq!(h.state().session.model.standard(), TechnicalStandard::Ansi);
    assert_eq!(h.state().session.model.units, bimcraft_core::units::Units::FeetInches);

    press(&mut h, "Cancel");
    assert!(h.state().standards_dialog.is_none(), "Cancel closes dialog");
}

#[test]
fn a_built_in_standard_duplicates_into_one_of_the_projects_from_the_dialog() {
    let mut h = app(BOX);
    press(&mut h, "Manage");
    press(&mut h, "Technical Standards");
    h.state_mut().standards_dialog.as_mut().unwrap().selected = TechnicalStandard::Nbr;
    press(&mut h, "Duplicate…");
    press(&mut h, "Create");
    let m = &h.state().session.model;
    assert!(!m.standard_locked(), "the copy is editable");
    assert!(m.standard_code().is_some_and(|code| code != "nbr"), "the project follows its own standard now");
    assert_eq!(m.standards.len(), 1);
}

#[test]
fn line_weights_and_level_types_are_read_only_under_a_built_in_standard_and_duplicate_opens_them() {
    let mut h = app(BOX);
    h.state_mut().run("standard", json!({"set": "nbr"}));
    let model = std::sync::Arc::clone(&h.state().session.model);
    h.state_mut().line_weights_dialog = Some(crate::lineweights::LineWeightsDialog::new(&model));
    h.run();
    press(&mut h, "Duplicate…");
    assert!(!h.state().session.model.standard_locked(), "Duplicate makes an editable copy");
    assert!(h.state().line_weights_dialog.is_some(), "the dialog stays open on the copy");
    h.state_mut().line_weights_dialog = None;

    h.state_mut().run("standard", json!({"set": "nbr"}));
    let model = std::sync::Arc::clone(&h.state().session.model);
    h.state_mut().level_type_dialog = Some(crate::leveltypes::LevelTypeDialog::new(&model, "Level Head".into(), Vec::new()));
    h.run();
    press(&mut h, "Duplicate Standard…");
    assert!(!h.state().session.model.standard_locked());
}

#[test]
fn ok_in_a_type_dialog_changes_the_type_and_the_elements_it_was_opened_for_as_one_undo_step() {
    let mut h = app(BOX);
    let level = ids(&h, "level")[0];
    let of = |h: &Harness<BimApp>| match h.state().session.model.elements.get(level) {
        Some(Element::Level(l)) => l.type_name.clone(),
        _ => panic!("the level"),
    };
    let model = std::sync::Arc::clone(&h.state().session.model);
    let name = model.default_type("level").unwrap().to_string();
    let (types, own) = (model.level_types.clone(), of(&h));
    let steps = h.state().session.history().len();
    h.state_mut().level_type_dialog = Some(crate::leveltypes::LevelTypeDialog::new(&model, name.clone(), vec![level]));
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Show level name").click_accesskit();
    h.run();
    press(&mut h, "OK");
    assert!(h.state().level_type_dialog.is_none());
    assert_ne!(h.state().session.model.level_types, types);
    assert_eq!(of(&h), Some(name));
    assert_eq!(h.state().session.history().len(), steps + 1);
    h.state_mut().run("undo", json!({}));
    assert_eq!((h.state().session.model.level_types.clone(), of(&h)), (types, own));
}

#[test]
fn a_duplicate_edited_and_given_to_the_selection_is_one_undo_step_for_a_wall_and_for_a_component() {
    // A wall's type, one of a category; a component's, one of a family.
    let table = r#"family {"name": "Undo Box", "category": "furniture", "parameters": [{"name": "Width", "value": 1000}], "types": {"A": {}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 500], [0, 500]], "to": 500}]}
component {"family": "Undo Box", "type": "A", "at": [3000, 3000]}"#;
    for (of, field_name, typed) in [("wall", "Thickness", "77"), ("component", "Width", "1234")] {
        let mut h = app(&format!("{BOX}\n{table}"));
        let id = ids(&h, of)[0];
        h.state_mut().selection = vec![id];
        h.run();
        let was = field(&h, id, "type");
        press(&mut h, "Edit Type");
        press(&mut h, "Duplicate…");
        type_into(&mut h, "New type", "Mine");
        press(&mut h, "Create");
        let made = std::sync::Arc::clone(&h.state().session.model);
        let steps = h.state().session.history().len();
        let node = h.query_all_by_role_and_label(Role::TextInput, field_name).next().unwrap();
        node.scroll_to_me();
        node.focus();
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.query_all_by_role_and_label(Role::TextInput, field_name).next().unwrap().type_text(typed);
        h.run();
        press(&mut h, "OK");
        assert!(h.state().type_dialog.is_none() && h.state().family_dialog.is_none(), "{of}: {}", h.state().status.text);
        assert_eq!(field(&h, id, "type"), json!("Mine"), "{of}");
        let now = std::sync::Arc::clone(&h.state().session.model);
        assert!(now.types != made.types || now.families != made.families, "{of}: the type changed");
        assert_eq!(h.state().session.history().len(), steps + 1, "{of}: one undo step");
        h.state_mut().run("undo", json!({}));
        assert_eq!(field(&h, id, "type"), was, "{of}");
        let back = std::sync::Arc::clone(&h.state().session.model);
        assert!(back.types == made.types && back.families == made.families, "{of}: undone together");
    }
}
