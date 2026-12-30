//! A schedule's contextual tab, Modify Schedule/Quantities: it comes up as a schedule opens and goes as it is left, holds only
//! what works on a schedule, and each of its buttons does its work as one undo step.

use bimcraft_core::model::Schedule;
use bimcraft_core::schedule::{Alignment, Op};

use super::schedgrid::{doors, heading, names, on_screen};
use super::*;
use crate::Tab;

const TAB: &str = "Modify Schedule/Quantities";

/// The doors' schedule in a window wide enough for the whole tab.
fn wide_doors() -> Harness<'static, BimApp> {
    let mut h = doors();
    h.set_size(vec2(1800.0, 900.0));
    h.run();
    h
}

fn plan(h: &mut Harness<BimApp>) {
    let level = ids(h, "level")[0];
    h.state_mut().open_sheet(Sheet::Plan(level));
    h.run();
}

fn schedule(h: &mut Harness<BimApp>, name: &str) {
    let id = h.state().session.model.elements.iter().find(|(_, e)| matches!(e, Element::Schedule(s) if s.name == name)).map(|(id, _)| *id);
    h.state_mut().open_sheet(Sheet::Table(id.expect("a schedule")));
    h.run();
}

/// Picks the column `label` at its heading.
fn pick_column(h: &mut Harness<BimApp>, label: &str) {
    let at = heading(h, label).left_center() + vec2(12.0, 0.0);
    click_at(h, at);
}

