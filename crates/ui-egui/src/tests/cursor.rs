//! The pointer of a tool: over a view, the system's cursor takes the shape the tool in hand says (the arrow to pick, a
//! crosshair for points, the text bar to type) and the tool's small symbol is drawn beside it; Modify leaves it alone.
use super::*;
use crate::cursor::{Cursor, Pointer, symbol_rect};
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

#[test]
fn modify_leaves_the_pointer_as_it_is() {
    let mut h = app(WALLS);
    over(&mut h, P2(3000.0, 2000.0));
    assert_eq!(h.state().pointer_shown(), None);
    assert_eq!(system(&h), CursorIcon::Default);
}

#[test]
fn a_tool_that_takes_points_shows_a_crosshair_and_its_symbol_beside_it() {
    let mut h = app(WALLS);
    shortcut(&mut h, "WA");
    let at = over(&mut h, P2(3000.0, 2000.0));
    let shown = h.state().pointer_shown().expect("the wall tool's pointer");
    assert_eq!(shown.cursor, Cursor { pointer: Pointer::Cross, symbol: Some(Icon::Wall) });
    assert_eq!(shown.symbol, Some(symbol_rect(at)), "the symbol beside the pointer");
    assert_eq!(system(&h), CursorIcon::Crosshair);
    // Escape back to Modify: the plain arrow again.
    key(&mut h, Key::Escape);
    over(&mut h, P2(3000.0, 2000.0));
    assert_eq!((h.state().pointer_shown(), system(&h)), (None, CursorIcon::Default));
}

#[test]
fn a_tool_that_picks_keeps_the_arrow_and_shows_its_symbol() {
    let mut h = app(WALLS);
    h.state_mut().set_tool(Tool::Split);
    over(&mut h, P2(3000.0, 2000.0));
    let shown = h.state().pointer_shown().expect("Split's pointer");
    assert_eq!(shown.cursor, Cursor::picks(Icon::CraftKnife));
    assert!(shown.symbol.is_some());
    assert_eq!(system(&h), CursorIcon::Default);
}

#[test]
fn the_text_tool_shows_the_text_bar() {
    let mut h = app(WALLS);
    h.state_mut().set_tool(Tool::Text);
    over(&mut h, P2(3000.0, 2000.0));
    assert_eq!(h.state().pointer_shown().map(|s| s.cursor), Some(Cursor::types(Icon::Text)));
    assert_eq!(system(&h), CursorIcon::Text);
}

#[test]
fn off_the_view_the_pointer_is_the_windows_own() {
    let mut h = app(WALLS);
    shortcut(&mut h, "WA");
    over(&mut h, P2(3000.0, 2000.0));
    assert!(h.state().pointer_shown().is_some());
    // Over the ribbon: no crosshair, no symbol.
    for _ in 0..2 {
        h.hover_at(pos2(300.0, 60.0));
        h.run();
    }
    assert_eq!((h.state().pointer_shown(), system(&h)), (None, CursorIcon::Default));
}

#[test]
fn the_symbol_can_be_turned_off_and_the_shape_stays() {
    let mut h = app(WALLS);
    h.state_mut().tool_symbol = false;
    shortcut(&mut h, "WA");
    over(&mut h, P2(3000.0, 2000.0));
    let shown = h.state().pointer_shown().expect("the wall tool's pointer");
    assert_eq!((shown.cursor.pointer, shown.symbol), (Pointer::Cross, None));
    assert_eq!(system(&h), CursorIcon::Crosshair);
}

#[test]
fn a_line_tool_carries_the_shape_the_draw_panel_has_picked() {
    let mut h = app(WALLS);
    h.state_mut().set_tool(Tool::DetailLine(Vec::new()));
    over(&mut h, P2(3000.0, 2000.0));
    assert_eq!(h.state().pointer_shown().map(|s| s.cursor), Some(Cursor::points(Icon::Line)));
    h.state_mut().set_shape(crate::draw::Target::Detail, crate::draw::Shape::Rectangle);
    over(&mut h, P2(3000.0, 2000.0));
    assert_eq!(h.state().pointer_shown().map(|s| s.cursor), Some(Cursor::points(Icon::Rectangle)));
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
    assert_eq!(h.state().pointer_shown().map(|s| s.cursor), Some(Cursor::picks(Icon::Gutter)));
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
#[ignore = "writes pictures for a person to look at"]
fn cursor_shots() {
    let Some(dir) = std::env::var_os("BIMCRAFT_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).expect("the folder");
    let tools: [(&str, Tool); 8] = [
        ("wall", Tool::Wall(Vec::new())),
        ("door", Tool::Door),
        ("dimension", Tool::Dimension(bimcraft_core::dims::Placing::Aligned, Vec::new())),
        ("split", Tool::Split),
        ("align", Tool::Align(None)),
        ("text", Tool::Text),
        ("section", Tool::Section(None)),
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
