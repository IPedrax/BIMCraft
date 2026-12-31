//! The schedule's grid: what is laid out, its columns moved, resized, sorted, hidden and renamed at their headings, its cells
//! picked in ranges, found and added up. Every change goes through the `schedule` command, as one undo step.

use super::*;

/// A box with eight doors marked D-1 to D-8 in it, and a schedule of them.
pub(super) fn doors() -> Harness<'static, BimApp> {
    let mut script = BOX.to_string();
    for i in 0..8 {
        script += &format!("\ndoor {{\"at\": [{}, {}]}}", 1000 + (i % 4) * 1900, if i < 4 { 0 } else { 6000 });
    }
    let mut h = app(&script);
    for (i, id) in ids(&h, "door").into_iter().enumerate() {
        h.state_mut().session.execute("modify", &json!({"id": id, "mark": format!("D-{}", i + 1)})).unwrap();
    }
    h.state_mut()
        .session
        .execute("schedule", &json!({"name": "Doors", "category": "door", "fields": ["Mark", "Type", "Width", "Height"], "sort": ["Mark"]}))
        .unwrap();
    h.run();
    browse(&mut h, "Doors");
    h
}

/// The schedule on screen, as the model has it.
pub(super) fn on_screen(h: &Harness<BimApp>) -> bimcraft_core::model::Schedule {
    h.state().shown_schedule().expect("a schedule on screen").1
}

pub(super) fn names(h: &Harness<BimApp>) -> Vec<String> {
    on_screen(h).fields.iter().map(|f| f.name.clone()).collect()
}

/// The heading `label` in the schedule: Properties and the browser may say the same.
pub(super) fn heading(h: &Harness<BimApp>, label: &str) -> egui::Rect {
    let view = h.state().view_rect;
    h.get_all_by_label(label).map(|n| n.rect()).find(|r| view.contains(r.center())).unwrap_or_else(|| panic!("no heading {label}"))
}

fn drag(h: &mut Harness<BimApp>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run();
    let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.event(press(from, true));
    h.run_steps(1);
    for i in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
        h.run_steps(1);
    }
    h.event(press(to, false));
    h.run();
}

/// Opens the menu of column `label` and picks `item`.
fn column(h: &mut Harness<BimApp>, label: &str, item: &str) {
    let at = h.get_by_label(&format!("Column: {label}")).rect().center();
    click_at(h, at);
    choose_item(h, item);
}

#[test]
fn the_grid_lays_out_only_the_rows_in_sight() {
    let mut script = BOX.to_string();
    for i in 0..400 {
        script += &format!("\nlevel {{\"name\": \"Storey {i}\", \"elevation\": {}}}", 4000 + i * 3000);
    }
    let mut h = app(&script);
    browse(&mut h, "Level Schedule");
    let laid = h.state().schedule_rows.len();
    assert!((5..80).contains(&laid), "{laid} rows of 400 are laid out");
    // The last comes into sight with the keys, and its element is picked.
    let first = h.state().schedule_rows[0].1.center();
    click_at(&mut h, first);
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.run();
    let last = ids(&h, "level").len() - 1;
    assert_eq!(h.state_mut().schedule_view().range().map(|[r, _]| r), Some((last, last)));
    assert_eq!(h.state().selection.len(), 1);
    let view = h.state().view_rect;
    assert!(h.get_all_by_label("Storey 399").any(|n| view.contains(n.rect().center())), "the last row is drawn");
}

#[test]
fn a_heading_dragged_moves_its_column_as_one_undo_step() {
    let mut h = doors();
    let (width, mark) = (heading(&h, "Width"), heading(&h, "Mark"));
    drag(&mut h, width.center(), pos2(mark.left() + 3.0, mark.center().y));
    assert_eq!(names(&h), ["Width", "Mark", "Type", "Height"]);
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(names(&h), ["Mark", "Type", "Width", "Height"]);
}

#[test]
fn a_columns_right_edge_dragged_gives_it_a_width_on_paper_and_a_double_click_fits_it() {
    let mut h = doors();
    let edge = h.get_by_label("Width of Type").rect().center();
    drag(&mut h, edge, edge + vec2(60.0, 0.0));
    let wide = on_screen(&h).fields[1].width_mm.expect("a width of its own");
    let was = heading(&h, "Type").width();
    assert!((f64::from(was) / 5.0 - wide).abs() < 1.0, "{wide} mm shows {was} wide");
    let edge = h.get_by_label("Width of Type").rect().center();
    double_click_at(&mut h, edge);
    h.run();
    assert_eq!(on_screen(&h).fields[1].width_mm, None, "fitted to its cells again");
}

#[test]
fn a_columns_menu_sorts_totals_hides_and_inserts() {
    let mut h = doors();
    column(&mut h, "Mark", "Sort Descending");
    assert!(on_screen(&h).sort[0].descending);
    let top = h.state().schedule_rows[0].2.clone();
    let Some(Element::Door(d)) = h.state().session.model.elements.get(top[0]) else { panic!("a door") };
    assert_eq!(d.mark, "D-8");
    column(&mut h, "Width", "Calculate Total");
    assert!(on_screen(&h).fields[2].total);
    column(&mut h, "Type", "Hide Column");
    assert!(on_screen(&h).fields[1].hidden);
    assert!(h.query_by_label("Column: Type").is_none(), "the column is gone");
    // The hidden one shows, dimmed, when asked for, and the sheet's table is without it still.
    h.get_by_label("Show Hidden Columns").click();
    h.run();
    h.get_by_label("Column: Type");
    column(&mut h, "Type", "Unhide Column");
    assert!(!on_screen(&h).fields[1].hidden);
}

