//! Find and the generic command form driven as a person drives them, headless: Rune's `Runtime` on the app's real state and view, a
//! key or a press at a window point, a paste into the field that has the focus, and the elements and the engine read back.

use rune::{Env, Key, KeyEvent, Mods, Runtime, WheelEvent};

use super::{on_key, view};
use crate::app::App;

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(on_key);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

/// A press on an element keyed `key`. A dialog opens on a spring and takes presses once it has come to rest (the kit's own dialog tests
/// frame 60 times at 1/60 s before they press), and `rt.frame(0.0)` does not move the clock, so the clock is run first.
fn tap(rt: &mut Runtime<App>, key: &str) {
    settle(rt);
    let at = rt.find(key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..2 {
        rt.frame(0.0);
    }
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    for _ in 0..2 {
        rt.frame(0.0);
    }
}

fn ctrl() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn manage_lists_select_by_id_as_a_dialog_and_typing_an_id_then_enter_selects_and_shows_it() {
    use crate::discipline::Kind;
    use crate::finder::Found;
    let mut rt = window();
    rt.poll = Some(super::poll);
    let wall = rt
        .state
        .session
        .model
        .elements
        .iter()
        .find_map(|(id, e)| matches!(e, bimcraft_core::model::Element::Wall(_)).then_some(*id))
        .expect("a wall of the sample");
    rt.update(|s, _| s.select(vec![wall]));
    rt.frame(0.0);
    rt.frame(0.0);
    tap(&mut rt, "manage");
    let hits = rt.state.found();
    let at = hits.iter().position(|h| h.found == Found::Discipline(Kind::ById)).expect("Select by ID is listed under Manage");
    assert_eq!(
        hits.iter().filter(|h| h.found == Found::Discipline(Kind::ById) || h.found == Found::Command("select_by_id")).count(),
        1,
        "one dialog row and no generic form row: {hits:?}"
    );
    tap(&mut rt, &format!("hit-{at}"));
    settle(&mut rt);
    assert!(rt.state.dialogs.find.is_none() && rt.state.dialogs.discipline.is_some(), "the row opens the dialog");
    assert!(rt.find("discipline-area-0").is_some(), "the field is drawn");
    assert!(rt.state.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.edit(0).is_some_and(|e| e.focused)));
    let foot_on = |rt: &Runtime<App>| {
        rt.state.dialogs.discipline.as_ref().and_then(|o| o.dialog.foot().into_iter().find(|f| f.action == "ok")).is_some_and(|f| f.on)
    };
    assert!(!foot_on(&rt), "OK waits for something found");
    // The keys are the dialog's: Delete does not delete the selected wall or anything else in the model.
    let elements = rt.state.session.model.elements.len();
    press(&mut rt, Key::Delete, Mods::default());
    assert_eq!(rt.state.session.model.elements.len(), elements, "Delete did not reach the plan");
    // The field took the focus when the dialog opened, so what is pasted goes into it.
    rt.paste(wall.to_string());
    rt.frame(0.0);
    rt.frame(0.0);
    settle(&mut rt);
    let typed = wall.to_string();
    assert_eq!(rt.state.dialogs.discipline.as_ref().and_then(|o| o.dialog.edit(0)).map(|e| e.text.as_str()), Some(typed.as_str()));
    assert!(foot_on(&rt), "the summary found the element and OK is on");
    let steps = rt.state.session.history().len();
    press(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt);
    assert!(rt.state.dialogs.discipline.is_none(), "Enter confirms and closes the dialog");
    assert_eq!(rt.state.selection, [wall]);
    assert_eq!(rt.state.palette.panel.ids, [wall], "Properties shows the selected element");
    assert_eq!(rt.state.message.as_deref(), Some("Selected 1."));
    assert_eq!(rt.state.session.history().len(), steps, "selection is no undo step");
}

