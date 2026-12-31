//! Framing systems that lay beams, in the window: a Framing System Type's own rows (its beam type, start, spacing, end, layout and
//! direction) and its picture, a system's own settings in Properties and in its dialog, its beams' way back to it on the
//! right-click menu, and a Framing Rule's window, which shows the settings of what the rule frames.

use super::*;
use crate::framing_diagram::On;
use bimcraft_core::framing::beams;
use bimcraft_core::sketch::SketchLine;

/// A system of beams `Joist`, 40 by 300, a metre apart over 6 m by 4 m of Level 2, and a second beam type, `Wide`.
const SYSTEM: &str = r#"type {"category": "beam", "name": "Joist", "width": 40, "depth": 300}
type {"category": "beam", "name": "Wide", "width": 80, "depth": 300}
type {"category": "framingsystem", "name": "Joists", "beam_type": "Joist", "spacing": 1000}
framing_system {"name": "S", "type": "Joists", "level": "Level 2", "outline": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]]}"#;

/// The app with the system of `script` selected.
fn selected(script: &str) -> (Harness<'static, BimApp>, Id) {
    let mut h = app(script);
    let id = *ids(&h, "framingsystem").first().unwrap_or_else(|| panic!("no system: {}", h.state().status.text));
    h.state_mut().selection = vec![id];
    h.run();
    (h, id)
}

/// The type of each beam a system holds and how far north it stands, in millimetres.
fn laid(h: &Harness<BimApp>, id: Id) -> Vec<(String, i64)> {
    let m = &h.state().session.model;
    let Some(Element::FramingSystem(sys)) = m.elements.get(id) else { panic!("{id} is no system") };
    let run = |id: Id| m.elements.get(id).and_then(Element::run);
    beams::beams(m, sys).into_iter().filter_map(run).map(|r| (r.type_name.clone(), r.start.1.round() as i64)).collect()
}

fn rows(name: &str, stations: &[i64]) -> Vec<(String, i64)> {
    stations.iter().map(|y| (name.to_string(), *y)).collect()
}

fn error(h: &Harness<BimApp>) -> String {
    let said = h.state().type_dialog.as_ref().and_then(|d| d.error.clone());
    said.unwrap_or_else(|| h.state().status.text.clone())
}

#[test]
fn a_system_types_beam_type_and_spacing_change_every_system_of_it_in_a_step() {
    let (mut h, id) = selected(SYSTEM);
    assert_eq!(laid(&h, id), rows("Joist", &[1000, 2000, 3000]));
    let steps = h.state().session.history().len();
    press(&mut h, "Edit Type");
    // What a system of beams has, and nothing of a wall's.
    for label in ["Beam Type", "Start Offset", "Spacing", "End Offset", "Layout", "Direction"] {
        assert!(h.query_all_by_label(label).next().is_some(), "no row {label}");
    }
    for label in ["Made Of", "Framing Rule", "Kings", "Top Plates", "Wall Openings"] {
        assert!(h.query_all_by_label(label).next().is_none(), "{label} is no setting of beams");
    }
    let d = h.state().type_dialog.as_ref().and_then(|d| d.system.as_ref());
    assert_eq!(d.map(|s| s.beam_type()), Some("Joist"));
    choose_in_dialog(&mut h, "Beam Type", "Wide");
    choose_in_dialog(&mut h, "Layout", "Centre");
    type_in_dialog(&mut h, "Spacing", "1500");
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_none(), "{}", error(&h));
    // Three axes at 1500 mm centres leave 500 mm clear to the limits on each side.
    assert_eq!(laid(&h, id), rows("Wide", &[500, 2000, 3500]), "{}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(laid(&h, id), rows("Joist", &[1000, 2000, 3000]));
}

#[test]
fn the_spacing_rule_can_be_changed_by_type_or_for_just_one_system() {
    let (mut h, id) = selected(SYSTEM);
    press(&mut h, "Edit Type");
    choose_in_dialog(&mut h, "Spacing Rule", "Maximum");
    type_in_dialog(&mut h, "Spacing", "1500");
    press(&mut h, "OK");
    assert_eq!(laid(&h, id), rows("Joist", &[1333, 2667]), "{}", error(&h));
    assert!(h.query_all_by_label("Actual Spacing").next().is_some());
    choose(&mut h, "Spacing Rule", "Fixed");
    assert_eq!(laid(&h, id), rows("Joist", &[1500, 3000]), "{}", error(&h));
    choose(&mut h, "Spacing Rule", "By Type");
    assert_eq!(laid(&h, id), rows("Joist", &[1333, 2667]), "{}", error(&h));
}

