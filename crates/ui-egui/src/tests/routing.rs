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

/// The fittings of the model: id, family.
fn fitting_ids(h: &Harness<BimApp>) -> Vec<(bimcraft_core::model::Id, String)> {
    h.state()
        .session
        .model
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Component(c) if c.fitting.is_some() => Some((*id, c.family.clone())),
            _ => None,
        })
        .collect()
}

fn part(h: &Harness<BimApp>, family: &str) -> bimcraft_core::routing::Part {
    h.state().session.model.families[family].routing.as_ref().unwrap().part
}

#[test]
fn drawing_an_l_shows_the_elbow_before_the_second_click_and_places_it_after() {
    let mut h = app(r#"pipe {"points": [[0, 0], [3000, 0]], "type": "PVC Water", "size": 50}"#);
    h.state_mut().types.insert("pipe", "PVC Water".into());
    // From the pipe's end, at its height and size, as Revit's Inherit Elevation and Inherit Size take them.
    h.state_mut().routing.inherit_elevation = true;
    h.state_mut().routing.inherit_size = true;
    shortcut(&mut h, "PI");
    click(&mut h, P2(3000.0, 0.0));
    assert!(fitting_ids(&h).is_empty(), "nothing placed yet");
    // The second point under the pointer: the elbow is drawn before the click…
    let level = h.state().plan_key().unwrap();
    let shown = h.state().routing_preview("pipe", level, P2(3000.0, 0.0), P2(3000.0, 2000.0));
    hover(&mut h, P2(3000.0, 2000.0));
    assert_eq!(shown.len(), 1, "the elbow the click would place");
    let Element::Component(c) = &shown[0] else { panic!("a fitting") };
    assert_eq!(part(&h, &c.family), bimcraft_core::routing::Part::Elbow);
    // …and the click places it, where it was shown.
    click(&mut h, P2(3000.0, 2000.0));
    let placed = fitting_ids(&h);
    assert_eq!(placed.len(), 1, "{placed:?}");
    assert_eq!(placed[0].1, c.family);
    let Some(Element::Component(p)) = h.state().session.model.elements.get(placed[0].0) else { panic!() };
    assert!(p.at.dist(c.at) < 1.0, "where the preview had it");
}

#[test]
fn a_plus_grip_turns_an_elbow_into_a_tee() {
    let mut h = app(r#"pipe {"points": [[0, 0], [3000, 0], [3000, 2000]], "type": "PVC Water", "size": 50}"#);
    let (elbow, family) = fitting_ids(&h)[0].clone();
    assert_eq!(part(&h, &family), bimcraft_core::routing::Part::Elbow);
    h.state_mut().selection = vec![elbow];
    h.run();
    let (_, grips) = h.state().fitting_grips().expect("a selected elbow has grips");
    let g = grips.iter().find(|g| g.upgrade).copied().expect("a +");
    let (a, b) = (h.state().screen(g.at), h.state().screen(g.at + g.toward * 1000.0));
    let pos = a + (b - a).normalized() * crate::routing::GRIP_REACH;
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
    let (_, now) = fitting_ids(&h).into_iter().find(|(id, _)| *id == elbow).expect("the same fitting");
    assert_eq!(part(&h, &now), bimcraft_core::routing::Part::Tee);
}

#[test]
fn routing_preferences_dialog_moves_a_rule_up_and_the_next_joint_takes_it() {
    let mut h = app(BOX);
    let m = std::sync::Arc::clone(&h.state().session.model);
    let pref = m.types.runs["duct"]["Rectangular Duct"].routing.clone().unwrap();
    let (first, second) = (pref.elbow[0].family.clone(), pref.elbow[1].family.clone());
    h.state_mut().open_routing_preferences("duct", "Rectangular Duct");
    h.run();
    assert!(h.query_by_label("Routing Preferences: Rectangular Duct").is_some());
    // The second elbow picked and moved to the top.
    h.state_mut().routing.prefs.as_mut().unwrap().row = Some(1);
    h.run();
    press(&mut h, "Move Up");
    press(&mut h, "OK");
    assert!(h.state().routing.prefs.is_none(), "closed");
    let elbow = &h.state().session.model.types.runs["duct"]["Rectangular Duct"].routing.as_ref().unwrap().elbow;
    assert_eq!((elbow[0].family.as_str(), elbow[1].family.as_str()), (second.as_str(), first.as_str()));
    // The next turn of a duct of the type takes it.
    h.state_mut().run(
        "duct",
        json!({"points": [[1000, 1000], [4000, 1000], [4000, 4000]], "type": "Rectangular Duct", "size": {"width": 400, "depth": 200}}),
    );
    let placed = fitting_ids(&h);
    assert_eq!(placed.len(), 1, "{placed:?}");
    assert_eq!(placed[0].1, second);
}

#[test]
fn connect_into_joins_a_washbasins_waste_to_the_drain() {
    let mut h = app(r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
component {"family": "Washbasin", "at": [2000, 1500]}
pipe {"points": [[500, 500], [5000, 500]], "type": "PVC Sewer", "size": 100}"#);
    let m = std::sync::Arc::clone(&h.state().session.model);
    let basin = m.elements.iter().find(|(_, e)| matches!(e, Element::Component(c) if c.family == "Washbasin")).map(|(id, _)| *id).unwrap();
    h.state_mut().selection = vec![basin];
    h.run();
    let tab = h.state().context().expect("Modify | Plumbing Fixtures");
    press(&mut h, &tab);
    press(&mut h, "Connect Into");
    assert_eq!(h.state().tool, Tool::ConnectInto(basin));
    click(&mut h, P2(3500.0, 500.0));
    assert_eq!(h.state().tool, Tool::Modify, "done: {}", h.state().status.text);
    let parts: Vec<_> = fitting_ids(&h).iter().map(|(_, f)| part(&h, f)).collect();
    assert!(parts.iter().any(|p| matches!(p, bimcraft_core::routing::Part::Tee | bimcraft_core::routing::Part::Wye)), "{parts:?}");
    let pipes = h.state().session.model.elements.iter().filter(|(_, e)| e.category() == "pipe").count();
    assert!(pipes >= 3, "the branch and the drain split at its tee: {pipes}");
}

#[test]
fn generate_layout_offers_solutions_in_turn_and_finish_builds_the_one_shown() {
    // Wide, as Revit's own tab would be: a narrow ribbon folds the panel under its name.
    let mut h = wide(
        r#"component {"family": "Washbasin", "at": [1000, 1500]}
component {"family": "Washbasin", "at": [2500, 1500]}
component {"family": "Washbasin", "at": [4000, 1500]}"#,
    );
    let m = std::sync::Arc::clone(&h.state().session.model);
    let basins: Vec<Id> =
        m.elements.iter().filter(|(_, e)| matches!(e, Element::Component(c) if c.family == "Washbasin")).map(|(id, _)| *id).collect();
    h.state_mut().selection = basins.clone();
    h.run();
    let tab = h.state().context().expect("Modify | Plumbing Fixtures");
    press(&mut h, &tab);
    press(&mut h, "Generate Layout");
    let open = |h: &Harness<BimApp>| h.state().routing.layout.as_ref().map(|l| (l.solution, l.index));
    assert_eq!(open(&h), Some(("network", 0)), "it opens on the network solutions");
    // Its system and type are what the first connector carries: a washbasin's cold water first.
    let domain = {
        let Some(Element::Component(c)) = m.elements.get(basins[0]) else { panic!() };
        m.component_connectors(c).iter().find_map(|(v, ..)| v.kind.carrier().map(|_| v.domain.map(|d| d.word())))
    }
    .flatten();
    let want = bimcraft_core::routing::tools::type_for(&m, bimcraft_core::routing::Carrier::Pipe, domain);
    assert_eq!(h.state().routing.layout.as_ref().map(|l| l.type_name.clone()), want);
    assert!(h.query_by_label_contains("Solution 1 of").is_some(), "it says which solution is shown");
    press(&mut h, "Next");
    assert_eq!(open(&h), Some(("network", 1)));
    press(&mut h, "Previous");
    assert_eq!(open(&h), Some(("network", 0)));
    press(&mut h, "Perimeter");
    assert_eq!(open(&h), Some(("perimeter", 0)));
    press(&mut h, "Finish");
    assert!(h.state().routing.layout.is_none(), "closed: {}", h.state().status.text);
    let pipes = h.state().session.model.elements.values().filter(|e| e.category() == "pipe").count();
    assert!(pipes >= 4, "the perimeter and a branch for each washbasin: {pipes}");
    // Cancel builds nothing.
    h.state_mut().selection = basins;
    h.run();
    let before = std::sync::Arc::clone(&h.state().session.model);
    press(&mut h, "Generate Layout");
    press(&mut h, "Cancel");
    assert!(h.state().routing.layout.is_none());
    assert!(std::sync::Arc::ptr_eq(&before, &h.state().session.model), "nothing built");
}

#[test]
fn show_disconnects_marks_an_open_end() {
    let mut h = app(r#"pipe {"points": [[1000, 1000], [4000, 1000]], "type": "PVC Water", "size": 50}"#);
    let level = h.state().plan_key().unwrap();
    press(&mut h, "Plumbing");
    press(&mut h, "Show Disconnects");
    assert!(h.state().routing.show_disconnects);
    let marks = h.state().disconnect_marks(level);
    assert_eq!(marks.len(), 2, "{marks:?}");
    assert!(marks.iter().any(|q| q.dist(P2(1000.0, 1000.0)) < 1.0));
    assert!(marks.iter().any(|q| q.dist(P2(4000.0, 1000.0)) < 1.0));
    press(&mut h, "Show Disconnects");
    assert!(!h.state().routing.show_disconnects, "off again");
}

#[test]
fn the_pipe_tools_options_bar_lists_its_types_sizes_and_draws_at_the_one_picked() {
    let mut h = app(BOX);
    h.state_mut().types.insert("pipe", "PVC Water".into());
    shortcut(&mut h, "PI");
    assert!(h.query_by_label("Size:").is_some() && h.query_by_label("Inherit Elevation").is_some());
    let sizes = bimcraft_core::routing::tools::sizes(&h.state().session.model, "pipe", "PVC Water");
    assert!(sizes.len() > 3, "{sizes:?}");
    h.state_mut().routing.size.insert("pipe", sizes[2]);
    h.state_mut().routing.slope = "2".into();
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(4000.0, 1000.0));
    let m = &h.state().session.model;
    let (_, e) = m.elements.iter().find(|(_, e)| e.category() == "pipe").expect("a pipe");
    let r = e.run().unwrap();
    assert_eq!(r.size, Some(sizes[2]));
    assert!(r.end_offset.is_some_and(|z| (z - (r.offset - 60.0)).abs() < 1e-6), "2 % over 3 m: {:?} {:?}", r.offset, r.end_offset);
}

/// Pictures of the routing tools in the three looks, when `BIMCRAFT_ROUTING_DUMP` names a folder: the pipe tool's Options
/// Bar with the elbow shown before the click, a selected elbow's grips with Show Disconnects, the Routing panel of a pipe and
/// of a washbasin, and the Routing Preferences dialog.
#[test]
fn routing_desktop_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_ROUTING_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{e}"));
    let script = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
component {"family": "Washbasin", "at": [5000, 4500]}
pipe {"points": [[1000, 1000], [4000, 1000], [4000, 3000]], "type": "PVC Water", "size": 50}"#;
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let save = |h: &mut Harness<BimApp>, what: &str| {
            let picture = h.render().unwrap_or_else(|e| panic!("{e}"));
            picture.save(std::path::Path::new(&folder).join(format!("{what}-{name}.png"))).unwrap_or_else(|e| panic!("{e}"));
        };
        let mut h = app(script);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        h.run();
        // Drawing on from the chain's end: the Options Bar, and the elbow before the click.
        h.state_mut().types.insert("pipe", "PVC Water".into());
        h.state_mut().routing.inherit_elevation = true;
        h.state_mut().routing.inherit_size = true;
        shortcut(&mut h, "PI");
        click(&mut h, P2(4000.0, 3000.0));
        hover(&mut h, P2(6500.0, 3000.0));
        save(&mut h, "draw");
        key(&mut h, Key::Escape);
        key(&mut h, Key::Escape);
        // The elbow selected, its + shown, and Show Disconnects on.
        let elbow = fitting_ids(&h)[0].0;
        h.state_mut().routing.show_disconnects = true;
        h.state_mut().selection = vec![elbow];
        h.run();
        let tab = h.state().context().unwrap_or_default();
        press(&mut h, &tab);
        save(&mut h, "grips");
        // A pipe selected: its Routing panel.
        let pipe = h.state().session.model.elements.iter().find(|(_, e)| e.category() == "pipe").map(|(id, _)| *id).unwrap();
        h.state_mut().selection = vec![pipe];
        h.run();
        let tab = h.state().context().unwrap_or_default();
        press(&mut h, &tab);
        save(&mut h, "pipe-panel");
        // A washbasin selected: Connect Into.
        let basin = h
            .state()
            .session
            .model
            .elements
            .iter()
            .find(|(_, e)| matches!(e, Element::Component(c) if c.family == "Washbasin"))
            .map(|(id, _)| *id)
            .unwrap();
        h.state_mut().selection = vec![basin];
        h.run();
        let tab = h.state().context().unwrap_or_default();
        press(&mut h, &tab);
        save(&mut h, "fixture-panel");
        // Routing Preferences on the type.
        h.state_mut().open_routing_preferences("pipe", "PVC Water");
        h.run();
        h.state_mut().routing.prefs.as_mut().unwrap().row = Some(0);
        h.run();
        save(&mut h, "routing-preferences");
    }
}

#[test]
fn duct_settings_opens_the_building_codes_mechanical_tab_at_the_duct_segments_and_duct_draws_ducts() {
    let mut h = app(BOX);
    press(&mut h, "Plumbing");
    press(&mut h, "Duct Settings");
    let d = h.state().codes_dialog.as_ref().expect("the Building Codes window opens");
    assert!(d.on_section(Discipline::Mechanical, &["duct_segments"]));
    h.state_mut().codes_dialog = None;
    h.run();
    press(&mut h, "Duct");
    assert_eq!(h.state().tool, Tool::Run("duct", None));
}

/// Generate Layout's panel in the three looks, the solution shown over the plan, when `BIMCRAFT_ROUTING_DUMP` names a folder.
#[test]
fn generate_layout_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_ROUTING_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{e}"));
    let script = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
component {"family": "Washbasin", "at": [1500, 4500]}
component {"family": "Washbasin", "at": [3500, 4500]}
component {"family": "WC", "at": [5500, 4500]}"#;
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = wide(script);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        let ids: Vec<Id> =
            h.state().session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Component(_))).map(|(id, _)| *id).collect();
        h.state_mut().selection = ids;
        h.run();
        let tab = h.state().context().unwrap_or_default();
        press(&mut h, &tab);
        press(&mut h, "Generate Layout");
        press(&mut h, "Perimeter");
        h.state_mut().routing.layout.as_mut().unwrap_or_else(|| panic!("open")).settings = true;
        h.run();
        let picture = h.render().unwrap_or_else(|e| panic!("{e}"));
        picture.save(std::path::Path::new(&folder).join(format!("layout-{name}.png"))).unwrap_or_else(|e| panic!("{e}"));
    }
}
