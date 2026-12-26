//! Insert > Insert Family, driven as a user drives it, over a small library of its own.
use super::*;
use std::path::{Path, PathBuf};

/// A library of a chair with two types and a door, and the folder it is in.
fn library() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut s = bimcraft_core::engine::Session::new();
    for (folder, name, category) in [("Furniture/Chairs", "Test Chair", "furniture"), ("Doors", "Test Door", "door")] {
        std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        s.execute(
            "family",
            &json!({"name": name, "category": category,
                "parameters": [{"name": "Width", "kind": "length", "value": 900}, {"name": "Height", "kind": "length", "value": 2100}],
                "types": {"Narrow": {"Width": 800}, "Wide": {"Width": 1000}},
                "forms": [{"profile": [["-Width / 2", -50], ["Width / 2", -50], ["Width / 2", 50], ["-Width / 2", 50]], "to": "Height"}]}),
        )
        .unwrap();
        s.execute("family", &json!({"name": name, "save": dir.path().join(folder).join(format!("{name}.bimf")).to_string_lossy()}))
            .unwrap();
    }
    dir
}

#[test]
fn a_family_is_found_by_its_folder_and_inserted_with_the_type_picked() {
    let dir = library();
    let mut h = app(BOX);
    h.set_size(vec2(1600., 1000.));
    h.state_mut().open_family_browser_in(Some(dir.path().to_path_buf()));
    h.run_steps(3);
    assert!(h.query_by_label("Test Chair").is_some() && h.query_by_label("Test Door").is_some(), "all of them at first");
    h.get_by_label("Furniture (1)").click();
    h.run_steps(3);
    assert!(h.query_by_label("Test Chair").is_some() && h.query_by_label("Test Door").is_none(), "the folder's alone");
    assert!(h.query_by_label("Chairs (1)").is_some(), "its own folders under it");
    h.get_by_label("Test Chair").click();
    h.run_steps(3);
    let b = h.state().family_browser.as_ref().unwrap();
    assert_eq!(b.type_name.as_deref(), Some("Narrow"));
    assert!(!h.state().session.model.families.contains_key("Test Chair"), "looked at, not loaded");
    h.state_mut().family_browser.as_mut().unwrap().type_name = Some("Wide".into());
    // The ribbon's tab has the same name: the window's button is the lower one.
    let insert = h.query_all_by_label("Insert").max_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap();
    insert.click();
    h.run_steps(3);
    assert!(!h.state().family_browser_open());
    assert!(h.state().session.model.families.contains_key("Test Chair"));
    assert_eq!(h.state().tool, Tool::Component);
    assert_eq!(h.state().component, Some(("Test Chair".to_string(), "Wide".to_string())));
}

#[test]
fn a_door_of_the_library_is_placed_by_the_door_tool() {
    let dir = library();
    let mut h = app(BOX);
    h.state_mut().insert_family(&dir.path().join("Doors/Test Door.bimf"), "Wide".into());
    h.run_steps(2);
    assert_eq!(h.state().tool, Tool::Door);
    assert_eq!(h.state().opening_pick("door"), (Some("Test Door".to_string()), Some("Wide".to_string())));
}

/// A column of the library goes up between two levels, so the Column tool takes it; inserted again it asks nothing, though the
/// project gave it the top level its file hasn't.
#[test]
fn a_decorative_column_of_the_library_is_placed_by_the_column_tool_and_inserted_again_unasked() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library/families/Decorative Columns/Tuscan Column.bimf");
    let mut h = app(BOX);
    for _ in 0..2 {
        h.state_mut().set_tool(Tool::Modify);
        h.state_mut().insert_family(&file, String::new());
        h.run_steps(2);
        assert!(h.state().family_loading.is_none(), "nothing to ask");
        assert_eq!(h.state().tool, Tool::Column, "{}", h.state().status.text);
        assert_eq!(h.state().opening_pick("column").0.as_deref(), Some("Tuscan Column"));
    }
}

#[test]
fn the_search_looks_in_every_folder_and_cancel_loads_nothing() {
    let dir = library();
    let mut h = app(BOX);
    h.set_size(vec2(1600., 1000.));
    h.state_mut().open_family_browser_in(Some(dir.path().to_path_buf()));
    let b = h.state_mut().family_browser.as_mut().unwrap();
    (b.folder, b.query) = ("Furniture".into(), "door wide".into());
    h.run_steps(3);
    assert!(h.query_by_label("Test Door").is_some() && h.query_by_label("Test Chair").is_none());
    let before = h.state().session.model.families.len();
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(!h.state().family_browser_open());
    assert_eq!(h.state().session.model.families.len(), before);
}

#[test]
fn the_insert_tab_has_insert_family() {
    let mut h = app(BOX);
    h.set_size(vec2(1600., 1000.));
    press(&mut h, "Insert");
    press(&mut h, "Insert Family");
    assert!(h.state().family_browser_open());
}

/// The files the system's window gives, picked in it.
fn picked_in_the_window(h: &mut Harness<BimApp>, paths: &[PathBuf]) {
    let tx = crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).expect("a dialog was begun");
    tx.send(Some(paths.to_vec())).unwrap();
    h.run_steps(4);
}

/// A file dropped on the window, as the windowing layer hands it over.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("a test's file is not read".into())
    }
}