#[test]
fn a_heading_is_renamed_where_it_stands() {
    let mut h = doors();
    column(&mut h, "Type", "Rename Heading");
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("Kind of door".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(on_screen(&h).fields[1].heading.as_deref(), Some("Kind of door"));
    heading(&h, "Kind of door");
    // Escape leaves it, and then lets the cells picked go.
    column(&mut h, "Kind of door", "Rename Heading");
    h.run();
    h.event(Event::Text("x".into()));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(on_screen(&h).fields[1].heading.as_deref(), Some("Kind of door"));
    let at = h.get_by_label("D-2").rect().center();
    click_at(&mut h, at);
    assert!(h.state_mut().schedule_view().at.is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state_mut().schedule_view().at.is_none() && h.state().selection.is_empty());
}

#[test]
fn a_cells_value_filters_and_the_columns_menu_clears_it() {
    let mut h = doors();
    let at = h.get_by_label("D-3").rect().center();
    right_click_at(&mut h, at);
    choose_item(&mut h, "Leave Out This Value");
    assert_eq!(on_screen(&h).filters.len(), 1);
    assert!(h.query_by_label("D-3").is_none());
    column(&mut h, "Mark", "Clear This Field's Filters");
    assert!(on_screen(&h).filters.is_empty());
    h.get_by_label("D-3");
}

#[test]
fn cells_dragged_over_are_added_up_and_their_rows_picked() {
    let mut h = doors();
    let (d2, d4) = (h.get_by_label("D-2").rect(), h.get_by_label("D-4").rect());
    let width = heading(&h, "Width").center().x;
    drag(&mut h, pos2(width, d2.center().y), pos2(width, d4.center().y));
    let [rows, columns] = h.state_mut().schedule_view().range().expect("a range");
    assert_eq!((rows, columns), ((1, 3), (2, 2)));
    assert_eq!(h.state().selection.len(), 3, "the doors of the three rows");
    let said = h.query_all_by_label_contains("Sum:").count();
    assert_eq!(said, 1, "what they come to is said");
    // Shift with an arrow makes it longer.
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.run();
    assert_eq!(h.state_mut().schedule_view().range().unwrap()[0], (1, 4));
    assert_eq!(h.state().selection.len(), 4);
}

#[test]
fn the_grids_controls_stay_in_reach_while_rows_are_picked() {
    let mut h = doors();
    let at = h.get_by_label("D-2").rect().center();
    click_at(&mut h, at);
    assert_eq!(h.state().options_rect, egui::Rect::NOTHING, "no bar over them");
    h.get_by_label("Schedule Fields").click();
    h.run();
    assert!(h.state().schedule_dialog.is_some());
}

#[test]
fn what_is_typed_in_find_is_gone_to_with_enter() {
    let mut h = doors();
    h.get_by_label("Find in schedule").click();
    h.run();
    h.event(Event::Text("D-6".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state_mut().schedule_view().at, Some((5, 0)));
    let Some(Element::Door(d)) = h.state().session.model.elements.get(h.state().selection[0]) else { panic!("a door") };
    assert_eq!(d.mark, "D-6");
}

#[test]
fn undo_redo_and_find_are_pressed_with_the_keyboard_in_the_grid() {
    let mut h = doors();
    let door = ids(&h, "door")[0];
    h.state_mut().run("modify", json!({"id": door, "mark": "Z-9"}));
    h.run();
    let at = h.get_by_label("D-2").rect().center();
    click_at(&mut h, at);
    let mark = |h: &Harness<BimApp>| match h.state().session.model.elements.get(door) {
        Some(Element::Door(d)) => d.mark.clone(),
        _ => panic!("a door"),
    };
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(mark(&h), "D-1");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    h.run();
    assert_eq!(mark(&h), "Z-9");
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    assert!(h.state().find.is_none(), "the schedule's own Find, not the window's");
    h.event(Event::Text("D-6".into()));
    h.run();
    assert_eq!(h.state_mut().schedule_view().find, "D-6");
    // In a text the keys are the text's.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(mark(&h), "Z-9");
}

#[test]
fn a_door_picked_elsewhere_comes_into_sight_and_selected_only_leaves_the_rest_out() {
    let mut h = doors();
    let door = ids(&h, "door")[4];
    h.state_mut().selection = vec![door];
    h.run();
    assert_eq!(h.state_mut().schedule_view().at, Some((4, 0)));
    h.get_by_label("Selected Only").click();
    h.run();
    assert_eq!(h.state().schedule_rows.iter().map(|r| r.2.clone()).collect::<Vec<_>>(), [vec![door]]);
}

#[test]
fn ctrl_and_the_wheel_zoom_the_grid_and_ctrl_0_puts_it_back() {
    let mut h = doors();
    let at = h.get_by_label("D-1").rect();
    h.hover_at(at.center());
    h.event(Event::Zoom(1.5));
    h.run();
    let big = h.get_by_label("D-1").rect();
    assert!((big.height() / at.height() - 1.5).abs() < 0.1, "{} to {}", at.height(), big.height());
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    h.run();
    let (back, zoom) = (h.get_by_label("D-1").rect(), h.state_mut().schedule_view().zoom);
    assert!((back.height() - at.height()).abs() < 0.5, "{} is {} at {zoom}", at.height(), back.height());
}

/// The wheel turned by `y` points with Ctrl held, as a mouse sends it.
fn ctrl_wheel(h: &mut Harness<BimApp>, at: Pos2, y: f32) {
    h.hover_at(at);
    h.key_down_modifiers(Modifiers::COMMAND, Key::F24);
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, y),
        phase: TouchPhase::Move,
        modifiers: Modifiers::COMMAND,
        source: egui::MouseWheelSource::Unknown,
    });
    h.key_up(Key::F24);
    h.run();
}

