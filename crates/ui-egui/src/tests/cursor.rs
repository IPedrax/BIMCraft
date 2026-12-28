//! The pointer of a tool: over a view, a tool with a symbol keeps the system's arrow and its small symbol is drawn beside
//! it; a tool a symbol would only repeat shows the crosshair with a dot, alone; a tool that cuts shows the craft knife,
//! its tip the point that clicks; Modify leaves the pointer alone.
use super::*;
use crate::cursor::{Cursor, Picture, symbol_rect};
use crate::icons::Icon;
use egui::CursorIcon;

const WALLS: &str = r#"wall {"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000], [0, 0]]}
roof {"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "slope": 30}"#;

/// The pointer brought over a plan's point: where it is on screen.
fn over(h: &mut Harness<BimApp>, p: P2) -> Pos2 {
    let at = h.state().screen(p);
    for _ in 0..2 {
        h.hover_at(at);
        h.run();
    }
    at
}

fn system(h: &Harness<BimApp>) -> CursorIcon {
    h.output().platform_output.cursor_icon
}

fn picture(h: &Harness<BimApp>) -> Option<egui::CustomCursorImage> {
    h.output().platform_output.cursor_image.clone()
}

#[test]
fn modify_leaves_the_pointer_as_it_is() {
    let mut h = app(WALLS);
    over(&mut h, P2(3000.0, 2000.0));
    assert_eq!(h.state().pointer_shown(), None);
    assert_eq!((system(&h), picture(&h)), (CursorIcon::Default, None));
}

#[test]
fn a_tool_with_a_symbol_keeps_the_arrow_and_shows_its_symbol_beside_it() {
    let mut h = app(WALLS);
    shortcut(&mut h, "WA");
    let at = over(&mut h, P2(3000.0, 2000.0));
    let shown = h.state().pointer_shown().expect("the wall tool's pointer");
    assert_eq!(shown.cursor, Cursor::Symbol(Icon::Wall));
    assert_eq!(shown.symbol, Some(symbol_rect(at)), "the symbol beside the pointer");
    assert_eq!((system(&h), picture(&h)), (CursorIcon::Default, None), "the system's own arrow");
    // Escape back to Modify: the plain arrow again.
    key(&mut h, Key::Escape);
    over(&mut h, P2(3000.0, 2000.0));
    assert_eq!((h.state().pointer_shown(), system(&h)), (None, CursorIcon::Default));
}

#[test]
fn a_tool_a_symbol_would_only_repeat_shows_the_dotted_crosshair_alone() {
    let mut h = app(WALLS);
    h.state_mut().set_tool(Tool::Section(None));
    over(&mut h, P2(3000.0, 2000.0));
    let shown = h.state().pointer_shown().expect("Section's pointer");
    assert_eq!((shown.cursor, shown.symbol), (Cursor::Cross, None));
    let image = picture(&h).expect("the crosshair, a picture handed to the system");
    let (rgba, side, hotspot) = crate::cursor::image::draw(Picture::Cross, 1.0);
    assert_eq!((&image.rgba[..], image.size, image.hotspot), (&rgba[..], [side, side], hotspot));
    assert_eq!(system(&h), CursorIcon::Crosshair, "the system's crosshair where a window takes no picture");
    // The same picture every frame, so the window uploads it once.
    over(&mut h, P2(3100.0, 2000.0));
    assert!(std::sync::Arc::ptr_eq(&image.rgba, &picture(&h).expect("still the crosshair").rgba));
    // Back to Modify: the picture is taken back.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    over(&mut h, P2(3000.0, 2000.0));
    assert_eq!((h.state().tool.clone(), picture(&h), system(&h)), (Tool::Modify, None, CursorIcon::Default));
}

#[test]
fn split_shows_the_knife_alone_its_tip_the_point_that_clicks() {
    let mut h = app(WALLS);
    h.state_mut().set_tool(Tool::Split);
    over(&mut h, P2(3000.0, 2000.0));
    let shown = h.state().pointer_shown().expect("Split's pointer");
    assert_eq!((shown.cursor, shown.symbol), (Cursor::Knife, None));
    let image = picture(&h).expect("the knife, a picture handed to the system");
    let (rgba, _, hotspot) = crate::cursor::image::draw(Picture::Knife, 1.0);
    assert_eq!((&image.rgba[..], image.hotspot), (&rgba[..], hotspot));
}

#[test]
fn off_the_view_the_pointer_is_the_windows_own() {
    let mut h = app(WALLS);
    h.state_mut().set_tool(Tool::Section(None));
    over(&mut h, P2(3000.0, 2000.0));
    assert!(h.state().pointer_shown().is_some() && picture(&h).is_some());
    // Over the ribbon: no crosshair, no picture, no symbol.
    for _ in 0..2 {
        h.hover_at(pos2(300.0, 60.0));
        h.run();
    }
    assert_eq!((h.state().pointer_shown(), system(&h), picture(&h)), (None, CursorIcon::Default, None));
}

#[test]
fn the_symbol_can_be_turned_off() {
    let mut h = app(WALLS);
    h.state_mut().tool_symbol = false;
    shortcut(&mut h, "WA");
    over(&mut h, P2(3000.0, 2000.0));
    let shown = h.state().pointer_shown().expect("the wall tool's pointer");
    assert_eq!((shown.cursor, shown.symbol), (Cursor::Symbol(Icon::Wall), None));
    // The crosshair and the knife are pointers, not symbols: they stay.
    h.state_mut().set_tool(Tool::Split);
    over(&mut h, P2(3000.0, 2000.0));
    assert!(picture(&h).is_some());
}

#[test]
fn the_3d_view_shows_the_tools_pointer_too() {
    let mut h = app(WALLS);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Gutter);
    let at = h.state().screen3([3000.0, 2000.0, 0.0]);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    assert_eq!(h.state().pointer_shown().map(|s| s.cursor), Some(Cursor::Symbol(Icon::Gutter)));
}

