//! The ribbon's large icons: in the accent's colours, faded when a button is off, and in their own ink where it says something.

use egui::{Color32, Rect, pos2, vec2};
use egui_kittest::Harness;

use super::*;

/// A button's icon in the picture: the pixels of the 32 points over its name.
fn icon_of(h: &mut Harness<BimApp>, label: &str) -> Vec<Color32> {
    let button = named_node(h, label).rect();
    let ppp = h.ctx.pixels_per_point();
    let picture = h.render().unwrap();
    let cell = Rect::from_center_size(pos2(button.center().x, button.top() + 18.0), vec2(28.0, 28.0));
    let at = |v: f32| (v * ppp) as u32;
    (at(cell.top())..at(cell.bottom()))
        .flat_map(|y| (at(cell.left())..at(cell.right())).map(move |x| (x, y)))
        .map(|(x, y)| picture.get_pixel(x, y).0)
        .map(|[r, g, b, _]| Color32::from_rgb(r, g, b))
        .collect()
}

fn has(pixels: &[Color32], [r, g, b]: [u8; 3]) -> bool {
    pixels.iter().any(|p| p.r().abs_diff(r) < 6 && p.g().abs_diff(g) < 6 && p.b().abs_diff(b) < 6)
}

#[test]
fn a_ribbon_icon_is_shaded_in_the_accent_and_changes_with_it() {
    let mut h = app("");
    h.ctx.set_theme(egui::ThemePreference::Dark);
    h.run();
    let blue = icon_of(&mut h, "Wall");
    assert!(has(&blue, [0x81, 0xAC, 0xFF]) && has(&blue, [0x94, 0xA2, 0xBC]), "the wall's face in the accent, its top grey");
    h.state_mut().accent = Some([0x2F, 0xA8, 0x66]);
    h.run();
    let green = icon_of(&mut h, "Wall");
    assert!(!has(&green, [0x81, 0xAC, 0xFF]) && has(&green, [0x2F, 0xA8, 0x66]));
}

#[test]
fn finish_and_cancel_keep_their_green_and_red() {
    let mut h = app("");
    h.ctx.set_theme(egui::ThemePreference::Light);
    press(&mut h, "Floor");
    h.run();
    let (finish, cancel) = (icon_of(&mut h, "Finish Edit Mode"), icon_of(&mut h, "Cancel Edit Mode"));
    let over = |a: u8, b: u8, c: u8| i32::from(a) - i32::from(b.max(c)) > 40;
    assert!(finish.iter().any(|p| over(p.g(), p.r(), p.b())), "Finish's tick is green");
    assert!(cancel.iter().any(|p| over(p.r(), p.g(), p.b())), "Cancel's cross is red");
}

/// The ribbon in the three looks and some accents, to look at: run with `BIMCRAFT_ICONS_DUMP` a folder.
#[test]
fn the_ribbons_icons_in_every_look() {
    let Ok(folder) = std::env::var("BIMCRAFT_ICONS_DUMP") else { return };
    let folder = std::path::Path::new(&folder);
    std::fs::create_dir_all(folder).unwrap();
    let looks = [
        ("light", false, false, None),
        ("dark", true, false, None),
        ("dark-ui-light-canvas", true, true, None),
        ("dark-orange", true, false, Some([0xE8, 0x86, 0x2E])),
        ("light-green", false, false, Some([0x2F, 0xA8, 0x66])),
    ];
    for (name, dark, light_canvas, accent) in looks {
        let mut h = app("");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        (h.state_mut().light_canvas, h.state_mut().accent) = (light_canvas, accent);
        h.set_size(vec2(1700.0, 700.0));
        for tab in ["Architecture", "Structure", "Annotate", "Site", "Modify"] {
            press(&mut h, tab);
            h.run();
            h.render().unwrap().save(folder.join(format!("{name}-{tab}.png"))).unwrap();
        }
        press(&mut h, "Architecture");
        press(&mut h, "Floor");
        h.run();
        h.render().unwrap().save(folder.join(format!("{name}-sketch.png"))).unwrap();
    }
}
