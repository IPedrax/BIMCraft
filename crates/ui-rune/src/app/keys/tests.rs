use bimcraft_core::geom::P2;
use bimcraft_core::shortcuts;
use bimcraft_core::snap::Kind as Snap;

use super::*;
use crate::select::How;

/// Types the letters one after another, 0.1 s apart from `from`, and says whether each belonged to a shortcut.
fn type_at(app: &mut App, text: &str, from: f64) -> Vec<bool> {
    text.chars()
        .enumerate()
        .map(|(i, c)| {
            app.tick(from + 0.1 * i as f64);
            app.type_key(c)
        })
        .collect()
}

#[test]
fn two_typed_letters_pick_the_tool_their_button_picks() {
    let mut app = App::sample();
    assert_eq!(type_at(&mut app, "WA", 0.0), [true, true]);
    assert_eq!(app.tool, Some("wall"), "WA is the Wall tool");
    assert!(app.letters.is_empty());
    assert_eq!(type_at(&mut app, "WA", 1.0), [true, true]);
    assert_eq!(app.tool, Some("wall"), "typed again it stays in hand: a shortcut picks, a button's press may put it down");
    type_at(&mut app, "MD", 2.0);
    assert_eq!(app.tool, None, "MD is Modify: the tool is put down");
    type_at(&mut app, "DR", 3.0);
    assert_eq!(app.tool, Some("door"), "a second tool takes the first's place");
}

#[test]
fn a_shortcut_of_the_desktop_acts_through_the_buttons_methods() {
    let mut app = App::sample();
    let fitted = app.camera;
    app.zoom_by(2.0);
    assert_ne!(app.camera, fitted);
    type_at(&mut app, "ZF", 0.0);
    assert_eq!(app.camera, fitted, "ZF is Zoom to Fit");
    type_at(&mut app, "3D", 1.0);
    assert_eq!(app.view, ViewKind::View3D(None), "3D is the 3D view");
    let level = app.level.expect("a level");
    app.set_level(level);
    assert_eq!(app.view, ViewKind::Plan(level));
}

#[test]
fn a_letter_that_waited_too_long_or_begins_nothing_is_the_windows_and_escape_drops_what_waits() {
    let mut app = App::sample();
    assert_eq!(type_at(&mut app, "Y", 0.0), [false], "Y begins no shortcut: the window's");
    assert_eq!(type_at(&mut app, "W", 1.0), [true]);
    assert_eq!(app.letters.text(), "W");
    assert_eq!(app.typed_in(), Some(2.0), "it waits two seconds from the letter");
    assert!(app.drop_typed() && app.letters.is_empty() && !app.drop_typed(), "Escape drops what waits");
    type_at(&mut app, "W", 5.0);
    app.tick(8.0);
    assert!(app.expire_typed() && app.letters.is_empty(), "time drops it");
    assert_eq!(app.tool, None);
    type_at(&mut app, "W", 10.0);
    assert_eq!(type_at(&mut app, "A", 13.0), [true], "A after too long a wait begins a new one");
    assert_eq!(app.tool, None, "WA did not run");
}

#[test]
fn an_open_dialog_has_the_letters() {
    let mut app = App::sample();
    app.toggle_find();
    assert!(app.dialogs.any());
    assert_eq!(type_at(&mut app, "WA", 0.0), [false, false]);
    assert_eq!(app.tool, None);
    assert!(app.letters.is_empty());
}

#[test]
fn a_shortcut_works_whatever_the_view_shown() {
    for name in ["section", "elevation", "sheet", "schedule", "ceiling", "3d"] {
        let mut app = App::sample();
        assert!(app.open_named(name), "{name}");
        let shown = app.view;
        type_at(&mut app, "BM", 0.0);
        assert_eq!(app.tool, Some("beam"), "BM in the {name}");
        type_at(&mut app, "ZF", 1.0);
        assert_eq!(app.view, shown, "ZF fits the {name}, it does not leave it");
        type_at(&mut app, "MD", 2.0);
        assert_eq!(app.tool, None, "MD in the {name}");
    }
}

