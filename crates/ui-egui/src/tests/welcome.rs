//! The welcome a newcomer steps through: when it comes, what each page does to the window, and what it leaves.

use super::*;
use crate::dock::Docking;
use crate::orbit::OrbitModifier;
use crate::presets::Discipline;
use crate::settings::first_run;
use crate::style::{Profile, Scheme};
use crate::welcome::Page;
use egui_kittest::kittest::NodeT;

/// The window as the desktop opens it the first time: on the start page, its settings to be kept in a file that isn't there.
fn newcomer(file: &std::path::Path) -> Harness<'static, BimApp> {
    let mut h = harness(BOX, 0.25, Profile::BimCraft);
    assert!(first_run(file));
    h.state_mut().show_start_page();
    h.state_mut().use_settings(file.to_path_buf());
    h.state_mut().show_welcome();
    h.run();
    h
}

fn page(h: &Harness<BimApp>) -> Option<Page> {
    h.state().welcome.as_ref().map(|w| w.page)
}

fn choose(h: &mut Harness<BimApp>, label: &str) {
    pick(h, Role::RadioButton, label);
    let node = h.get_by_role_and_label(Role::RadioButton, label);
    assert_eq!(node.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "{label} is picked");
}

#[test]
fn next_goes_through_the_pages_each_choice_changes_the_window_at_once_and_the_settings_keep_them() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = newcomer(&file);
    assert_eq!(page(&h), Some(Page::Hello));
    assert!(h.query_by_label("BIMCraft").is_some());
    for link in ["Website", "Wiki", "How to contribute"] {
        assert!(h.query_by_label(link).is_some(), "{link}");
    }
    assert!(!h.state().home.shown, "the start page waits, so the window's layout shows");

    press(&mut h, "Next");
    choose(&mut h, "Revit-like");
    assert_eq!((h.state().profile, h.state().docking.clone()), (Profile::Rev, Docking::revit()));
    assert!(h.query_by_label("Minimize the Ribbon").is_some(), "the ribbon is there behind the dialog");
    choose(&mut h, "Archicad-like");
    assert_eq!((h.state().profile, h.state().docking.clone()), (Profile::Archicad, Docking::archicad()));
    assert_eq!(h.state().shortcuts.profile, crate::shortcuts::Profile::Archicad, "its keys come with it");
    choose(&mut h, "BIMCraft");
    assert_eq!((h.state().profile, h.state().docking.clone()), (Profile::BimCraft, Docking::default()));
    assert_eq!(h.state().shortcuts.profile, crate::shortcuts::Profile::BimCraft);
    assert_eq!(h.state().views.len(), 1, "the 3D tab Archicad's opened went with it");
    choose(&mut h, "Revit-like");

    press(&mut h, "Next");
    choose(&mut h, "Dark");
    assert_eq!(h.ctx.options(|o| o.theme_preference), egui::ThemePreference::Dark);
    choose(&mut h, "DTG Light");
    assert_eq!(h.state().scheme, Scheme::Dtg);
    assert_eq!(h.ctx.options(|o| o.theme_preference), egui::ThemePreference::Light);
    choose(&mut h, "Midnight");
    assert_eq!(h.state().scheme, Scheme::Midnight);

    press(&mut h, "Next");
    assert!(h.query_all_by_role_and_label(Role::Button, "Structure").next().is_some());
    choose(&mut h, "Architecture");
    assert_eq!(h.state().discipline, Discipline::Architecture);
    assert!(h.query_all_by_role_and_label(Role::Button, "Structure").next().is_none(), "the tab left the ribbon");

    press(&mut h, "Next");
    choose(&mut h, "Archicad-like");
    choose(&mut h, "Shift");
    assert!(!file.exists(), "nothing is written before the end");

    press(&mut h, "Next");
    assert_eq!(page(&h), Some(Page::Done));
    press(&mut h, "Get started");
    assert_eq!(page(&h), None);
    assert!(h.state().home.shown, "the start page is back");
    h.run();
    assert!(!first_run(&file), "the settings are there, so it never comes again");

    let mut again = harness(BOX, 0.25, Profile::BimCraft);
    again.state_mut().use_settings(file);
    again.run();
    let s = again.state();
    assert_eq!((s.profile, s.docking.clone(), s.scheme), (Profile::Rev, Docking::revit(), Scheme::Midnight));
    assert_eq!((s.discipline, s.orbit_modifier), (Discipline::Architecture, OrbitModifier::Shift));
    assert_eq!(s.shortcuts.profile, crate::shortcuts::Profile::Archicad);
}

