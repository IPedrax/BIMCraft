//! Manage > Key Tables, its grid typed in with real keys, and the pick in Properties, driven as a user drives them.

use super::*;
use bimcraft_core::key_tables::KeyTable;

/// The box with a room in it, a table of uses, and the rooms' pick from it.
fn uses(units: &str) -> (Harness<'static, BimApp>, Id) {
    let mut h = app(BOX);
    let s = &mut h.state_mut().session;
    let mut run = |c: &str, p: Value| s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"));
    run("units", json!({"length": units}));
    let room = run("room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    run(
        "key_table",
        json!({"name": "Use",
            "columns": [{"name": "SF per Person", "kind": "number"}, {"name": "Width", "kind": "length"}, {"name": "Sprinklers", "kind": "yesno"}],
            "rows": [{"key": "Assembly", "values": {"SF per Person": 15}},
                {"key": "Business", "values": {"SF per Person": 150, "Width": 914.4, "Sprinklers": true}},
                {"key": "Mercantile", "values": {"SF per Person": 60}}]}),
    );
    run("parameter", json!({"name": "Use", "kind": "key", "table": "Use", "categories": ["room"]}));
    h.run();
    (h, room)
}

fn open(h: &mut Harness<BimApp>) {
    h.state_mut().open_key_tables(None, None);
    h.run();
    h.run();
}

fn table(h: &Harness<BimApp>) -> KeyTable {
    h.state().session.model.key_tables["Use"].clone()
}

fn keys(h: &Harness<BimApp>) -> Vec<String> {
    table(h).in_order().into_iter().map(|(k, _)| k.clone()).collect()
}

fn value(h: &Harness<BimApp>, key: &str, column: &str) -> Value {
    let v = table(h).rows[key].values.get(column).cloned().unwrap_or(Value::Null);
    v.as_f64().map_or(v, |x| json!(x))
}

