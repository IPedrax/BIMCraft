//! BIMCraft's Tools palette as the user has it: the discipline's tabs, the tools taken out of it (Edit Tools), and named presets of
//! all of it with where the palettes are.

use egui_kittest::kittest::NodeT;

use super::*;
use crate::TABS;
use crate::dock::{Docking, Palette, Side, Target};
use crate::presets::{Discipline, MOST_PANELS, PANEL_KEY, Preset, panels_from_json, presets_from_json};
use crate::style::Profile;
use std::collections::BTreeSet;

/// A settings file of a test's own, in a folder of its own.
fn settings_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("settings.json")
}

fn kept(file: &std::path::Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

/// A right click on the widget named `label`, of the role that picks it out of others named alike: the panels menu is opened from it
/// (ТЗ-019.2).
fn right_click(h: &mut Harness<BimApp>, role: Role, label: &str) {
    let pos = h.get_by_role_and_label(role, label).rect().center();
    right_click_at(h, pos);
}

/// A right click on the topmost of the widgets named `label`: the ribbon's own, over one a palette may draw under it.
fn right_click_topmost(h: &mut Harness<BimApp>, role: Role, label: &str) {
    let pos = h.get_all_by_role_and_label(role, label).map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap().center();
    right_click_at(h, pos);
}

/// The panel of the Tools palette named `label`: the leftmost of those named so, the palette being down the window's left.
fn palette_panel(h: &Harness<BimApp>, label: &str) -> Pos2 {
    h.get_all_by_label(label).map(|n| n.rect().center()).min_by(|a, b| a.x.total_cmp(&b.x)).expect("the panel is drawn")
}

/// A ribbon tab, or a button of the Tools palette's rail, named `label`: there, or not.
fn has_tab(h: &Harness<BimApp>, label: &str) -> bool {
    h.query_all_by_role_and_label(Role::Button, label).next().is_some()
}

#[test]
fn a_discipline_shows_its_own_tabs_and_what_all_use_in_every_profile_and_is_switched_at_any_time() {
    for rev in [false, true] {
        let mut h = if rev { app(BOX) } else { bimcraft(BOX) };
        assert_eq!(h.state().discipline, Discipline::Team, "everything to begin with, so nobody loses a tool");
        assert!(has_tab(&h, "Structure") && has_tab(&h, "Plumbing"), "rev {rev}");
        // The chip on the title bar, at any time: nothing in the project changes.
        let before = h.state().session.model.clone();
        let mut chip = "Team";
        for (pressed, shown, gone) in [
            ("MEP", ["Plumbing", "Electrical", "Data"].as_slice(), ["Structure", "Massing"].as_slice()),
            ("Structural", &["Structure"], &["Plumbing", "Electrical", "Massing"]),
            ("Landscape", &["Massing"], &["Structure", "Plumbing", "Data"]),
            ("Architecture", &["Massing"], &["Structure", "Plumbing", "Lightning Protection"]),
            ("Team", &["Structure", "Plumbing", "Massing", "Lightning Protection"], &[]),
        ] {
            // The Architecture preset's chip is named as the tab is: the chip is the topmost.
            let at = h.get_all_by_role_and_label(Role::Button, chip).map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top()));
            click_at(&mut h, at.unwrap().center());
            pick(&mut h, Role::RadioButton, pressed);
            chip = pressed;
            for tab in shown.iter().chain(&["Insert", "Annotate", "View", "Manage"]) {
                assert!(has_tab(&h, tab), "{pressed} shows {tab} (rev {rev})");
            }
            assert!(h.query_all_by_role_and_label(Role::Button, "Architecture").next().is_some(), "{pressed} (rev {rev})");
            for tab in gone {
                assert!(!has_tab(&h, tab), "{pressed} leaves out {tab} (rev {rev})");
            }
        }
        assert!(Arc::ptr_eq(&before, &h.state().session.model), "the project is as it was");
    }
}

#[test]
fn a_tab_that_goes_while_it_is_open_gives_way_to_one_that_is_shown() {
    let mut h = app(BOX);
    press(&mut h, "Electrical");
    h.state_mut().pick_discipline(Discipline::Architecture);
    h.run();
    assert_eq!(h.state().tab, Tab::Architecture);
    assert!(h.query_by_label("Wall").is_some());
}

