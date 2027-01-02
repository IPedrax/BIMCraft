//! Visibility/Graphics' Linked Models tab, and a template's: a linked file's instances under it, hidden and halftoned, and a
//! link's own display settings.

use super::*;
use bimcraft_core::link::shown::By;

/// A project linking a box of walls twice: the app, the type's name and the file.
fn linked(name: &str) -> (Harness<'static, BimApp>, String, std::path::PathBuf) {
    let mut s = Session::new();
    s.script(BOX).unwrap();
    let path = std::env::temp_dir().join(format!("bimcraft-ui-linked-vg-{name}-{}.bimc", std::process::id()));
    s.execute("save", &json!({"path": path})).unwrap();
    let mut h = app("");
    h.state_mut().link_path(&path);
    h.state_mut().run("link", json!({"path": path, "name": "East", "at": [20_000, 0]}));
    h.run();
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    (h, name, path)
}

fn links(h: &Harness<BimApp>) -> bimcraft_core::link::shown::Links {
    bimcraft_core::graphics::graphics_of(&h.state().session.model, 100000).cloned().unwrap().links
}

#[test]
fn the_linked_models_tab_halftones_a_file_and_hides_one_link_of_it() {
    let (mut h, name, path) = linked("tab");
    shortcut(&mut h, "VV");
    press(&mut h, "Linked Models");
    let half = format!("{name}: Halftone");
    pick(&mut h, Role::CheckBox, &half);
    let unfold = format!("{name}: Unfold");
    pick(&mut h, Role::Button, &unfold);
    assert!(is_disabled(&h, Role::CheckBox, "East: Halftone"), "its file's halftone is of it too");
    pick(&mut h, Role::CheckBox, "East");
    assert!(links(&h).is_empty(), "a draft until OK");
    press(&mut h, "OK");
    let l = links(&h);
    assert!(l.types[&name].halftone && !l.types[&name].hidden);
    assert_eq!(l.instances.len(), 1);
    assert!(l.instances.values().all(|i| i.hidden && !i.halftone));
    // Unticked again, nothing is left of it.
    shortcut(&mut h, "VV");
    press(&mut h, "Linked Models");
    pick(&mut h, Role::CheckBox, &half);
    press(&mut h, "OK");
    assert!(links(&h).types.is_empty());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_link_has_display_settings_of_its_own() {
    let (mut h, name, path) = linked("display");
    shortcut(&mut h, "VV");
    press(&mut h, "Linked Models");
    let settings = format!("{name}: Display Settings");
    pick(&mut h, Role::Button, &settings);
    pick(&mut h, Role::RadioButton, "Custom");
    // The tabs of the dialog over Visibility/Graphics, which has tabs of the same names.
    h.get_all_by_label("Model Categories").last().unwrap().click_accesskit();
    h.run();
    choose(&mut h, "Model categories:", "Custom");
    h.get_all_by(|n| n.role() == Role::CheckBox && n.label().as_deref() == Some("Walls")).last().unwrap().click_accesskit();
    h.run();
    h.get_all_by_label("OK").last().unwrap().click_accesskit();
    h.run();
    assert!(h.state().vg_dialog.is_some(), "back to Visibility/Graphics");
    press(&mut h, "OK");
    let l = links(&h);
    let d = l.types[&name].display.clone().unwrap();
    assert_eq!(d.by, By::Custom);
    assert!(d.model.unwrap()["wall"].hidden && d.imported.is_none());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_template_says_how_links_show() {
    let (mut h, name, path) = linked("template");
    h.state_mut().run("template", json!({"name": "Base", "from": 100000}));
    shortcut(&mut h, "VT");
    press(&mut h, "Base");
    press(&mut h, "Edit V/G Linked Models");
    let half = format!("{name}: Halftone");
    pick(&mut h, Role::CheckBox, &half);
    press(&mut h, "OK");
    press(&mut h, "OK");
    assert!(h.state().session.model.view_templates["Base"].graphics.links.types[&name].halftone, "{}", h.state().status.text);
    let _ = std::fs::remove_file(&path);
}

/// The tab and a link's display settings in the three looks, to look at: run with `BIMCRAFT_LINKED_VG_UI_DUMP` a folder.
#[test]
fn the_linked_models_tab_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_LINKED_VG_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let (mut h, name, path) = linked(look);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        h.run();
        shortcut(&mut h, "VV");
        press(&mut h, "Linked Models");
        pick(&mut h, Role::Button, &format!("{name}: Unfold"));
        pick(&mut h, Role::CheckBox, "East: Halftone");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("tab-{look}.png"))).unwrap();
        // The file's, above its first link of the same name.
        h.get_all_by_label(&format!("{name}: Display Settings")).next().unwrap().click_accesskit();
        h.run();
        pick(&mut h, Role::RadioButton, "Custom");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("display-{look}.png"))).unwrap();
        h.get_all_by_label("Model Categories").last().unwrap().click_accesskit();
        h.run();
        choose(&mut h, "Model categories:", "Custom");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("categories-{look}.png"))).unwrap();
        let _ = std::fs::remove_file(&path);
    }
}
