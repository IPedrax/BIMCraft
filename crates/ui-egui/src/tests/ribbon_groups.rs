//! How the ribbon's tools are grouped: the Tag panel's drop-downs, Plugins beside Run Script, and tabs no taller than a big button.

use super::*;

/// The window on `tab`, wide enough that no panel folds.
fn on_tab(tab: &str) -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    h.set_size(vec2(2600.0, 900.0));
    h.run();
    press(&mut h, tab);
    h.run();
    h
}

#[test]
fn the_tag_panel_keeps_what_tags_most_in_sight_and_drops_the_rest_down() {
    let mut h = on_tab("Annotate");
    for shown in ["Tag by Category", "Tag All", "Keynote", "More Tags", "Tag Layout"] {
        assert!(h.query_by_label(shown).is_some(), "{shown} is on the ribbon");
    }
    for dropped in ["Material Tag", "Framing Tag", "Framing Callout", "Arrange Tags", "Check Tags"] {
        assert!(h.query_by_label(dropped).is_none(), "{dropped} is in a list");
    }
    press(&mut h, "More Tags");
    for tool in ["Material Tag", "Framing Tag", "Framing Callout"] {
        assert!(h.query_by_label(tool).is_some(), "{tool} is under More Tags");
    }
    press(&mut h, "Framing Tag");
    assert_eq!(h.state().tool, Tool::FramingTag);
    // The tool in hand opens its own tab.
    press(&mut h, "Annotate");
    press(&mut h, "Tag Layout");
    press(&mut h, "Check Tags");
    assert!(h.state().tag_check.is_some());
}

#[test]
fn the_tag_panels_list_has_every_tool_as_a_row_of_its_own() {
    let mut h = on_tab("Annotate");
    press(&mut h, "Tag ▾");
    for tool in ["Material Tag", "Framing Tag", "Framing Callout", "Arrange Tags", "Check Tags"] {
        assert!(h.query_by_label(tool).is_some(), "{tool} is a row");
    }
    press(&mut h, "Material Tag");
    assert_eq!(h.state().tool, Tool::MaterialTag);
}

#[test]
fn a_tag_tool_taken_out_of_the_window_is_out_of_its_drop_down() {
    let mut h = on_tab("Annotate");
    h.state_mut().tools_hidden.insert("Framing Tag".into());
    h.run();
    press(&mut h, "More Tags");
    assert!(h.query_by_label("Framing Callout").is_some());
    assert!(h.query_by_label("Framing Tag").is_none());
}

#[test]
fn plugins_stands_beside_run_script() {
    let h = on_tab("Manage");
    let (script, plugins) = (h.get_by_label("Run Script").rect(), h.get_by_label("Plugins").rect());
    assert!((plugins.left() - script.right()).abs() < 8.0 && plugins.top() == script.top(), "{script:?} {plugins:?}");
}

/// Four small buttons one over another made these tabs' ribbon taller than the others', and the view under it jumped.
#[test]
fn manage_and_pyaddins_are_no_taller_than_the_other_tabs() {
    let mut h = on_tab("Architecture");
    let name = |h: &Harness<BimApp>, panel: &str| h.get_by_label(&format!("{panel} ▾")).rect().top();
    let usual = name(&h, "Build");
    for (tab, panel) in [("Manage", "Settings"), ("PyAddins", "Scripts")] {
        press(&mut h, tab);
        h.run();
        assert_eq!(name(&h, panel), usual, "{tab}'s panels are named at the same height");
    }
}

/// A sketched element's tool, from the tab it is on.
fn sketch(h: &mut Harness<BimApp>, name: &str) {
    if name == "Filled Region" {
        press(h, "Annotate");
        press(h, name);
    } else {
        tool(h, name);
    }
    h.run();
}

/// The Modify tools stood in three rows, taller than a big button, so the ribbon grew while a sketch was drawn.
#[test]
fn a_sketchs_ribbon_is_no_taller_than_the_other_tabs() {
    let name = |h: &Harness<BimApp>, panel: &str| h.get_by_label(&format!("{panel} ▾")).rect().top();
    for tool_name in ["Floor", "Ceiling", "Roof", "Filled Region", "Shaft"] {
        let mut h = wide(BOX);
        h.set_size(vec2(2600.0, 900.0));
        press(&mut h, "Architecture");
        h.run();
        let usual = name(&h, "Build");
        sketch(&mut h, tool_name);
        h.run();
        assert!(h.state().sketch.is_some(), "{tool_name} is sketched");
        assert_eq!(name(&h, "Modify"), usual, "{tool_name}");
        let mut rows: Vec<i32> = ["Align", "Offset", "Move", "Rotate", "Split Element", "Trim/Extend Multiple Elements"]
            .iter()
            .map(|l| h.get_by_label(l).rect().top().round() as i32)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        assert_eq!(rows.len(), 2, "{tool_name}: {rows:?}");
    }
}