#[test]
fn create_similar_and_select_all_instances_work_on_the_selection() {
    let mut app = App::sample();
    let wall = app.session.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).expect("a wall");
    let door = app.session.model.elements.iter().find(|(_, e)| e.category() == "door").map(|(id, _)| *id).expect("a door");
    app.select(vec![door]);
    type_at(&mut app, "CS", 0.0);
    assert_eq!(app.tool, Some("door"), "Create Similar picks the tool of the selected element's category");
    app.select(vec![wall]);
    type_at(&mut app, "SA", 1.0);
    let walls = app.session.model.elements.iter().filter(|(_, e)| e.category() == "wall").count();
    assert!(app.selection.contains(&wall) && app.selection.len() > 1 && app.selection.len() <= walls, "{:?} of {walls}", app.selection);
    app.select(vec![]);
    type_at(&mut app, "CS", 2.0);
    assert!(app.message.as_deref().is_some_and(|m| m.starts_with("Create Similar")), "{:?}", app.message);
}

#[test]
fn undo_redo_and_delete_are_commands_shortcuts_and_chords() {
    let mut app = App::sample();
    let wall = app.session.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).expect("a wall");
    app.select(vec![wall]);
    assert_eq!(shortcuts::chord("Delete"), Some("cmd.delete"));
    assert!(app.run_action("cmd.delete"));
    assert!(app.session.model.elements.get(wall).is_none(), "Delete deletes");
    assert!(app.run_action("cmd.undo"));
    assert!(app.session.model.elements.get(wall).is_some(), "Ctrl+Z gives it back");
    assert!(app.run_action("cmd.redo"));
    assert!(app.session.model.elements.get(wall).is_none());
    assert!(app.run_action("ui.view.3d") && app.view == ViewKind::View3D(None));
    assert!(app.run_action("ui.view.plan") && matches!(app.view, ViewKind::Plan(_)));
    assert!(app.run_action("ui.find") && app.dialogs.any());
    app.close_dialogs();
    assert!(!app.run_action("ui.palette.properties") && app.message.as_deref().is_some_and(|m| m.ends_with("not in this window yet")));
}

#[test]
fn every_shortcut_of_the_table_does_what_it_names_or_says_it_cannot() {
    let (mut commands, mut commands_done, mut desktop_done) = (0, 0, 0);
    let mut refused: Vec<&str> = Vec::new();
    for &(code, target) in shortcuts::table() {
        let mut app = App::sample();
        let wall = app.session.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).expect("a wall");
        app.select(vec![wall]);
        let did = app.run_target(target);
        // What it cannot do it says: that it is not here yet, or the core's refusal (a stair's shortcut on a wall).
        assert!(did || app.message.is_some(), "{code} {target:?} did nothing and said nothing: {:?}", app.message);
        match target {
            Target::Command(id) => {
                commands += 1;
                commands_done += usize::from(did);
                if !did {
                    refused.push(id);
                }
            }
            Target::Desktop(_) => desktop_done += usize::from(did),
        }
    }
    assert_eq!(commands_done + refused.len(), commands);
    assert_eq!(refused, ["stair_storeys"], "every command's shortcut puts its tool in hand or opens its form, but the stair's on a wall");
    assert!(desktop_done >= 7, "the desktop's own that this window has: {desktop_done}");
}

#[test]
fn rf_qt_bl_and_cu_open_the_dialog_of_their_own_not_the_generic_form() {
    let mut app = App::sample();
    let title = |app: &App| app.dialogs.discipline.as_ref().map(|o| o.dialog.title());
    for (i, (code, kind)) in [("QT", Kind::Materials), ("BL", Kind::SteelList), ("CU", Kind::CutPlan)].into_iter().enumerate() {
        assert_eq!(type_at(&mut app, code, 10.0 * (i + 1) as f64), [true, true]);
        let want = kind.open(&app.session.model, &[]).ok().map(|d| d.title());
        assert!(want.is_some() && title(&app) == want, "{code} opens its dialog: {:?}", title(&app));
        assert!(app.dialogs.form.is_none(), "{code} is not the generic form");
        // With a dialog open the letters are its: the next code waits for it to close.
        app.close_dialogs();
    }
    type_at(&mut app, "RF", 50.0);
    assert!(app.dialogs.form.is_none(), "RF is not the generic form");
    assert!(
        app.dialogs.discipline.is_some() || app.message.as_deref().is_some_and(|m| !m.ends_with("not in this window yet")),
        "RF opens Reinforce or says why it cannot: {:?}",
        app.message
    );
}