#[test]
fn ctrl_and_the_wheel_zoom_about_the_pointer_from_anywhere_over_the_grid() {
    let mut h = doors();
    h.set_size(vec2(1280.0, 570.0));
    h.run();
    let at = h.get_by_label("D-3").rect();
    ctrl_wheel(&mut h, at.center(), 100.0);
    let zoom = h.state_mut().schedule_view().zoom;
    let big = h.get_by_label("D-3").rect();
    assert!(zoom > 1.2 && (big.height() / at.height() - zoom).abs() < 0.1, "{zoom}: {} to {}", at.height(), big.height());
    assert!(big.contains(at.center()), "the door under the pointer stays there: {at:?} to {big:?}");
    // Back out again, over the headings, then over the empty ground beside the table.
    let head = heading(&h, "Mark").center();
    ctrl_wheel(&mut h, head, -100.0);
    let out = h.state_mut().schedule_view().zoom;
    assert!((out - 1.0).abs() < 0.05, "{out}");
    let empty = h.state().view_rect.right_bottom() - vec2(60.0, 60.0);
    ctrl_wheel(&mut h, empty, -100.0);
    assert!(h.state_mut().schedule_view().zoom < 0.95);
    // Elsewhere it is not the schedule's, though the grid has the keyboard.
    let cell = h.get_by_label("D-1").rect().center();
    click_at(&mut h, cell);
    let before = h.state_mut().schedule_view().zoom;
    ctrl_wheel(&mut h, pos2(100.0, 300.0), 100.0);
    assert_eq!(h.state_mut().schedule_view().zoom, before);
}

/// What the doors' field `name` says, in the schedule's order.
fn column_of(h: &Harness<BimApp>, c: usize) -> Vec<String> {
    let (id, sc) = h.state().shown_schedule().unwrap();
    let table = bimcraft_core::schedule::table_kept(&h.state().session.model, id, &sc).unwrap();
    table.rows.iter().map(|r| r[c].as_str().map_or_else(|| r[c].to_string(), String::from)).collect()
}

fn types(h: &mut Harness<BimApp>, text: &str) {
    h.event(Event::Text(text.into()));
    h.run();
}

#[test]
fn a_cell_is_typed_in_and_enter_goes_down() {
    let mut h = doors();
    let at = h.get_by_label("D-2").rect().center();
    click_at(&mut h, at);
    types(&mut h, "D-2");
    assert!(h.query_by_label("Cell: Mark").is_some(), "typing opens the field");
    types(&mut h, "b");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(column_of(&h, 0)[1], "D-2b");
    assert_eq!(h.state_mut().schedule_view().at, Some((2, 0)));
    // Escape leaves the next as it was.
    types(&mut h, "x");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(column_of(&h, 0)[2], "D-3");
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(column_of(&h, 0)[1], "D-2", "one undo step");
}

#[test]
fn tab_writes_the_cell_and_goes_along_the_row_with_the_keyboard() {
    let mut h = doors();
    h.state_mut().run("schedule", json!({"name": "Doors", "fields": ["Mark", "Comments", "Width"]}));
    h.run();
    let at = h.get_by_label("D-1").rect().center();
    click_at(&mut h, at);
    types(&mut h, "A-1");
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(h.state_mut().schedule_view().to.1, 1);
    assert!(h.state().schedule_has_keys(&h.ctx), "the keys stay in the grid");
    types(&mut h, "Rehang");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    h.run();
    assert_eq!(h.state_mut().schedule_view().to.1, 0);
    assert!(h.state().schedule_has_keys(&h.ctx));
    assert!(column_of(&h, 0).contains(&"A-1".to_string()) && column_of(&h, 1).contains(&"Rehang".to_string()));
}

#[test]
fn undo_in_a_cell_being_typed_in_never_brings_another_cells_text() {
    let mut h = doors();
    h.state_mut().run("schedule", json!({"name": "Doors", "fields": ["Mark", "Comments", "Width"]}));
    h.run();
    let at = h.get_by_label("D-1").rect().center();
    click_at(&mut h, at);
    for letter in ["2", "0", "m", "i", "n"] {
        types(&mut h, letter);
    }
    h.key_press(Key::Tab);
    h.run();
    for letter in ["o", "t", "h", "e", "r"] {
        types(&mut h, letter);
    }
    for _ in 0..4 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
    }
    h.key_press(Key::Enter);
    h.run();
    let marks = column_of(&h, 0);
    let row = marks.iter().position(|m| m == "20min").expect("the mark typed");
    let said = column_of(&h, 1)[row].clone();
    assert!("other".starts_with(&said), "{said}");
}