#[test]
fn manage_lists_ids_of_selection_and_it_shows_and_copies_the_selected_elements_names() {
    use crate::discipline::Kind;
    use crate::finder::Found;
    let mem = rune::clipboard::memory();
    let mut rt = window();
    rt.use_clipboard(&mem);
    rt.poll = Some(super::poll);
    let walls: Vec<u64> = rt
        .state
        .session
        .model
        .elements
        .iter()
        .filter_map(|(id, e)| matches!(e, bimcraft_core::model::Element::Wall(_)).then_some(*id))
        .take(2)
        .collect();
    assert_eq!(walls.len(), 2, "two walls of the sample");
    let (a, b) = (walls[0], walls[1]);
    let (na, nb) = (
        bimcraft_core::inquiry::names(&rt.state.session.model, a).expect("the first wall's names"),
        bimcraft_core::inquiry::names(&rt.state.session.model, b).expect("the second wall's names"),
    );
    rt.update(|s, _| s.select(vec![a, b]));
    rt.frame(0.0);
    rt.frame(0.0);
    tap(&mut rt, "manage");
    let hits = rt.state.found();
    let at = hits.iter().position(|h| h.found == Found::Discipline(Kind::Ids)).expect("IDs of Selection is listed under Manage");
    assert_eq!(
        hits.iter().filter(|h| h.found == Found::Discipline(Kind::Ids) || h.found == Found::Command("ids_of")).count(),
        1,
        "one dialog row and no generic form row: {hits:?}"
    );
    tap(&mut rt, &format!("hit-{at}"));
    settle(&mut rt);
    assert!(rt.state.dialogs.find.is_none() && rt.state.dialogs.discipline.is_some(), "the row opens the dialog");
    for key in [
        "discipline-body",
        "discipline-copy_row-0",
        "discipline-copy_row-1",
        "discipline-foot-copy_ids",
        "discipline-foot-copy_guids",
        "discipline-foot-copy_ifc",
        "discipline-foot-copy_all",
        "discipline-foot-close",
    ] {
        assert!(rt.find(key).is_some(), "{key} is in the dialog");
    }
    let dialog = &rt.state.dialogs.discipline.as_ref().expect("the dialog").dialog;
    let shown: Vec<String> = dialog
        .sections()
        .into_iter()
        .flat_map(|s| s.rows)
        .flatten()
        .filter_map(|c| match c {
            crate::discipline::Cell::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    for text in [a.to_string(), b.to_string(), na.guid.to_string(), nb.ifc.clone(), na.name.clone()] {
        assert!(shown.contains(&text), "{text} is shown: {shown:?}");
    }
    assert!(dialog.notes().contains(&"2 selected.".to_string()), "{:?}", dialog.notes());

    tap(&mut rt, "discipline-foot-copy_ids");
    settle(&mut rt);
    assert_eq!(mem.text().map(|t| t.to_string()), Some(format!("{a}\n{b}")));
    assert!(
        rt.state.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.notes().contains(&"Copied 2 IDs.".to_string())),
        "{:?}",
        rt.state.dialogs.discipline.as_ref().map(|o| o.dialog.notes())
    );
    let steps = rt.state.session.history().len();
    tap(&mut rt, "discipline-copy_row-1");
    settle(&mut rt);
    assert_eq!(mem.text().map(|t| t.to_string()), Some(format!("{}\t{}\t{}", nb.id, nb.guid, nb.ifc)));
    tap(&mut rt, "discipline-foot-close");
    settle(&mut rt);
    assert!(rt.state.dialogs.discipline.is_none(), "Close closes it");
    assert_eq!(rt.state.selection, [a, b], "the selection is kept");
    assert_eq!(rt.state.session.history().len(), steps, "looking at IDs is no undo step");
}

#[test]
fn no_dialog_is_drawn_until_one_is_open() {
    let rt = window();
    assert!(rt.find("find-input").is_none() && rt.find("form-run").is_none());
    assert!(rt.find("find").is_some(), "the top bar has a Find button");
}

#[test]
fn ctrl_k_opens_find_and_what_is_typed_lists_rows_and_a_press_takes_one() {
    let mut rt = window();
    press(&mut rt, Key::Command('k'), ctrl());
    assert!(rt.state.dialogs.find.is_some(), "Ctrl+K opens Find");
    assert!(rt.find("find-input").is_some());
    tap(&mut rt, "find-input");
    rt.paste("wall");
    rt.frame(0.0);
    rt.frame(0.0);
    assert_eq!(rt.state.dialogs.find.as_ref().map(|f| f.edit.text.as_str()), Some("wall"), "what is typed goes to its field");
    assert!(rt.find("hit-0").is_some(), "the best match is a row");
    tap(&mut rt, "hit-0");
    assert_eq!(rt.state.tool, Some("wall"), "a tool is put in hand");
    assert!(rt.state.dialogs.find.is_none() && rt.find("find-input").is_none(), "Find closes");

    press(&mut rt, Key::Command('k'), ctrl());
    assert!(rt.state.dialogs.find.is_some());
    press(&mut rt, Key::Command('k'), ctrl());
    assert!(rt.state.dialogs.find.is_none(), "Ctrl+K again closes it");
}

#[test]
fn escape_closes_a_dialog() {
    let mut rt = window();
    tap(&mut rt, "find");
    assert!(rt.state.dialogs.find.is_some(), "the Find button opens it");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.dialogs.find.is_none(), "Escape closes it");
    rt.update(|s, _| {
        s.open_command("level");
    });
    rt.frame(0.0);
    assert!(rt.find("form-run").is_some());
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.dialogs.form.is_none() && rt.find("form-run").is_none(), "Escape closes a form");
}