#[test]
fn the_setting_is_kept() {
    let mut h = app(WALLS);
    let now = h.state().settings_now(egui::ThemePreference::Light);
    assert!(now.tool_symbol, "on from the start");
    let mut json = now.to_json();
    json["tool_symbol"] = false.into();
    assert!(!crate::settings::Settings::from_json(&json, now).tool_symbol);
    h.run();
}

/// Pictures of the pointers, for looking at (`BIMCRAFT_SHOTS=dir`, `--ignored`): each tool's symbol as the window
/// draws it, in the three looks. The system's pointer is not in a picture: `pointer.txt` says where it was.
#[test]
fn in_tiled_views_the_active_views_pointer_stands_whichever_view_draws_last() {
    let mut h = app(WALLS);
    let plan = h.state().sheet;
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.state_mut().tile_views();
    h.run();
    for active in [Sheet::View3D, plan] {
        h.state_mut().open_sheet(active);
        h.state_mut().set_tool(Tool::Split);
        h.run();
        let at = h.state().view_rect.center();
        for _ in 0..2 {
            h.hover_at(at);
            h.run();
        }
        assert_eq!(h.state().arrange, crate::dock::Arrange::Tile);
        assert_eq!(h.state().pointer_shown().map(|s| s.cursor), Some(Cursor::Knife), "{active:?}");
        assert!(picture(&h).is_some(), "the knife's picture over {active:?}");
    }
}

#[test]
fn the_start_page_takes_the_tools_picture_back() {
    let mut h = app(WALLS);
    h.state_mut().set_tool(Tool::Section(None));
    over(&mut h, P2(3000.0, 2000.0));
    assert!(picture(&h).is_some());
    h.state_mut().show_start_page();
    h.run();
    h.run();
    assert_eq!((picture(&h), system(&h)), (None, CursorIcon::Default));
}

#[test]
#[ignore = "writes pictures for a person to look at"]
fn cursor_shots() {
    let Some(dir) = std::env::var_os("BIMCRAFT_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).expect("the folder");
    // The pointers that are pictures, as the system is handed them, at one and two pixels a point.
    for (name, which) in [("cross", Picture::Cross), ("knife", Picture::Knife)] {
        for scale in [1.0, 2.0] {
            let (rgba, side, _) = crate::cursor::image::draw(which, scale);
            let image = image::RgbaImage::from_raw(u32::from(side), u32::from(side), rgba).expect("its pixels");
            image.save(dir.join(format!("pointer-{name}-{scale}x.png"))).expect("saved");
        }
    }
    let tools: [(&str, Tool); 8] = [
        ("wall", Tool::Wall(Vec::new())),
        ("door", Tool::Door),
        ("dimension", Tool::Dimension(bimcraft_core::dims::Placing::Aligned, Vec::new())),
        ("fascia", Tool::Fascia),
        ("align", Tool::Align(None)),
        ("text", Tool::Text),
        ("window", Tool::Window),
        ("tag", Tool::Tag),
    ];
    for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-light-canvas", true, true)] {
        for (name, tool) in &tools {
            let mut h = super::software::drawn(WALLS, crate::style::Profile::Rev, dark, light_canvas);
            h.state_mut().set_tool(tool.clone());
            let at = over(&mut h, P2(4200.0, 1500.0));
            std::fs::write(dir.join("pointer.txt"), format!("{} {}", at.x, at.y)).expect("written");
            h.set_render_cursor(false);
            let image = h.render().expect("a picture");
            image.save(dir.join(format!("{look}-{name}.png"))).expect("saved");
        }
    }
}
