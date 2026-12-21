//! The routing settings' buttons: Plumbing > Pipe Settings and Electrical > Cable Tray & Conduit Settings open the one
//! Building Codes window on their discipline's sections.

use super::*;
use bimcraft_core::codes::Discipline;

#[test]
fn pipe_settings_opens_the_building_codes_plumbing_tab_at_the_pipe_segments() {
    let mut h = app(BOX);
    press(&mut h, "Plumbing");
    press(&mut h, "Pipe Settings");
    let d = h.state().codes_dialog.as_ref().expect("the Building Codes window opens");
    assert!(d.on_section(Discipline::Plumbing, &["pipe_segments"]), "on the plumbing code's pipe segments");
    // The segments are rules there: the international PE is listed.
    assert!(h.query_all_by_label_contains("PE 100 SDR 11").next().is_some(), "the PE segment is shown");
}

#[test]
fn cable_tray_and_conduit_settings_opens_the_electrical_tab_at_the_tray_sizes() {
    let mut h = app(BOX);
    press(&mut h, "Electrical");
    press(&mut h, "Cable Tray & Conduit Settings");
    let d = h.state().codes_dialog.as_ref().expect("the Building Codes window opens");
    assert!(d.on_section(Discipline::Electrical, &["cable_tray_segments"]));
}
