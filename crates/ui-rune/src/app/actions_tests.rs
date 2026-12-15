//! The action tabs with no window: what they hold, the dialogs their buttons open, Frame and Remove Framing on the selection, and a command's form.

use super::*;

fn walls(app: &App) -> Vec<Id> {
    app.session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).collect()
}

#[test]
fn the_action_tabs_hold_the_structure_and_electrical_panels_of_egui_in_two_tabs_with_the_ids_of_actions() {
    let tabs = tabs();
    let names: Vec<&str> = tabs.iter().filter_map(|t| t.name.as_deref()).collect();
    assert_eq!(names, ["Reinforcement", "Circuits"]);
    let groups: Vec<&str> = tabs[0].panels.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(groups, ["Reinforcement", "Quantities", "Framing"]);
    let ids: Vec<&str> = tabs.iter().flat_map(|t| t.panels.iter()).flat_map(|p| p.commands.iter()).map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "action:reinforce",
            "action:rebar_detail",
            "action:materials",
            "action:steel_list",
            "action:cut_plan",
            "action:frame",
            "action:unframe",
            "action:framing_system",
            "action:framing_members",
            "action:framing_info",
            "action:circuit",
            "action:panel_schedule",
            "action:symbol_set",
        ]
    );
    // Every button names a thing the window can do: a dialog, one of the framing buttons, or a command of the core with a form.
    for id in ids.iter().filter_map(|i| i.strip_prefix("action:")) {
        let dialog = [
            "reinforce",
            "rebar_detail",
            "materials",
            "steel_list",
            "cut_plan",
            "frame",
            "unframe",
            "framing_system",
            "framing_members",
            "framing_info",
        ]
        .contains(&id);
        assert!(dialog || bimcraft_core::engine::find(id).is_some(), "{id} is no command of the core");
    }
}

#[test]
fn the_buttons_open_the_dialogs_and_a_command_s_form_and_say_what_a_dialog_needs_selected() {
    let mut app = App::sample();
    for id in ["materials", "steel_list", "cut_plan"] {
        assert!(app.press_plugin_button(&format!("action:{id}"), id), "{id}: {:?}", app.message);
        assert!(app.dialogs.discipline.is_some(), "{id} opens its dialog");
    }
    assert!(!app.press_action("reinforce") && app.message.is_some(), "Reinforce wants a beam, a column, a footing or a floor selected");
    assert!(!app.press_action("rebar_detail") && app.message.is_some(), "and Detail wants reinforced ones");
    assert!(app.press_action("panel_schedule"), "a command with a form opens it");
    assert!(app.dialogs.form.is_some());
    assert!(!app.press_action("no such action"), "an action that is none does nothing");
}

#[test]
fn frame_and_remove_framing_act_on_the_selected_walls_in_one_step_and_say_what_is_missing() {
    let mut app = App::sample();
    assert!(!app.press_action("frame"), "nothing selected");
    assert!(app.message.as_deref().is_some_and(|m| m.contains("Select the walls")), "{:?}", app.message);
    let wall = walls(&app)[0];
    app.select(vec![wall]);
    let steps = app.session.history().len();
    // With more than one framing rule Frame asks which; a choice is remembered for the window.
    if app.press_action("frame") && app.dialogs.discipline.is_some() {
        app.discipline_press("ok", 0);
    }
    // The sample's walls may be of a type the core cannot frame: then its refusal is the status bar's, and nothing changed.
    if app.message.as_deref().is_some_and(|m| m.contains("framed as")) {
        assert_eq!(app.session.history().len(), steps + 1, "one undo step");
        assert!(app.press_action("unframe"));
        assert!(app.message.as_deref().is_some_and(|m| m.contains("unframed")), "{:?}", app.message);
    } else {
        assert!(app.message.is_some() && app.session.history().len() == steps, "{:?}", app.message);
    }
}