#[test]
fn the_x_puts_the_defaults_back_and_the_welcome_does_not_return() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = newcomer(&file);
    press(&mut h, "Next");
    choose(&mut h, "Archicad-like");
    press(&mut h, "Next");
    choose(&mut h, "Dracula");
    press(&mut h, "Next");
    choose(&mut h, "MEP");
    press(&mut h, "Next");
    choose(&mut h, "Revit-like");
    choose(&mut h, "No key");
    press(&mut h, "Close dialog");
    h.run();
    let s = h.state();
    assert!(s.welcome.is_none() && s.home.shown);
    assert_eq!((s.profile, s.docking.clone(), s.scheme), (Profile::BimCraft, Docking::default(), Scheme::Own));
    assert_eq!((s.discipline, s.orbit_modifier), (Discipline::Team, OrbitModifier::default()));
    assert!(s.tabs_hidden.is_empty() && s.ac.other_dock.is_none() && s.active_shortcut_preset.is_none());
    assert_eq!(s.shortcuts.profile, crate::shortcuts::Profile::BimCraft);
    assert_eq!(h.ctx.options(|o| o.theme_preference), egui::ThemePreference::System);
    assert!(!first_run(&file), "closed is answered: the settings are written though none changed");
}

#[test]
fn the_dots_go_to_any_page_and_back_keeping_what_was_picked() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = newcomer(&dir.path().join("settings.json"));
    press(&mut h, "Page 4 of 6: Preset");
    choose(&mut h, "Landscape");
    press(&mut h, "Page 2 of 6: Layout");
    assert_eq!(page(&h), Some(Page::Layout));
    press(&mut h, "Page 4 of 6: Preset");
    let node = h.get_by_role_and_label(Role::RadioButton, "Landscape");
    assert_eq!(node.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True));
}

#[test]
fn a_window_whose_settings_are_there_or_cannot_be_told_is_no_newcomers() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    assert!(first_run(&file) && first_run(&dir.path().join("no/folder/yet/settings.json")));
    std::fs::write(&file, "damaged").unwrap();
    assert!(!first_run(&file), "a damaged file is still someone's");
}

#[test]
fn every_page_fits_the_smallest_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = newcomer(&dir.path().join("settings.json"));
    let [w, height] = crate::window::MIN_SIZE;
    h.set_size(vec2(w, height));
    h.run();
    for i in 0..Page::ALL.len() {
        let next = h.get_by_label(if i + 1 == Page::ALL.len() { "Get started" } else { "Next" }).rect();
        assert!(next.right() <= w && next.bottom() <= height, "page {i}: {next:?} in {w} x {height}");
        if i + 1 < Page::ALL.len() {
            press(&mut h, "Next");
        }
    }
}

/// The orbit key is the window's, as the theme is: another project keeps it.
#[test]
fn a_new_project_keeps_the_orbit_key() {
    let mut h = bimcraft(BOX);
    h.state_mut().orbit_modifier = OrbitModifier::Shift;
    h.state_mut().reopened();
    h.run();
    assert_eq!(h.state().orbit_modifier, OrbitModifier::Shift);
}

/// A project the system opens in the window meanwhile: the welcome stays, and closed it leaves that project in front.
#[test]
fn a_project_opened_under_the_welcome_stays_in_front_when_it_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = newcomer(&dir.path().join("settings.json"));
    h.state_mut().reopened();
    h.run();
    let own = h.state().views.clone();
    assert!(h.state().welcome.is_some());
    press(&mut h, "Close dialog");
    assert_eq!(h.state().views, own);
    assert!(!h.state().home.shown, "the project stays in front");
}

/// On the desktop dialogs are windows of their own, which a system may open under the main window while that is still coming
/// up: the welcome is part of the main window, where it cannot be missed.
#[test]
fn the_welcome_is_in_the_main_window_where_dialogs_have_their_own() {
    let mut h = bimcraft(BOX);
    super::own_windows::own_windows(&mut h);
    h.state_mut().show_welcome();
    h.run();
    assert!(!super::own_windows::shown().iter().any(|t| t == "Welcome"));
    press(&mut h, "Next");
    assert_eq!(page(&h), Some(Page::Layout));
    choose(&mut h, "Revit-like");
    assert_eq!(h.state().profile, Profile::Rev);
}