#[test]
fn every_dialog_with_a_shortcut_opens_by_it_not_as_the_generic_form_and_not_as_nothing() {
    for kind in Kind::ALL {
        for (i, code) in kind.shortcut().split(", ").filter(|c| !c.is_empty()).enumerate() {
            let mut app = App::sample();
            assert_eq!(type_at(&mut app, code, 10.0 * (i + 1) as f64), [true, true], "{code} is a shortcut");
            assert!(app.dialogs.form.is_none(), "{code} ({kind:?}) is not the command's generic form");
            assert!(
                app.dialogs.discipline.is_some() || app.message.as_deref().is_some_and(|m| !m.ends_with("not in this window yet")),
                "{code} ({kind:?}) opens its dialog or says why it cannot: {:?}",
                app.message
            );
            // A host selected is what these two need: the rest open on the project as it is, on the page the kind opens.
            if !matches!(kind, Kind::Reinforce | Kind::RebarDetail) {
                let want = kind.open(&app.session.model, &[]).ok().map(|d| (d.title(), d.tab()));
                let open = app.dialogs.discipline.as_ref().map(|o| (o.dialog.title(), o.dialog.tab()));
                assert!(want.is_some() && open == want, "{code} opens {kind:?}: {open:?}");
            }
        }
    }
    // DD asks for a host, so it says what to select.
    let mut app = App::sample();
    type_at(&mut app, "DD", 0.0);
    assert!(app.dialogs.form.is_none() && app.message.as_deref().is_some_and(|m| m.contains("Select")), "{:?}", app.message);
}

#[test]
fn a_chord_or_action_of_a_command_that_has_a_dialog_opens_the_dialog_too() {
    let mut app = App::sample();
    assert!(app.run_action("cmd.building_code"));
    assert!(app.dialogs.discipline.is_some() && app.dialogs.form.is_none());
    app.close_dialogs();
    assert!(app.run_action("cmd.quantities"));
    assert!(app.dialogs.discipline.is_some() && app.dialogs.form.is_none());
}

/// The Wall tool in hand over a corner of the sample house, the pointer 3 px off it: the pointer's place, and the app.
fn over_a_corner() -> (App, (f32, f32)) {
    let mut app = App::sample();
    app.set_tool("wall");
    let view = app.camera.view(app.size.0, app.size.1);
    let (x, y) = view.px(P2(10000.0, 7000.0));
    let at = (x + 3.0, y - 2.0);
    app.hover(at.0, at.1);
    (app, at)
}

fn lands_free(app: &App) -> bool {
    app.landing.as_ref().is_some_and(|l| l.found.kind == Snap::Free)
}

#[test]
fn a_snap_override_typed_is_for_the_next_point_and_ends_by_a_click_escape_ss_or_another_tool() {
    let (mut app, (x, y)) = over_a_corner();
    assert!(!lands_free(&app), "the corner snaps as Manage > Snaps says");
    assert_eq!(type_at(&mut app, "SO", 0.0), [true, true]);
    assert_eq!(app.snapper.once, Some(Once::Off));
    assert!(lands_free(&app), "SO: the same pointer lands on nothing");
    assert!(app.status().contains("Snaps off (next point)"), "{}", app.status());
    app.release((x, y), (x, y), How::Replace);
    assert_eq!(app.picked.len(), 1, "the click picked its point");
    assert_eq!(app.snapper.once, None, "and spent the override");
    assert!(!lands_free(&app), "the next point snaps again");
    assert!(!app.status().contains("next point"));

    type_at(&mut app, "SE", 5.0);
    assert_eq!(app.snapper.once, Some(Once::Only(Snap::Endpoint)));
    assert!(app.status().contains("Snap: Endpoint (next point)"), "{}", app.status());
    assert!(app.escape(), "Escape goes first for the override");
    assert_eq!((app.snapper.once, app.picked.len()), (None, 1), "it leaves the point picked");
    assert!(app.escape() && app.picked.is_empty(), "the next Escape gives the point up");

    type_at(&mut app, "SM", 10.0);
    type_at(&mut app, "SS", 15.0);
    assert_eq!(app.snapper.once, None, "SS takes it away");
    type_at(&mut app, "SM", 20.0);
    app.set_tool("door");
    assert_eq!(app.snapper.once, None, "a tool put in hand ends it");
    type_at(&mut app, "SN", 25.0);
    assert_eq!(app.snapper.once, Some(Once::Only(Snap::Nearest)));
    type_at(&mut app, "MD", 30.0);
    assert_eq!(app.snapper.once, None, "Modify ends it");
}

