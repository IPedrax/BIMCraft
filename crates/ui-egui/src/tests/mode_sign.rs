//! The sign of a sketch mode beyond its green tab: the ribbon in a muted green, a thin green frame round the view, and the
//! mode's name in the view's corner.

use super::*;

fn pixel(h: &mut Harness<BimApp>, at: egui::Pos2) -> [u8; 3] {
    let picture = h.render().unwrap();
    let ppp = h.ctx.pixels_per_point();
    let [r, g, b, _] = picture.get_pixel((at.x * ppp) as u32, (at.y * ppp) as u32).0;
    [r, g, b]
}

#[test]
fn a_sketch_is_named_and_leaving_it_takes_the_sign_away() {
    let mut h = wide(BOX);
    assert_eq!(h.state().mode_sign(), None, "no mode, no sign");
    h.state_mut().set_tool(Tool::Floor);
    h.run();
    let name = h.state().mode_sign().expect("a floor's sketch is a mode");
    assert!(!name.starts_with("Modify"), "the tag says the mode, not the tab's Modify | : {name}");
    assert!(h.state().context().is_some_and(|tab| tab.ends_with(&name)), "as the green tab names it: {name}");
    h.state_mut().cancel_sketch();
    h.run();
    assert_eq!(h.state().mode_sign(), None);
}

#[test]
fn a_placing_tool_is_no_mode() {
    let mut h = wide(BOX);
    h.state_mut().set_tool(Tool::Wall(Vec::new()));
    h.run();
    assert_eq!(h.state().mode_sign(), None, "a wall is placed, not finished");
}

#[test]
fn the_muted_green_is_a_little_of_the_tabs_green_over_the_panel() {
    use crate::mode_sign::muted;
    use egui::Color32;
    let green = Color32::from_rgb(0x4A, 0xDE, 0x80);
    // Light: 9 parts in a hundred. Dark: half as strong.
    assert_eq!(muted(Color32::WHITE, green, false), Color32::from_rgb(239, 252, 244));
    let dark = muted(Color32::from_rgb(30, 32, 40), green, true);
    assert_eq!(dark, Color32::from_rgb(32, 42, 44));
    // The plain black look keeps a tint that can be seen.
    let black = muted(Color32::BLACK, green, true);
    assert!(black.g() >= 14 && black.g() > black.r() && black.g() > black.b(), "{black:?}");
}

#[test]
fn in_a_sketch_the_ribbon_is_muted_green_and_the_view_has_a_green_frame() {
    let mut h = super::software::drawn(BOX, crate::style::Profile::Rev, false, false);
    h.run();
    let view = h.state().view_rect;
    // The ribbon's ground, just above its lower edge at the far right, and the view's left edge half way down.
    let ground = egui::pos2(view.right() - 30.0, 172.0);
    let edge = egui::pos2(view.left() + 1.0, view.center().y);
    let (plain, bare) = (pixel(&mut h, ground), pixel(&mut h, edge));
    h.state_mut().set_tool(Tool::Floor);
    h.run();
    h.run();
    let view = h.state().view_rect;
    let edge = egui::pos2(view.left() + 1.0, view.center().y);
    let (tinted, framed) = (pixel(&mut h, ground), pixel(&mut h, edge));
    assert_ne!(tinted, plain, "the ribbon changes");
    assert!(tinted[1] > tinted[0] && tinted[1] > tinted[2], "towards green: {tinted:?} from {plain:?}");
    assert_ne!(framed, bare, "the view's edge changes");
    assert!(i32::from(framed[1]) > i32::from(framed[0]) + 40, "to the tab's green: {framed:?}");
}

/// Screenshots for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui mode_sign_shots -- --ignored`.
#[test]
#[ignore]
fn mode_sign_shots() {
    use crate::style::{Profile, Scheme};
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let looks = [
        ("ribbon-light", Profile::Rev, false, false, false),
        ("ribbon-dark", Profile::Rev, true, false, false),
        ("ribbon-black", Profile::Rev, true, true, false),
        ("ribbon-dark-light-canvas", Profile::Rev, true, false, true),
        ("tools-light", Profile::BimCraft, false, false, false),
        ("tools-dark", Profile::BimCraft, true, false, false),
    ];
    for (name, profile, dark, black, light_canvas) in looks {
        let mut h = super::software::drawn(&format!("units {{\"length\": \"ft-in\"}}\n{BOX}"), profile, dark, light_canvas);
        if black {
            h.state_mut().scheme = Scheme::Amoled;
        }
        h.set_size(vec2(1600.0, 900.0));
        h.run();
        h.state_mut().set_tool(Tool::Floor);
        h.run();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("floor-sketch-{name}.png"))).unwrap();
    }
}
