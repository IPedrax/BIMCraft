//! Insert > Insert Family, driven as a user drives it, over a small library of its own.
use super::*;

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