#[test]
fn every_snap_shortcut_of_the_table_sets_its_override() {
    let mut found = 0;
    for &(code, target) in shortcuts::table() {
        let Target::Desktop(label) = target else { continue };
        let Some(once) = Once::of_label(label) else { continue };
        let mut app = App::sample();
        assert!(app.run_target(target), "{code}");
        assert_eq!(app.snapper.once, Some(once), "{code} {label}");
        found += 1;
    }
    assert_eq!(found, 9, "SE SM SI SC SP SQ ST SN and SO");
}

#[test]
fn ag_and_og_and_f8_switch_the_alignment_guides() {
    let mut app = App::sample();
    assert!(app.snapper.snaps.alignment_guides);
    type_at(&mut app, "AG", 0.0);
    assert!(!app.snapper.snaps.alignment_guides);
    type_at(&mut app, "OG", 1.0);
    assert!(app.snapper.snaps.alignment_guides, "Orthogonal Guides is the same switch, as egui has it");
    assert_eq!(shortcuts::chord("F8"), Some("ui.view.alignment_guides"));
    assert!(app.run_action("ui.view.alignment_guides") && !app.snapper.snaps.alignment_guides, "F8");
}

#[test]
fn the_shortcuts_of_the_managers_open_the_manager_not_the_generic_form() {
    for (code, source) in [
        ("FT", Source::ViewFilters),
        ("VT", Source::ViewTemplates),
        ("CI", Source::Classification),
        ("LO", Source::Locations),
        ("TB", Source::TitleBlocks),
        ("PH", Source::Phases),
    ] {
        let mut app = App::sample();
        assert_eq!(type_at(&mut app, code, 0.0), [true, true], "{code} is a shortcut");
        assert_eq!(app.dialogs.library.as_ref().map(|d| d.info.source), Some(source), "{code}");
        assert!(app.dialogs.form.is_none(), "{code} is not the generic form");
    }
}

#[test]
fn ks_and_its_chord_open_the_list_of_every_shortcut() {
    let mut app = App::sample();
    type_at(&mut app, "KS", 0.0);
    let title = |app: &App| app.dialogs.discipline.as_ref().map(|o| o.dialog.title());
    assert_eq!(title(&app).as_deref(), Some("Keyboard Shortcuts"));
    app.close_dialogs();
    assert_eq!(shortcuts::chord("Ctrl+Shift+K"), Some("ui.settings.shortcuts"));
    assert!(app.run_action("ui.settings.shortcuts"));
    assert_eq!(title(&app).as_deref(), Some("Keyboard Shortcuts"));
}

#[test]
fn a_code_named_by_the_words_of_a_tool_puts_it_in_hand() {
    let mut found = 0;
    for &(code, target) in shortcuts::table() {
        let Target::Desktop(label) = target else { continue };
        let Some(tool) = tools::id_of_label(label) else { continue };
        let mut app = App::sample();
        assert!(app.run_target(target), "{code}");
        assert_eq!(app.tool, Some(tool), "{code} {label}");
        found += 1;
    }
    assert!(found >= 12, "PX PF PA EE LF AT EG IB DT VO RK PB SB: {found}");
}

#[test]
fn convert_to_sketch_and_separate_storeys_work_on_the_selection_and_say_when_there_is_none() {
    let mut app = App::sample();
    type_at(&mut app, "TS", 0.0);
    assert_eq!(app.message.as_deref(), Some("Convert to Sketch: select a stair"));
    let wall = app.session.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).expect("a wall");
    app.select(vec![wall]);
    app.message = None;
    type_at(&mut app, "SY", 5.0);
    assert!(
        app.message.as_deref().is_some_and(|m| !m.is_empty() && !m.ends_with("not in this window yet")),
        "the core's refusal: {:?}",
        app.message
    );
}