#[test]
fn a_length_typed_in_metres_is_the_types_and_the_window_says_how_many_it_reaches() {
    let mut h = doors();
    let (y, x) = (h.get_by_label("D-1").rect().center().y, heading(&h, "Width").center().x);
    click_at(&mut h, pos2(x, y));
    h.key_press(Key::F2);
    h.run();
    types(&mut h, "0.95 m");
    h.key_press(Key::Enter);
    h.run();
    assert!(column_of(&h, 2).iter().all(|w| w == "950.0"), "{:?}", column_of(&h, 2));
    assert!(h.state().status.text.contains("8 elements"), "{:?}", h.state().status);
}

#[test]
fn the_fill_handle_goes_on_in_the_series_and_ctrl_d_repeats() {
    let mut h = doors();
    let (d1, d5) = (h.get_by_label("D-1").rect(), h.get_by_label("D-5").rect());
    click_at(&mut h, d1.center());
    types(&mut h, "X-01");
    h.key_press(Key::Enter);
    h.run();
    // Sorted by its new mark it is last: sorted by the level they share, it is back among the rest.
    h.state_mut().run("schedule", json!({"name": "Doors", "sort": ["Level"]}));
    h.run();
    let first = h.get_by_label("X-01").rect();
    click_at(&mut h, first.center());
    let grip = h.get_by_label("Fill Down").rect().center();
    drag(&mut h, grip, pos2(grip.x, d5.center().y));
    let row = column_of(&h, 0);
    let at = row.iter().position(|m| m == "X-01").unwrap();
    assert_eq!(&row[at..at + 5], ["X-01", "X-02", "X-03", "X-04", "X-05"], "{row:?}");
}

#[test]
fn a_range_is_copied_as_a_spreadsheet_takes_it_and_pasted_back_over_one() {
    let mut h = doors();
    let (d1, d3) = (h.get_by_label("D-1").rect().center(), h.get_by_label("D-3").rect().center());
    drag(&mut h, d1, d3);
    h.event(Event::Copy);
    h.run_steps(1);
    let copied = h.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(s) => Some(s.clone()),
        _ => None,
    });
    assert_eq!(copied.as_deref(), Some("D-1\nD-2\nD-3"));
    h.event(Event::Paste("P-1\r\nP-2\r\nP-3\r\n".into()));
    h.run();
    let marks = column_of(&h, 0);
    assert!(["P-1", "P-2", "P-3"].iter().all(|m| marks.contains(&m.to_string())), "{marks:?}");
}

#[test]
fn delete_clears_the_cells_and_not_the_doors() {
    let mut h = doors();
    let at = h.get_by_label("D-4").rect().center();
    click_at(&mut h, at);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(ids(&h, "door").len(), 8, "no door is deleted");
    assert!(!column_of(&h, 0).contains(&"D-4".to_string()));
}

#[test]
fn a_cell_worked_out_says_why_and_takes_nothing() {
    let mut h = doors();
    h.state_mut().run("schedule", json!({"name": "Doors", "fields": ["Mark", "Wall"]}));
    h.run();
    let (y, x) = (h.get_by_label("D-1").rect().center().y, heading(&h, "Wall").center().x);
    click_at(&mut h, pos2(x, y));
    types(&mut h, "North");
    assert!(h.state().status.text.starts_with("Worked out"), "{:?}", h.state().status);
    assert!(h.query_by_label("Cell: Wall").is_none(), "no field opens");
}

#[test]
fn replace_all_turns_what_is_found_in_one_step() {
    let mut h = doors();
    h.get_by_label("Find in schedule").click();
    h.run();
    types(&mut h, "d-");
    h.get_by_label("Replace with").click();
    h.run();
    types(&mut h, "Door ");
    h.get_by_label("Replace All").click();
    h.run();
    assert_eq!(column_of(&h, 0), (1..=8).map(|i| format!("Door {i}")).collect::<Vec<_>>());
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(column_of(&h, 0)[0], "D-1");
}

/// Screenshots of the grid in the three looks, to be looked at: `SHOTS=<folder> cargo test … schedgrid_shots -- --ignored`.
#[test]
#[ignore = "needs a graphics card or Mesa, and someone to look"]
fn schedgrid_shots() {
    let folder = std::env::var("SHOTS").expect("SHOTS names a folder");
    for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        for dressed in [false, true] {
            let mut h = doors();
            h.set_size(vec2(1500.0, 800.0));
            if dark {
                h.ctx.set_theme(egui::Theme::Dark);
            }
            h.state_mut().light_canvas = light_canvas;
            h.state_mut().run(
                "schedule",
                json!({"name": "Doors", "appearance": {"stripe": [235, 241, 250], "heading": {"background": [205, 217, 235]}},
                       "fields": ["Mark", "Type", {"name": "Width", "total": true, "alignment": "right"}, {"name": "Height", "hidden": true}, "Level", "Wall"],
                       "conditional": [{"field": "Mark", "op": "equals", "value": "D-2", "text_color": [200, 0, 0], "bold": true}]}),
            );
            h.state_mut().schedule_view().dressed = dressed;
            h.state_mut().schedule_view().hidden = true;
            h.run();
            let (a, b) = (h.get_by_label("D-2").rect().center(), h.get_by_label("D-5").rect().center());
            let x = heading(&h, "Width").center().x;
            drag(&mut h, pos2(x, a.y), pos2(x, b.y));
            h.run_steps(3);
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("schedgrid-{look}-{dressed}.png"))).unwrap();
            // Typing in a cell, with what may be chosen there under it.
            let level = h.get_by_label("D-3").rect().center().y;
            let x = heading(&h, "Type").center().x;
            click_at(&mut h, pos2(x, level));
            h.key_press(Key::F2);
            h.run_steps(3);
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("schedgrid-typing-{look}-{dressed}.png"))).unwrap();
        }
    }
}