fn off(h: &Harness<BimApp>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Presses `label`, sees that the schedule is as `then` has it, and that one Undo puts back what it was.
fn does(h: &mut Harness<BimApp>, label: &str, then: impl Fn(&Schedule) -> bool) {
    let was = on_screen(h);
    press(h, label);
    let now = on_screen(h);
    assert!(then(&now), "{label}: {} {now:?}", h.state().status.text);
    h.state_mut().session.execute("undo", &json!({})).unwrap();
    h.run();
    assert!(on_screen(h) == was, "{label}: one step back");
    h.state_mut().session.execute("redo", &json!({})).unwrap();
    h.run();
    assert!(on_screen(h) == now, "{label}: and forth");
}

#[test]
fn a_schedule_brings_its_tab_up_and_leaving_it_goes_back() {
    let mut h = wide_doors();
    plan(&mut h);
    press(&mut h, "View");
    assert!(h.query_by_label(TAB).is_none());
    schedule(&mut h, "Doors");
    assert!(h.query_by_label(TAB).is_some() && h.state().tab == Tab::Context);
    // A row picked is still the schedule's tab, not Modify | Doors.
    let at = h.get_by_label("D-2").rect().center();
    click_at(&mut h, at);
    assert_eq!(h.state().selection.len(), 1);
    assert!(h.query_by_label(TAB).is_some() && h.query_by_label("Modify | Doors").is_none());
    // The door stays picked in the plan, whose own tab waits to be asked for.
    plan(&mut h);
    assert!(h.query_by_label(TAB).is_none());
    assert_eq!(h.state().tab, Tab::View);
}

#[test]
fn another_tab_picked_over_a_schedule_stays_till_a_schedule_is_opened_again() {
    let mut h = wide_doors();
    h.state_mut().run("schedule", json!({"name": "Walls", "category": "wall", "fields": ["Type"]}));
    press(&mut h, "Insert");
    assert_eq!(h.state().tab, Tab::Insert);
    let at = h.get_by_label("D-2").rect().center();
    click_at(&mut h, at);
    h.run_steps(5);
    assert_eq!(h.state().tab, Tab::Insert, "picking rows leaves it");
    assert!(h.query_by_label(TAB).is_some(), "and the schedule's is there to go back to");
    // A tool taken and let go comes back to the same tab too.
    h.state_mut().set_tool(Tool::Wall(Vec::new()));
    h.run();
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    assert_eq!(h.state().tab, Tab::Insert);
    schedule(&mut h, "Walls");
    assert_eq!(h.state().tab, Tab::Context, "another schedule opened");
    plan(&mut h);
    assert_eq!(h.state().tab, Tab::Insert);
}

#[test]
fn the_tab_has_no_tool_of_a_drawing_and_waits_for_a_column_or_a_row() {
    let mut h = wide_doors();
    for label in ["Align", "Offset", "Move", "Rotate", "Trim/Extend to Corner", "Split Element", "Create Group", "Paste", "Delete", "Pin"] {
        assert!(h.query_by_label(label).is_none(), "{label}");
    }
    let columns = ["Remove Column", "Rename Heading", "Move Column Left", "Column Width", "Hide Columns", "Sort Ascending", "Align Left"];
    let rows = ["Filter by This Value", "Delete Rows"];
    for label in columns.iter().chain(&rows) {
        assert!(off(&h, label), "{label} has nothing to act on yet");
    }
    for label in ["Schedule Fields", "Calculated Value", "Insert Column", "Schedule Appearance", "Spreadsheet", "Check", "Compare"] {
        assert!(!off(&h, label), "{label}");
    }
    assert!(h.query_by_label("Rooms").is_none(), "of a room schedule alone");
    pick_column(&mut h, "Type");
    for label in columns {
        assert!(!off(&h, label), "{label}");
    }
    let at = h.get_by_label("D-2").rect().center();
    click_at(&mut h, at);
    for label in rows {
        assert!(!off(&h, label), "{label}");
    }
}

#[test]
fn columns_are_put_in_moved_hidden_and_taken_out() {
    let mut h = wide_doors();
    pick_column(&mut h, "Type");
    press(&mut h, "Insert Column");
    does(&mut h, "Level", |s| s.fields[2].name == "Level" && s.fields.len() == 5);
    pick_column(&mut h, "Type");
    does(&mut h, "Move Column Right", |s| s.fields[1].name == "Level" && s.fields[2].name == "Type");
    // The pick goes with the column.
    does(&mut h, "Move Column Left", |s| s.fields[1].name == "Type");
    does(&mut h, "Move Column Left", |s| s.fields[0].name == "Type");
    assert!(off(&h, "Move Column Left"), "it is the first");
    pick_column(&mut h, "Level");
    does(&mut h, "Remove Column", |s| s.fields.iter().all(|f| f.name != "Level"));
    assert_eq!(names(&h), ["Type", "Mark", "Width", "Height"]);
    pick_column(&mut h, "Type");
    does(&mut h, "Hide Columns", |s| s.fields[0].hidden);
    assert!(off(&h, "Hide Columns"), "the column picked is gone, and none slides in under the button");
    press(&mut h, "Show Hidden Columns");
    pick_column(&mut h, "Type");
    does(&mut h, "Hide Columns", |s| !s.fields[0].hidden);
    does(&mut h, "Hide Columns", |s| s.fields[0].hidden);
    does(&mut h, "Unhide All Columns", |s| s.fields.iter().all(|f| !f.hidden));
    assert!(off(&h, "Unhide All Columns"));
}

#[test]
fn a_columns_width_is_typed_fitted_and_its_place_held() {
    let mut h = wide_doors();
    pick_column(&mut h, "Type");
    press(&mut h, "Column Width");
    h.get_by_role_and_label(Role::TextInput, "Width on paper, mm:").focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Width on paper, mm:").type_text("42.5");
    h.run();
    does(&mut h, "OK", |s| s.fields[1].width_mm == Some(42.5));
    // Nothing typed fits it to its cells.
    press(&mut h, "Column Width");
    let typed = h.get_by_role_and_label(Role::TextInput, "Width on paper, mm:");
    assert_eq!(typed.value().as_deref(), Some("42.5"));
    typed.focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run();
    does(&mut h, "OK", |s| s.fields[1].width_mm.is_none());
    press(&mut h, "Freeze Columns");
    assert_eq!(h.state_mut().schedule_view().frozen, 2);
    press(&mut h, "Freeze Columns");
    assert_eq!(h.state_mut().schedule_view().frozen, 0, "and let go");
    press(&mut h, "Rename Heading");
    assert!(h.state().schedule_writes(), "the heading is written where it stands");
}

#[test]
fn rows_are_sorted_filtered_and_itemized() {
    let mut h = wide_doors();
    pick_column(&mut h, "Mark");
    does(&mut h, "Sort Descending", |s| s.sort[0].descending);
    does(&mut h, "Sort Ascending", |s| !s.sort[0].descending);
    let at = h.get_by_label("D-2").rect().center();
    click_at(&mut h, at);
    does(&mut h, "Leave Out This Value", |s| s.filters.len() == 1 && s.filters[0].op == Op::NotEquals);
    assert!(h.query_by_label("D-2").is_none());
    does(&mut h, "Clear Filters", |s| s.filters.is_empty());
    let at = h.get_by_label("D-2").rect().center();
    click_at(&mut h, at);
    does(&mut h, "Filter by This Value", |s| s.filters.len() == 1 && s.filters[0].op == Op::Equals);
    does(&mut h, "Clear Filters", |s| s.filters.is_empty());
    let was = on_screen(&h).grouped;
    does(&mut h, "Itemize Every Instance", |s| s.grouped != was);
    pick_column(&mut h, "Width");
    does(&mut h, "Calculate Total", |s| s.fields[2].total);
}

#[test]
fn deleting_rows_names_the_elements_and_asks_first() {
    let mut h = wide_doors();
    let all = ids(&h, "door");
    let (d2, d3) = (h.get_by_label("D-2").rect().center(), h.get_by_label("D-3").rect().center());
    click_at(&mut h, d2);
    h.hover_at(d3);
    h.run();
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.run();
    press(&mut h, "Delete Rows");
    assert_eq!(ids(&h, "door").len(), 8, "asked first");
    for id in &all[1..3] {
        assert!(h.query_by_label_contains(&id.to_string()).is_some(), "{id} is named");
    }
    press(&mut h, "Cancel");
    assert_eq!(ids(&h, "door").len(), 8);
    press(&mut h, "Delete Rows");
    press(&mut h, "Delete Elements");
    assert_eq!(ids(&h, "door").len(), 6);
    h.state_mut().session.execute("undo", &json!({})).unwrap();
    h.run();
    assert_eq!(ids(&h, "door"), all, "in one step");
}

#[test]
fn a_row_of_a_part_of_an_element_is_not_deleted_with_it() {
    // A curtain panel's row names the wall it is in.
    let mut h = app(r#"wall {"points": [[0, 0], [6000, 0]], "type": "Curtain Wall"}"#);
    h.set_size(vec2(1800.0, 900.0));
    h.state_mut().run("schedule", json!({"name": "Panels", "category": "curtainpanel", "fields": ["Type", "Width"]}));
    schedule(&mut h, "Panels");
    assert!(!h.state().schedule_rows.is_empty(), "{}", h.state().status.text);
    pick_column(&mut h, "Width");
    assert!(off(&h, "Delete Rows"));
}

#[test]
fn headings_are_put_under_one_and_let_go() {
    let mut h = wide_doors();
    pick_column(&mut h, "Width");
    let height = heading(&h, "Height").left_center() + vec2(12.0, 0.0);
    h.hover_at(height);
    h.run();
    for pressed in [true, false] {
        let click = Event::PointerButton { pos: height, button: PointerButton::Primary, pressed, modifiers: Modifiers::SHIFT };
        h.event_modifiers(click, Modifiers::SHIFT);
    }
    h.run();
    assert_eq!(h.state_mut().schedule_view().range().unwrap()[1], (2, 3), "Shift takes the columns between");
    assert!(off(&h, "Ungroup Headings"));
    press(&mut h, "Group Headings");
    h.event(Event::Text("Size".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let over = |s: &Schedule| s.fields.iter().map(|f| f.over.clone()).collect::<Vec<_>>();
    assert_eq!(over(&on_screen(&h)), [None, None, Some("Size".into()), Some("Size".into())]);
    pick_column(&mut h, "Width");
    does(&mut h, "Ungroup Headings", |s| over(s).iter().all(Option::is_none));
}

#[test]
fn rows_are_numbered_and_not() {
    let mut h = wide_doors();
    does(&mut h, "Row Numbers", |s| s.fields[0].name == "Row Number" && s.fields.len() == 5);
    does(&mut h, "Row Numbers", |s| s.fields[0].name != "Row Number" && s.fields.len() == 4);
}

#[test]
fn rows_columns_and_cells_are_styled_from_the_tab() {
    let mut h = wide_doors();
    assert!(off(&h, "Row Style") && off(&h, "Column Style") && off(&h, "Cell Style") && off(&h, "Clear Styles"));
    pick_column(&mut h, "Width");
    press(&mut h, "Column Style");
    does(&mut h, "Bold", |s| {
        s.overrides.len() == 1
            && s.overrides[0].bold == Some(true)
            && s.overrides[0].field.as_deref() == Some("Width")
            && s.overrides[0].element.is_none()
    });
    h.state_mut().schedule_view().at = Some((1, 0));
    h.state_mut().schedule_view().to = (2, 1);
    h.run();
    press(&mut h, "Row Style");
    does(&mut h, "Bold", |s| s.overrides.iter().filter(|o| o.element.is_some() && o.field.is_none()).count() == 2);
    press(&mut h, "Cell Style");
    does(&mut h, "Bold", |s| s.overrides.iter().filter(|o| o.element.is_some() && o.field.is_some()).count() == 4);
    does(&mut h, "Clear Styles", |s| s.overrides.is_empty());
}

#[test]
fn headings_go_to_the_side_from_the_tab() {
    let mut h = wide_doors();
    press(&mut h, "Headings at");
    does(&mut h, "Right", |s| s.layout.headings == bimcraft_core::schedule::layout::Side::Right);
}

#[test]
fn a_columns_look_is_set_and_put_back() {
    let mut h = wide_doors();
    pick_column(&mut h, "Width");
    does(&mut h, "Align Center", |s| s.fields[2].alignment == Some(Alignment::Center));
    does(&mut h, "Align Right", |s| s.fields[2].alignment == Some(Alignment::Right));
    let text = h.state().session.model.text_types.keys().next().cloned().unwrap();
    press(&mut h, "Column Text Type");
    does(&mut h, &text, |s| s.fields[2].cell_text_type.as_deref() == Some(&text));
    press(&mut h, "Column Borders");
    does(&mut h, "Thin Lines", |s| s.fields[2].cell_border_line_style.is_some() && s.fields[2].heading_border_line_style.is_some());
    does(&mut h, "Reset Columns", |s| s.fields[2] == bimcraft_core::schedule::Field { name: "Width".into(), ..Default::default() });
    press(&mut h, "As on Sheet");
    assert!(h.state_mut().schedule_view().dressed);
}

#[test]
fn the_dialogs_open_where_the_button_says() {
    let mut h = wide_doors();
    pick_column(&mut h, "Width");
    for (label, there) in [
        ("Schedule Fields", "Calculated Value…"),
        ("Schedule Filter", "Add Filter"),
        ("Schedule Sorting", "Itemize every instance"),
        ("Schedule Formatting", "Reset field"),
        ("Format Units", "Copy formatting to all fields"),
        ("Conditional Formatting", "Conditional formats for Width"),
        ("Schedule Appearance", "Styles"),
        ("Calculated Value", "Formula"),
    ] {
        press(&mut h, label);
        assert!(h.state().schedule_dialog.is_some(), "{label}");
        assert!(h.query_all_by_label(there).next().is_some(), "{label} shows {there}");
        h.state_mut().schedule_dialog = None;
        h.run();
    }
}

#[test]
fn the_rows_elements_are_shown_in_the_model() {
    let mut h = wide_doors();
    assert!(off(&h, "Highlight in Model"));
    let at = h.get_by_label("D-2").rect().center();
    click_at(&mut h, at);
    press(&mut h, "Selected Only");
    assert_eq!(h.state().schedule_rows.len(), 1);
    press(&mut h, "Highlight in Model");
    assert!(matches!(h.state().sheet, Sheet::Plan(_)) && h.state().selection.len() == 1);
    assert!(h.query_by_label(TAB).is_none());
}

#[test]
fn a_takeoff_and_a_graphic_schedule_show_only_what_works_on_them() {
    let mut h = wide_doors();
    h.state_mut().run("takeoff", json!({"name": "Materials"}));
    schedule(&mut h, "Materials");
    assert!(h.query_by_label(TAB).is_some(), "{}", h.state().status.text);
    for label in ["As on Sheet", "Spreadsheet", "Compare", "Selected Only"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    for label in ["Schedule Fields", "Hide Columns", "Sort Ascending", "Group Headings", "Check", "Delete Rows"] {
        assert!(h.query_by_label(label).is_none(), "{label}");
    }
    let made = h.state_mut().run("graphic_schedule", json!({"name": "Fronts", "category": "door"}));
    assert!(made.is_some(), "{}", h.state().status.text);
    schedule(&mut h, "Fronts");
    assert!(h.query_by_label("Spreadsheet").is_none() && h.query_by_label("Columns ▾").is_none());
    press(&mut h, "Edit Graphic Schedule");
    assert!(h.state().table_edit.is_some());
}

#[test]
fn a_column_schedule_keeps_the_tab_in_front_and_has_no_drawing_tools() {
    let mut h = app(r#"structural_column {"at": [0, 0], "level": "Level 1", "height": 3000}"#);
    h.set_size(vec2(1800.0, 900.0));
    h.run();
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Graphical Column Schedule");
    assert_eq!(h.state().tab, Tab::View, "it has its own bar, and a tab of two buttons is no better");
    press(&mut h, "Modify");
    assert!(h.query_by_label("Properties ▾").is_some());
    for label in ["Align", "Move", "Create Group", "Schedule Fields"] {
        assert!(h.query_by_label(label).is_none(), "{label}");
    }
}

#[test]
fn a_modify_tab_taken_out_stays_out_over_a_schedule_and_a_panel_of_its_tab_is_hidden_alone() {
    let mut h = wide_doors();
    h.state_mut().tabs_hidden.insert("Modify".into());
    h.run();
    assert_eq!(h.query_all_by_label("Modify").count(), 1, "the tool alone, no tab");
    assert!(h.query_by_label(TAB).is_some());
    h.state_mut().panels_hidden.insert("tab:Modify Schedule/Rows".into());
    h.run();
    assert!(h.query_by_label("Delete Rows").is_none() && h.query_by_label("Hide Columns").is_some());
}

#[test]
fn every_panel_is_in_reach_in_a_narrow_window() {
    let mut h = doors();
    for width in [1280.0, 1024.0] {
        h.set_size(vec2(width, 800.0));
        h.run_steps(4);
        for panel in ["Fields", "Columns", "Rows", "Headings", "Appearance", "Data"] {
            let r = h.query_by_label(&format!("{panel} ▾")).or_else(|| h.query_by_label(panel)).map(|n| n.rect());
            let r = r.unwrap_or_else(|| panic!("{panel} at {width}"));
            assert!(r.right() <= width, "{panel} ends at {} of {width}", r.right());
        }
        // It is no taller than another tab: the view would jump as it comes up.
        let top = h.state().view_rect.top();
        h.state_mut().tab = Tab::View;
        h.run_steps(4);
        assert_eq!(h.state().view_rect.top(), top, "the ribbon's height at {width}");
        h.state_mut().tab = Tab::Context;
        h.run_steps(4);
        if width == 1280.0 {
            for last in ["Freeze Columns", "Delete Rows", "Reset Columns", "Selected Only", "Compare"] {
                assert!(h.query_by_label(last).is_some(), "{last}: every tool is in sight at 1280");
            }
        }
    }
}

/// Screenshots of the tab in the three looks and in a narrow window, to be looked at:
/// `SHOTS=<folder> cargo test … schedule_tab_shots -- --ignored`.
#[test]
#[ignore]
fn schedule_tab_shots() {
    let folder = std::env::var("SHOTS").expect("SHOTS names a folder");
    for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = doors();
        if dark {
            h.ctx.set_theme(egui::Theme::Dark);
        }
        h.state_mut().light_canvas = light_canvas;
        for width in [1600.0, 1280.0, 1024.0] {
            h.set_size(vec2(width, 760.0));
            h.run_steps(4);
            pick_column(&mut h, "Width");
            h.run_steps(3);
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("schedtab-{look}-{width}.png"))).unwrap();
        }
    }
}
