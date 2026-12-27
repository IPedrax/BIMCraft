//! The ribbon's tab row in a window too narrow for its tabs: overflow arrows, the More tabs menu, the wheel, keeping the
//! active tab in view as the window changes size, and keyboard focus reaching the hidden tabs.

use egui::{Event, Key, Modifiers, MouseWheelUnit, TouchPhase, vec2};

use super::*;

/// The window at a width where the ribbon's built-in tabs do not all fit. (900 x 700 is the least a window may be in width.)
fn narrow() -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    h.set_size(vec2(900.0, 700.0));
    h.run();
    h
}

/// An extra plugin tab on the ribbon, as a loaded plugin declares one.
fn with_plugin(h: &mut Harness<BimApp>, name: &str) {
    h.state_mut().plugin_tabs.push(bimcraft_plugin::RibbonTab {
        name: Some(name.to_string()),
        icon: None,
        plugins: Vec::new(),
        panels: Vec::new(),
    });
    h.run();
}

/// Where the visible tab strip starts and ends on screen: inside the arrows when overflowing, else up to the ribbon's fold
/// button.
fn row_bounds(h: &Harness<BimApp>) -> (f32, f32) {
    let left = h.query_by_label("Scroll tabs left").map_or(0.0, |n| n.rect().right());
    let right = match h.query_by_label("Scroll tabs right") {
        Some(n) => n.rect().left(),
        None => h.get_by_label("Minimize the Ribbon").rect().left(),
    };
    (left, right)
}

/// Whether the tab named `label` lies wholly inside the visible tab strip.
fn tab_in_view(h: &Harness<BimApp>, label: &str) -> bool {
    let (left, right) = row_bounds(h);
    let tab = h.get_by_label(label).rect();
    tab.left() >= left - 0.5 && tab.right() <= right + 0.5
}

/// Sends a wheel event over the ribbon tab row and lets the window settle.
fn wheel(h: &mut Harness<BimApp>, delta: egui::Vec2, modifiers: Modifiers) {
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta,
        phase: TouchPhase::Move,
        modifiers,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run();
}

/// The popup item named `label` under the `•••` button, if the More tabs menu lists it.
fn menu_item(h: &Harness<BimApp>, fake: Pos2, label: &str) -> Option<Pos2> {
    let screen = h.ctx.content_rect();
    h.get_all_by_label(label)
        .map(|n| n.rect().center())
        .filter(|p| p.y > fake.y + 8.0 && screen.contains(*p))
        .min_by(|a, b| a.y.total_cmp(&b.y))
}

#[test]
fn a_narrow_windows_ribbon_tabs_reach_every_tab_with_the_arrows() {
    let mut h = narrow();
    assert!(h.query_by_label("Scroll tabs right").is_some(), "the right arrow shows when tabs overflow");
    assert!(h.query_by_label("Scroll tabs left").is_some(), "the left arrow shows when tabs overflow");
    assert!(h.get_by_label("Scroll tabs left").accesskit_node().is_disabled(), "at the start the left arrow is inactive");
    assert!(!h.get_by_label("Scroll tabs right").accesskit_node().is_disabled());
    let active = h.state().tab;
    let mut clicks = 0;
    while !h.get_by_label("Scroll tabs right").accesskit_node().is_disabled() && clicks < 40 {
        press(&mut h, "Scroll tabs right");
        clicks += 1;
    }
    assert!(clicks > 0 && h.state().ribbon_scroll > 0.0, "the row scrolled right over {clicks} clicks");
    assert!(h.get_by_label("Scroll tabs right").accesskit_node().is_disabled(), "at the end the right arrow is inactive");
    assert!(!h.get_by_label("Scroll tabs left").accesskit_node().is_disabled(), "and the left one is active");
    assert_eq!(h.state().tab, active, "scrolling with the arrows does not change the active tab");
    // The end of the row is in view: pick Manage and check its panels are drawn.
    assert!(tab_in_view(&h, "Manage"), "Manage is at the end of the row");
    press(&mut h, "Manage");
    assert_eq!(h.state().tab, Tab::Manage);
    assert!(h.query_by_label("Materials").is_some() || h.query_by_label("Settings ▾").is_some(), "Manage's panels are drawn");
    // And the left arrow scrolls back without changing the tab.
    let before = h.state().ribbon_scroll;
    press(&mut h, "Scroll tabs left");
    assert!(h.state().ribbon_scroll < before, "the left arrow scrolls back");
    assert_eq!(h.state().tab, Tab::Manage, "still on Manage");
    assert!(!h.get_by_label("Scroll tabs left").accesskit_node().is_disabled());
}