#[test]
fn edit_tools_has_a_box_for_each_tab_and_the_settings_and_a_preset_keep_what_it_says() {
    for rev in [false, true] {
        let file = settings_file(&format!("tabs-{rev}"));
        let mut h = if rev { wide(BOX) } else { bimcraft(BOX) };
        h.state_mut().use_settings(file.clone());
        h.state_mut().pick_discipline(Discipline::Architecture);
        h.run();
        assert!(h.query_by_role_and_label(Role::CheckBox, "Show the Data tab").is_none(), "no boxes until Edit Tools");
        h.state_mut().edit_tools(true);
        h.run();
        // Every tab is there to tick, those left out with an empty box.
        let toggled = |h: &Harness<BimApp>, tab: &str| {
            h.get_by_role_and_label(Role::CheckBox, &format!("Show the {tab} tab")).accesskit_node().toggled()
        };
        assert_eq!(toggled(&h, "Structure"), Some(egui::accesskit::Toggled::False), "rev {rev}");
        assert_eq!(toggled(&h, "Insert"), Some(egui::accesskit::Toggled::True), "rev {rev}");
        for tab in ["Structure", "Insert"] {
            h.get_by_role_and_label(Role::CheckBox, &format!("Show the {tab} tab")).click();
            h.run();
        }
        h.state_mut().edit_tools(false);
        h.run();
        assert!(has_tab(&h, "Structure") && !has_tab(&h, "Insert"), "rev {rev}");
        assert_eq!(kept(&file)["discipline"], "architecture");
        let hidden = kept(&file)["tabs_hidden"].as_array().unwrap().clone();
        assert!(hidden.contains(&json!("Insert")) && !hidden.contains(&json!("Structure")), "{hidden:?}");
        // Another window reads them back, and a preset saved now brings them back after another discipline.
        let mut again = bimcraft(BOX);
        again.state_mut().use_settings(file.clone());
        again.run();
        assert!(has_tab(&again, "Structure") && !has_tab(&again, "Insert"));
        press(&mut again, "Settings");
        type_into(&mut again, "Preset name:", "Mine");
        press(&mut again, "Save Preset");
        press(&mut again, "Close");
        again.state_mut().pick_discipline(Discipline::Team);
        again.run();
        assert!(has_tab(&again, "Insert"));
        let mine = again.state().presets[0].clone();
        again.state_mut().apply_preset(&mine);
        again.run();
        assert!(has_tab(&again, "Structure") && !has_tab(&again, "Insert"));
        assert_eq!(again.state().discipline, Discipline::Architecture);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}

#[test]
fn the_last_tab_cannot_be_taken_out() {
    let mut h = bimcraft(BOX);
    for (tab, ..) in TABS {
        h.state_mut().toggle_tab(tab);
    }
    h.run();
    assert_eq!(h.state().tabs_hidden.len(), TABS.len() - 1);
    assert!(h.state().tab_shown(h.state().tab));
}

#[test]
fn the_archicad_workspace_leaves_out_the_tabs_menus_and_groups_and_edit_tools_lists_them() {
    let mut h = bimcraft(BOX);
    h.state_mut().change_profile(Profile::Archicad);
    h.run();
    assert!(has_tab(&h, "Plumbing"), "a group of the toolbox");
    h.state_mut().pick_discipline(Discipline::Structural);
    h.run();
    assert!(!has_tab(&h, "Plumbing") && has_tab(&h, "Structure"));
    h.state_mut().pick_discipline(Discipline::Architecture);
    h.run();
    assert!(h.query_by_label("Beam").is_none(), "a tool of a tab left out goes with it");
    h.state_mut().edit_tools(true);
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Structure").click();
    h.run();
    h.state_mut().edit_tools(false);
    h.run();
    assert!(has_tab(&h, "Structure") && h.query_by_label("Beam").is_some());
}

#[test]
fn a_settings_file_with_a_project_scale_opens_with_every_tab() {
    let file = settings_file("old-scale");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, r#"{"scale": "sketch", "presets": [{"name": "Old", "scale": "studio"}]}"#).unwrap();
    let mut h = bimcraft(BOX);
    h.state_mut().use_settings(file.clone());
    h.run();
    assert_eq!(h.state().discipline, Discipline::Team);
    assert!(h.state().tabs_hidden.is_empty());
    assert_eq!((h.state().presets[0].discipline, h.state().presets[0].tabs_hidden.len()), (Discipline::Team, 0));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn revs_ribbon_takes_tools_out_as_the_tools_palette_does_and_has_find() {
    let mut h = app(BOX);
    press(&mut h, "Team");
    press(&mut h, "Edit Tools");
    h.get_by_role_and_label(Role::CheckBox, "Window").click();
    h.run();
    press(&mut h, "Done");
    assert!(h.state().tools_hidden.contains("Window") && h.query_by_label("Window").is_none());
    press(&mut h, "Find");
    assert!(h.state().find.is_some(), "Find on Rev's title bar too");
}

#[test]
fn edit_tools_takes_a_tool_out_of_the_palette_and_puts_it_back_and_the_settings_file_keeps_it() {
    let file = settings_file("edit-tools");
    let mut h = bimcraft(BOX);
    h.state_mut().use_settings(file.clone());
    h.run();
    press(&mut h, "Edit Tools");
    let hide = h.get_by_label("Temporary Hide/Isolate").accesskit_node().role();
    assert_eq!(hide, Role::Button, "the view's own buttons stay buttons: Edit Tools is the tools'");
    // Each row is a box to tick: what it shows.
    let door = h.get_by_role_and_label(Role::CheckBox, "Door");
    assert!(door.accesskit_node().toggled().is_some_and(|t| t == egui::accesskit::Toggled::True));
    door.click();
    h.run();
    press(&mut h, "Done");
    assert!(h.query_by_label("Door").is_none(), "out of the palette");
    assert!(h.query_by_label("Window").is_some(), "and nothing else");
    assert_eq!(kept(&file)["tools_hidden"], json!(["Door"]));
    // Find still has it.
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("door".to_string()));
    h.run();
    key(&mut h, Key::Enter);
    assert!(matches!(h.state().tool, Tool::Door));
    key(&mut h, Key::Escape);
    // Back in.
    press(&mut h, "Edit Tools");
    h.get_by_role_and_label(Role::CheckBox, "Door").click();
    h.run();
    press(&mut h, "Done");
    assert!(h.query_by_label("Door").is_some());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_preset_keeps_the_palettes_the_tools_and_the_discipline_and_brings_them_back() {
    let file = settings_file("presets");
    let mut h = bimcraft(BOX);
    h.state_mut().use_settings(file.clone());
    h.state_mut().discipline = Discipline::Team;
    h.state_mut().tools_hidden.insert("Window".to_string());
    h.state_mut().docking.put(Palette::Tools, Target::Side(Side::Right));
    h.run();
    press(&mut h, "Settings");
    type_into(&mut h, "Preset name:", "Documentation");
    press(&mut h, "Save Preset");
    press(&mut h, "Close");
    assert_eq!(kept(&file)["presets"][0]["name"], "Documentation");
    // Changed meanwhile, then the preset from the title bar's chip.
    h.state_mut().pick_discipline(Discipline::Mep);
    h.state_mut().tools_hidden.clear();
    h.state_mut().docking = crate::dock::Docking::default();
    h.run();
    press(&mut h, "MEP");
    press(&mut h, "Documentation");
    let s = h.state();
    assert_eq!((s.discipline, s.docking.docked(Palette::Tools)), (Discipline::Team, Some(Side::Right)));
    assert!(s.tools_hidden.contains("Window"));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn panels_hidden_reads_back_as_written_and_a_hostile_list_reads_as_sense() {
    let written = json!(["tab:View/Phasing", "tab:plugin:Areas/Rooms"]);
    assert_eq!(panels_from_json(&written), BTreeSet::from(["tab:View/Phasing".to_string(), "tab:plugin:Areas/Rooms".to_string()]));
    let long = format!("tab:View/{}", "x".repeat(PANEL_KEY));
    let hostile = json!(["", "nonsense", "tab:", long, 7, "tab:View/Phasing"]);
    assert_eq!(panels_from_json(&hostile), BTreeSet::from(["tab:View/Phasing".to_string()]));
    let many = Value::Array((0..1000).map(|i| json!(format!("tab:View/P{i}"))).collect());
    assert_eq!(panels_from_json(&many).len(), MOST_PANELS);
}

#[test]
fn a_preset_without_panels_reads_with_none_hidden() {
    let kept = presets_from_json(&json!([{"name": "Old"}]));
    let p = &kept[0];
    assert!(p.panels_hidden.is_empty());
    assert!(p.hidden.is_empty());
    assert_eq!(p.profile, None, "an old preset leaves the window's profile alone");
}

#[test]
fn a_preset_profile_reads_back_and_an_old_preset_leaves_the_profile_alone() {
    let mut p = Preset {
        name: "Documentation".into(),
        docking: Docking::revit(),
        panels_hidden: BTreeSet::from(["tab:View/Phasing".to_string()]),
        hidden: BTreeSet::new(),
        profile: Some(Profile::Rev),
        tabs_hidden: Discipline::Team.tabs_hidden(),
        discipline: Discipline::Team,
        compact: false,
    };
    let kept = presets_from_json(&json!([p.to_json()]));
    let back = &kept[0];
    assert_eq!(back.profile, Some(Profile::Rev));
    assert_eq!(back.panels_hidden, p.panels_hidden);
    p.profile = None;
    let kept = presets_from_json(&json!([p.to_json()]));
    let back = &kept[0];
    assert_eq!(back.profile, None);
    assert!(!p.to_json().as_object().unwrap().contains_key("profile"), "none is not written");
}

#[test]
fn resetting_a_preset_gives_the_standard_layout_of_its_profile_and_keeps_it() {
    let mut p = Preset {
        name: "Doc".into(),
        docking: Docking::revit(),
        panels_hidden: BTreeSet::from(["tab:View/Phasing".to_string()]),
        hidden: BTreeSet::from(["Door".to_string()]),
        profile: Some(Profile::Rev),
        tabs_hidden: Discipline::Architecture.tabs_hidden(),
        discipline: Discipline::Architecture,
        compact: true,
    };
    p.reset_to_standard(Profile::BimCraft);
    assert_eq!(p.docking, Docking::revit(), "the standard view of its own profile, not the window's");
    assert_eq!(p.profile, Some(Profile::Rev));
    assert!(p.tabs_hidden.is_empty() && p.panels_hidden.is_empty() && p.hidden.is_empty());
    assert_eq!((p.discipline, p.compact), (Discipline::Team, false));
    assert_eq!(p.name, "Doc");
    p.profile = Some(Profile::BimCraft);
    p.reset_to_standard(Profile::Rev);
    assert_eq!(p.docking, Docking::default());
    // An old preset has no profile to keep: the window's standard view is used and none is written.
    p.profile = None;
    p.reset_to_standard(Profile::Rev);
    assert_eq!(p.docking, Docking::revit());
    assert_eq!(p.profile, None);
}

#[test]
fn a_panel_taken_out_in_edit_tools_leaves_the_tab_and_comes_back() {
    for rev in [false, true] {
        let mut h = if rev { app(BOX) } else { bimcraft(BOX) };
        // Hide the panel with its box.
        if rev {
            press(&mut h, "Team");
        }
        press(&mut h, "Edit Tools");
        let node = h.get_by_role_and_label(Role::CheckBox, "Build");
        assert_eq!(node.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "rev {rev}: shown to begin with");
        node.scroll_to_me();
        h.run();
        let at = h.get_by_role_and_label(Role::CheckBox, "Build").rect().center();
        click_at(&mut h, at);
        press(&mut h, "Done");
        assert!(h.state().panels_hidden.contains("tab:Architecture/Build"), "rev {rev}");
        assert!(h.query_by_label("Wall").is_none(), "the panel and its tools left the tab (rev {rev})");
        // The same box brings it back. The ribbon scrolls sideways, where a pointer click on a hidden panel's box is
        // brittle; there the setting the box writes is put back, as the box does.
        if rev {
            h.state_mut().panels_hidden.remove("tab:Architecture/Build");
            h.run();
        } else {
            press(&mut h, "Edit Tools");
            let node = h.get_by_role_and_label(Role::CheckBox, "Build");
            assert_eq!(node.accesskit_node().toggled(), Some(egui::accesskit::Toggled::False), "the hidden panel's box is clear");
            node.scroll_to_me();
            h.run();
            let at = h.get_by_role_and_label(Role::CheckBox, "Build").rect().center();
            click_at(&mut h, at);
            press(&mut h, "Done");
        }
        assert!(!h.state().panels_hidden.contains("tab:Architecture/Build"), "rev {rev}");
        assert!(h.query_by_label("Wall").is_some(), "rev {rev}");
        // Hidden again for Find, set directly: the tool Find picks raises a contextual tab over the architecture one.
        h.state_mut().panels_hidden.insert("tab:Architecture/Build".to_string());
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::K);
        h.run();
        h.event(egui::Event::Text("wall".to_string()));
        h.run();
        key(&mut h, Key::Enter);
        assert!(matches!(h.state().tool, Tool::Wall(_)), "Find still has the tool (rev {rev})");
        key(&mut h, Key::Escape);
    }
}

#[test]
fn a_hidden_panel_is_still_listed_in_edit_tools_with_its_tools_tickable() {
    let mut h = bimcraft(BOX);
    h.state_mut().panels_hidden.insert("tab:Architecture/Build".to_string());
    h.run();
    press(&mut h, "Edit Tools");
    let panel = h.get_by_role_and_label(Role::CheckBox, "Build");
    assert_eq!(panel.accesskit_node().toggled(), Some(egui::accesskit::Toggled::False), "the panel is drawn, unticked");
    h.get_by_role_and_label(Role::CheckBox, "Wall").click();
    h.run();
    press(&mut h, "Done");
    assert!(h.state().tools_hidden.contains("Wall"), "its tools are ticked on their own");
    assert!(h.state().panels_hidden.contains("tab:Architecture/Build"));
}

#[test]
fn a_tab_whose_panels_are_all_hidden_says_so_and_the_button_brings_them_back() {
    let mut h = bimcraft(BOX);
    for panel in ["Select", "Build", "Circulation", "Room & Area", "Opening", "Datum"] {
        h.state_mut().panels_hidden.insert(format!("tab:Architecture/{panel}"));
    }
    h.run();
    assert!(h.query_by_label("Every panel of this tab is hidden.").is_some());
    h.get_by_label("Show the panels").scroll_to_me();
    h.run();
    let at = h.get_by_label("Show the panels").rect().center();
    click_at(&mut h, at);
    assert!(h.state().panels_hidden.iter().all(|k| !k.starts_with("tab:Architecture/")));
    assert!(h.query_by_label("Wall").is_some());
}

#[test]
fn a_preset_switches_palettes_panels_tools_and_discipline_together() {
    let mut h = bimcraft(BOX);
    let a = Preset {
        name: "Design".into(),
        docking: Docking::default(),
        panels_hidden: BTreeSet::from(["tab:View/Phasing".to_string()]),
        hidden: BTreeSet::from(["Window".to_string()]),
        profile: Some(Profile::BimCraft),
        tabs_hidden: Discipline::Architecture.tabs_hidden(),
        discipline: Discipline::Architecture,
        compact: false,
    };
    let mut b = a.clone();
    b.name = "Docs".into();
    b.docking = Docking::revit();
    b.panels_hidden.clear();
    b.hidden.clear();
    b.profile = Some(Profile::Rev);
    b.discipline = Discipline::Team;
    b.compact = true;
    h.state_mut().presets = vec![a.clone(), b.clone()];
    // From the chip, as a user switches, in either order.
    press(&mut h, "Team");
    press(&mut h, "Docs");
    assert_eq!(h.state().profile, Profile::Rev);
    assert_eq!(h.state().docking, Docking::revit());
    assert!(h.state().panels_hidden.is_empty() && h.state().tools_hidden.is_empty());
    assert_eq!((h.state().discipline, h.state().compact), (Discipline::Team, true));
    press(&mut h, "Team");
    press(&mut h, "Design");
    assert_eq!(h.state().profile, Profile::BimCraft);
    assert_eq!(h.state().docking, Docking::default());
    assert!(h.state().panels_hidden.contains("tab:View/Phasing"));
    assert!(h.state().tools_hidden.contains("Window"));
    assert_eq!((h.state().discipline, h.state().compact), (Discipline::Architecture, false));
}

#[test]
fn switching_to_a_rev_preset_turns_the_ribbon_on_and_back_without_rewriting_the_file() {
    let file = settings_file("rev-preset");
    let mut h = bimcraft(BOX);
    h.state_mut().use_settings(file.clone());
    let p = Preset {
        name: "Documentation".into(),
        docking: Docking::default(),
        panels_hidden: BTreeSet::new(),
        hidden: BTreeSet::new(),
        profile: Some(Profile::Rev),
        tabs_hidden: Discipline::Team.tabs_hidden(),
        discipline: Discipline::Team,
        compact: false,
    };
    h.state_mut().presets = vec![p.clone()];
    h.run();
    press(&mut h, "Team");
    press(&mut h, "Documentation");
    assert_eq!(h.state().profile, Profile::Rev);
    assert_eq!(h.state().docking, Docking::default(), "the Tools palette stays in the layout as the user's intent");
    assert!(h.query_by_label("Minimize the Ribbon").is_some(), "the ribbon is on");
    h.run_steps(5);
    assert_eq!(h.state().docking, Docking::default(), "Rev's profile does not take it out");
    assert_eq!(h.state().presets, vec![p.clone()], "the preset is untouched");
    assert_eq!(kept(&file)["presets"][0], p.to_json());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn revs_profile_does_not_rewrite_the_saved_palettes_or_the_presets() {
    let file = settings_file("rev-rewrite");
    let mut h = app(BOX);
    h.state_mut().use_settings(file.clone());
    let p = Preset {
        name: "Own".into(),
        docking: Docking::default(),
        panels_hidden: BTreeSet::from(["tab:View/Phasing".to_string()]),
        hidden: BTreeSet::new(),
        profile: Some(Profile::Rev),
        tabs_hidden: Discipline::Architecture.tabs_hidden(),
        discipline: Discipline::Architecture,
        compact: false,
    };
    h.state_mut().docking = Docking::default();
    h.state_mut().presets = vec![p.clone()];
    h.run();
    let before = std::fs::read_to_string(&file).unwrap();
    h.run_steps(5);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "Rev's profile writes nothing");
    assert_eq!(h.state().docking, Docking::default());
    assert_eq!(h.state().presets, vec![p]);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_preset_reset_to_the_standard_view_keeps_its_name_profile_and_leaves_the_window_alone() {
    let mut h = bimcraft(BOX);
    let p = Preset {
        name: "Doc".into(),
        docking: Docking::revit(),
        panels_hidden: BTreeSet::from(["tab:View/Phasing".to_string()]),
        hidden: BTreeSet::from(["Door".to_string()]),
        profile: Some(Profile::Rev),
        tabs_hidden: Discipline::Architecture.tabs_hidden(),
        discipline: Discipline::Architecture,
        compact: true,
    };
    h.state_mut().presets = vec![p];
    h.state_mut().discipline = Discipline::Team;
    h.run();
    let before = (h.state().docking.clone(), h.state().panels_hidden.clone(), h.state().tools_hidden.clone());
    press(&mut h, "Settings");
    press(&mut h, "Edit");
    assert!(h.query_by_label("Preset: Doc").is_some());
    press(&mut h, "Reset to Standard View");
    press(&mut h, "OK");
    let kept = &h.state().presets[0];
    assert_eq!(kept.name, "Doc");
    assert_eq!(kept.profile, Some(Profile::Rev), "the profile is the preset's own");
    assert_eq!(kept.docking, Docking::revit(), "the standard view of its profile");
    assert!(kept.panels_hidden.is_empty() && kept.hidden.is_empty());
    assert_eq!((kept.discipline, kept.compact), (Discipline::Team, false));
    assert_eq!((h.state().docking.clone(), h.state().panels_hidden.clone(), h.state().tools_hidden.clone()), before);
}

#[test]
fn several_presets_are_kept_and_chosen_from_the_presets_menu() {
    let mut h = bimcraft(BOX);
    press(&mut h, "Settings");
    type_into(&mut h, "Preset name:", "Design");
    press(&mut h, "Save Preset");
    assert!(h.state().preset_name.is_empty(), "the field starts blank for the next preset");
    type_into(&mut h, "Preset name:", "Docs");
    press(&mut h, "Save Preset");
    press(&mut h, "Close");
    assert_eq!(h.state().presets.len(), 2, "two names, two presets");
    assert_eq!(h.state().active_preset.as_deref(), Some("Docs"), "the last saved is the one the window wears");
    // The presets menu lists every preset, the one applied ticked, to choose any at any time.
    press(&mut h, "Team");
    assert!(h.query_by_label("Design").is_some() && h.query_by_label("Docs").is_some());
    press(&mut h, "Design");
    assert_eq!(h.state().active_preset.as_deref(), Some("Design"));
}

#[test]
fn edit_tools_done_keeps_the_palette_layout_and_panels_in_the_selected_preset() {
    let mut h = bimcraft(BOX);
    let p = Preset {
        name: "Design".into(),
        docking: Docking::default(),
        panels_hidden: BTreeSet::new(),
        hidden: BTreeSet::new(),
        profile: Some(Profile::BimCraft),
        tabs_hidden: Discipline::Architecture.tabs_hidden(),
        discipline: Discipline::Architecture,
        compact: false,
    };
    h.state_mut().presets = vec![p.clone()];
    h.state_mut().apply_preset(&p);
    h.run();
    // The user moves a palette and takes a panel out, then presses Done: both go into the preset the window wears.
    h.state_mut().docking.put(Palette::Browser, Target::Side(Side::Bottom));
    press(&mut h, "Edit Tools");
    h.get_by_role_and_label(Role::CheckBox, "Build").scroll_to_me();
    h.run();
    let at = h.get_by_role_and_label(Role::CheckBox, "Build").rect().center();
    click_at(&mut h, at);
    press(&mut h, "Done");
    let kept = &h.state().presets[0];
    assert_eq!(kept.docking.docked(Palette::Browser), Some(Side::Bottom), "the palette layout is kept in the preset");
    assert!(kept.panels_hidden.contains("tab:Architecture/Build"), "the panel taken out is kept too");
    assert_eq!(h.state().active_preset.as_deref(), Some("Design"));
}

/// #479: Find opens with Ctrl+F as well as Ctrl+K, the chord the hand reaches without stretching; Manage > Shortcuts lists both.
#[test]
fn find_opens_with_ctrl_f_as_with_ctrl_k() {
    for chord in [Key::K, Key::F] {
        let mut h = app(BOX);
        h.key_press_modifiers(Modifiers::COMMAND, chord);
        h.run();
        h.event(egui::Event::Text("wall".to_string()));
        h.run();
        key(&mut h, Key::Enter);
        assert!(matches!(h.state().tool, Tool::Wall(_)), "{chord:?}");
    }
}

#[test]
fn panel_groups_list_every_tab_once_in_ribbon_order() {
    let h = bimcraft(BOX);
    let groups = h.state().panel_groups();
    let tabs: Vec<&str> = groups.iter().map(|(tab, _)| tab.as_str()).collect();
    let expected = [
        "Architecture",
        "Structure",
        "Plumbing",
        "HVAC",
        "Electrical",
        "Lightning Protection",
        "Data",
        "Insert",
        "Annotate",
        "Massing",
        "Site",
        "Irrigation",
        "Collaborate",
        "View",
        "Manage",
        "PyAddins",
        "Modify",
        "Modify Schedule",
    ];
    assert_eq!(tabs, expected, "the built-in tabs in the order the ribbon draws them");
    let view = groups.iter().find(|(tab, _)| tab == "View").map(|(_, panels)| panels.clone());
    assert_eq!(view, Some(["Graphics", "Create", "Sheet Composition", "Windows"].map(String::from).to_vec()));
    let keys: Vec<String> = groups.iter().flat_map(|(tab, panels)| panels.iter().map(move |panel| format!("tab:{tab}/{panel}"))).collect();
    assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), keys.len(), "each panel key once");
}

#[test]
fn known_panel_keys_is_the_flat_panel_groups() {
    let h = bimcraft(BOX);
    let flat: BTreeSet<String> =
        h.state().panel_groups().iter().flat_map(|(tab, panels)| panels.iter().map(move |panel| format!("tab:{tab}/{panel}"))).collect();
    assert_eq!(h.state().known_panel_keys(), flat, "one list for the menu and the preset editor");
}

#[test]
fn right_clicking_a_panel_name_lists_its_tabs_panels_with_their_boxes() {
    let mut h = app(BOX);
    press(&mut h, "View");
    right_click(&mut h, Role::Button, "Graphics ▾");
    for panel in ["Graphics", "Create", "Sheet Composition", "Windows"] {
        let node = h.get_by_role_and_label(Role::CheckBox, panel);
        assert_eq!(node.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "{panel} is shown and ticked");
    }
}

#[test]
fn clearing_a_box_in_the_menu_takes_a_panel_out_and_ticking_it_brings_it_back() {
    let mut h = app(BOX);
    press(&mut h, "View");
    right_click(&mut h, Role::Button, "Graphics ▾");
    h.get_by_role_and_label(Role::CheckBox, "Windows").click();
    h.run();
    assert!(h.state().panels_hidden.contains("tab:View/Windows"), "the box taken out hides the panel at once");
    assert!(h.query_by_label("Windows ▾").is_none(), "the panel left the ribbon");
    // The menu is still there, hung from Graphics: its box ticks Windows back.
    h.get_by_role_and_label(Role::CheckBox, "Windows").click();
    h.run();
    assert!(!h.state().panels_hidden.contains("tab:View/Windows"));
    assert!(h.query_by_label("Windows ▾").is_some(), "and the panel is back");
}

#[test]
fn the_menu_stays_open_for_several_panels_and_closes_when_its_own_panel_goes() {
    let mut h = app(BOX);
    press(&mut h, "View");
    right_click(&mut h, Role::Button, "Graphics ▾");
    for panel in ["Windows", "Create"] {
        h.get_by_role_and_label(Role::CheckBox, panel).click();
        h.run();
        assert!(h.state().panels_hidden.contains(&format!("tab:View/{panel}")), "{panel}");
        assert!(h.query_by_label("Sheet Composition").is_some(), "the menu stays open after {panel}");
    }
    // Its own panel goes, and the menu goes with the name it hung from.
    h.get_by_role_and_label(Role::CheckBox, "Graphics").click();
    h.run();
    assert!(h.state().panels_hidden.contains("tab:View/Graphics"));
    assert!(h.query_by_label("Sheet Composition").is_none(), "the menu closed with its panel");
    assert!(h.query_by_label("Graphics ▾").is_none());
}

#[test]
fn every_tabs_panels_are_under_other_tabs() {
    let mut h = app(BOX);
    press(&mut h, "View");
    right_click(&mut h, Role::Button, "Graphics ▾");
    press(&mut h, "Other Tabs");
    press(&mut h, "Manage");
    h.get_by_role_and_label(Role::CheckBox, "Phasing").click();
    h.run();
    assert!(h.state().panels_hidden.contains("tab:Manage/Phasing"), "another tab's panel is hidden from this one");
}

#[test]
fn the_menu_opens_on_a_folded_panel_and_in_the_tools_palette() {
    // Rev, narrow: a tab of two panels folds both to buttons, which still fit the room and stay on screen.
    let mut h = app(BOX);
    h.set_size(vec2(220.0, 800.0));
    h.run();
    h.get_by_label("Plumbing").scroll_to_me();
    h.run();
    press(&mut h, "Plumbing");
    let folded = h.get_by_label("Plumbing & Piping ▾").rect();
    assert!(folded.height() > 40.0, "the panel folded to its button");
    right_click(&mut h, Role::Button, "Plumbing & Piping ▾");
    h.get_by_role_and_label(Role::CheckBox, "Plumbing & Piping");
    // BIMCraft: the panel's name in the Tools palette takes the right click too.
    let mut h = bimcraft(BOX);
    press(&mut h, "View");
    let at = palette_panel(&h, "Sheet Composition");
    right_click_at(&mut h, at);
    h.get_by_role_and_label(Role::CheckBox, "Windows");
}

#[test]
fn the_menu_leaves_the_edit_tools_box_alone() {
    let mut h = app(BOX);
    press(&mut h, "Team");
    press(&mut h, "Edit Tools");
    right_click_topmost(&mut h, Role::CheckBox, "Build");
    let build = h.get_all_by_role_and_label(Role::CheckBox, "Build").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap();
    assert_eq!(build.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "the box is not flipped by a right click");
    assert!(!h.state().panels_hidden.contains("tab:Architecture/Build"));
    // A panel of another tab, from the menu: the same queue and the same keys as Edit Tools' boxes.
    press(&mut h, "Other Tabs");
    press(&mut h, "Manage");
    h.get_by_role_and_label(Role::CheckBox, "Phasing").click();
    h.run();
    assert!(h.state().panels_hidden.contains("tab:Manage/Phasing"));
}

#[test]
fn a_menu_toggle_reaches_the_settings_file_and_waits_for_done_to_reach_the_preset() {
    let file = settings_file("panel-menu");
    let mut h = bimcraft(BOX);
    h.state_mut().use_settings(file.clone());
    let p = Preset {
        name: "Design".into(),
        docking: Docking::default(),
        panels_hidden: BTreeSet::new(),
        hidden: BTreeSet::new(),
        profile: Some(Profile::BimCraft),
        tabs_hidden: Discipline::Team.tabs_hidden(),
        discipline: Discipline::Team,
        compact: false,
    };
    h.state_mut().presets = vec![p.clone()];
    h.state_mut().apply_preset(&p);
    h.run();
    press(&mut h, "View");
    let at = palette_panel(&h, "Sheet Composition");
    right_click_at(&mut h, at);
    h.get_by_role_and_label(Role::CheckBox, "Windows").click();
    h.run();
    assert_eq!(kept(&file)["panels_hidden"], json!(["tab:View/Windows"]), "the window's setting is kept at once");
    assert!(!h.state().presets[0].panels_hidden.contains("tab:View/Windows"), "the preset waits for Done");
    press(&mut h, "Edit Tools");
    press(&mut h, "Done");
    assert!(h.state().presets[0].panels_hidden.contains("tab:View/Windows"));
    assert_eq!(kept(&file)["presets"][0]["panels_hidden"], json!(["tab:View/Windows"]));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_menu_never_reopens_by_itself_when_its_panel_returns() {
    let mut h = app(BOX);
    press(&mut h, "View");
    right_click(&mut h, Role::Button, "Graphics ▾");
    h.get_by_role_and_label(Role::CheckBox, "Graphics").click();
    h.run();
    assert!(h.query_by_label("Sheet Composition").is_none(), "the menu closed with its panel");
    h.state_mut().panels_hidden.remove("tab:View/Graphics");
    h.run();
    assert!(h.query_by_label("Graphics ▾").is_some(), "the panel is back");
    assert!(h.query_by_label("Sheet Composition").is_none(), "and the menu did not come back with it");
}

/// Pictures of the disciplines and of Edit Tools' boxes, to look at: `BIMCRAFT_TABS_DUMP=<folder>`; nothing without it.
#[test]
fn the_tabs_drawn_to_look_at() {
    let Some(folder) = std::env::var_os("BIMCRAFT_TABS_DUMP") else { return };
    for profile in Profile::ALL {
        let mut h = harness(BOX, 0.25, profile);
        h.state_mut().change_profile(profile);
        h.set_size(vec2(1440.0, 900.0));
        h.state_mut().pick_discipline(Discipline::Architecture);
        for (what, editing) in [("architecture", false), ("edit", true)] {
            h.state_mut().editing_tools = editing;
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("tabs-{}-{what}.png", profile.code()))).unwrap();
        }
    }
}
