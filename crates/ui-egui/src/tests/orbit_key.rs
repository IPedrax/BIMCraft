//! The key that orbits a 3D view with the primary button (Settings > Graphics): a Mac's trackpad or mouse has no middle button, and
//! the middle button's own gesture (Shift and the middle button) is one macOS often does not report (⌥ and ⇧ together type a
//! character). Kept in the settings file.

use super::*;
use bimcraft_core::view3d::P3;

/// A point on the south wall's outer face (`BOX`'s walls are 200 mm thick about their lines), as `working3d.rs` uses.
const FACE: P3 = [5000.0, -100.0, 1500.0];

/// The Mac's ⌘, as a key event carries it: `mac_cmd` and `command` both set, and false off a Mac.
fn command() -> Modifiers {
    Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE }
}

/// A drag with `button` and `mods` between points on screen, in steps.
fn drag_with(h: &mut Harness<BimApp>, a: Pos2, b: Pos2, button: PointerButton, mods: Modifiers) {
    h.event(Event::ModifiersChanged(mods));
    h.hover_at(a);
    h.run();
    h.event(Event::PointerButton { pos: a, button, pressed: true, modifiers: mods });
    h.run();
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.event(Event::PointerMoved(a + (b - a) * t));
        h.run();
    }
    h.event(Event::PointerButton { pos: b, button, pressed: false, modifiers: mods });
    h.run();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
}

/// The sample box's 3D view, open.
fn view3d() -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    shortcut(&mut h, "3D");
    assert_eq!(h.state().sheet, Sheet::View3D);
    h
}

#[test]
fn the_orbit_key_and_the_primary_button_turn_the_3d_view() {
    let mut h = view3d();
    let before = h.state().orbit.camera.unwrap();
    let at = h.state().screen3(FACE);
    drag_with(&mut h, at, at + vec2(90.0, 40.0), PointerButton::Primary, command());
    let turned = h.state().orbit.camera.unwrap();
    assert!((turned.azimuth - before.azimuth).abs() > 10.0, "the key turns the view: {turned:?} from {before:?}");
    // With the key off, the primary button is the view's tools' again: a selection box, and no turn.
    h.state_mut().orbit_modifier = crate::orbit::OrbitModifier::Off;
    h.run();
    let before = h.state().orbit.camera;
    let at = h.state().screen3(FACE);
    drag_with(&mut h, at, at + vec2(90.0, 40.0), PointerButton::Primary, command());
    assert_eq!(h.state().orbit.camera, before, "off leaves the primary button to the tools");
    // The middle button is unchanged: Shift and the middle button orbit whatever the key is.
    let before = h.state().orbit.camera.unwrap();
    let at = h.state().screen3(FACE);
    drag_with(&mut h, at, at + vec2(90.0, 0.0), PointerButton::Middle, Modifiers::SHIFT);
    assert!((h.state().orbit.camera.unwrap().azimuth - before.azimuth).abs() > 10.0, "Shift and the middle button still orbit");
}

#[test]
fn the_orbit_key_is_the_users_kept_in_settings() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = app(BOX);
    h.state_mut().use_settings(file.clone());
    assert_eq!(h.state().orbit_modifier, crate::orbit::OrbitModifier::Command, "⌘ until the user picks another");
    h.state_mut().settings_page = Some(crate::settings::Page::Graphics);
    h.run();
    choose(&mut h, "Orbit with the primary button and", "Control ⌃");
    assert_eq!(h.state().orbit_modifier, crate::orbit::OrbitModifier::Control);
    press(&mut h, "Close");
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(kept["orbit_modifier"], "control");
    // Another window starts with it.
    let mut again = app("");
    again.state_mut().use_settings(file.clone());
    assert_eq!(again.state().orbit_modifier, crate::orbit::OrbitModifier::Control);
    // What is not a key keeps the default.
    std::fs::write(&file, r#"{"orbit_modifier": "hyper"}"#).unwrap();
    let mut fresh = app("");
    fresh.state_mut().use_settings(file.clone());
    assert_eq!(fresh.state().orbit_modifier, crate::orbit::OrbitModifier::Command);
}