/// Text as a keyboard gives it: each letter's key and its text, a space's too.
fn typed(h: &mut Harness<BimApp>, text: &str) {
    for c in text.chars() {
        let name = c.to_uppercase().to_string();
        let k = if c == ' ' { Some(Key::Space) } else { Key::from_name(&name) };
        if let Some(key) = k {
            h.event(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
        }
        h.event(Event::Text(c.to_string()));
        if let Some(key) = k {
            h.event(Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
        }
        h.run();
    }
}

fn cell(h: &mut Harness<BimApp>, key: &str, column: &str) {
    let at = h.get_by_role_and_label(Role::GridCell, &format!("{key}, {column}")).rect().center();
    // To the side of a tick's box.
    click_at(h, at + vec2(-20.0, 0.0));
    h.run();
}

fn picked(h: &Harness<BimApp>) -> Option<(usize, usize)> {
    h.state().key_tables_dialog.as_ref().unwrap().picked_cell()
}

#[test]
fn a_table_is_made_named_and_filled_in_from_the_keyboard() {
    let mut h = app(BOX);
    h.state_mut().tab = Tab::Manage;
    h.run();
    press(&mut h, "Key Tables");
    press(&mut h, "New Table…");
    h.run();
    typed(&mut h, "Use");
    key(&mut h, Key::Enter);
    h.run();
    assert_eq!(h.state().session.model.key_tables.keys().collect::<Vec<_>>(), ["Use"]);
    // The row to add has the keys: a letter that is a shortcut elsewhere is a letter here.
    let tool = format!("{:?}", h.state().tool);
    typed(&mut h, "WA");
    key(&mut h, Key::Enter);
    typed(&mut h, "Business");
    key(&mut h, Key::Enter);
    assert_eq!(keys(&h), ["WA", "Business"]);
    assert_eq!(format!("{:?}", h.state().tool), tool, "WA started no wall");
    // Enter on the empty row makes none.
    key(&mut h, Key::Enter);
    assert_eq!((keys(&h).len(), picked(&h)), (2, Some((2, 0))));
    press(&mut h, "Add a column");
    h.run();
    typed(&mut h, "SF per Person");
    choose(&mut h, "Kind:", "Number");
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(table(&h).columns[0].name, "SF per Person");
    cell(&mut h, "WA", "SF per Person");
    typed(&mut h, "15");
    key(&mut h, Key::Enter);
    typed(&mut h, "150");
    key(&mut h, Key::Enter);
    assert_eq!((value(&h, "WA", "SF per Person"), value(&h, "Business", "SF per Person")), (json!(15.0), json!(150.0)));
}

#[test]
fn tab_enter_and_the_arrows_go_from_cell_to_cell() {
    let (mut h, _) = uses("ft-in");
    open(&mut h);
    cell(&mut h, "Assembly", "SF per Person");
    typed(&mut h, "7");
    key(&mut h, Key::Tab);
    assert_eq!(picked(&h), Some((0, 2)));
    typed(&mut h, "3'");
    key(&mut h, Key::Tab);
    assert_eq!(value(&h, "Assembly", "Width"), json!(914.4));
    // Space on a tick ticks it, and opens nothing.
    typed(&mut h, " ");
    assert_eq!(value(&h, "Assembly", "Sprinklers"), json!(true));
    assert!(h.state().key_tables_dialog.is_some());
    // Enter goes on under where the Tabs began, Shift+Enter back up.
    key(&mut h, Key::Enter);
    assert_eq!(picked(&h), Some((1, 1)));
    shift_key(&mut h, Key::Enter);
    assert_eq!(picked(&h), Some((0, 1)));
    // Typed over, an arrow takes the value and moves; after F2 it moves in the text.
    typed(&mut h, "8");
    key(&mut h, Key::ArrowDown);
    assert_eq!((value(&h, "Assembly", "SF per Person"), picked(&h)), (json!(8.0), Some((1, 1))));
    key(&mut h, Key::F2);
    key(&mut h, Key::ArrowLeft);
    typed(&mut h, "5");
    key(&mut h, Key::Enter);
    assert_eq!(value(&h, "Business", "SF per Person"), json!(1550.0));
    assert_eq!(table(&h).rows["Business"].values["Width"], json!(914.4), "untouched, to its last decimal");
}

#[test]
fn a_value_refused_stays_in_red_until_put_right_or_let_go() {
    let (mut h, _) = uses("ft-in");
    open(&mut h);
    cell(&mut h, "Business", "SF per Person");
    typed(&mut h, "many");
    key(&mut h, Key::Enter);
    assert_eq!((value(&h, "Business", "SF per Person"), picked(&h)), (json!(150.0), Some((1, 1))));
    h.get_by_label("A number goes here.");
    // Elsewhere goes on; closing says so once, then lets it go.
    cell(&mut h, "Assembly", "SF per Person");
    typed(&mut h, "9");
    key(&mut h, Key::Enter);
    assert_eq!(value(&h, "Assembly", "SF per Person"), json!(9.0));
    // Enter came down onto the cell refused; Escape gives it its value again.
    assert_eq!(picked(&h), Some((1, 1)));
    key(&mut h, Key::Escape);
    assert_eq!(h.get_by_role_and_label(Role::GridCell, "Business, SF per Person").value().as_deref(), Some("150"));
    typed(&mut h, "none");
    key(&mut h, Key::Enter);
    press(&mut h, "Close");
    assert!(h.state().key_tables_dialog.is_some(), "said once");
    press(&mut h, "Close");
    assert!(h.state().key_tables_dialog.is_none());
}

#[test]
fn escape_gives_up_the_edit_then_the_pick_then_the_window() {
    let (mut h, _) = uses("mm");
    open(&mut h);
    cell(&mut h, "Business", "SF per Person");
    typed(&mut h, "9");
    key(&mut h, Key::Escape);
    assert_eq!((value(&h, "Business", "SF per Person"), picked(&h)), (json!(150.0), Some((1, 1))));
    key(&mut h, Key::Escape);
    assert_eq!(picked(&h), None);
    key(&mut h, Key::Escape);
    assert!(h.state().key_tables_dialog.is_none());
}

#[test]
fn a_list_pasted_goes_by_its_keys_in_one_step() {
    let (mut h, room) = uses("ft-in");
    h.state_mut().session.execute("modify", &json!({"id": room, "params": {"Use": "Business"}})).unwrap();
    open(&mut h);
    let before = steps_made(&h);
    cell(&mut h, "Assembly", "Key");
    h.event(Event::Paste("Key\tSF per Person\nMercantile\t30\nBusiness\t100\nStorage\tlots\nSchool\t20\n".into()));
    h.run();
    assert_eq!(keys(&h), ["Assembly", "Business", "Mercantile", "Storage", "School"]);
    assert_eq!((value(&h, "Business", "SF per Person"), value(&h, "Mercantile", "SF per Person")), (json!(100.0), json!(30.0)));
    assert_eq!(value(&h, "Storage", "SF per Person"), Value::Null, "refused, and shown so");
    press(&mut h, "Show refused");
    h.get_by_label("Storage, SF per Person: A number goes here.");
    assert_eq!(steps_made(&h), before + 1);
    // Ctrl+Z takes the paste back, and goes no further than the window did.
    let z = |h: &mut Harness<BimApp>| {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
    };
    z(&mut h);
    assert_eq!(keys(&h), ["Assembly", "Business", "Mercantile"]);
    z(&mut h);
    assert!(h.state().session.model.key_tables.contains_key("Use"));
    h.get_by_label("Nothing more to undo here.");
}

fn steps_made(h: &Harness<BimApp>) -> usize {
    h.state().key_tables_dialog.as_ref().unwrap().steps()
}

#[test]
fn one_value_copied_fills_the_range_and_delete_clears_it() {
    let (mut h, _) = uses("mm");
    open(&mut h);
    cell(&mut h, "Assembly", "SF per Person");
    shift_key(&mut h, Key::ArrowDown);
    shift_key(&mut h, Key::ArrowDown);
    h.event(Event::Paste("40".into()));
    h.run();
    for k in ["Assembly", "Business", "Mercantile"] {
        assert_eq!(value(&h, k, "SF per Person"), json!(40.0));
    }
    key(&mut h, Key::Delete);
    assert_eq!(value(&h, "Business", "SF per Person"), Value::Null);
    // A key isn't cleared.
    cell(&mut h, "Assembly", "Key");
    key(&mut h, Key::Delete);
    assert_eq!(keys(&h).len(), 3);
    h.get_by_label_contains("A row keeps its key.");
}

#[test]
fn a_row_in_use_is_deleted_with_another_in_its_place() {
    let (mut h, room) = uses("mm");
    h.state_mut().session.execute("modify", &json!({"id": room, "params": {"Use": "Business"}})).unwrap();
    open(&mut h);
    press(&mut h, "Row 2");
    key(&mut h, Key::Delete);
    h.get_by_label("In use: 1 Room with Business.");
    choose(&mut h, "Replace with", "Assembly");
    press(&mut h, "Delete");
    assert_eq!(keys(&h), ["Assembly", "Mercantile"]);
    let of = h.state().session.model.elements[&room].params().unwrap()["Use"].clone();
    assert_eq!(of, "Assembly");
}

#[test]
fn a_key_typed_over_is_renamed_and_its_picks_follow() {
    let (mut h, room) = uses("mm");
    h.state_mut().session.execute("modify", &json!({"id": room, "params": {"Use": "Business"}})).unwrap();
    open(&mut h);
    cell(&mut h, "Business", "Key");
    typed(&mut h, "Office");
    key(&mut h, Key::Enter);
    assert_eq!(keys(&h), ["Assembly", "Office", "Mercantile"]);
    assert_eq!(h.state().session.model.elements[&room].params().unwrap()["Use"], "Office");
    // One there already is refused.
    typed(&mut h, "Office");
    key(&mut h, Key::Enter);
    h.get_by_label("There is a key Office already.");
    assert_eq!(keys(&h), ["Assembly", "Office", "Mercantile"]);
}

#[test]
fn headings_and_rows_have_their_menus() {
    let (mut h, _) = uses("mm");
    open(&mut h);
    let heading = h.get_by_role_and_label(Role::ColumnHeader, "Width").rect().center();
    right_click_at(&mut h, heading);
    choose_item(&mut h, "Move Left");
    assert_eq!(table(&h).columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Width", "SF per Person", "Sprinklers"]);
    let row = h.get_by_role_and_label(Role::RowHeader, "Row 2").rect().center();
    right_click_at(&mut h, row);
    choose_item(&mut h, "Insert Row Above");
    assert_eq!(keys(&h), ["Assembly", "New", "Business", "Mercantile"]);
    typed(&mut h, "Bank");
    key(&mut h, Key::Enter);
    assert_eq!(keys(&h), ["Assembly", "Bank", "Business", "Mercantile"]);
}

#[test]
fn a_room_picks_its_use_in_properties_and_reads_what_goes_with_it() {
    let (mut h, room) = uses("ft-in");
    h.state_mut().selection = vec![room];
    h.run();
    choose(&mut h, "Use", "Business");
    assert_eq!(h.state().session.model.elements[&room].params().unwrap()["Use"], "Business");
    h.get_by_label("SF per Person");
    h.get_by_label("150");
    choose(&mut h, "Use", "(none)");
    assert!(h.state().session.model.elements[&room].params().is_none_or(|p| !p.contains_key("Use")));
    h.get_by_role_and_label(Role::ComboBox, "Use").click_accesskit();
    h.run();
    press_accesskit(&mut h, "Edit Table…");
    assert!(h.state().key_tables_dialog.is_some());
}

#[test]
fn a_levels_building_story_is_a_tick_in_its_properties() {
    let mut h = app(BOX);
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().selection = vec![level];
    h.run();
    pick(&mut h, Role::CheckBox, "Building Story");
    let Some(Element::Level(l)) = h.state().session.model.elements.get(level) else { panic!("a level") };
    assert!(!l.building_story);
}

#[test]
fn a_pick_is_made_from_the_window() {
    let mut h = app(BOX);
    h.state_mut().session.execute("key_table", &json!({"name": "Finish", "rows": [{"key": "Oak"}]})).unwrap();
    open(&mut h);
    press(&mut h, "Use On…");
    h.get_by_role_and_label(Role::CheckBox, "Floors").click_accesskit();
    h.run();
    press(&mut h, "OK");
    let p = &h.state().session.model.parameters["Finish"];
    assert_eq!((p.table.as_deref(), p.categories.clone()), (Some("Finish"), vec!["floor".to_string()]));
}

#[test]
fn rows_pasted_into_the_row_to_add_are_rows() {
    let (mut h, _) = uses("mm");
    open(&mut h);
    press(&mut h, "Click to add a row");
    h.event(Event::Paste("School\t20\nStorage\t300\n".into()));
    h.run();
    assert_eq!(keys(&h), ["Assembly", "Business", "Mercantile", "School", "Storage"]);
    assert_eq!(value(&h, "Storage", "SF per Person"), json!(300.0));
    h.get_by_label("4 cells pasted.");
    // Undone, what was said of it goes too.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(keys(&h).len(), 3);
    assert!(h.query_by_label("4 cells pasted.").is_none());
}

#[test]
fn a_long_list_is_searched_as_it_opens() {
    let (mut h, room) = uses("mm");
    let rows: Vec<Value> = (1..=20).map(|i| json!({"key": format!("Kind {i}")})).collect();
    h.state_mut().session.execute("key_table", &json!({"name": "Use", "rows": rows})).unwrap();
    h.state_mut().selection = vec![room];
    h.run();
    let now = |h: &Harness<BimApp>| h.state().session.model.elements.get(room).unwrap().params().unwrap().get("Use").cloned();
    for (text, downs, taken) in [("merc", 0, "Mercantile"), ("kind 1", 2, "Kind 11"), ("", 1, "Assembly")] {
        h.get_by_role_and_label(Role::ComboBox, "Use").click_accesskit();
        h.run();
        typed(&mut h, text);
        (0..downs).for_each(|_| key(&mut h, Key::ArrowDown));
        key(&mut h, Key::Enter);
        assert_eq!(now(&h), Some(json!(taken)));
    }
}

#[test]
fn enter_deletes_rows_and_cut_leaves_their_keys() {
    let (mut h, _) = uses("mm");
    open(&mut h);
    press(&mut h, "Row 1");
    h.event(Event::Cut);
    h.run();
    assert_eq!((keys(&h).len(), value(&h, "Assembly", "SF per Person")), (3, Value::Null));
    key(&mut h, Key::Delete);
    h.get_by_label("Delete Assembly?");
    key(&mut h, Key::Enter);
    assert_eq!(keys(&h), ["Business", "Mercantile"]);
}

#[test]
fn every_category_a_pick_goes_on_has_a_name() {
    for c in bimcraft_core::model::PARAMETER_CATEGORIES {
        assert_ne!(crate::lang::category(c, true), *c);
    }
}

#[test]
fn a_rooms_area_reads_as_its_label_does() {
    let (mut h, _) = uses("ft-in");
    let s = &mut h.state_mut().session;
    s.execute("wall", &json!({"points": [[20000, 0], [27137, 0], [27137, 7233], [20000, 7233]], "closed": true})).unwrap();
    let room = s.execute("room", &json!({"point": [23000, 3000]})).unwrap()["id"].as_u64().unwrap();
    h.run();
    let m = std::sync::Arc::clone(&h.state().session.model);
    let area = h.state().elements_json(&m, &[room])[0]["area_m2"].as_f64().unwrap();
    let told = bimcraft_core::element_json(&m, room)["area_m2"].as_f64().unwrap();
    assert!((area - told).abs() < 0.005 && area != told, "{area} {told}");
}

#[test]
fn used_by_selects_what_picks_the_row() {
    let (mut h, room) = uses("mm");
    h.state_mut().session.execute("modify", &json!({"id": room, "params": {"Use": "Business"}})).unwrap();
    open(&mut h);
    let at = h.get_by_role_and_label(Role::Link, "Business, Used by").rect().center();
    click_at(&mut h, at);
    h.run();
    assert_eq!(h.state().selection, [room]);
    assert!(h.state().key_tables_dialog.is_none(), "closed, for them to be seen");
}

#[test]
fn a_rename_says_what_became_of_the_pick() {
    let (mut h, _) = uses("mm");
    for (to, said) in [("Occupancy", "The list Use in Properties is now Occupancy."), ("Taken", "There is a parameter Taken already")] {
        if to == "Taken" {
            let p = json!({"name": "Taken", "kind": "text", "categories": ["wall"]});
            h.state_mut().session.execute("parameter", &p).unwrap();
        }
        open(&mut h);
        press(&mut h, "Rename…");
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        typed(&mut h, to);
        press(&mut h, "OK");
        h.get_by_label_contains(said);
    }
}

#[test]
fn a_file_brought_in_says_first_what_it_does() {
    let (mut h, _) = uses("mm");
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Use.csv");
    std::fs::write(&path, "Key,SF per Person\nBusiness,100\nSchool,20\nStorage,lots\n").unwrap();
    open(&mut h);
    h.state_mut().key_table_file(path);
    h.run();
    h.get_by_label("Will add 1, change 1, leave 0 as they are; 1 can't be read");
    h.get_by_label("(2 rows not in the file will go)");
    press(&mut h, "Show…");
    h.get_by_label("Row 4, Storage: SF per Person needs a number, not \"lots\"");
    assert_eq!(keys(&h).len(), 3, "nothing yet");
    press_near(&mut h, "Import", "Cancel");
    assert_eq!(keys(&h), ["Assembly", "Business", "Mercantile", "School"]);
}

/// The window in the looks, to look at: run with `BIMCRAFT_KEY_TABLES_DUMP` a folder.
#[test]
fn the_key_tables_window_in_its_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_KEY_TABLES_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}.png"))).unwrap();
    };
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let (mut h, room) = uses("ft-in");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1280., 800.));
        h.state_mut().session.execute("modify", &json!({"id": room, "params": {"Use": "Business"}})).unwrap();
        h.state_mut().selection = vec![room];
        h.state_mut().tab = Tab::Manage;
        // The groups over the pick's folded, for it to be seen.
        h.state_mut().collapsed.extend(["Constraints", "Dimensions", "Identity Data"]);
        h.run();
        h.hover_at(pos2(150., 450.));
        let phase = egui::TouchPhase::Move;
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., -600.),
            phase,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        (0..20).for_each(|_| h.step());
        save(&mut h, &format!("properties-{name}"));
        h.get_by_role_and_label(Role::ComboBox, "Use").click_accesskit();
        save(&mut h, &format!("pick-{name}"));
        h.key_press(Key::Escape);
        h.run();
        h.state_mut().session.execute("modify", &json!({"id": room, "params": {"Use": null}})).unwrap();
        save(&mut h, &format!("properties-none-{name}"));
        h.state_mut().session.execute("modify", &json!({"id": room, "params": {"Use": "Business"}})).unwrap();
        h.set_size(vec2(1280., 800.));
        open(&mut h);
        press(&mut h, "Add a column");
        save(&mut h, &format!("column-{name}"));
        press(&mut h, "Cancel");
        cell(&mut h, "Business", "SF per Person");
        typed(&mut h, "many");
        key(&mut h, Key::Enter);
        save(&mut h, &format!("window-{name}"));
        cell(&mut h, "Assembly", "SF per Person");
        shift_key(&mut h, Key::ArrowDown);
        shift_key(&mut h, Key::ArrowRight);
        save(&mut h, &format!("range-{name}"));
        press(&mut h, "Row 2");
        key(&mut h, Key::Delete);
        save(&mut h, &format!("delete-{name}"));
        press(&mut h, "Cancel");
        let file = std::path::Path::new(&folder).join("Use.csv");
        std::fs::write(&file, "Key,SF per Person\nBusiness,100\nSchool,20\nStorage,lots\n").unwrap();
        h.state_mut().key_table_file(file);
        h.run();
        press(&mut h, "Show…");
        save(&mut h, &format!("import-{name}"));
        h.state_mut().key_tables_dialog = None;
        let s = &mut h.state_mut().session;
        s.execute("parameter", &json!({"name": "Finish", "kind": "key", "table": "Use", "scope": "type", "categories": ["wall"]})).unwrap();
        let wall = s.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap();
        s.execute("schedule", &json!({"category": "room", "name": "Rooms", "fields": ["Name", "Use", "SF per Person"]})).unwrap();
        h.state_mut().selection = vec![wall];
        h.run();
        press_accesskit(&mut h, "Edit Type");
        save(&mut h, &format!("type-{name}"));
        press(&mut h, "Cancel");
        h.state_mut().selection.clear();
        h.run();
        browse_entry(&mut h, "Rooms");
        h.run();
        press_accesskit(&mut h, "Edit Fields");
        save(&mut h, &format!("fields-{name}"));
    }
    let mut h = app(BOX);
    h.set_size(vec2(1280., 800.));
    open(&mut h);
    save(&mut h, "empty");
    let rows: Vec<Value> = (1..=200).map(|i| json!({"key": format!("Room Finish {i}"), "values": {"Maker": "Maker", "Cost": i}})).collect();
    let columns: Vec<Value> = ["Maker", "Color", "Cost", "Base", "Wainscot", "Ceiling", "Notes"]
        .iter()
        .map(|n| json!({"name": n, "kind": if *n == "Cost" { "number" } else { "text" }}))
        .collect();
    h.state_mut().session.execute("key_table", &json!({"name": "Finishes", "columns": columns, "rows": rows})).unwrap();
    h.run();
    h.state_mut().open_key_tables(Some("Finishes"), Some("Room Finish 120"));
    save(&mut h, "long");
    // Nothing picks from it yet: the next step stands out.
    save(&mut h, "unused");
    let mut h = bimcraft(BOX);
    h.set_size(vec2(1280., 800.));
    h.state_mut().open_key_tables(None, None);
    save(&mut h, "bimcraft-empty");
}
