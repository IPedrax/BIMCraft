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

#[test]
fn a_project_adds_copies_renames_and_deletes_pipe_segments_and_systems() {
    use bimcraft_core::routing::Carrier;
    let mut h = app(BOX);
    press(&mut h, "Plumbing");
    press(&mut h, "Pipe Settings");
    let entry = |h: &mut Harness<BimApp>, name: &str| {
        h.state_mut().codes_dialog.as_mut().unwrap().entry = name.into();
        h.run();
    };
    let rules =
        |h: &mut Harness<BimApp>, key: &str| h.state_mut().codes_dialog.as_mut().unwrap().tab_mut(Discipline::Plumbing).rules[key].clone();
    // A new segment, named: blank, and its sizes open to fill in.
    entry(&mut h, "PEX");
    press(&mut h, "Add Segment");
    assert!(rules(&mut h, "pipe_segments")["PEX"]["sizes"].is_array(), "round, as a pipe is");
    assert_eq!(h.state().codes_dialog.as_ref().unwrap().table, Some(("pipe_segments".into(), "PEX".into())), "its sizes open");
    let pex = json!({"material": "PEX", "sizes": [{"dn": 16, "inner": 12, "outer": 16}]});
    let tab = h.state_mut().codes_dialog.as_mut().unwrap().tab_mut(Discipline::Plumbing);
    tab.rules.get_mut("pipe_segments").unwrap().insert("PEX".into(), pex.clone());
    h.run();
    // Copied under the next free name, then renamed.
    press(&mut h, "Duplicate");
    assert_eq!(rules(&mut h, "pipe_segments")["PEX 2"], pex);
    entry(&mut h, "PEX-AL");
    press(&mut h, "Rename");
    assert_eq!(rules(&mut h, "pipe_segments")["PEX-AL"], pex);
    assert!(rules(&mut h, "pipe_segments").get("PEX 2").is_none(), "only the project had it: gone");
    // One of the library's, deleted: listed below with the way back until OK.
    h.state_mut().codes_dialog.as_mut().unwrap().card = Some(("pipe_segments".into(), "PE 100 SDR 17".into()));
    h.run();
    press(&mut h, "Delete");
    assert_eq!(rules(&mut h, "pipe_segments")["PE 100 SDR 17"], Value::Null);
    assert!(h.query_by_label("Deleted in this project").is_some());
    // A system, picked from the carrier's classifications.
    h.state_mut().codes_dialog.as_mut().unwrap().tab_mut(Discipline::Plumbing).section = "pipe_systems".into();
    h.run();
    entry(&mut h, "Grey Water Reuse");
    press(&mut h, "Add System");
    press(&mut h, "OK");
    let m = &h.state().session.model;
    let pipes = m.segments(Carrier::Pipe);
    assert!(pipes.contains_key("PEX") && pipes.contains_key("PEX-AL"), "{:?}", pipes.keys());
    assert!(!pipes.contains_key("PE 100 SDR 17"));
    let systems = m.systems(Carrier::Pipe);
    assert_eq!(systems.get("Grey Water Reuse").map(|s| s.classification.as_str()), Some(Carrier::Pipe.classifications()[0]));
}

/// Pictures of the Building Codes window at the routing sections and a few others, in the light and dark looks, when
/// `BIMCRAFT_CODES_DUMP` names a folder: what to look at after a change to the window.
#[test]
fn codes_window_gallery() {
    let Ok(folder) = std::env::var("BIMCRAFT_CODES_DUMP") else { return };
    let shots: &[(Discipline, &str)] = &[
        (Discipline::Plumbing, "pipe_segments"),
        (Discipline::Plumbing, "pipe_systems"),
        (Discipline::Plumbing, "cold_water"),
        (Discipline::Plumbing, "drainage"),
        (Discipline::Plumbing, "fixtures"),
        (Discipline::Mechanical, "duct_segments"),
        (Discipline::Mechanical, "duct_systems"),
        (Discipline::Electrical, "cable_tray_segments"),
        (Discipline::Electrical, "conduit_segments"),
        (Discipline::Electrical, "conduit_systems"),
        (Discipline::Electrical, "circuits"),
        (Discipline::Architectural, "stairs"),
        (Discipline::Architectural, "rooms"),
    ];
    for dark in [false, true] {
        for (d, key) in shots {
            let mut h = app(BOX);
            h.set_size(egui::vec2(1600.0, 1000.0));
            if dark {
                h.ctx.set_theme(egui::Theme::Dark);
            }
            let m = h.state().session.model.clone();
            h.state_mut().codes_dialog = Some(crate::codes::CodesDialog::at_section(&m, *d, key));
            h.run();
            let look = if dark { "dark" } else { "light" };
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{}-{key}-{look}.png", d.key()))).unwrap();
            // And its first rule that is a table, opened.
            let first = h.state().codes_dialog.as_ref().and_then(|c| {
                let tab = c.tabs.iter().find(|t| t.discipline == *d)?;
                tab.rules.get(*key)?.iter().find(|(_, v)| v.is_object() || v.is_array()).map(|(k, _)| k.clone())
            });
            if let Some(rule) = first {
                if let Some(c) = h.state_mut().codes_dialog.as_mut() {
                    c.table = Some((key.to_string(), rule.clone()));
                    c.card = Some((key.to_string(), rule));
                }
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{}-{key}-{look}-open.png", d.key()))).unwrap();
            }
        }
        // A catalogue edited: a segment added and one of the library's deleted.
        let mut h = app(BOX);
        h.set_size(egui::vec2(1600.0, 1000.0));
        if dark {
            h.ctx.set_theme(egui::Theme::Dark);
        }
        let m = h.state().session.model.clone();
        h.state_mut().codes_dialog = Some(crate::codes::CodesDialog::at_section(&m, Discipline::Plumbing, "pipe_segments"));
        h.run();
        h.state_mut().codes_dialog.as_mut().unwrap().entry = "PEX".into();
        h.run();
        press(&mut h, "Add Segment");
        h.state_mut().codes_dialog.as_mut().unwrap().card = Some(("pipe_segments".into(), "PE 100 SDR 17".into()));
        h.run();
        press(&mut h, "Delete");
        h.state_mut().codes_dialog.as_mut().unwrap().table = Some(("pipe_segments".into(), "PEX".into()));
        h.run();
        let look = if dark { "dark" } else { "light" };
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("plumbing-pipe_segments-{look}-edited.png"))).unwrap();
    }
}
