//! Repeat: the last tool started again from the view's right-click menu, its Recent Commands, or Enter, as Revit's Repeat
//! [command] and Recent Commands.

use super::*;

/// A wall drawn with the Wall tool, then Esc twice: back in Modify with nothing selected.
fn after_a_wall() -> Harness<'static, BimApp> {
    let mut h = app("");
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(4000.0, 0.0));
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    h.state_mut().selection.clear();
    h.run();
    h
}

#[test]
fn the_right_click_menu_repeats_the_last_tool_by_its_name() {
    let mut h = after_a_wall();
    let at = h.state().screen(P2(2000.0, 3000.0));
    assert_eq!(offered(&mut h, at, &["Repeat [Place Wall]"]), ["Repeat [Place Wall]"]);
    choose_item(&mut h, "Repeat [Place Wall]");
    assert!(matches!(h.state().tool, Tool::Wall(_)), "{:?}", h.state().tool);
    click(&mut h, P2(0.0, 2000.0));
    click(&mut h, P2(4000.0, 2000.0));
    assert_eq!(ids(&h, "wall").len(), 2, "the tool repeated draws as it did");
}

#[test]
fn enter_in_modify_with_nothing_to_take_repeats_the_last_tool() {
    let mut h = after_a_wall();
    h.hover_at(h.state().screen(P2(2000.0, 3000.0)));
    h.run();
    key(&mut h, Key::Enter);
    assert!(matches!(h.state().tool, Tool::Wall(_)), "{:?}", h.state().tool);
}

#[test]
fn recent_commands_lists_the_last_five_tools_newest_first_and_starts_the_one_picked() {
    let mut h = after_a_wall();
    tool(&mut h, "Column");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    let names: Vec<String> = h.state().recent_tools.iter().filter_map(|t| h.state().place_title(t)).map(str::to_string).collect();
    assert_eq!(names, ["Place Column", "Place Wall"], "newest first, each once");
    let at = h.state().screen(P2(2000.0, 3000.0));
    right_click_at(&mut h, at);
    choose_item(&mut h, "Recent Commands");
    choose_item(&mut h, "Place Wall");
    assert!(matches!(h.state().tool, Tool::Wall(_)), "{:?}", h.state().tool);
    let names: Vec<String> = h.state().recent_tools.iter().filter_map(|t| h.state().place_title(t)).map(str::to_string).collect();
    assert_eq!(names, ["Place Wall", "Place Column"], "the one picked comes first again");
}

#[test]
fn nothing_is_repeated_before_a_tool_was_used() {
    let mut h = app(BOX);
    let at = h.state().screen(P2(4000.0, 3000.0));
    assert!(offered(&mut h, at, &["Repeat", "Recent Commands"]).is_empty());
    key(&mut h, Key::Escape);
    h.hover_at(h.state().screen(P2(4000.0, 3000.0)));
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn a_tool_started_on_one_piece_of_ground_is_not_repeated_after_it() {
    let mut h = after_a_wall();
    let ground = 100001;
    for on_one in [
        Tool::Excavate(ground, Vec::new()),
        Tool::Grade(ground, None),
        Tool::LabelContours(ground, None),
        Tool::InterpolatePoint(ground, Vec::new()),
    ] {
        h.state_mut().set_tool(on_one);
        h.state_mut().set_tool(Tool::Modify);
        let names: Vec<_> = h.state().recent_tools.iter().filter_map(|t| h.state().place_title(t)).collect();
        assert_eq!(names, ["Place Wall"], "the ground may be gone by then");
    }
}

#[test]
fn another_project_starts_with_nothing_to_repeat() {
    let mut h = after_a_wall();
    assert!(!h.state().recent_tools.is_empty());
    let s = h.state().fresh_session();
    h.state_mut().install_new_project(s);
    h.run();
    assert!(h.state().recent_tools.is_empty(), "{:?}", h.state().recent_tools);
}
