//! The Materials window: its three columns, its patterns, its stars, its standard colours and its parameters.

use super::*;

type Build = fn(&str) -> Harness<'static, BimApp>;

fn open_materials(h: &mut Harness<BimApp>) {
    press(h, "Manage");
    press(h, "Materials");
}

/// A folder of this test's own for the favorites and the colours the user keeps, and the app told of it.
fn keep_in(h: &mut Harness<BimApp>, test: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("bimcraft-ui-materials-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    h.state_mut().favorites_path = Some(folder.join("favorites.json"));
    folder
}

#[test]
fn its_three_columns_stand_side_by_side() {
    let mut h = app(BOX);
    open_materials(&mut h);
    let x = |h: &Harness<BimApp>, role, name: &str| h.get_by_role_and_label(role, name).rect().center().x;
    let list = x(&h, Role::Button, "Duplicate");
    let settings = x(&h, Role::ComboBox, "Surface Foreground Pattern");
    let side = h.get_by_label("Mark").rect().center().x;
    assert!(list < settings && settings < side, "{list} {settings} {side}");
    assert!(h.query_by_label("Material preview").is_some());
}

/// The window can be made shorter by dragging its bottom edge, and a double click on it gives the window's height back.
#[test]
fn the_window_is_narrowed_in_height_by_dragging_its_bottom_edge() {
    let mut h = app(BOX);
    h.set_size(egui::vec2(1500.0, 1000.0));
    open_materials(&mut h);
    h.run();
    let area = |h: &Harness<BimApp>| h.ctx.memory(|m| m.area_rect(egui::Id::unique("materials"))).expect("Materials is open");
    let tall = area(&h);
    let at = egui::pos2(tall.center().x, tall.bottom() - 2.0);
    h.event(egui::Event::PointerMoved(at));
    h.run();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    for k in 1..=10 {
        h.event(egui::Event::PointerMoved(at - egui::vec2(0.0, 20.0 * k as f32)));
        h.run();
    }
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run();
    h.run();
    let short = area(&h);
    assert!(short.height() < tall.height() - 100.0, "narrowed: {} then {}", tall.height(), short.height());
    assert!(short.height() >= 459.0, "not below its least: {}", short.height());
    // The footer is still in the dialog.
    let close = h.get_by_role_and_label(Role::Button, "OK").rect();
    assert!(short.contains_rect(close), "{close:?} in {short:?}");
}

#[test]
fn each_pattern_is_picked_from_a_list_that_shows_it() {
    use bimcraft_core::model::Pattern;
    let mut h = app(BOX);
    open_materials(&mut h);
    press(&mut h, "Brick");
    pick(&mut h, Role::ComboBox, "Surface Background Pattern");
    press(&mut h, "Square Grid");
    pick(&mut h, Role::ComboBox, "Cut Background Pattern");
    press(&mut h, "Solid Fill");
    let m = &library(&h).materials["Brick"];
    assert_eq!(m.surface_background.as_ref().map(|l| l.pattern), Some(Pattern::Grid));
    assert_eq!(m.cut_background.as_ref().map(|l| l.pattern), Some(Pattern::Solid));
    // The project's fill patterns are in the list too.
    let name = library(&h).fill_patterns.keys().next().unwrap().clone();
    choose(&mut h, "Surface Foreground Pattern", &name);
    assert_eq!(library(&h).materials["Brick"].surface_pattern.as_ref(), Some(&name));
}

#[test]
fn a_surfaces_patterns_say_which_show_in_elevations_and_a_cuts_do_not() {
    let mut h = app(BOX);
    open_materials(&mut h);
    press(&mut h, "Brick");
    pick(&mut h, Role::ComboBox, "Surface Foreground Pattern");
    let y = |h: &Harness<BimApp>, name: &str| h.get_by_label(name).rect().center().y;
    assert!(y(&h, "In plans only") < y(&h, "Square Grid"));
    assert!(h.query_by_label("In plans, elevations and sections").is_some());
    key(&mut h, Key::Escape);
    pick(&mut h, Role::ComboBox, "Cut Foreground Pattern");
    assert!(h.query_by_label("In plans only").is_none());
}

#[test]
fn manage_materials_edits_a_project_with_a_placed_png_and_pdf() {
    use bimcraft_core::model::Pattern;

    let mut h = app(BOX);
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("site.png");
    let pdf = dir.path().join("plans.pdf");
    let mut source = Session::new();
    let sheet = source.execute("sheet", &json!({})).unwrap()["id"].as_u64().unwrap();
    source.execute("export", &json!({"format": "png", "view": "Level 1", "path": png})).unwrap();
    source.execute("export", &json!({"format": "pdf", "view": sheet, "path": pdf})).unwrap();
    h.state_mut().place_image(&png, false, None);
    h.state_mut().place_image(&pdf, false, None);
    assert_eq!(ids(&h, "image").len(), 2);

    open_materials(&mut h);
    press(&mut h, "Brick");
    choose(&mut h, "Surface Background Pattern", "Square Grid");
    assert!(!h.state().status.error, "{}", h.state().status.text);
    assert_eq!(library(&h).materials["Brick"].surface_background.as_ref().map(|l| l.pattern), Some(Pattern::Grid));
}

#[test]
fn duplicate_makes_a_copy_and_picks_it() {
    let mut h = app(BOX);
    open_materials(&mut h);
    press(&mut h, "Brick");
    press(&mut h, "Duplicate");
    let materials = &library(&h).materials;
    assert_eq!(materials["Brick 2"], materials["Brick"]);
    assert_eq!(h.get_by_label("Name").value().as_deref(), Some("Brick 2"));
}

#[test]
fn a_star_keeps_a_material_in_the_favorites_and_the_list_can_show_them_alone() {
    let mut h = app(BOX);
    let folder = keep_in(&mut h, "star");
    open_materials(&mut h);
    pick(&mut h, Role::CheckBox, "Favorite Concrete");
    press(&mut h, "OK");
    let kept =
        |h: &Harness<BimApp>| bimcraft_core::favorites::Favorites::read(h.state().favorites_path.as_ref().unwrap()).unwrap().materials;
    assert!(kept(&h).contains_key("Concrete"));
    open_materials(&mut h);
    pick(&mut h, Role::CheckBox, "Favorites only");
    assert!(h.query_by_label("Favorite Concrete").is_some());
    assert!(h.query_by_label("Favorite Brick").is_none());
    pick(&mut h, Role::CheckBox, "Favorites only");
    pick(&mut h, Role::CheckBox, "Favorite Concrete");
    assert!(kept(&h).contains_key("Concrete"), "still kept until OK");
    press(&mut h, "OK");
    assert!(!kept(&h).contains_key("Concrete"));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_standard_colour_is_searched_for_and_makes_a_material() {
    let mut h = app(BOX);
    let folder = keep_in(&mut h, "ral");
    open_materials(&mut h);
    press(&mut h, "New");
    press(&mut h, "Standard Color…");
    assert!(h.query_by_label("Colors are RGB approximations of standard colors.").is_some(), "it says what they are");
    assert!(h.query_by_label_contains("Source: the CIELAB values").is_some(), "it says where the colours are from");
    type_into(&mut h, "Search by code or name", "3020");
    press(&mut h, "RAL 3020 Traffic red");
    press(&mut h, "Create Material");
    let m = &library(&h).materials["RAL 3020 Traffic red"];
    assert_eq!(m.surface, bimcraft_core::model::Pattern::Solid);
    assert_eq!(m.cut, bimcraft_core::model::Pattern::Solid);
    assert_eq!((m.surface_color, m.cut_color), (Some(m.color), Some(m.color)));
    assert_eq!(h.get_by_label("Name").value().as_deref(), Some("RAL 3020 Traffic red"));
    assert!(h.query_by_label("Create Material").is_none(), "the window has closed");
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_table_of_the_users_own_comes_in_as_a_collection() {
    let mut h = app(BOX);
    let folder = keep_in(&mut h, "csv");
    let file = folder.join("Office.csv");
    std::fs::write(&file, "Code,Name,Colour\n18 E 53,Poppy,#c8102e\n").unwrap();
    open_materials(&mut h);
    press(&mut h, "New");
    press(&mut h, "Standard Color…");
    h.state_mut().import_colors(file);
    h.run();
    type_into(&mut h, "Source", "Our licensed table");
    press(&mut h, "Import");
    assert!(h.query_by_label("Source: Our licensed table").is_some());
    press(&mut h, "Office 18 E 53 Poppy");
    press(&mut h, "Create Material");
    assert_eq!(library(&h).materials["Office 18 E 53 Poppy"].color, [0xc8, 0x10, 0x2e]);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn parameters_are_typed_beside_the_preview_and_new_ones_added_there() {
    let mut h = app(BOX);
    open_materials(&mut h);
    press(&mut h, "Brick");
    type_into(&mut h, "Mark", "M-01");
    key(&mut h, Key::Enter);
    type_into(&mut h, "Cost", "12.5");
    key(&mut h, Key::Enter);
    let held = |h: &Harness<BimApp>, n: &str| library(h).materials["Brick"].parameters.get(n).cloned();
    assert_eq!(held(&h, "Mark"), Some(json!("M-01")));
    assert_eq!(held(&h, "Cost"), Some(json!(12.5)));
    // Nonsense is said in the window, and nothing changes.
    type_into(&mut h, "Cost", "cheap");
    key(&mut h, Key::Enter);
    assert!(h.state().status.error);
    assert_eq!(held(&h, "Cost"), Some(json!(12.5)));
    // A parameter of the project's, for materials, there to be filled in.
    h.get_by_label("Add Parameter").click_accesskit();
    h.run();
    type_into(&mut h, "Parameter Name", "Fire Rating");
    h.get_by_label("Add").click_accesskit();
    h.run();
    assert_eq!(library(&h).parameters["Fire Rating"].categories, ["material"]);
    type_into(&mut h, "Fire Rating", "A1");
    key(&mut h, Key::Enter);
    assert_eq!(held(&h, "Fire Rating"), Some(json!("A1")));
}

/// A picture for an image fill: a JPEG of 16 by 8 pixels, `gradient`.
const FILL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/testdata/gradient.jpg");

#[test]
fn an_image_fill_takes_the_place_of_a_surfaces_patterns_and_is_sized_there() {
    let mut h = app(BOX);
    let folder = keep_in(&mut h, "image-fill");
    let file = std::path::PathBuf::from(FILL);
    open_materials(&mut h);
    press(&mut h, "Brick");
    assert!(h.query_by_label("Surface Foreground Pattern").is_some());
    h.state_mut().load_fill_image("Brick", false, &file);
    h.run();
    assert!(library(&h).materials["Brick"].surface_image.is_some());
    assert!(h.query_by_label("Surface Foreground Pattern").is_none(), "the patterns make way for it");
    assert!(h.query_by_label("Cut Foreground Pattern").is_some(), "the cut keeps its own");
    assert!(h.query_by_label_contains("gradient (16 × 8 px)").is_some());
    type_into(&mut h, "Surface Image Width", "250");
    key(&mut h, Key::Enter);
    type_into(&mut h, "Surface Image Angle", "45");
    key(&mut h, Key::Enter);
    let fill = library(&h).materials["Brick"].surface_image.clone().unwrap();
    assert_eq!((fill.size[0], fill.angle), (250.0, 45.0));
    // Back to patterns: the picture goes, and the patterns are as they were.
    press(&mut h, "Surface Pattern Fill");
    assert!(library(&h).materials["Brick"].surface_image.is_none());
    assert!(h.query_by_label("Surface Foreground Pattern").is_some());
    // A file that is no picture is said in the window.
    h.state_mut().load_fill_image("Brick", true, &folder.join("favorites.json"));
    h.run();
    assert!(library(&h).materials["Brick"].cut_image.is_none());
    assert!(h.state().status.error);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn the_columns_fill_the_window_down_to_its_footer() {
    let mut h = app(BOX);
    h.set_size(egui::vec2(1280.0, 1500.0));
    h.run();
    open_materials(&mut h);
    press(&mut h, "Brick");
    h.state_mut().load_fill_image("Brick", false, std::path::Path::new(FILL));
    h.state_mut().load_fill_image("Brick", true, std::path::Path::new(FILL));
    h.run();
    // Both image fills and the texture: the dialog is as the Studio sets it, its body 528 tall at most however tall the screen,
    // the form in the middle column scrolling in it: its last field scrolls into view, above the footer.
    let footer = h.get_by_role_and_label(Role::Button, "Favorites…").rect();
    assert!(footer.bottom() < 1500.0, "the dialog stands in the window: {footer:?}");
    h.get_by_label("Texture Offset Up").scroll_to_me();
    h.run();
    let last = h.get_by_label("Texture Offset Up").rect();
    assert!(last.bottom() < footer.top(), "the last field {last:?} shows, above the footer {footer:?}");
}

#[test]
fn the_window_fits_a_small_screen() {
    let mut h = app(BOX);
    open_materials(&mut h);
    h.set_size(egui::vec2(1000.0, 640.0));
    h.run();
    let close = h.get_by_role_and_label(Role::Button, "OK").rect();
    assert!(close.right() <= 1000.0 && close.bottom() <= 640.0, "{close:?}");
}

#[test]
fn nothing_changes_in_the_project_before_ok_and_ok_is_one_undo_step() {
    let mut h = app(BOX);
    let (before, steps) = (h.state().session.model.materials.clone(), h.state().session.history().len());
    open_materials(&mut h);
    press(&mut h, "Brick");
    press(&mut h, "Duplicate");
    choose(&mut h, "Surface Background Pattern", "Square Grid");
    type_into(&mut h, "Mark", "M-01");
    key(&mut h, Key::Enter);
    assert!(library(&h).materials.contains_key("Brick 2"), "the window shows it");
    assert_eq!(h.state().session.model.materials, before, "the project is as it was");
    assert_eq!(h.state().session.history().len(), steps);
    press(&mut h, "OK");
    assert!(h.state().materials_dialog.is_none(), "{}", h.state().status.text);
    let made = h.state().session.model.materials["Brick 2"].clone();
    assert_eq!(made.surface_background.map(|l| l.pattern), Some(bimcraft_core::model::Pattern::Grid));
    assert_eq!(made.parameters["Mark"], json!("M-01"));
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
    h.state_mut().run("undo", json!({}));
    assert_eq!(h.state().session.model.materials, before);
}

#[test]
fn cancel_and_escape_drop_the_changes_and_the_stars() {
    let mut h = app(BOX);
    let folder = keep_in(&mut h, "cancel");
    let before = h.state().session.model.materials.clone();
    for escape in [false, true] {
        open_materials(&mut h);
        press(&mut h, "Brick");
        press(&mut h, "Duplicate");
        pick(&mut h, Role::CheckBox, "Favorite Concrete");
        assert!(library(&h).materials.contains_key("Brick 2"));
        if escape {
            key(&mut h, Key::Escape)
        } else {
            press(&mut h, "Cancel")
        }
        assert!(h.state().materials_dialog.is_none());
        assert_eq!(h.state().session.model.materials, before);
        assert!(!folder.join("favorites.json").exists());
    }
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn ok_takes_in_what_is_still_being_typed_and_stays_open_when_it_is_nonsense() {
    let mut h = app(BOX);
    open_materials(&mut h);
    press(&mut h, "Brick");
    type_into(&mut h, "Cost", "cheap");
    press(&mut h, "OK");
    h.run();
    assert!(h.state().materials_dialog.is_some(), "what is wrong is said in the window");
    assert!(h.state().status.error);
    type_into(&mut h, "Cost", "12.5");
    press(&mut h, "OK");
    h.run();
    assert!(h.state().materials_dialog.is_none(), "{}", h.state().status.text);
    assert_eq!(h.state().session.model.materials["Brick"].parameters["Cost"], json!(12.5));
}

#[test]
fn a_change_of_the_project_meanwhile_is_kept_under_the_windows_own() {
    let mut h = app(BOX);
    open_materials(&mut h);
    press(&mut h, "Brick");
    press(&mut h, "Duplicate");
    h.state_mut().run("material", json!({"name": "From elsewhere"}));
    h.run();
    assert!(["Brick 2", "From elsewhere"].iter().all(|n| library(&h).materials.contains_key(*n)));
    press(&mut h, "OK");
    let m = &h.state().session.model.materials;
    assert!(m.contains_key("Brick 2") && m.contains_key("From elsewhere"));
}

#[test]
fn the_asset_manager_waits_for_ok() {
    let mut h = app(BOX);
    open_materials(&mut h);
    press(&mut h, "Brick");
    press(&mut h, "Duplicate");
    press(&mut h, "Asset Manager…");
    assert!(h.state().materials_dialog.is_some() && h.state().asset_manager.is_none());
}

/// The middle column's scroll bar comes and goes with what a material has; its fields stay as they are.
#[test]
fn the_fields_keep_their_width_when_the_scroll_bar_comes() {
    let mut h = app(BOX);
    h.set_size(egui::vec2(1400.0, 860.0));
    open_materials(&mut h);
    let name = |h: &Harness<BimApp>| h.get_by_label("Name").rect();
    let mut seen = Vec::new();
    // Tall enough for a material without a texture's fields, then too short for any: the bar is there for some of these.
    for height in [860.0, 780.0, 700.0, 620.0] {
        h.set_size(egui::vec2(1400.0, height));
        for material in ["Bark", "Brick"] {
            press(&mut h, material);
            h.run();
            seen.push((name(&h).left(), name(&h).right()));
        }
    }
    assert!(seen.windows(2).all(|w| w[0] == w[1]), "{seen:?}");
}

/// What the window looks like, for a person to look at: `BIMCRAFT_MATERIALS_DUMP=<folder>` writes it, a pattern's list open and
/// the Standard Colors window, in the three looks.
#[test]
fn materials_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_MATERIALS_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let builds: [(&str, Build); 2] = [("rev", app), ("bimcraft", bimcraft)];
    for (profile, build) in builds {
        for (dark, light_canvas, look) in [(false, false, "light"), (true, false, "dark"), (true, true, "dark-ui")] {
            let mut h = build(BOX);
            keep_in(&mut h, &format!("shots-{profile}-{look}"));
            h.state_mut().light_canvas = light_canvas;
            if dark {
                h.ctx.set_theme(egui::Theme::Dark);
            }
            h.run();
            let save = |h: &mut Harness<BimApp>, name: &str| {
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("materials-{profile}-{name}-{look}.png"))).unwrap();
            };
            open_materials(&mut h);
            press(&mut h, "Brick");
            save(&mut h, "window");
            pick(&mut h, Role::ComboBox, "Surface Background Pattern");
            save(&mut h, "patterns");
            key(&mut h, Key::Escape);
            h.state_mut().load_fill_image("Brick", true, std::path::Path::new(FILL));
            save(&mut h, "image-fill");
            press(&mut h, "New");
            press(&mut h, "Standard Color…");
            type_into(&mut h, "Search by code or name", "red");
            save(&mut h, "colors");
        }
    }
}