#[test]
fn the_more_tabs_menu_lists_what_does_not_fit_and_chooses_it() {
    let mut h = narrow();
    with_plugin(&mut h, "Areas");
    press(&mut h, "More tabs");
    let fake = h.get_by_role_and_label(Role::Button, "More tabs").rect().center();
    let listed = |h: &Harness<BimApp>, name: &str| menu_item(h, fake, name);
    let areas = listed(&h, "Areas").expect("the hidden plugin tab is listed");
    assert!(listed(&h, "Manage").is_some() || listed(&h, "Modify").is_some(), "a hidden built-in tab is listed too");
    click_at(&mut h, areas);
    h.run();
    assert_eq!(h.state().tab, Tab::Plugin(0), "the plugin tab chosen from the menu becomes active");
    assert!(tab_in_view(&h, "Areas"), "the chosen tab is scrolled into view");
    assert!(menu_item(&h, fake, "Areas").is_none(), "the menu closes after choosing");
}

#[test]
fn the_mouse_wheel_scrolls_an_overflowing_ribbon_row_sideways() {
    let mut h = narrow();
    let active = h.state().tab;
    let at = h.get_by_label("Architecture").rect().center();
    h.hover_at(at);
    h.run();
    // A vertical wheel down scrolls the row right; up scrolls it back left.
    wheel(&mut h, vec2(0.0, -120.0), Modifiers::NONE);
    let down = h.state().ribbon_scroll;
    assert!(down > 0.0, "wheel down scrolls right: {down}");
    assert_eq!(h.state().tab, active, "the wheel does not change the active tab");
    wheel(&mut h, vec2(0.0, 120.0), Modifiers::NONE);
    assert!(h.state().ribbon_scroll < down, "wheel up scrolls left");
    // Shift+wheel scrolls right.
    h.state_mut().ribbon_scroll = 0.0;
    h.run();
    wheel(&mut h, vec2(0.0, -120.0), Modifiers::SHIFT);
    assert!(h.state().ribbon_scroll > 0.0, "Shift+wheel scrolls horizontally: {}", h.state().ribbon_scroll);
    // A horizontal trackpad/wheel delta scrolls directly.
    h.state_mut().ribbon_scroll = 0.0;
    h.run();
    wheel(&mut h, vec2(-120.0, 0.0), Modifiers::NONE);
    assert!(h.state().ribbon_scroll > 0.0, "a horizontal delta scrolls the row: {}", h.state().ribbon_scroll);
    assert_eq!(h.state().tab, active);
    // A row that fits has no overflow controls and the wheel leaves it alone.
    let mut wide = app(BOX);
    wide.set_size(vec2(1280.0, 800.0));
    wide.run();
    assert!(wide.query_by_label("Scroll tabs right").is_none(), "no arrows when every tab fits");
    assert!(wide.query_by_label("Scroll tabs left").is_none());
    assert!(wide.query_by_label("More tabs").is_none(), "no More tabs menu when every tab fits");
    let at = wide.get_by_label("Architecture").rect().center();
    wide.hover_at(at);
    wide.run();
    wheel(&mut wide, vec2(0.0, -120.0), Modifiers::NONE);
    assert_eq!(wide.state().ribbon_scroll, 0.0, "a row that fits does not scroll");
}

#[test]
fn the_active_tab_scrolls_into_view_and_the_offset_resets_when_the_tabs_fit() {
    let mut h = narrow();
    h.state_mut().tab = Tab::PyAddins;
    h.run();
    assert!(tab_in_view(&h, "PyAddins"), "the picked last tabs are wholly in the row");
    h.state_mut().tab = Tab::Manage;
    h.run();
    assert!(tab_in_view(&h, "Manage"));
    // Narrowing keeps the active tab in view.
    h.set_size(vec2(760.0, 700.0));
    h.run();
    assert!(tab_in_view(&h, "Manage"), "still visible after narrowing");
    // Widening until the tabs fit resets the scroll and removes the overflow controls.
    h.set_size(vec2(1280.0, 800.0));
    h.run();
    assert_eq!(h.state().ribbon_scroll, 0.0, "the offset resets when the tabs fit");
    assert!(h.query_by_label("Scroll tabs right").is_none());
    assert!(h.query_by_label("Scroll tabs left").is_none());
    assert!(h.query_by_label("More tabs").is_none());
    assert!(tab_in_view(&h, "Manage"), "and the active tab stays in view");
}