fn drop_files(h: &mut Harness<BimApp>, paths: &[PathBuf]) {
    for p in paths {
        h.input_mut().dropped_files.push(Arc::new(Dropped(p.clone())));
    }
    h.run_steps(4);
}

fn has(h: &Harness<BimApp>, family: &str) -> bool {
    h.state().session.model.families.contains_key(family)
}

#[test]
fn load_from_file_in_insert_family_loads_the_file_picked_and_places_it() {
    let dir = library();
    let mut h = app(BOX);
    h.set_size(vec2(1600., 1000.));
    // Without a library too: the button is there whatever the window holds.
    h.state_mut().open_family_browser_in(None);
    h.run_steps(3);
    press(&mut h, "Load from File…");
    assert!(h.state().family_browser_open(), "the window waits behind the system's");
    picked_in_the_window(&mut h, &[dir.path().join("Doors/Test Door.bimf")]);
    assert!(!h.state().family_browser_open());
    assert!(has(&h, "Test Door"));
    assert_eq!(h.state().tool, Tool::Door);
}

#[test]
fn a_family_dropped_on_a_project_is_loaded_into_it_and_placed() {
    let dir = library();
    let mut h = app(BOX);
    drop_files(&mut h, &[dir.path().join("Furniture/Chairs/Test Chair.bimf")]);
    assert!(has(&h, "Test Chair"));
    assert!(h.state().active_family().is_none(), "loaded, not opened to edit");
    assert_eq!(h.state().tool, Tool::Component);
    assert_eq!(h.state().component, Some(("Test Chair".to_string(), "Narrow".to_string())));
}

#[test]
fn families_dropped_together_are_all_loaded_and_one_that_cannot_be_is_named() {
    let dir = library();
    let broken = dir.path().join("Broken.bimf");
    std::fs::write(&broken, "{").unwrap();
    let mut h = app(BOX);
    let files = [dir.path().join("Doors/Test Door.bimf"), broken, dir.path().join("Furniture/Chairs/Test Chair.bimf")];
    drop_files(&mut h, &files);
    assert!(has(&h, "Test Door") && has(&h, "Test Chair"));
    assert_eq!(h.state().tool, Tool::Modify, "which of them to place is the user's to say");
    let status = &h.state().status;
    assert!(status.error && status.text.contains("Broken.bimf") && status.text.contains("Test Chair"), "{status:?}");
}

#[test]
fn a_dropped_family_the_project_has_otherwise_asks_and_the_next_waits_for_the_answer() {
    let dir = library();
    let chair = dir.path().join("Furniture/Chairs/Test Chair.bimf");
    let mut h = app(BOX);
    drop_files(&mut h, std::slice::from_ref(&chair));
    h.state_mut().set_tool(Tool::Modify);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&chair).unwrap()).unwrap();
    v["parameters"][0]["value"] = json!(700);
    std::fs::write(&chair, v.to_string()).unwrap();
    drop_files(&mut h, &[chair, dir.path().join("Doors/Test Door.bimf")]);
    assert!(h.query_by_label("Family Already Exists").is_some());
    assert!(!has(&h, "Test Door"), "it waits");
    // Refused, the project keeps its chair, and the door still comes.
    key(&mut h, Key::Escape);
    h.run_steps(6);
    assert!(h.query_by_label("Family Already Exists").is_none());
    assert_ne!(h.state().session.model.families["Test Chair"].parameters[0].value, json!(700));
    assert!(has(&h, "Test Door"));
}

#[test]
fn a_profile_dropped_is_loaded_and_starts_no_tool() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Test Bead.bimf");
    let mut s = bimcraft_core::engine::Session::new();
    let c = [[0, 0], [20, 0], [20, 20], [0, 20]];
    let lines: Vec<Value> = (0..4).map(|i| json!({"start": c[i], "end": c[(i + 1) % 4]})).collect();
    s.execute("family", &json!({"name": "Test Bead", "category": "profile", "types": {"A": {}}, "profile": lines})).unwrap();
    s.execute("family", &json!({"name": "Test Bead", "save": file.to_string_lossy()})).unwrap();
    let mut h = app(BOX);
    drop_files(&mut h, &[file]);
    assert!(has(&h, "Test Bead"));
    assert_eq!(h.state().tool, Tool::Modify);
}

/// The browser over BIMCraft's own library in the three looks, to look at: run with `BIMCRAFT_FAMILY_BROWSER_DUMP` a folder.
#[test]
fn the_family_browser_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_FAMILY_BROWSER_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(BOX);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        press(&mut h, "Insert");
        h.run_steps(3);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("insert-tab-{name}.png"))).unwrap();
        let over = egui::HoveredFile { path: Some("/families/Chair.bimf".into()), ..Default::default() };
        h.input_mut().hovered_files.push(over);
        h.run_steps(2);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("drop-{name}.png"))).unwrap();
        h.input_mut().hovered_files.clear();
        press(&mut h, "Insert Family");
        let library = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library/families");
        h.state_mut().open_family_browser_in(Some(library));
        let b = h.state_mut().family_browser.as_mut().unwrap();
        b.folder = "Seating".into();
        for _ in 0..60 {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        h.get_by_label("Barrel Armchair").click();
        h.run_steps(3);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        h.run_steps(3);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("browser-{name}.png"))).unwrap();
    }
}