#[test]
fn escape_closes_a_markdown_report_and_the_close_button_closes_it_too() {
    let mut rt = window();
    rt.update(|s, _| s.open_report("Report".to_string(), "# Report\n\n- one\n", crate::discipline::report::Format::Markdown));
    settle(&mut rt);
    assert!(rt.state.dialogs.discipline.is_some(), "the report opens");
    assert!(rt.find("discipline-foot-close").is_some(), "the report has its Close button");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.dialogs.discipline.is_none(), "Escape closes the Markdown report on the first press");
    rt.update(|s, _| s.open_report("Report".to_string(), "plain", crate::discipline::report::Format::Text));
    settle(&mut rt);
    tap(&mut rt, "discipline-foot-close");
    assert!(rt.state.dialogs.discipline.is_none(), "Close closes the report too");
}

#[test]
fn a_form_is_filled_run_and_the_engine_makes_what_it_says() {
    let mut rt = window();
    rt.update(|s, _| {
        s.open_command("level");
    });
    rt.frame(0.0);
    rt.frame(0.0);
    let fields: Vec<String> =
        rt.state.dialogs.form.as_ref().map(|f| f.form.fields.iter().map(|x| x.name.clone()).collect()).unwrap_or_default();
    let (elevation, name) =
        (fields.iter().position(|n| n == "elevation").expect("elevation"), fields.iter().position(|n| n == "name").expect("name"));
    tap(&mut rt, &format!("field-{elevation}"));
    rt.paste("9000");
    tap(&mut rt, &format!("field-{name}"));
    rt.paste("Attic");
    rt.frame(0.0);
    tap(&mut rt, "form-run");
    assert!(
        rt.state.levels.iter().any(|(_, n)| n == "Attic"),
        "the engine made the level: {:?}",
        rt.state.dialogs.form.as_ref().map(|f| &f.error)
    );
    assert!(rt.find("form-reply").is_some(), "the reply is shown, in the dialog");
    assert!(rt.find("form-error").is_none());
}

#[test]
fn what_stops_a_run_is_said_inside_the_dialog() {
    let mut rt = window();
    rt.update(|s, _| {
        s.open_command("level");
    });
    rt.frame(0.0);
    rt.frame(0.0);
    tap(&mut rt, "form-run");
    assert_eq!(text_of(&rt, "form-error").as_deref(), Some("elevation is required"));
    assert!(rt.find("form-run").is_some(), "and the buttons are still there to press");
    assert!(rt.state.message.is_none());
}

#[test]
fn a_choice_is_made_from_its_list() {
    let mut rt = window();
    rt.update(|s, _| {
        s.open_command("level");
    });
    rt.frame(0.0);
    rt.frame(0.0);
    let base =
        rt.state.dialogs.form.as_ref().and_then(|f| f.form.fields.iter().position(|x| x.name == "elevation_base")).expect("a choice");
    tap(&mut rt, &format!("choice-{base}-trigger"));
    assert_eq!(rt.state.dialogs.form.as_ref().and_then(|f| f.open), Some(base), "its list opens");
    settle(&mut rt);
    tap(&mut rt, "option2");
    assert_eq!(
        rt.state.dialogs.form.as_ref().map(|f| f.entries[base].choice.as_str()),
        Some("survey"),
        "the third row is the second choice"
    );
    assert_eq!(rt.state.dialogs.form.as_ref().and_then(|f| f.open), None);
    assert!(rt.state.dialogs.form.is_some(), "and the form stays open");
}