/// The project's Doors taken to a workbook, two marks typed over there, and the second changed in the project since.
fn a_file_brought_back(h: &mut Harness<BimApp>) -> std::path::PathBuf {
    use bimcraft_core::xlsx::book::{Said, read};
    let path = std::env::temp_dir().join(format!("bimcraft-review-{}-{:?}.csv", std::process::id(), std::thread::current().id()));
    h.state_mut().export_schedules(&path, json!({"schedules": "Doors"}));
    assert!(h.state().status.text.contains("Written to"), "{}", h.state().status.text);
    // The workbook that goes out is one that reads back, its first door first.
    let book = path.with_extension("xlsx");
    h.state_mut().export_schedules(&book, json!({"schedules": "Doors"}));
    let sheets = read(&std::fs::read(&book).unwrap()).unwrap();
    assert!(sheets[0].rows[1].1.contains(&Said::Text("D-1".into())), "{:?}", sheets[0].rows[1]);
    let _ = std::fs::remove_file(&book);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("D-1,", "X-1,").replace("D-2,", "X-2,")).unwrap();
    path
}

#[test]
fn a_file_brought_back_is_reviewed_and_only_what_is_ticked_is_written() {
    let mut h = doors();
    let path = a_file_brought_back(&mut h);
    h.state_mut().review_schedules(&path, "Doors");
    let _ = std::fs::remove_file(&path);
    h.run();
    assert!(h.query_by_label("Changed in the file: 2").is_some());
    let marks = |h: &Harness<BimApp>| ids(h, "door").iter().map(|d| field(h, *d, "mark")).collect::<Vec<_>>();
    assert!(!marks(&h).contains(&json!("X-1")), "nothing is written yet");
    let report = h.state().schedule_review.as_ref().unwrap().report.clone();
    let second = report["changed"][1]["at"].as_str().unwrap().to_string();
    h.get_by_role_and_label(Role::CheckBox, &format!("Take {second}")).click();
    h.run();
    assert!(h.query_by_label("Cells to write: 1").is_some());
    // The file is read again when it is applied: here it is gone, and the window says so and stays.
    h.get_by_role_and_label(Role::Button, "Import").click();
    h.run();
    assert!(h.state().schedule_review.is_some());
    let path = a_file_brought_back(&mut h);
    h.state_mut().review_schedules(&path, "Doors");
    h.run();
    h.get_by_role_and_label(Role::CheckBox, &format!("Take {second}")).click();
    h.run();
    h.get_by_role_and_label(Role::Button, "Import").click();
    h.run();
    let _ = std::fs::remove_file(&path);
    assert!(h.state().schedule_review.is_none());
    assert!(marks(&h).contains(&json!("X-1")) && !marks(&h).contains(&json!("X-2")), "{:?}", marks(&h));
}

#[test]
fn the_spreadsheet_menu_asks_how_a_text_file_is_written() {
    let mut h = doors();
    h.get_by_label("Spreadsheet").click();
    h.run();
    for item in ["Export to Excel…", "Export All Schedules to Excel…", "Import…"] {
        assert!(h.query_by_label(item).is_some(), "{item}");
    }
    h.get_by_label("Export as Text…").click();
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Totals").click();
    h.run();
    assert!(h.query_by_role_and_label(Role::CheckBox, "Column headings").is_some());
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run();
    assert!(h.state().schedule_text.is_none());
}

/// Screenshots of the review of a file brought back: `SHOTS=<folder> … schedreview_shots -- --ignored`.
#[test]
#[ignore = "needs a graphics card or Mesa, and someone to look"]
fn schedreview_shots() {
    let folder = std::env::var("SHOTS").expect("SHOTS names a folder");
    for (look, dark) in [("light", false), ("dark", true)] {
        let mut h = doors();
        h.set_size(vec2(1500.0, 850.0));
        if dark {
            h.ctx.set_theme(egui::Theme::Dark);
        }
        let path = a_file_brought_back(&mut h);
        h.state_mut().review_schedules(&path, "Doors");
        let _ = std::fs::remove_file(&path);
        h.run_steps(3);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("schedreview-{look}.png"))).unwrap();
    }
}

/// How many cells of the schedule on screen fail a check, and how many of its rows changed.
fn marked(h: &Harness<BimApp>) -> (usize, usize) {
    use bimcraft_core::schedule::{check, snapshot, table_kept};
    let (id, sc) = h.state().shown_schedule().unwrap();
    let m = &h.state().session.model;
    let t = table_kept(m, id, &sc).unwrap();
    let changed = |c: snapshot::Comparison| c.rows.iter().filter(|r| **r != snapshot::Stand::Same).count();
    (check::problems(m, id, &sc, &t).unwrap().len(), snapshot::since(m, id, &sc, &t).map_or(0, changed))
}