#[test]
fn number_is_on_annotate_and_not_on_site() {
    let mut h = on_tab("Annotate");
    assert!(h.query_by_label("Number").is_some());
    press(&mut h, "Site");
    assert!(h.query_by_label("Number").is_none());
}

#[test]
fn toposolids_ways_are_rows_as_tall_as_import_toposurfaces() {
    let mut h = on_tab("Site");
    press(&mut h, "Import Toposurface");
    let tall = h.get_by_label("From LandXML…").rect().height();
    key(&mut h, Key::Escape);
    press(&mut h, "Toposolid");
    for way in ["By Sketch", "By Points"] {
        assert_eq!(h.get_by_label(way).rect().height(), tall, "{way}");
    }
}

#[test]
fn a_locations_name_stands_level_with_its_numbers() {
    let mut h = app(BOX);
    press(&mut h, "Manage");
    from_list(&mut h, "Project Location", "Location");
    let (name, east) = (h.get_by_label("Location 1 name").rect(), h.get_by_label("Location 1 east").rect());
    assert!((name.center().y - east.center().y).abs() < 0.6 && (name.height() - east.height()).abs() < 0.6, "{name:?} {east:?}");
}

#[test]
fn the_interfaces_colours_stand_one_under_another() {
    let mut h = app(BOX);
    h.set_size(vec2(1400.0, 1300.0));
    h.state_mut().settings_page = Some(crate::settings::Page::Interface);
    h.run();
    let left: Vec<f32> = swatches(&mut h).iter().map(|r| r.left()).collect();
    assert!(left.iter().all(|x| *x == left[0]), "{left:?}");
}

/// The colour buttons of Settings > User Interface, each named by its label, scrolled into view.
fn swatches(h: &mut Harness<BimApp>) -> Vec<egui::Rect> {
    let labels = ["Accent colour", "Panel colour", "Canvas colour", "Text colour"];
    h.get_by_role_and_label(Role::ColorWell, labels[3]).scroll_to_me();
    h.run();
    labels.iter().map(|l| h.get_by_role_and_label(Role::ColorWell, l).rect()).collect()
}

/// The dialogs and lists this PR touches, to look at: run with `BIMCRAFT_RIBBON_DUMP` a folder.
#[test]
fn dialog_pictures() {
    let Ok(folder) = std::env::var("BIMCRAFT_RIBBON_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (look, theme) in [("light", egui::ThemePreference::Light), ("dark", egui::ThemePreference::Dark)] {
        let mut h = app(BOX);
        h.set_size(vec2(1500.0, 860.0));
        h.ctx.set_theme(theme);
        h.run();
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{look}-{name}.png"))).unwrap();
        };
        press(&mut h, "Site");
        press(&mut h, "Toposolid");
        save(&mut h, "toposolid");
        key(&mut h, Key::Escape);
        press(&mut h, "Manage");
        from_list(&mut h, "Project Location", "Location");
        save(&mut h, "location");
        press(&mut h, "Cancel");
        h.state_mut().settings_page = Some(crate::settings::Page::Interface);
        h.run();
        swatches(&mut h);
        save(&mut h, "settings");
        h.state_mut().settings_page = None;
        press(&mut h, "Manage");
        press(&mut h, "Materials");
        for material in ["Bark", "Brick"] {
            press(&mut h, material);
            save(&mut h, &format!("materials-{material}"));
        }
        press(&mut h, "Cancel");
        sketch(&mut h, "Filled Region");
        save(&mut h, "region");
    }
}

#[test]
fn a_wide_name_breaks_at_a_space_or_after_a_slash() {
    assert_eq!(crate::two_lines("Visibility/Graphics"), ["Visibility/", "Graphics"]);
    assert_eq!(crate::two_lines("Project Information"), ["Project", "Information"]);
    assert_eq!(crate::two_lines("Видимость/Графика"), ["Видимость/", "Графика"]);
    assert_eq!(crate::two_lines("Extrusion"), ["Extrusion"]);
    assert_eq!(crate::two_lines("Trailing/"), ["Trailing/"]);
}

/// The tabs this groups, to look at: run with `BIMCRAFT_RIBBON_DUMP` a folder.
#[test]
fn ribbon_pictures() {
    let Ok(folder) = std::env::var("BIMCRAFT_RIBBON_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut h = on_tab("Annotate");
    h.set_size(vec2(2000.0, 420.0));
    for (look, theme, light_canvas) in [
        ("light", egui::ThemePreference::Light, false),
        ("dark", egui::ThemePreference::Dark, false),
        ("mixed", egui::ThemePreference::Dark, true),
    ] {
        h.ctx.set_theme(theme);
        h.state_mut().light_canvas = light_canvas;
        for tab in ["Annotate", "Structure", "Plumbing", "Insert", "View", "Manage", "PyAddins"] {
            press(&mut h, tab);
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{look}-{tab}.png"))).unwrap();
        }
        press(&mut h, "Annotate");
        press(&mut h, "More Tags");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{look}-more-tags.png"))).unwrap();
        key(&mut h, Key::Escape);
    }
}