#[test]
fn settings_open_from_the_bar_and_from_ctrl_comma_and_close() {
    let mut rt = window();
    tap(&mut rt, "settings");
    assert!(rt.state.dialogs.settings.is_some(), "the Settings button opens it");
    for key in ["language-row", "units-row", "theme-row", "profile-row", "settings-project-info", "settings-close"] {
        assert!(rt.find(key).is_some(), "{key} is in the dialog");
    }
    tap(&mut rt, "settings-close");
    assert!(rt.state.dialogs.settings.is_none() && rt.find("settings-close").is_none());
    press(&mut rt, Key::Command(','), ctrl());
    assert!(rt.state.dialogs.settings.is_some(), "Ctrl+, opens it");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.dialogs.settings.is_none(), "Escape closes it");
}

#[test]
fn a_unit_chosen_in_settings_is_the_projects_through_the_engine() {
    let mut rt = window();
    tap(&mut rt, "settings");
    tap(&mut rt, "units-trigger");
    assert_eq!(rt.state.dialogs.settings.as_ref().and_then(|d| d.open), Some(crate::app::settings::Choice::Units), "its list opens");
    settle(&mut rt);
    tap(&mut rt, "option4");
    assert_eq!(rt.state.session.model.units, bimcraft_core::units::Units::Feet, "the fifth unit is feet");
    assert!(rt.state.dialogs.settings.as_ref().is_some_and(|d| d.open.is_none() && d.error.is_none()));
}

#[test]
fn the_theme_and_the_profile_are_chosen_and_the_window_is_drawn_again() {
    let mut rt = window();
    tap(&mut rt, "settings");
    tap(&mut rt, "theme-trigger");
    settle(&mut rt);
    tap(&mut rt, "option1");
    assert!(!rt.state.dark(), "the second theme is light");
    assert!(rt.find("settings-close").is_some(), "and the dialog is still drawn");
    tap(&mut rt, "profile-trigger");
    settle(&mut rt);
    tap(&mut rt, "option1");
    assert_eq!(rt.state.profile, crate::profile::Profile::Rev);
    assert!(rt.find("ribbon").is_some(), "Rev draws its ribbon");
}

#[test]
fn project_information_is_the_commands_own_form() {
    let mut rt = window();
    tap(&mut rt, "settings");
    tap(&mut rt, "settings-project-info");
    assert!(rt.state.dialogs.settings.is_none(), "Settings gives way");
    assert_eq!(rt.state.dialogs.form.as_ref().map(|f| f.form.id), Some("project_info"));
    assert!(rt.find("form-run").is_some());
}

#[test]
fn edit_type_opens_type_properties_on_the_selected_walls_type_and_apply_changes_it() {
    let mut rt = window();
    rt.update(|s, _| {
        let made = s.session.execute("type", &serde_json::json!({"category": "wall", "name": "Rune Test Wall", "thickness": 200}));
        assert!(made.is_ok(), "{made:?}");
        let wall = s.session.execute("wall", &serde_json::json!({"points": [[50000, 50000], [53000, 50000]], "type": "Rune Test Wall"}));
        assert!(wall.is_ok(), "{wall:?}");
    });
    let model = rt.state.session.model.clone();
    let id = model
        .elements
        .iter()
        .map(|(id, _)| *id)
        .find(|id| bimcraft_core::element_json(&model, *id)["type"] == "Rune Test Wall")
        .expect("the wall");
    rt.update(|s, _| s.select(vec![id]));
    rt.frame(0.0);
    rt.frame(0.0);
    tap(&mut rt, "edit-type");
    assert!(rt.state.dialogs.types.is_some(), "Edit Type opens it");
    let i = rt.state.dialogs.types.as_ref().and_then(|d| d.fields.iter().position(|f| f.name == "thickness")).expect("thickness");
    tap(&mut rt, &format!("type-field-{i}"));
    press(&mut rt, Key::Command('a'), ctrl());
    rt.paste("350");
    rt.frame(0.0);
    tap(&mut rt, "type-apply");
    assert_eq!(rt.state.session.model.types.wall["Rune Test Wall"].thickness, 350.0, "the type changed through the engine");
    assert!(rt.find("type-done").is_some() && rt.find("type-error").is_none());
    tap(&mut rt, "type-close");
    assert!(rt.state.dialogs.types.is_none());
}

