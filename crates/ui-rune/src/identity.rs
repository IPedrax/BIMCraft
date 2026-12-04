//! What the desktop knows the app by, as `apps/bimcraft` tells it for the egui window: the app id (Wayland's `app_id` and X11's window
//! class, which a Linux desktop matches to the `.desktop` file of that name for the launcher and its icon) and the logo the window
//! shows in its title bar and the taskbar.

/// The window's app id, also the `.desktop` file's name and its `StartupWMClass`, the Flatpak's id and the macOS bundle's identifier.
pub const APP_ID: &str = "io.github.ipedrax.bimcraft";

/// The logo as a PNG, which Rune decodes (256 pixels is what it asks of one).
#[cfg_attr(target_os = "macos", allow(dead_code))]
const ICON: &[u8] = include_bytes!("../../../assets/app-icon/bimcraft-256.png");

/// Tells Rune the app id and the icon, before the window opens (each window opened after takes them).
pub fn apply() {
    rune::set_app_id(APP_ID);
    // macOS shows the bundle's own icon in the Dock, as it does for the egui app; setting one here would replace it.
    #[cfg(not(target_os = "macos"))]
    let _ = rune::set_app_icon_choice(rune::AppIcon::Image(ICON.to_vec()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_id_is_the_one_the_launcher_names() {
        let desktop = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/linux/io.github.ipedrax.bimcraft.desktop");
        let text = std::fs::read_to_string(desktop).unwrap();
        assert!(desktop.ends_with(&format!("{APP_ID}.desktop")));
        assert!(text.lines().any(|l| l == format!("StartupWMClass={APP_ID}")), "{text}");
    }

    #[test]
    fn the_icon_is_a_256_pixel_png() {
        assert_eq!(ICON.get(..8), Some(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..]));
        // IHDR: width and height, big-endian, after the length and the name of the first chunk.
        let side = |at: usize| ICON.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
        assert_eq!((side(16), side(20)), (Some(256), Some(256)));
    }
}
