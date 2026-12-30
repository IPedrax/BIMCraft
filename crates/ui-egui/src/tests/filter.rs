//! Filter on the selection, by category and by a parameter they share, driven as a user drives it.

use super::*;

/// The box's four walls, the east and west ones of a thicker type, and a door in the south one: all selected.
fn house() -> (Harness<'static, BimApp>, Vec<Id>, Id) {
    let mut h = app(BOX);
    let s = &mut h.state_mut().session;
    let mut walls: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.category() == "wall").map(|(id, _)| *id).collect();
    walls.sort_unstable();
    s.execute("type", &json!({"category": "wall", "name": "Thick", "thickness": 300})).unwrap();
    s.execute("modify", &json!({"ids": [walls[1], walls[3]], "type": "Thick"})).unwrap();
    let door = s.execute("door", &json!({"wall": walls[0], "offset": 2000})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().selection = walls.iter().copied().chain([door]).collect();
    h.run();
    (h, walls, door)
}

#[test]
fn filter_leaves_a_cleared_category_out_of_the_selection() {
    let (mut h, walls, _) = house();
    press(&mut h, "Filter");
    assert!(h.state().selection_filter.is_some(), "the Select panel's Filter opens it");
    h.get_by_label("Total selected items: 5");
    pick(&mut h, Role::CheckBox, "Doors");
    h.get_by_label("Total selected items: 4");
    press(&mut h, "OK");
    assert!(h.state().selection_filter.is_none());
    assert_eq!(h.state().selection, walls);
}

/// FF opens it as the button does, and with nothing selected does nothing.
#[test]
fn ff_filters_the_projects_selection() {
    let (mut h, walls, _) = house();
    shortcut(&mut h, "FF");
    assert!(h.state().selection_filter.is_some(), "FF opens the filter");
    pick(&mut h, Role::CheckBox, "Doors");
    press(&mut h, "OK");
    assert_eq!(h.state().selection, walls);
    h.state_mut().selection.clear();
    h.run();
    shortcut(&mut h, "FF");
    assert!(h.state().selection_filter.is_none(), "nothing to filter");
}

#[test]
fn filter_by_a_parameter_the_walls_share_keeps_those_of_a_value() {
    let (mut h, walls, _) = house();
    h.state_mut().selection = walls.clone();
    h.state_mut().open_filter();
    h.run();
    let d = h.state().selection_filter.as_ref().unwrap();
    assert!(d.fields.iter().any(|f| f == "Type") && d.fields.iter().any(|f| f == "Length"), "{:?}", d.fields);
    h.state_mut().filter_by("Type");
    h.run();
    pick(&mut h, Role::CheckBox, "Generic - 200mm");
    h.get_by_label("Total selected items: 2");
    press(&mut h, "OK");
    assert_eq!(h.state().selection, [walls[1], walls[3]]);
}

#[test]
fn check_none_then_cancel_keeps_the_selection() {
    let (mut h, walls, door) = house();
    h.state_mut().open_filter();
    h.run();
    press(&mut h, "Check None");
    h.get_by_label("Total selected items: 0");
    press(&mut h, "Cancel");
    assert!(h.state().selection_filter.is_none());
    assert_eq!(h.state().selection, walls.iter().copied().chain([door]).collect::<Vec<_>>());
}

#[test]
fn the_status_bar_funnel_opens_the_filter() {
    let (mut h, _, _) = house();
    h.state_mut().selection_filter = None;
    assert!(h.state().selection_filter.is_none());
    press(&mut h, "Filter Selection");
    assert!(h.state().selection_filter.is_some());
}

/// Filter by's list drops down inside the dialog, however few rows the dialog lists: a dialog in a window of its own grows to
/// hold a list that leaves it (`popup::holding`), and grew and shrank back each time the list opened and closed, a flash.
#[test]
fn filter_by_drops_its_list_inside_the_dialog() {
    let (mut h, walls, _) = house();
    // One wall: one row, the shortest the dialog is.
    h.state_mut().selection = vec![walls[0]];
    h.state_mut().open_filter();
    h.run();
    let dialog = h.ctx.memory(|m| m.area_rect(egui::Id::unique("selection-filter"))).expect("the dialog is open");
    let before = h.ctx.memory(|m| m.areas().visible_layer_ids());
    h.get_by_role_and_label(Role::ComboBox, "Filter by:").click();
    h.run();
    let fields = h.state().selection_filter.as_ref().map_or(0, |d| d.fields.len());
    assert!(fields > 10, "a long list to drop down: {fields}");
    let popups: Vec<egui::Rect> = h.ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| !before.contains(l) && matches!(l.order, egui::Order::Middle | egui::Order::Foreground))
            .filter_map(|l| m.area_rect(l.id))
            .collect()
    });
    assert!(!popups.is_empty(), "the list is open");
    for p in popups {
        assert!(dialog.contains_rect(p), "the list {p:?} stays inside the dialog {dialog:?}");
    }
}

/// The Filter dialog of one wall with Filter by's list open, in the three looks, to look at: run with `BIMCRAFT_FILTER_DUMP` a
/// folder.
#[test]
fn the_filter_dialog_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_FILTER_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let (mut h, walls, _) = house();
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        h.state_mut().selection = vec![walls[0]];
        h.state_mut().open_filter();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("filter-{name}.png"))).unwrap();
        h.get_by_role_and_label(Role::ComboBox, "Filter by:").click();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("filter-open-{name}.png"))).unwrap();
    }
}