#[test]
fn checks_are_written_in_a_window_and_the_next_problem_is_gone_to() {
    let mut h = doors();
    let third = ids(&h, "door")[2];
    h.state_mut().session.execute("modify", &json!({"id": third, "mark": ""})).unwrap();
    h.run();
    h.get_by_label("Check").click();
    h.run();
    h.get_by_label("Checks…").click();
    h.run();
    h.get_by_label("Add Check").click();
    h.run();
    h.get_by_label("OK").click();
    h.run();
    let sc = on_screen(&h);
    assert_eq!((sc.checks.len(), sc.checks[0].field.as_str()), (1, "Mark"), "{}", h.state().status.text);
    assert_eq!(marked(&h).0, 1);
    h.get_by_label("Problems: 1").click();
    h.run();
    assert_eq!(h.state().selection, [third], "the row that fails is picked");
    // Put right, nothing is marked.
    h.state_mut().session.execute("modify", &json!({"id": third, "mark": "D-3"})).unwrap();
    h.run();
    assert!(h.query_by_label("Problems: 1").is_none());
}

#[test]
fn a_range_is_typed_in_the_projects_units_and_kept_when_not_typed_over() {
    let mut h = doors();
    let checks = json!([{"field": "Width", "rule": "range", "min": 800.25, "max": 1000.0}]);
    h.state_mut().session.execute("schedule_check", &json!({"schedule": "Doors", "checks": checks})).unwrap();
    h.state_mut().session.execute("units", &json!({"length": "m"})).unwrap();
    h.run();
    h.get_by_label("Check").click();
    h.run();
    h.get_by_label("Checks…").click();
    h.run();
    let to = h.get_by_label("Up to, check 1");
    to.focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label("Up to, check 1").type_text("1.2");
    h.run();
    h.get_by_label("OK").click();
    h.run();
    let c = &on_screen(&h).checks[0];
    assert_eq!((c.min, c.max), (Some(800.25), Some(1200.0)), "{}", h.state().status.text);
}

#[test]
fn a_snapshot_is_taken_and_what_changed_since_is_marked_and_listed() {
    let mut h = doors();
    h.get_by_label("Compare").click();
    h.run();
    h.get_by_label("Take Snapshot…").click();
    h.run();
    let name = h.get_by_label("Snapshot Name:");
    name.focus();
    h.run();
    h.get_by_label("Snapshot Name:").type_text("Tender");
    h.run();
    h.get_by_label("OK").click();
    h.run();
    assert!(h.state().session.model.schedule_snapshots.contains_key("Tender"), "{}", h.state().status.text);

    let third = ids(&h, "door")[2];
    h.state_mut().session.execute("modify", &json!({"id": third, "mark": "D-33"})).unwrap();
    h.state_mut().session.execute("schedule_compare", &json!({"schedule": "Doors", "snapshot": "Tender", "mark": "screen"})).unwrap();
    h.run();
    assert_eq!(marked(&h).1, 1);
    h.get_by_label("Changed since Tender: 1").click();
    h.run();
    assert_eq!(h.state().schedule_dialogs.changes.as_ref().unwrap().report["counts"]["changed"], json!(1));
    // A click on the line picks the row's elements and closes the list.
    h.get_by_label_contains("D-3  →  D-33").click();
    h.run();
    assert!(h.state().schedule_dialogs.changes.is_none());
    assert_eq!(h.state().selection, [third]);
}

/// Screenshots of a schedule with its checks and changes marked, and their windows: `SHOTS=<folder> … schedcheck_shots -- --ignored`.
#[test]
#[ignore = "needs a graphics card or Mesa, and someone to look"]
fn schedcheck_shots() {
    let folder = std::env::var("SHOTS").expect("SHOTS names a folder");
    for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = doors();
        h.set_size(vec2(1500.0, 850.0));
        if dark {
            h.ctx.set_theme(egui::Theme::Dark);
        }
        h.state_mut().light_canvas = light_canvas;
        let shot = |h: &mut Harness<BimApp>, name: &str| {
            h.run_steps(3);
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("schedcheck-{name}-{look}.png"))).unwrap();
        };
        let doors = ids(&h, "door");
        let run = |h: &mut Harness<BimApp>, cmd: &str, p: Value| h.state_mut().session.execute(cmd, &p).unwrap();
        run(&mut h, "schedule_snapshot", json!({"name": "Tender", "note": "Issued for tender"}));
        run(&mut h, "modify", json!({"id": doors[1], "mark": "D-22"}));
        run(&mut h, "modify", json!({"id": doors[4], "mark": ""}));
        run(&mut h, "modify", json!({"id": doors[5], "mark": "D-7"}));
        run(&mut h, "delete", json!({"ids": [doors[7]]}));
        run(&mut h, "door", json!({"at": [2000, 6000], "mark": "D-9"}));
        run(&mut h, "schedule_compare", json!({"schedule": "Doors", "snapshot": "Tender", "mark": "sheet"}));
        let checks = json!([{"field": "Mark", "rule": "required"}, {"field": "Mark", "rule": "unique", "message": "Marks are unique"},
                            {"field": "Width", "rule": "range", "min": 700, "max": 1200},
                            {"field": "Type", "rule": "one_of", "values": ["Single 900 x 2100", "Single 800 x 2100"]}]);
        run(&mut h, "schedule_check", json!({"schedule": "Doors", "checks": checks, "on_sheet": true}));
        h.run();
        shot(&mut h, "grid");
        h.get_by_label("Compare").click();
        h.run();
        shot(&mut h, "menu");
        h.key_press(Key::Escape);
        h.run();
        h.get_by_label("Check").click();
        h.run();
        h.get_by_label("Checks…").click();
        h.run();
        shot(&mut h, "checks");
        h.get_by_label("Cancel").click();
        h.run();
        let changed = h.get_by_label_contains("Changed since Tender").rect().center();
        click_at(&mut h, changed);
        shot(&mut h, "changes");
    }
}