#[test]
fn edit_type_with_nothing_selected_says_so_in_the_status_bar() {
    let mut rt = window();
    assert!(rt.find("edit-type").is_none(), "the palette has no type to edit with nothing selected");
    rt.update(|s, _| {
        s.open_type_of_selection();
    });
    assert!(rt.state.dialogs.types.is_none());
    assert!(rt.state.message.is_some());
}

#[test]
fn the_manage_button_lists_the_managers_and_a_press_opens_one() {
    let mut rt = window();
    tap(&mut rt, "manage");
    assert_eq!(rt.state.dialogs.find.as_ref().map(|f| f.edit.text.as_str()), Some("manage"), "Find opens on the word");
    assert!(rt.find("hit-14").is_some(), "the fifteen managers are listed");
    tap(&mut rt, "hit-0");
    assert_eq!(rt.state.dialogs.library.as_ref().map(|d| d.info.source), Some(crate::library::Source::Materials));
    assert!(rt.state.dialogs.find.is_none() && rt.find("lib-apply").is_some());
    tap(&mut rt, "lib-close");
    assert!(rt.state.dialogs.library.is_none());
}

#[test]
fn an_entry_of_a_manager_is_edited_and_applied_through_the_engine() {
    let mut rt = window();
    rt.update(|s, _| {
        let made = s.session.execute("text_type", &serde_json::json!({"name": "Rune Text", "size": 3}));
        assert!(made.is_ok(), "{made:?}");
        s.open_library(crate::library::Source::TextTypes);
        s.library_select("Rune Text");
    });
    rt.frame(0.0);
    rt.frame(0.0);
    let i = rt.state.dialogs.library.as_ref().and_then(|d| d.fields.iter().position(|f| f.name == "size")).expect("size");
    tap(&mut rt, &format!("lib-field-{i}"));
    press(&mut rt, Key::Command('a'), ctrl());
    rt.paste("7");
    rt.frame(0.0);
    tap(&mut rt, "lib-apply");
    assert_eq!(rt.state.session.model.text_types["Rune Text"].size, 7.0, "the entry changed through the engine");
    assert!(rt.find("lib-done").is_some() && rt.find("lib-error").is_none());
    assert!(rt.find("lib-delete").is_some() && rt.find("lib-rename").is_some(), "a text type is renamed and deleted");
}

#[test]
fn the_locations_manager_offers_the_forms_of_the_commands_that_go_with_it() {
    let mut rt = window();
    rt.update(|s, _| s.open_library(crate::library::Source::Locations));
    rt.frame(0.0);
    rt.frame(0.0);
    let n = crate::library::Source::Locations.also().len();
    assert!(rt.find(&format!("lib-also-{}", n - 1)).is_some() && rt.find("lib-also-0").is_some(), "one button for each command");
    tap(&mut rt, "lib-also-1");
    assert_eq!(rt.state.dialogs.form.as_ref().map(|f| f.form.id), Some("specify_coordinates"), "Specify Coordinates at a Point");
    assert!(rt.state.dialogs.library.is_none(), "dialogs are open one at a time");
}

#[test]
fn find_opens_the_start_dialog_and_new_empties_the_project() {
    let mut rt = window();
    press(&mut rt, Key::Command('k'), ctrl());
    tap(&mut rt, "find-input");
    rt.paste("start");
    rt.frame(0.0);
    rt.frame(0.0);
    let hit = rt.state.found().iter().position(|h| h.found == crate::finder::Found::Start).expect("Start is found");
    tap(&mut rt, &format!("hit-{hit}"));
    assert!(rt.state.dialogs.start.is_some() && rt.find("start-new").is_some() && rt.find("start-open").is_some());
    let built =
        |app: &App| app.session.model.elements.iter().filter(|(_, e)| !matches!(e, bimcraft_core::model::Element::Level(_))).count();
    assert!(built(&rt.state) > 0);
    tap(&mut rt, "start-new");
    assert!(rt.state.dialogs.start.is_none(), "New closes the dialog");
    assert_eq!(built(&rt.state), 0, "and the project is a new one");
}