/// The keys a user reaches for first are in every set the welcome offers, and no set gives up a combination it starts with.
#[test]
fn every_set_of_shortcuts_offered_has_the_everyday_keys() {
    use crate::shortcuts::{Profile, Shortcuts, display_binding};
    for p in [Profile::BimCraft, Profile::Revit, Profile::Archicad] {
        let set = Shortcuts::defaults(p);
        let has = |action: &str, keys: &str| {
            let bound: Vec<String> = set.bindings(action).iter().map(|b| display_binding(*b)).collect();
            assert!(bound.iter().any(|b| b == keys), "{p:?}: {action} has {bound:?}, not {keys}");
        };
        for (action, keys) in [
            ("cmd.save", "Ctrl+S"),
            ("cmd.undo", "Ctrl+Z"),
            ("cmd.redo", "Ctrl+Y"),
            ("cmd.delete", "Delete"),
            ("ui.view.story_up", "Ctrl+Up"),
            ("ui.view.story_down", "Ctrl+Down"),
            ("cmd.wall", "WA"),
            ("cmd.floor", "FO"),
            ("cmd.ceiling", "CE"),
            ("cmd.stair", "SG"),
            ("cmd.ramp", "RW"),
            ("cmd.railing", "RI"),
            ("cmd.shaft", "SH"),
            ("cmd.room_separator", "RX"),
            ("cmd.elevation", "EV"),
            // The new ones took nothing from these.
            ("ui.tool.floor_structural", "SB"),
            ("cmd.section", "CR"),
            ("cmd.room", "RM"),
        ] {
            has(action, keys);
        }
        if p != Profile::Revit {
            assert!(!set.bindings("ui.view.home").is_empty(), "{p:?} can go to the start page");
            has("ui.view.last_section", "F6");
            has("ui.view.last_sheet", "F7");
        }
    }
}

#[test]
fn the_new_keys_take_their_tools_and_go_up_and_down_the_stories() {
    let mut h = bimcraft(BOX);
    shortcut(&mut h, "EV");
    assert!(matches!(h.state().tool, Tool::Elevation));
    h.state_mut().set_tool(Tool::Modify);
    let start = h.state().sheet;
    h.key_press_modifiers(Modifiers::COMMAND, Key::ArrowUp);
    h.run();
    assert_ne!(h.state().sheet, start, "a story up");
    h.key_press_modifiers(Modifiers::COMMAND, Key::ArrowDown);
    h.run();
    assert_eq!(h.state().sheet, start);
    shortcut(&mut h, "FO");
    assert!(h.state().sketch.is_some(), "Floor opens its boundary's sketch");
}

/// Its pages to look at: `BIMCRAFT_WELCOME_DUMP=<folder>`, light and dark, and the logo at steps of its building.
#[test]
fn welcome_screenshots() {
    let Some(folder) = std::env::var_os("BIMCRAFT_WELCOME_DUMP") else { return };
    let folder = std::path::Path::new(&folder);
    for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = newcomer(&dir.path().join("settings.json"));
        h.set_size(vec2(1440.0, 900.0));
        h.ctx.set_theme(theme);
        for i in 0..Page::ALL.len() {
            h.run();
            h.render().unwrap().save(folder.join(format!("welcome-{theme:?}-{i}.png"))).unwrap();
            if i + 1 < Page::ALL.len() {
                press(&mut h, "Next");
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(BOX, 0.25, Profile::BimCraft);
    h.state_mut().use_settings(dir.path().join("settings.json"));
    h.state_mut().show_welcome();
    for step in 0..9 {
        h.step();
        h.render().unwrap().save(folder.join(format!("logo-{step}.png"))).unwrap();
    }
}

#[test]
fn animated_splash_is_opt_in_after_welcome_and_stays_selected_until_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut first = newcomer(&file);
    assert!(!first.state().show_animated_splash);
    press(&mut first, "Close dialog");
    first.run();
    assert!(!first_run(&file));
    drop(first);

    for (expected, toggle) in [(false, true), (true, false), (true, true), (false, false)] {
        let mut h = harness(BOX, 0.25, Profile::BimCraft);
        h.state_mut().use_settings(file.clone());
        assert_eq!(h.state().show_animated_splash, expected);
        h.state_mut().start_animated_splash();
        h.step();
        assert_eq!(h.state().splash_started.is_some(), expected);
        assert!(h.state().welcome.is_none());
        if expected {
            for _ in 0..15 {
                h.step();
            }
            assert!(h.state().splash_started.is_none());
            assert!(h.state().show_animated_splash);
        }
        if toggle {
            h.state_mut().settings_page = Some(crate::settings::Page::Interface);
            h.run();
            pick(&mut h, Role::CheckBox, "Show animated splashscreen at startup");
            assert_ne!(h.state().show_animated_splash, expected);
            press(&mut h, "Close");
            h.run();
        }
    }
}