#[test]
fn a_system_types_offsets_set_the_limits_and_blank_uses_the_contour() {
    let (mut h, id) = selected(SYSTEM);
    press(&mut h, "Edit Type");
    type_in_dialog(&mut h, "Start Offset", "500");
    type_in_dialog(&mut h, "End Offset", "0");
    press(&mut h, "OK");
    assert_eq!(laid(&h, id), rows("Joist", &[1500, 2500, 3500]), "{}", error(&h));
    press(&mut h, "Edit Type");
    type_in_dialog(&mut h, "Start Offset", "");
    type_in_dialog(&mut h, "End Offset", "");
    press(&mut h, "OK");
    assert_eq!(laid(&h, id), rows("Joist", &[1000, 2000, 3000]), "{}", error(&h));
}

#[test]
fn a_beam_of_a_system_is_deleted_by_hand_and_another_spacing_brings_them_all_back() {
    let (mut h, id) = selected(SYSTEM);
    let beam = ids(&h, "beam")[2];
    h.state_mut().selection = vec![beam];
    h.run();
    key(&mut h, Key::Delete);
    assert_eq!(laid(&h, id), rows("Joist", &[1000, 2000]), "{}", h.state().status.text);
    h.state_mut().selection = vec![id];
    h.run();
    type_role(&mut h, Role::TextInput, "Offset", "-100");
    assert_eq!(laid(&h, id), rows("Joist", &[1000, 2000]), "{}", h.state().status.text);
    type_role(&mut h, Role::TextInput, "Spacing", "1500");
    assert_eq!(laid(&h, id), rows("Joist", &[1500, 3000]), "{}", h.state().status.text);
}