#[test]
fn a_discipline_dialog_is_drawn_from_what_it_says_a_list_is_chosen_from_and_close_closes_it() {
    use crate::discipline::Kind;
    let mut rt = window();
    assert!(rt.find("discipline-body").is_none(), "nothing is drawn until one is open");
    rt.update(|s, _| {
        s.open_discipline(Kind::Materials);
    });
    rt.frame(0.0);
    rt.frame(0.0);
    settle(&mut rt);
    for key in [
        "discipline-body",
        "discipline-tabs",
        "discipline-footer",
        "discipline-foot-calculate",
        "discipline-foot-close",
        "discipline-selected-0",
    ] {
        assert!(rt.find(key).is_some(), "{key} is in the dialog");
    }
    // The Level list opens over the dialog, and a row of it is the level the dialog asks about.
    tap(&mut rt, "discipline-pick-0-trigger");
    assert_eq!(rt.state.dialogs.discipline.as_ref().and_then(|o| o.open), Some(0), "its list opens");
    settle(&mut rt);
    tap(&mut rt, "option1");
    assert_eq!(rt.state.dialogs.discipline.as_ref().and_then(|o| o.open), None);
    let choice = rt.state.dialogs.discipline.as_ref().and_then(|o| o.dialog.choice(0)).expect("the level list");
    let asked = choice.current.and_then(|i| choice.options.get(i).cloned());
    assert!(
        choice.options.len() > 1 && asked.as_ref() == choice.options.get(1),
        "the second row is the first level: {asked:?} of {:?}",
        choice.options
    );
    tap(&mut rt, "discipline-foot-close");
    assert!(rt.state.dialogs.discipline.is_none() && rt.find("discipline-body").is_none(), "Close closes it");
}

#[test]
fn a_report_offers_save_copy_close_and_saves_its_source_through_the_file_dialog() {
    use crate::discipline::report::Format;
    let dir = std::env::temp_dir().join(format!("bimcraft-rune-report-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let mut rt = window();
    let source = "# Report\n\none\ntwo";
    let text = source.to_string();
    rt.update(move |s, _| s.open_report("01. Project report".to_string(), &text, Format::Markdown));
    settle(&mut rt);
    let x = |rt: &Runtime<App>, key: &str| rt.find(key).unwrap_or_else(|| panic!("{key} in the report")).0;
    assert!(
        x(&rt, "discipline-foot-save") < x(&rt, "discipline-foot-copy") && x(&rt, "discipline-foot-copy") < x(&rt, "discipline-foot-close"),
        "Save, Copy, Close are left to right"
    );
    let body = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("discipline-body")).expect("the report body");
    assert_eq!(body.scroll_axes, [false, true], "a narrow report only scrolls down");

    tap(&mut rt, "discipline-foot-save");
    rt.frame(0.0);
    let (kind, options) = rt.file_dialog().expect("Save asks the system's dialog");
    assert_eq!(kind, rune::FileDialogKind::Save);
    assert_eq!(options.file_name.as_deref(), Some("01. Project report.md"));
    assert_eq!(options.filters, vec![("Markdown".to_string(), vec!["md".to_string()])]);
    rt.resolve_file_dialog(Some(dir.join("out"))).expect("the dialog answers");
    rt.frame(0.0);
    rt.frame(0.0);
    assert_eq!(std::fs::read(dir.join("out.md")).expect("the report was written"), source.as_bytes());
    assert!(rt.state.status().starts_with("Written to "), "{}", rt.state.status());
    assert!(rt.find("discipline-foot-save").is_some(), "the report stays open");

    let before = rt.state.status();
    tap(&mut rt, "discipline-foot-save");
    rt.frame(0.0);
    rt.resolve_file_dialog(None).expect("a cancelled dialog");
    rt.frame(0.0);
    assert_eq!(rt.state.status(), before, "cancelling says nothing new");
    assert!(rt.find("discipline-body").is_some(), "the report stays open");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_wide_report_scrolls_both_ways_and_copy_keeps_its_position() {
    use crate::discipline::report::Format;
    let mut rt = window();
    let line = "z".repeat(160);
    let source = format!("| A | B |\n|---|---|\n| {} | {} |\n\n```\n{}\n```\n", "x".repeat(120), "y".repeat(120), line);
    let text = source.clone();
    rt.update(move |s, _| s.open_report("Wide".to_string(), &text, Format::Markdown));
    settle(&mut rt);
    let body = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("discipline-body")).expect("the report body");
    assert_eq!(body.scroll_axes, [true, true], "a wide report body scrolls sideways too");
    let line_rect = |rt: &Runtime<App>| {
        rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.contains(line.as_str()))).map(|e| (e.rect, e.scrolled))
    };
    let before = line_rect(&rt).expect("the long code line is laid out");
    let (x, y) = rt.find("discipline-body").expect("the body");
    rt.wheel_xy(x, y, -2000.0, 0.0);
    for _ in 0..240 {
        rt.frame(1.0 / 60.0);
    }
    let after = line_rect(&rt).expect("still laid out");
    assert!(after.0[0] < before.0[0] - 1.0 || after.1[0].abs() > 1.0, "the body scrolled right: {before:?} -> {after:?}");
    // Copy takes the source and does not reset the horizontal position.
    tap(&mut rt, "discipline-foot-copy");
    assert!(rt.state.status().contains("copy") || !rt.state.status().contains("Written to "), "Copy says nothing in the status bar");
    assert!(rt.find("discipline-foot-copy").is_some());
    let copy = line_rect(&rt).expect("still laid out");
    assert!((copy.0[0] - after.0[0]).abs() < 2.0, "Copy kept the sideways scroll: {after:?} -> {copy:?}");
}

