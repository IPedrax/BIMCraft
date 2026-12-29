//! The Project Browser driven as a person drives it, headless: its tabs, the search, Ctrl and Shift on a row, the right click.

use rune::{Env, Key, KeyEvent, Mods, PhysicalInput, Runtime, TextEdit};

use crate::app::App;
use crate::ui::view;
use crate::views::{Pick, Tab, ViewKind};

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let at = rt.find(key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.3);
    }
}

#[test]
fn a_tab_keeps_the_browser_to_one_kind_and_shows_its_rows_without_the_groups_name() {
    let mut rt = window();
    let sheet = rt.state.views.groups.iter().find(|g| g.label == "Sheets (all)").map(|g| g.entries[0].key.clone()).expect("a sheet");
    assert!(rt.find("group-Floor Plans").is_some() && rt.find(&sheet).is_some(), "All lists everything");
    tap(&mut rt, "tab-sheets");
    assert_eq!(rt.state.views.tab, Tab::Sheets);
    assert!(rt.find(&sheet).is_some(), "the sheets' rows");
    assert!(rt.find("group-Sheets (all)").is_none() && rt.find("group-Floor Plans").is_none(), "no group's name: it is all there is");
    tap(&mut rt, "tab-families");
    let families = rt.state.views.groups.iter().find(|g| g.label == "Families").map(|g| g.entries[0].key.clone()).expect("a type");
    // The Families group starts folded, and the tab now lists the framing groups beside it: open it.
    rt.update(|s, _| {
        if s.views.folded.contains("Families") {
            s.views.toggle("Families");
        }
    });
    for _ in 0..3 {
        rt.frame(0.3);
    }
    assert!(rt.find(&families).is_some(), "the families, once opened in their tab");
    tap(&mut rt, "tab-all");
    assert!(rt.find("group-Families").is_some() && rt.find(&families).is_some(), "opened under All too");
    rt.update(|s, _| {
        if !s.views.folded.contains("Families") {
            s.views.toggle("Families");
        }
    });
    rt.frame(0.3);
    assert!(rt.find(&families).is_none(), "folded");
    rt.update(|s, _| s.views.toggle("Families"));
    rt.frame(0.3);
    assert!(rt.find(&families).is_some(), "opened");
}

#[test]
fn what_is_typed_in_the_search_keeps_the_list_to_what_it_finds_and_opens_the_groups() {
    let mut rt = window();
    let level = rt.state.levels[0].0;
    let name = rt.state.levels[0].1.to_lowercase();
    rt.update(|s, _| s.views_find = TextEdit::new(format!("ceiling {name}")));
    for _ in 0..3 {
        rt.frame(0.3);
    }
    assert!(rt.find(&format!("ceiling-{level}")).is_some(), "the ceiling plan of the level");
    assert!(rt.find(&format!("level-{level}")).is_none() && rt.find("group-Floor Plans").is_none(), "the floor plans do not match");
    assert!(rt.find("browser-find").is_some());
    rt.update(|s, _| s.views_find = TextEdit::new("fam* wall"));
    for _ in 0..3 {
        rt.frame(0.3);
    }
    assert!(rt.find("group-Families").is_some(), "a search opens the group it finds something in, folded or not");
    let wall = rt.state.views.rows("fam* wall").into_iter().flat_map(|(_, e)| e).map(|e| e.key.clone()).next().expect("a wall type");
    assert!(rt.find(&wall).is_some());
}

#[test]
fn ctrl_on_a_row_picks_views_together_and_opens_none_and_a_right_click_opens_the_menu() {
    let mut rt = window();
    let shown = rt.state.view;
    let (a, b) = (rt.state.levels[0].0, rt.state.levels[1].0);
    rt.physical_input(PhysicalInput::Modifiers(Mods { cmd: true, ..Mods::default() }));
    tap(&mut rt, &format!("level-{b}"));
    assert_eq!(rt.state.view, shown, "Ctrl opens nothing");
    assert_eq!(rt.state.views.picked, [ViewKind::Plan(a), ViewKind::Plan(b)], "the view on screen counts, then the one pressed");
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));

    let at = rt.find(&format!("level-{b}")).expect("its row");
    assert!(rt.find("browser-menu-menu").is_none(), "closed, nothing is built");
    rt.secondary_down(at.0, at.1);
    rt.secondary_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.3);
    }
    assert!(rt.state.views.menu.as_ref().is_some_and(|(_, _, t)| matches!(t, crate::views::Target::View(ViewKind::Plan(id)) if *id == b)));
    assert!(rt.find("browser-menu-menu").is_some(), "the menu is on screen");
    // A level's plan: Duplicate, with Detailing, as Dependent, a separator, Create Print Set, a separator, Expand All, Collapse All.
    let duplicate = rt.find("browser-menu-item0").expect("Duplicate");
    rt.pointer_down(duplicate.0, duplicate.1);
    rt.pointer_up(duplicate.0, duplicate.1);
    for _ in 0..3 {
        rt.frame(0.3);
    }
    assert!(rt.state.views.menu.is_none() && rt.find("browser-menu-menu").is_none(), "the item closed the menu");
    let ViewKind::Plan(copy) = rt.state.view else { panic!("the copy opened: {:?}", rt.state.view) };
    assert!(copy != a && copy != b, "a new plan view of the level, opened");
}

fn key_window() -> Runtime<App> {
    let mut rt = window();
    rt.on_key = Some(crate::ui::on_key);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    for _ in 0..3 {
        rt.frame(0.3);
    }
}