#[test]
fn a_floor_with_no_framing_of_its_own_takes_a_system_of_beams_under_it() {
    let mut h = app(r#"type {"category": "beam", "name": "Joist", "width": 40, "depth": 300}
type {"category": "framingsystem", "name": "Joists", "beam_type": "Joist", "spacing": 1000}
floor {"level": "Level 2", "boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]]}"#);
    h.state_mut().selection = ids(&h, "floor");
    h.run();
    press(&mut h, "Structure");
    press(&mut h, "Framing System");
    assert!(h.query_all_by_label("Header Height").next().is_none() && h.query_all_by_label("Framing Rule").next().is_none());
    press(&mut h, "OK");
    let system = ids(&h, "framingsystem");
    assert_eq!(system.len(), 1, "{}", h.state().status.text);
    assert_eq!(laid(&h, system[0]), rows("Joist", &[1000, 2000, 3000]), "{}", h.state().status.text);
    assert_eq!(field(&h, system[0], "host"), json!(ids(&h, "floor")[0]));
    assert_eq!(h.state().selection, system, "the new system is ready for Edit Type");
}

/// `choose`, for a label Properties and the dialog over it both have: the dialog's, the last.
fn choose_in_dialog(h: &mut Harness<BimApp>, label: &str, option: &str) {
    let combo = |h: &Harness<BimApp>| h.get_all_by_role_and_label(Role::ComboBox, label).last().expect("the combo").accesskit_node().id();
    let id = combo(h);
    h.get_by(|n| n.id() == id).click_accesskit();
    h.run();
    h.get_all_by_label(option).last().expect("the option").click_accesskit();
    h.run();
    if egui::Popup::is_any_open(&h.ctx) {
        let id = combo(h);
        h.get_by(|n| n.id() == id).click_accesskit();
        h.run();
    }
}

/// `type_into`, for such a label.
fn type_in_dialog(h: &mut Harness<BimApp>, label: &str, text: &str) {
    let id = h.get_all_by_role_and_label(Role::TextInput, label).last().expect("the field").accesskit_node().id();
    h.get_by(|n| n.id() == id).focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    if text.is_empty() {
        h.key_press(Key::Backspace);
    } else {
        h.get_by(|n| n.id() == id).type_text(text);
    }
    h.run();
}

#[test]
fn a_system_types_beam_type_is_edited_from_it_and_a_copy_made_there_is_the_one_it_lays() {
    let (mut h, id) = selected(SYSTEM);
    press(&mut h, "Edit Type");
    type_in_dialog(&mut h, "Spacing", "2000");
    press(&mut h, "Edit Beam Type");
    let over = |h: &Harness<BimApp>| h.state().type_dialog.as_ref().map(|d| (d.category, d.back.is_some()));
    assert_eq!(over(&h), Some(("beam", true)), "the beam type's own window, over the system type's");
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Deep");
    press(&mut h, "Create");
    type_into(&mut h, "Depth", "400");
    press(&mut h, "OK");
    // Back in the system type's, as it was left, with the copy picked.
    assert_eq!(over(&h), Some(("framingsystem", false)), "{}", error(&h));
    assert_eq!(h.state().type_dialog.as_ref().and_then(|d| d.system.as_ref()).map(|s| s.beam_type()), Some("Deep"));
    press(&mut h, "OK");
    assert_eq!(laid(&h, id), rows("Deep", &[2000]), "{}", error(&h));
    assert_eq!(h.state().session.model.types.runs["beam"]["Deep"].depth, 400.0);
}

#[test]
fn a_system_type_says_what_its_rows_cannot_take_and_changes_nothing() {
    let (mut h, id) = selected(SYSTEM);
    let was = laid(&h, id);
    press(&mut h, "Edit Type");
    for (typed, said) in [("wide", "is not a length"), ("0", "above zero")] {
        type_in_dialog(&mut h, "Spacing", typed);
        press_near(&mut h, "Apply", "Cancel");
        assert!(error(&h).contains(said), "{}", error(&h));
        assert_eq!(laid(&h, id), was);
    }
    type_in_dialog(&mut h, "Spacing", "1000");
    choose_in_dialog(&mut h, "Direction", "At an Angle");
    type_in_dialog(&mut h, "Angle", "north");
    press_near(&mut h, "Apply", "Cancel");
    assert!(error(&h).contains("is not an angle"), "{}", error(&h));
    type_in_dialog(&mut h, "Angle", "90");
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.types.framing_system["Joists"].direction.as_deref(), Some("y"), "{}", error(&h));
    assert_eq!(laid(&h, id).len(), 5);
}

#[test]
fn a_system_type_goes_from_a_framing_rule_to_beams_in_its_window() {
    let (mut h, id) = selected(
        r#"type {"category": "beam", "name": "Joist", "width": 40, "depth": 300}
type {"category": "framing", "name": "Studs", "spacing": 1000}
type {"category": "framingsystem", "name": "Ruled", "framing_type": "Studs"}
framing_system {"kind": "manual", "type": "Ruled", "outline": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "generate": true}"#,
    );
    assert_eq!(ids(&h, "structuralframing").len(), 5, "{}", h.state().status.text);
    press(&mut h, "Edit Type");
    choose_in_dialog(&mut h, "Made Of", "Beams");
    choose_in_dialog(&mut h, "Beam Type", "Joist");
    press(&mut h, "OK");
    assert_eq!(laid(&h, id), rows("Joist", &[1200, 2400, 3600]), "{}", error(&h));
    assert!(ids(&h, "structuralframing").is_empty());
}

#[test]
fn a_contour_drawn_lays_beams_though_the_projects_system_type_follows_a_framing_rule() {
    let mut h = app(r#"type {"category": "framing", "name": "Studs", "spacing": 1000}
type {"category": "framingsystem", "name": "Ruled", "framing_type": "Studs"}"#);
    let made = h.state_mut().ensure_system_type().unwrap_or_default();
    let m = &h.state().session.model;
    assert!(made != "Ruled" && m.types.framing_system.get(&made).is_some_and(|t| t.lays_beams()), "{made}: {}", h.state().status.text);
    assert_eq!(h.state_mut().ensure_system_type(), Some(made), "the one it made is taken again");
}

#[test]
fn a_systems_own_settings_are_its_properties_and_blank_is_by_type() {
    let (mut h, id) = selected(SYSTEM);
    type_role(&mut h, Role::TextInput, "Spacing", "2000");
    assert_eq!(laid(&h, id), rows("Joist", &[2000]), "{}", h.state().status.text);
    choose(&mut h, "Beam Type", "Wide");
    assert_eq!(laid(&h, id), rows("Wide", &[2000]), "{}", h.state().status.text);
    type_role(&mut h, Role::TextInput, "Start Offset", "500");
    assert_eq!(laid(&h, id), rows("Wide", &[2500]), "{}", h.state().status.text);
    type_role(&mut h, Role::TextInput, "End Offset", "500");
    assert_eq!(laid(&h, id), rows("Wide", &[2500]), "{}", h.state().status.text);
    type_role(&mut h, Role::TextInput, "Offset", "-100");
    let beam = ids(&h, "beam")[0];
    assert_eq!(field(&h, beam, "offset"), json!(-100.0));
    // Its type's again.
    choose(&mut h, "Beam Type", "By Type");
    type_role(&mut h, Role::TextInput, "Spacing", "");
    type_role(&mut h, Role::TextInput, "Start Offset", "");
    type_role(&mut h, Role::TextInput, "End Offset", "");
    assert_eq!(laid(&h, id), rows("Joist", &[1000, 2000, 3000]), "{}", h.state().status.text);
}

#[test]
fn a_beam_leads_back_to_the_system_that_laid_it() {
    let (mut h, id) = selected(SYSTEM);
    let laid = ids(&h, "beam");
    h.state_mut().selection = laid[..2].to_vec();
    h.run();
    h.state_mut().act(crate::context::Action::SelectFramingSystem);
    h.run();
    assert_eq!(h.state().selection, [id]);
    // One beam names it in its Properties, a link to it.
    h.state_mut().selection = vec![laid[0]];
    h.run();
    assert!(h.query_all_by_label("Framing System").next().is_some());
}

#[test]
fn a_rectangle_in_edit_boundary_splits_two_beams_and_keeps_every_piece_in_the_system() {
    let mut h = wide(
        r#"type {"category":"framingsystem","name":"Floor Beams","beam_type":"IPE 200","spacing":1200,"direction":"y"}
framing_system {"type":"Floor Beams","level":"Level 1","outline":[[0,0],[7200,0],[7200,6000],[0,6000]]}"#,
    );
    let sys = ids(&h, "framingsystem")[0];
    h.state_mut().selection = vec![sys];
    h.run();
    assert_eq!(ids(&h, "beam").len(), 5);
    press(&mut h, "Modify | Framing Systems");
    press(&mut h, "Edit Boundary");
    press(&mut h, "Rectangle");
    click(&mut h, P2(1800.0, 2100.0));
    click(&mut h, P2(4200.0, 3600.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    assert_eq!(ids(&h, "framingsystem"), [sys]);
    assert_eq!(field(&h, sys, "holes").as_array().map(Vec::len), Some(1));
    let m = &h.state().session.model;
    let Some(Element::FramingSystem(system)) = m.elements.get(sys) else { panic!("no system") };
    let members = beams::beams(m, system);
    assert_eq!(members.len(), 7, "{}", h.state().status.text);
    let pieces: Vec<_> = members
        .iter()
        .copied()
        .filter(|b| m.elements.get(*b).and_then(Element::run).is_some_and(|r| r.start.dist(r.end) < 5900.0))
        .collect();
    assert_eq!(pieces.len(), 4);
    for &piece in &pieces {
        assert_eq!(beams::system_of(m, piece), Some(sys));
    }
    h.state_mut().selection = vec![pieces[0]];
    h.run();
    key(&mut h, Key::Delete);
    let beams_left = ids(&h, "beam");
    assert_eq!(beams_left.len(), 6);
    assert!(!beams_left.contains(&pieces[0]) && pieces[1..].iter().all(|id| beams_left.contains(id)));
    h.state_mut().selection = vec![pieces[1]];
    h.run();
    h.state_mut().act(crate::context::Action::SelectFramingSystem);
    h.run();
    assert_eq!(h.state().selection, [sys]);
}

#[test]
fn a_new_systems_beams_lie_at_the_level_of_the_plan_it_is_drawn_in() {
    let mut h = app(r#"type {"category": "beam", "name": "Joist", "width": 40, "depth": 300}"#);
    let second = h.state().session.model.levels()[1].0;
    h.state_mut().open_sheet(crate::Sheet::Plan(second));
    h.run();
    h.state_mut().new_framing_system();
    h.run();
    let corners = [P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 4000.0), P2(0.0, 4000.0)];
    h.state_mut().sketch.as_mut().expect("its contour is being drawn").lines =
        (0..4).map(|i| SketchLine::new(corners[i], corners[(i + 1) % 4])).collect();
    press(&mut h, "Finish Edit Mode");
    let system = ids(&h, "framingsystem")[0];
    assert_eq!(field(&h, system, "level"), json!(second), "{}", h.state().status.text);
    let beams = ids(&h, "beam");
    assert!(beams.len() == 3 && beams.iter().all(|b| field(&h, *b, "level") == json!(second)));
    assert!(h.state().status.text.contains(&format!("{} members", beams.len())), "{}", h.state().status.text);
}

#[test]
fn the_framing_system_dialog_of_a_system_of_beams_is_about_its_beams() {
    let (mut h, id) = selected(SYSTEM);
    press(&mut h, "Structure");
    press(&mut h, "Framing System");
    assert!(h.query_all_by_label("Header Height").next().is_none(), "nothing of a wall's");
    choose_in_dialog(&mut h, "Beam Type", "Wide");
    type_in_dialog(&mut h, "Spacing", "1500");
    press(&mut h, "OK");
    assert_eq!(laid(&h, id), rows("Wide", &[1500, 3000]), "{}", h.state().status.text);
    // OK selects the system and shows its Modify tab. Members is on the Structure ribbon.
    assert_eq!(h.state().selection, vec![id]);
    press(&mut h, "Structure");
    press(&mut h, "Members");
    assert!(h.query_by_label("Beams (2)").is_some(), "its beams, listed");
}

#[test]
fn a_framing_rules_window_shows_the_settings_of_what_it_frames() {
    let rule = bimcraft_core::framing::DEFAULT_TYPE;
    let mut h = app(&format!("type {{\"category\": \"framing\", \"name\": \"{rule}\"}}"));
    let model = std::sync::Arc::clone(&h.state().session.model);
    h.state_mut().type_dialog = Some(crate::properties::TypeDialog::new(&model, "framing", rule.to_string(), Vec::new(), true));
    h.run();
    let on = |h: &Harness<BimApp>| h.state().type_dialog.as_ref().and_then(|d| d.framing.as_ref()).map(|f| f.on);
    let has = |h: &Harness<BimApp>, label: &str| h.query_all_by_label(label).next().is_some();
    assert_eq!(on(&h), Some(On::Walls), "one nothing uses: a wall's");
    assert!(has(&h, "Kings") && has(&h, "Wall Openings") && !has(&h, "Lap at Supports") && !has(&h, "Ridge Board"));
    press_near(&mut h, "Floors", "Settings for:");
    assert_eq!(on(&h), Some(On::Floors));
    assert!(has(&h, "Lap at Supports") && has(&h, "Joists Under Partitions"));
    assert!(!has(&h, "Kings") && !has(&h, "Wall Openings") && !has(&h, "Ridge Board"));
    press_near(&mut h, "Roofs", "Settings for:");
    assert_eq!(on(&h), Some(On::Roofs));
    assert!(has(&h, "Lap at Supports") && has(&h, "Ridge Board") && !has(&h, "Kings") && !has(&h, "Joists Under Partitions"));
    // What a tab doesn't show is saved as it was.
    let was = h.state().session.model.types.framing[rule].clone();
    type_into(&mut h, "Lap at Supports", "230");
    press(&mut h, "OK");
    let now = h.state().session.model.types.framing[rule].clone();
    assert_eq!(now, bimcraft_core::framing::FramingType { lap: 230.0, ..was }, "{}", error(&h));
}

#[test]
fn the_rule_of_a_system_drawn_as_a_contour_shows_what_the_contour_takes_alone() {
    let (mut h, _) = selected(
        r#"type {"category": "framing", "name": "Rule", "spacing": 600}
type {"category": "framingsystem", "name": "Ruled", "framing_type": "Rule"}
framing_system {"kind": "manual", "type": "Ruled", "outline": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "generate": true}"#,
    );
    press(&mut h, "Edit Type");
    press(&mut h, "Edit");
    let on = h.state().type_dialog.as_ref().and_then(|d| d.framing.as_ref()).map(|f| f.on);
    assert_eq!(on, Some(On::Contours));
    // Joists at a spacing, and nothing round its openings; no tabs of what else a rule frames.
    for (label, there) in [
        ("Spacing", true),
        ("Depth", true),
        ("Settings for:", false),
        ("Lap at Supports", false),
        ("Trimmer and Header Plies", false),
        ("Rim Joists and Eave Boards", false),
        ("Species", false),
        ("Stock Lengths", false),
    ] {
        assert_eq!(h.query_all_by_label(label).next().is_some(), there, "{label}");
    }
}

/// What systems of beams look like in the window, for a person to look at: `BIMCRAFT_SHOTS=<folder>`.
#[test]
#[ignore]
fn framing_beams_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, what: &str| {
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}.png"))).unwrap();
    };
    let (mut h, _) = selected(SYSTEM);
    save(&mut h, "beam-system-properties");
    press(&mut h, "Edit Type");
    save(&mut h, "beam-system-type");
}