#[test]
fn a_path_field_has_a_browse_button_and_a_file_chosen_is_typed_in_its_box() {
    let mut rt = window();
    rt.update(|s, _| {
        s.open_command("link");
    });
    settle(&mut rt);
    let at = rt.state.dialogs.form.as_ref().and_then(|f| f.form.fields.iter().position(|x| x.name == "path")).expect("link has a path");
    assert!(rt.find(&format!("browse-{at}")).is_some(), "a path has a Browse button");
    rt.update(|s, _| s.set_field_path(at, std::path::Path::new("/models/tower.bimc")));
    assert_eq!(rt.state.dialogs.form.as_ref().map(|f| f.entries[at].edit.text.clone()), Some("/models/tower.bimc".to_string()));
    // A form with no file in it has no button.
    rt.update(|s, _| {
        s.open_command("wall");
    });
    settle(&mut rt);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("browse-"))));
}

#[test]
fn a_template_of_the_start_dialog_is_taken_out_by_its_remove_button_and_a_recent_file_has_none() {
    let dir = std::env::temp_dir().join(format!("rune-start-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let settings = dir.join("settings.json");
    crate::recent::write(&crate::recent::templates_file(&settings), &[dir.join("a.bimt")]).expect("a list");
    crate::recent::write(&crate::recent::recent_file(&settings), &[dir.join("b.bimc")]).expect("a list");
    let mut rt = window();
    rt.update(|s, _| {
        s.prefs.path = Some(settings.clone());
        s.open_start();
    });
    settle(&mut rt);
    assert!(rt.find("start-add-template").is_some() && rt.find("template-0").is_some() && rt.find("recent-0").is_some());
    assert!(rt.find("recent-remove-0").is_none(), "a recent file is the settings folder's own record");
    tap(&mut rt, "template-remove-0");
    assert!(rt.state.dialogs.start.as_ref().is_some_and(|d| d.templates.is_empty()));
    assert!(rt.find("template-0").is_none() && rt.find("recent-0").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_map_system_dialog_draws_its_dial_and_map_and_a_press_on_the_map_puts_the_degrees_in_its_boxes() {
    let mut rt = window();
    rt.update(|s, _| {
        s.open_discipline(crate::discipline::Kind::MapSystem);
    });
    settle(&mut rt);
    assert!(rt.find("discipline-canvas-0").is_some(), "the dial");
    let map = rt.find("discipline-canvas-1").expect("the world map");
    let boxed = |rt: &Runtime<App>, i: usize| rt.state.dialogs.discipline.as_ref().and_then(|o| o.dialog.edit(i)).map(|e| e.text.clone());
    assert_eq!(boxed(&rt, 2).as_deref(), Some(""), "nothing typed yet");
    rt.pointer_down(map.0 + 56.0, map.1);
    rt.pointer_up(map.0 + 56.0, map.1);
    rt.frame(0.0);
    let lon: f64 = boxed(&rt, 2).and_then(|t| t.parse().ok()).expect("a longitude");
    assert!(lon > 20.0 && lon < 50.0, "a press 56 points east of the middle, the whole world across 560, is 36 degrees east: {lon}");
    // The wheel zooms the map about the pointer.
    rt.wheel_event(WheelEvent::new(0.0, 200.0).at(map.0, map.1));
    rt.frame(0.0);
    assert!(rt.find("discipline-canvas-1").is_some());
}

#[test]
fn the_curtain_module_is_drawn_and_a_press_on_a_piece_picks_it_and_a_press_with_shift_adds_one() {
    use crate::discipline::Kind;
    let mut rt = window();
    rt.update(|s, _| {
        let pattern = serde_json::json!({
            "columns": {"segments": [1000, 1500]}, "rows": {"segments": [1200]},
            "panels": [["Glazed", "Glazed"]], "vertical": [[{"type": "50 x 150"}, null]], "horizontal": [[null, null]]
        });
        let made = s.session.execute("type", &serde_json::json!({"category": "wall", "name": "CW", "curtain": pattern}));
        let level = s.level;
        let at = serde_json::json!([[-30000.0, -30000.0], [-26000.0, -30000.0]]);
        let wall = s.session.execute("wall", &serde_json::json!({"points": at, "type": "CW", "height": 3000.0, "level": level}));
        let id = wall.ok().and_then(|w| w["ids"][0].as_u64());
        assert!(made.is_ok() && id.is_some());
        s.select(id.into_iter().collect());
        assert!(s.open_discipline(Kind::CurtainPattern), "{:?}", s.message);
    });
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(rt.find("discipline-picture").is_some(), "the module is drawn above the rows");
    let picked = |rt: &Runtime<App>| {
        rt.state.dialogs.discipline.as_ref().and_then(|o| o.dialog.picture()).map_or(0, |p| p.patches.iter().filter(|q| q.picked).count())
    };
    tap(&mut rt, "discipline-patch-0");
    assert_eq!(picked(&rt), 1, "a press picks the panel");
    tap(&mut rt, "discipline-patch-1");
    assert_eq!(picked(&rt), 1, "another press replaces it");
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { shift: true, ..Mods::default() }));
    tap(&mut rt, "discipline-patch-0");
    assert_eq!(picked(&rt), 2, "with Shift it is added");
}

#[test]
fn the_world_map_is_pressed_dragged_and_zoomed_through_the_window() {
    use crate::discipline::Kind;
    let mut rt = window();
    rt.update(|s, _| {
        assert!(s.open_discipline(Kind::MapSystem));
    });
    settle(&mut rt);
    let (x, y) = rt.find("discipline-canvas-1").expect("the world map");
    let dialog = |rt: &Runtime<App>| {
        rt.state
            .dialogs
            .discipline
            .as_ref()
            .map(|o| &*o.dialog)
            .map(|d| (d.edit(1).map(|e| e.text.clone()), d.edit(2).map(|e| e.text.clone()), d.stamp(1)))
    };
    let frames = |rt: &mut Runtime<App>| {
        for _ in 0..3 {
            rt.frame(0.0);
        }
    };
    let (lat0, lon0, shape0) = dialog(&rt).expect("the dialog");
    assert!(lat0.as_deref().is_some_and(str::is_empty) && lon0.as_deref().is_some_and(str::is_empty), "nothing is placed yet");
    // A press puts the latitude and longitude of the place in the boxes.
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frames(&mut rt);
    let (lat, lon, shape1) = dialog(&rt).expect("the dialog");
    let degrees = |text: &Option<String>| text.as_deref().and_then(|t| t.parse::<f64>().ok());
    assert!(degrees(&lat).is_some_and(|d| d.abs() <= 90.0), "a latitude: {lat:?}");
    assert!(degrees(&lon).is_some_and(|d| d.abs() <= 180.0), "a longitude: {lon:?}");
    assert_ne!(shape1, shape0, "the cross is on the map");
    // A drag pans it and is no press.
    rt.pointer_down(x - 100.0, y);
    rt.pointer_move(x - 50.0, y);
    rt.pointer_move(x, y);
    rt.pointer_up(x, y);
    frames(&mut rt);
    let (lat2, lon2, shape2) = dialog(&rt).expect("the dialog");
    assert_ne!(shape2, shape1, "the map moved");
    assert_eq!((lat2, lon2), (lat, lon), "a drag is no press: the boxes are as the press left them");
    // The wheel zooms about the pointer.
    rt.wheel_event(WheelEvent::new(0.0, 200.0).at(x, y));
    frames(&mut rt);
    assert_ne!(dialog(&rt).map(|d| d.2), Some(shape2), "a notch in zooms the map");
}