fn sheet_rows(rt: &Runtime<App>) -> Vec<(ViewKind, String)> {
    rt.state
        .views
        .groups
        .iter()
        .find(|g| g.label == "Sheets (all)")
        .map(|g| g.entries.iter().map(|e| (e.kind, e.key.clone())).collect())
        .unwrap_or_default()
}

#[test]
fn arrows_move_the_cursor_over_visible_rows_and_enter_opens_the_cursor_row() {
    let mut rt = key_window();
    let sheets = sheet_rows(&rt);
    assert!(sheets.len() >= 3, "the sample has several sheets");
    tap(&mut rt, "tab-sheets");
    tap(&mut rt, &sheets[0].1);
    assert_eq!(rt.state.view, sheets[0].0);
    assert!(rt.state.browser_focused());
    assert_eq!(rt.state.views.cursor.as_deref(), Some(sheets[0].1.as_str()), "the clicked row is the cursor");
    press(&mut rt, Key::Down);
    assert_eq!(rt.state.views.cursor.as_deref(), Some(sheets[1].1.as_str()));
    assert_eq!(rt.state.view, sheets[0].0, "moving the cursor opens nothing");
    assert_eq!(rt.state.views.picked, vec![sheets[1].0]);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.view, sheets[1].0, "Enter opens the row under the cursor");
    press(&mut rt, Key::End);
    assert_eq!(rt.state.views.cursor.as_deref(), Some(sheets[2].1.as_str()));
    press(&mut rt, Key::Home);
    assert_eq!(rt.state.views.cursor.as_deref(), Some(sheets[0].1.as_str()));
}

#[test]
fn enter_in_the_search_field_is_not_the_browsers() {
    let mut rt = key_window();
    let sheets = sheet_rows(&rt);
    tap(&mut rt, "tab-sheets");
    tap(&mut rt, &sheets[0].1);
    press(&mut rt, Key::Down);
    assert_eq!(rt.state.views.cursor.as_deref(), Some(sheets[1].1.as_str()));
    tap(&mut rt, "browser-find");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.view, sheets[0].0, "the search field's Enter does not open the cursor row");
}

#[test]
fn a_manual_tool_keeps_enter_instead_of_the_browser() {
    let mut rt = key_window();
    let sheets = sheet_rows(&rt);
    tap(&mut rt, "tab-sheets");
    tap(&mut rt, &sheets[0].1);
    press(&mut rt, Key::Down);
    assert_eq!(rt.state.views.cursor.as_deref(), Some(sheets[1].1.as_str()));
    rt.update(|s, _| s.set_tool("wall"));
    for _ in 0..3 {
        rt.frame(0.3);
    }
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.view, sheets[0].0, "the tool's Enter does not open the browser row");
    assert_eq!(rt.state.tool, Some("wall"));
}

fn sheet_entry(rt: &Runtime<App>, sheet: u64) -> crate::views::Entry {
    let kind = ViewKind::Sheet(sheet);
    rt.state.views.groups.iter().flat_map(|g| &g.entries).find(|e| e.kind == kind).cloned().expect("the sheet's row")
}

#[test]
fn a_sheet_row_expands_with_its_marker_and_nested_rows_open_views_kept_open_for_search() {
    let mut rt = window();
    rt.update(|s, _| s.set_browser_tab(Tab::Sheets));
    for _ in 0..3 {
        rt.frame(0.3);
    }
    let sheet = rt
        .state
        .session
        .model
        .sheets()
        .into_iter()
        .find(|id| rt.state.session.model.sheet(*id).is_some_and(|s| s.number == "A101"))
        .expect("A101");
    let kind = ViewKind::Sheet(sheet);
    let entry = sheet_entry(&rt, sheet);
    let toggle = format!("{}-toggle", entry.key);
    let plan = entry.children.iter().find(|c| matches!(c.kind, ViewKind::Plan(_))).cloned().expect("a plan on the sheet");
    let other = entry.children.iter().find(|c| c.pick == Pick::Open && c.kind != plan.kind).cloned().expect("another view on the sheet");
    assert!(rt.find(&plan.key).is_none(), "a sheet starts collapsed");
    let at = rt.find(&toggle).expect("the sheet's marker");
    assert!(rt.contains(&toggle, at.0, at.1), "the marker is on screen: {at:?}");

    let before = rt.state.view;
    tap(&mut rt, &toggle);
    assert_eq!(rt.state.view, before, "the marker opens no view");
    assert!(rt.state.views.sheet_expanded(kind));
    assert!(rt.find(&plan.key).is_some() && rt.find(&other.key).is_some(), "the nested rows are shown");

    tap(&mut rt, &other.key);
    assert_eq!(rt.state.view, other.kind, "a nested row opens its view");
    assert!(rt.state.views.sheet_expanded(kind) && rt.find(&plan.key).is_some(), "the sheet stays as it was");

    tap(&mut rt, &toggle);
    assert!(!rt.state.views.sheet_expanded(kind));
    assert!(rt.find(&plan.key).is_none(), "folded again");

    rt.update(|s, _| s.views_find = TextEdit::new("room schedule"));
    for _ in 0..3 {
        rt.frame(0.3);
    }
    assert!(rt.state.views_find_text() == "room schedule");
    assert!(rt.find(&format!("sheet-{sheet}-toggle")).is_some());
    assert!(rt.find(&other.key).is_some(), "a search shows the sheet open on its found nested row");
    assert!(!rt.state.views.sheet_expanded(kind), "the search does not change the saved state");
}