/// The names of the photos the schedule's column `Photo` shows, by row.
fn photos_of(h: &Harness<BimApp>) -> Vec<String> {
    let at = names(h).iter().position(|n| n == "Photo").expect("a column of photos");
    column_of(h, at).into_iter().map(|n| if n == "null" { String::new() } else { n }).collect()
}

/// The middle of the cell of row `r` under the heading `label`.
fn cell_at(h: &Harness<BimApp>, r: usize, label: &str) -> Pos2 {
    let y = h.state().schedule_rows[r].1.center().y;
    pos2(heading(h, label).center().x, y)
}

/// The dialog begun last, answered with the test pictures `files`.
fn answer(h: &mut Harness<BimApp>, files: &[&str]) {
    let of = |n: &&str| std::path::PathBuf::from(format!("{}/../core/testdata/{n}", env!("CARGO_MANIFEST_DIR")));
    let tx = crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).expect("a dialog was begun");
    tx.send(Some(files.iter().map(of).collect())).unwrap();
    h.run();
}

#[test]
fn a_photo_column_is_added_from_a_heading_and_takes_a_pasted_photo_its_files_and_copies() {
    let mut h = doors();
    // A photo pasted with no column for one says what to do.
    let red = std::sync::Arc::new(egui::ColorImage::filled([80, 40], egui::Color32::RED));
    let at = h.get_by_label("D-1").rect().center();
    click_at(&mut h, at);
    h.event(Event::PasteImage(red.clone()));
    h.run();
    assert!(h.state().status.text.contains("Insert Photo Column"), "{}", h.state().status.text);
    // The column comes after the one its menu is of, in one undo step, each door type's photo; its rows are taller.
    let low = h.state().schedule_rows[0].1.height();
    column(&mut h, "Mark", "Insert Photo Column");
    assert_eq!(names(&h), ["Mark", "Photo", "Type", "Width", "Height"]);
    assert_eq!(h.state().session.model.parameters["Photo"].scope, bimcraft_core::model::Scope::Type);
    h.state_mut().run("undo", json!({}));
    assert!(!h.state().session.model.parameters.contains_key("Photo"));
    // One of each door's own, so every row shows another.
    h.state_mut().run("parameter", json!({"name": "Photo", "kind": "image", "categories": ["door"]}));
    h.run();
    column(&mut h, "Mark", "Insert Photo Column");
    assert_eq!(names(&h)[1], "Photo", "the one the doors have already");
    assert!(h.state().schedule_rows[0].1.height() > 2.0 * low);
    // Pasted into a cell: the photo is drawn there, and called after the door's type or Photo.
    let at = cell_at(&h, 0, "Photo");
    click_at(&mut h, at);
    h.event(Event::PasteImage(red));
    h.run();
    let first = photos_of(&h)[0].clone();
    assert!(!first.is_empty(), "{}", h.state().status.text);
    assert_eq!(h.state().session.model.images.values().filter(|p| p.name() == first).map(|p| p.size()).next(), Some((80, 40)));
    // Copied to the next one, and gone from the first with Delete.
    h.event(Event::Copy);
    h.run_steps(1);
    let at = cell_at(&h, 1, "Photo");
    click_at(&mut h, at);
    h.event(Event::Paste(first.clone()));
    h.run();
    assert_eq!(photos_of(&h)[..2], [first.clone(), first.clone()]);
    let at = cell_at(&h, 0, "Photo");
    click_at(&mut h, at);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(photos_of(&h)[..2], [String::new(), first]);
    // Enter loads files: the first here, the rest down the column, as one undo step.
    click_at(&mut h, at);
    h.key_press(Key::Enter);
    h.run();
    answer(&mut h, &["corner.webp", "corner-turned.jpg"]);
    assert_eq!(photos_of(&h)[..2], ["corner", "corner-turned"]);
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(photos_of(&h)[0], "");
}

#[test]
fn cells_copied_from_a_spreadsheet_go_to_the_cells_though_a_picture_comes_with_them() {
    let mut h = doors();
    h.state_mut().clipboard_picture = || Some(std::sync::Arc::new(egui::ColorImage::filled([80, 40], egui::Color32::RED)));
    let held = h.state().session.model.images.len();
    let at = cell_at(&h, 0, "Mark");
    click_at(&mut h, at);
    h.event(Event::Paste("X-7".into()));
    h.run();
    let marks = column_of(&h, 0);
    assert!(marks.iter().any(|m| m == "X-7"), "{marks:?} {}", h.state().status.text);
    assert_eq!(h.state().session.model.images.len(), held);
}