#[test]
fn tab_focus_scrolls_a_hidden_tab_into_view_and_enter_or_space_activates_it() {
    let mut h = narrow();
    h.get_by_label("Architecture").focus();
    h.run();
    let mut reached = false;
    for _ in 0..40 {
        h.key_press(Key::Tab);
        h.run();
        if h.get_by_label("Manage").is_focused() {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab reaches the hidden Manage tab");
    assert!(tab_in_view(&h, "Manage"), "the focused hidden tab is scrolled into the row");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().tab, Tab::Manage, "Enter activates the focused tab");
    let mut reached = false;
    for _ in 0..12 {
        h.key_press(Key::Tab);
        h.run();
        if h.get_by_label("PyAddins").is_focused() {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab reaches PyAddins");
    assert!(tab_in_view(&h, "PyAddins"), "the next focused hidden tab is scrolled into the row");
    key(&mut h, Key::Space);
    assert_eq!(h.state().tab, Tab::PyAddins, "Space activates the focused tab");
}

#[test]
fn choosing_a_tab_out_of_view_in_the_folded_ribbon_shows_its_tools_as_a_peek() {
    let mut h = narrow();
    h.state_mut().ribbon_min = true;
    h.run();
    press(&mut h, "More tabs");
    let fake = h.get_by_role_and_label(Role::Button, "More tabs").rect().center();
    let manage = menu_item(&h, fake, "Manage").expect("Manage is hidden at the start of the folded row");
    click_at(&mut h, manage);
    h.run();
    assert_eq!(h.state().tab, Tab::Manage);
    assert!(h.state().ribbon_min && h.state().ribbon_peek, "the folded ribbon peeks at the chosen tab's tools");
    assert!(
        h.query_by_label("Materials").is_some() || h.query_by_label("Settings ▾").is_some(),
        "the chosen tab's panels are drawn under the tabs"
    );
}

/// A tab hidden by its box in Edit Tools is no tab of the row: neither there nor in the More tabs menu, and the arrows go past it.
#[test]
fn a_tab_hidden_by_its_box_is_not_in_the_more_tabs_menu() {
    let mut h = narrow();
    h.state_mut().tabs_hidden.insert("Manage".into());
    h.run();
    assert!(h.query_by_label("Manage").is_none(), "gone from the row");
    press(&mut h, "More tabs");
    let fake = h.get_by_role_and_label(Role::Button, "More tabs").rect().center();
    let below = |h: &Harness<BimApp>, name: &str| h.query_all_by_label(name).any(|n| n.rect().center().y > fake.y + 8.0);
    assert!(below(&h, "PyAddins"), "a tab only scrolled out of view is listed");
    assert!(!below(&h, "Manage"), "one hidden by its box is not");
    key(&mut h, Key::Escape);
    // In Edit Tools the row has every tab for its box, the menu still only those that are shown.
    h.state_mut().editing_tools = true;
    h.run();
    press(&mut h, "More tabs");
    assert!(below(&h, "PyAddins") && !below(&h, "Manage"));
    key(&mut h, Key::Escape);
    while !h.get_by_label("Scroll tabs right").accesskit_node().is_disabled() {
        press(&mut h, "Scroll tabs right");
    }
    press(&mut h, "Show the Manage tab");
    assert!(h.state().tabs_hidden.is_empty(), "the arrows reach the box that brings it back");
}

/// Enough tabs hidden by their boxes, and the row fits a narrow window: no arrows and no menu.
#[test]
fn a_presets_fewer_tabs_need_no_overflow_controls() {
    let mut h = narrow();
    assert!(h.query_by_label("More tabs").is_some());
    h.state_mut().pick_discipline(crate::presets::Discipline::Structural);
    h.state_mut().tabs_hidden.extend(["Insert", "Annotate", "Collaborate"].map(String::from));
    h.run();
    for gone in ["More tabs", "Scroll tabs left", "Scroll tabs right"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
}
