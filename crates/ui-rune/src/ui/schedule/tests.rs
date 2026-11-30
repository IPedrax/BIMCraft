//! A schedule opened in the window, driven headless: the grid's rows, the row a click picks, and the row lit while it is selected.

use rune::{Env, PhysicalInput, Mods, Runtime};

use crate::app::App;
use crate::ui::view;
use crate::views::ViewKind;

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt.update(|s, _| {
        s.open_view(ViewKind::Schedule("room"));
    });
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn tap(rt: &mut Runtime<App>, at: (f32, f32)) {
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..2 {
        rt.frame(0.0);
    }
}

/// The middle of row `i` of the grid: its element is keyed by its index, and so are its cells, so it is found by its role.
fn row(rt: &Runtime<App>, i: usize) -> (f32, f32) {
    let e = rt.elements().into_iter().find(|e| e.role == "row" && e.key.as_deref() == Some(i.to_string().as_str())).expect("the row");
    (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
}

#[test]
fn a_schedule_is_a_grid_with_a_row_for_each_of_its_rows() {
    let rt = window();
    assert!(rt.find("schedule").is_some() && rt.find("plan").is_none() && rt.find("view-pending").is_none());
    let rows = rt.elements().into_iter().filter(|e| e.role == "row").count();
    assert!(rows >= 4, "the four rooms are rows: {rows}");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Living")), "a room's name is a cell");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Room Schedule")), "the schedule's name heads the page");
}

#[test]
fn a_click_on_a_row_selects_what_it_lists_and_the_plan_has_it_selected_too() {
    let mut rt = window();
    let first = row(&rt, 0);
    tap(&mut rt, first);
    assert!(!rt.state.selection.is_empty() && rt.state.row_lit(0), "the row's rooms are selected: {:?}", rt.state.selection);
    let ids = rt.state.grid.shown.ids[0].clone();
    assert_eq!(rt.state.selection, ids);

    let second = row(&rt, 1);
    rt.physical_input(PhysicalInput::Modifiers(Mods { cmd: true, ..Mods::default() }));
    tap(&mut rt, second);
    assert!(rt.state.row_lit(0) && rt.state.row_lit(1), "Ctrl adds the next row's");
}

#[test]
fn a_right_click_on_a_row_opens_the_menu_of_the_selection_without_the_zooms() {
    let mut rt = window();
    let first = row(&rt, 0);
    tap(&mut rt, first);
    assert!(rt.state.tooling.menu.is_none());
    rt.secondary_down(first.0, first.1);
    rt.secondary_up(first.0, first.1);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    assert!(rt.state.tooling.menu.is_some(), "the menu opens at the row");
    let actions: Vec<crate::context::Action> = rt.state.menu_items().iter().flatten().map(|i| i.action).collect();
    assert!(actions.contains(&crate::context::Action::Delete), "what the selection can do: {actions:?}");
    assert!(!actions.contains(&crate::context::Action::ZoomIn), "a schedule has nothing to zoom");
}

#[test]
fn a_header_sorts_the_rows_and_a_click_on_a_row_still_picks_what_that_row_lists() {
    let mut rt = window();
    rt.update(|s, _| s.sort_grid("0", rune_kit::SortDir::Descending));
    for _ in 0..3 {
        rt.frame(0.0);
    }
    let shown = &rt.state.grid.shown;
    let names: Vec<String> = shown.rows.iter().map(|r| r[0].to_lowercase()).collect();
    assert!(names.windows(2).all(|w| w[0] >= w[1]), "{names:?}");
    // A row is keyed by where the core listed it: the one at the top of the sorted grid is found by its own key.
    let top_key = shown.origin[0];
    let top_ids = shown.ids[0].clone();
    let at = {
        let e = rt.elements().into_iter().find(|e| e.role == "row" && e.key.as_deref() == Some(top_key.to_string().as_str())).expect("the row");
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    };
    tap(&mut rt, at);
    assert_eq!(rt.state.selection, top_ids, "the click picks the elements the row lists after the sort");
}