/// A schedule with photos in the grid, light and dark, in both layouts, and its sheet, to look at: run with
/// `BIMCRAFT_PHOTOS_DUMP` a folder and `BIMCRAFT_PHOTOS_PROJECT` a script that makes a schedule `FURNITURE SCHEDULE` on a sheet.
#[test]
fn photos_in_the_grid_in_every_look() {
    let (Ok(folder), Ok(script)) = (std::env::var("BIMCRAFT_PHOTOS_DUMP"), std::env::var("BIMCRAFT_PHOTOS_PROJECT")) else { return };
    let script = std::fs::read_to_string(script).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}.png"))).unwrap();
    };
    for (layout, profile) in [("tools", crate::style::Profile::default()), ("ribbon", crate::style::Profile::Rev)] {
        let mut h = harness(&script, 0.25, profile);
        h.set_size(vec2(1500., 950.));
        h.run();
        let sc = h.state().session.model.elements.iter().find(|(_, e)| matches!(e, Element::Schedule(s) if s.name == "FURNITURE SCHEDULE"));
        let id = *sc.unwrap().0;
        h.state_mut().open_sheet(Sheet::Table(id));
        h.run();
        for (look, theme) in [("light", egui::ThemePreference::Light), ("dark", egui::ThemePreference::Dark)] {
            h.ctx.set_theme(theme);
            save(&mut h, &format!("grid-{layout}-{look}"));
        }
        let at = h.state().schedule_rows[1].1.left_center() + vec2(60.0, 0.0);
        click_at(&mut h, at);
        h.key_press(Key::Delete);
        save(&mut h, &format!("grid-{layout}-empty"));
    }
}

/// Marks typed down the column the schedule is sorted by go to the doors that were under each other, though each one written sorts
/// away; and no letter is lost, however slow the frames.
#[test]
fn marks_typed_down_a_sorted_column_go_to_the_next_door_and_lose_no_letter() {
    let mark = |h: &Harness<BimApp>, id: Id| match h.state().session.model.elements.get(id) {
        Some(Element::Door(d)) => d.mark.clone(),
        _ => panic!("a door"),
    };
    let key_down = |key: Key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    // A letter a frame, and all of it in one frame.
    for at_once in [false, true] {
        let mut h = doors();
        let doors = ids(&h, "door");
        let at = h.get_by_label("D-1").rect().center();
        click_at(&mut h, at);
        h.run();
        for i in 1..=3 {
            let typed = [Event::Text("X".into()), Event::Text(format!("{i}")), Event::Text("9".into()), key_down(Key::Enter)];
            if at_once {
                h.input_mut().events.extend(typed);
            } else {
                for event in typed {
                    h.input_mut().events.push(event);
                    h.step();
                }
            }
        }
        h.step();
        h.run();
        let marks: Vec<String> = doors.iter().take(4).map(|id| mark(&h, *id)).collect();
        assert_eq!(marks, ["X19", "X29", "X39", "D-4"], "at once: {at_once}");
    }
}

/// A sheet list with a register of two revisions on screen, the first on A1.
fn registered() -> Harness<'static, BimApp> {
    let mut h = app(&format!(
        "{BOX}\nsheet {{\"number\": \"A1\", \"name\": \"Plans\"}}\nsheet {{\"number\": \"A2\", \"name\": \"Roof\"}}\n\
         revision {{\"description\": \"Permit\", \"date\": \"5 Jan\", \"add_to\": [\"A1\"]}}\nrevision {{\"description\": \"Tender\", \"date\": \"9 Feb\"}}\n\
         schedule {{\"category\": \"sheet\", \"fields\": [\"Number\", \"Revision Register\", \"Name\"]}}"
    ));
    browse(&mut h, "Sheet List");
    h
}

#[test]
fn a_registers_columns_are_headed_by_description_or_date_and_are_one_field() {
    let mut h = registered();
    heading(&h, "Permit");
    heading(&h, "Tender");
    let at = h.get_by_label("Column: Tender").rect().center();
    click_at(&mut h, at);
    // In the column's menu and on the Modify tab alike.
    assert!(h.get_all_by_label("Rename Heading").all(|n| n.accesskit_node().is_disabled()), "it is the revision's");
    key(&mut h, Key::Escape);
    column(&mut h, "Tender", "Head Columns by Date");
    heading(&h, "5 Jan");
    heading(&h, "9 Feb");
    assert_eq!(names(&h), ["Number", "Revision Register", "Name"]);
    // The column after them is still its own field.
    column(&mut h, "Name", "Hide Column");
    assert!(on_screen(&h).fields[2].hidden);
    // Dropped on its own columns it stays; past the last, it moves whole.
    let steps = h.state().session.history().len();
    let (a, b) = (heading(&h, "5 Jan"), heading(&h, "9 Feb"));
    drag(&mut h, a.center(), b.center());
    assert_eq!((names(&h).len(), h.state().session.history().len()), (3, steps));
    column(&mut h, "9 Feb", "Hide Column");
    assert!(on_screen(&h).fields[1].hidden, "any of its columns hides them all");
}
