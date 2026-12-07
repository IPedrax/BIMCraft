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
