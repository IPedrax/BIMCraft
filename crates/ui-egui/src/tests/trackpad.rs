//! A trackpad over a view (`scrolling.rs`): two fingers pan it and a pinch zooms it, a mouse's wheel zooms it, and Alt with the
//! primary button is the middle button; what two fingers do is the user's (Settings > Mouse and Trackpad).

use super::*;
use crate::scrolling::TwoFingers;
use crate::style::Profile;
use egui::{MouseWheelSource, Vec2};

const P: P2 = P2(2000.0, 1500.0);
const FAR: P2 = P2(4000.0, 1500.0);

/// A frame's events as the window hands them over: through the app's hook, then egui.
pub(super) fn window(h: &mut Harness<BimApp>, events: Vec<Event>) {
    let mut raw = egui::RawInput { events, ..Default::default() };
    let ctx = h.ctx.clone();
    h.state_mut().input_hook(&ctx, &mut raw);
    h.input_mut().events.append(&mut raw.events);
    h.run();
}

/// A scroll by `delta`, a trackpad's as a Mac gives it, in a gesture that has begun ([`lifted`] ends it).
pub(super) fn scroll(source: MouseWheelSource, unit: MouseWheelUnit, delta: Vec2) -> Vec<Event> {
    let step = |phase, delta| Event::MouseWheel { unit, delta, phase, modifiers: Modifiers::NONE, source };
    if source != MouseWheelSource::Trackpad {
        return vec![step(TouchPhase::Move, delta)];
    }
    vec![step(TouchPhase::Start, Vec2::ZERO), step(TouchPhase::Move, delta)]
}

/// The fingers leave the trackpad.
fn lifted(h: &mut Harness<BimApp>) {
    let (unit, source) = (MouseWheelUnit::Point, MouseWheelSource::Trackpad);
    window(h, vec![Event::MouseWheel { unit, delta: Vec2::ZERO, phase: TouchPhase::End, modifiers: Modifiers::NONE, source }]);
}

/// Where two points of the plan stand on screen.
fn stand(h: &Harness<BimApp>) -> [Pos2; 2] {
    [P, FAR].map(|p| h.state().screen(p))
}

/// The plan moved by `by` and kept its scale.
fn panned(before: [Pos2; 2], after: [Pos2; 2], by: Vec2) {
    for (a, b) in before.into_iter().zip(after) {
        assert!((b - a - by).length() < 0.5, "moved {:?}, not {by:?}", b - a);
    }
}

/// The plan drew closer and `P`, under the pointer, stayed.
fn zoomed(before: [Pos2; 2], after: [Pos2; 2]) {
    assert!((after[0] - before[0]).length() < 0.5, "about the pointer: {before:?}, {after:?}");
    assert!(after[1].x - after[0].x > (before[1].x - before[0].x) * 1.05, "closer: {before:?}, {after:?}");
}

/// A plan with the pointer over `P`.
fn plan() -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    let at = h.state().screen(P);
    window(&mut h, vec![Event::PointerMoved(at)]);
    h
}

#[test]
fn two_fingers_pan_a_plan_where_the_system_tells_them_from_a_wheel() {
    use MouseWheelSource::{Momentum, Trackpad, Unknown, Wheel};
    let mut h = plan();
    // A Mac's fingers, their momentum, and Wayland's fingers, which come in points.
    for source in [Trackpad, Momentum, Unknown] {
        let before = stand(&h);
        window(&mut h, scroll(source, MouseWheelUnit::Point, vec2(30.0, -20.0)));
        panned(before, stand(&h), vec2(30.0, -20.0));
        window(&mut h, scroll(source, MouseWheelUnit::Point, vec2(-30.0, 20.0)));
    }
    // A wheel, on a Mac and everywhere else: it zooms, after fingers too.
    for source in [Wheel, Unknown] {
        let at = h.state().screen(P);
        window(&mut h, vec![Event::PointerMoved(at)]);
        let before = stand(&h);
        window(&mut h, scroll(source, MouseWheelUnit::Line, vec2(0.0, 1.0)));
        zoomed(before, stand(&h));
    }
}

#[test]
fn a_pinch_zooms_a_plan() {
    let mut h = plan();
    let before = stand(&h);
    window(&mut h, vec![Event::Zoom(1.2)]);
    zoomed(before, stand(&h));
}

#[test]
fn two_fingers_zoom_where_the_user_says_and_a_wheel_always_does() {
    let mut h = plan();
    h.state_mut().two_fingers = TwoFingers::Zoom;
    h.run();
    let before = stand(&h);
    window(&mut h, scroll(MouseWheelSource::Trackpad, MouseWheelUnit::Point, vec2(0.0, 40.0)));
    zoomed(before, stand(&h));
    for two in TwoFingers::ALL {
        h.state_mut().two_fingers = two;
        h.run();
        // A whole notch, and a free-spinning wheel's part of one.
        for notch in [1.0, 0.25] {
            let before = stand(&h);
            window(&mut h, scroll(MouseWheelSource::Unknown, MouseWheelUnit::Line, vec2(0.0, notch)));
            let after = stand(&h);
            assert!((after[0] - before[0]).length() < 0.5, "{two:?}: about the pointer");
            assert!(after[1].x - after[0].x > (before[1].x - before[0].x) * 1.02, "{two:?}: a wheel zooms");
        }
    }
}

/// A driver that smooths a wheel gives a Mac precise steps, which come as a trackpad's but belong to no gesture.
#[test]
fn a_smoothed_wheel_on_a_mac_zooms() {
    let mut h = plan();
    for left in [false, true] {
        window(&mut h, scroll(MouseWheelSource::Trackpad, MouseWheelUnit::Point, vec2(0.0, 20.0)));
        if left {
            // The window lost the gesture before it ended.
            window(&mut h, vec![Event::WindowFocused(false)]);
            window(&mut h, vec![Event::WindowFocused(true)]);
        } else {
            lifted(&mut h);
        }
        let at = h.state().screen(P);
        window(&mut h, vec![Event::PointerMoved(at)]);
        let before = stand(&h);
        let (unit, delta, source) = (MouseWheelUnit::Point, vec2(0.0, 20.0), MouseWheelSource::Trackpad);
        window(&mut h, vec![Event::MouseWheel { unit, delta, phase: TouchPhase::Move, modifiers: Modifiers::NONE, source }]);
        zoomed(before, stand(&h));
    }
}

#[test]
fn alt_and_the_primary_button_pan_a_plan_and_leave_its_tools_alone() {
    let mut h = plan();
    let elements = h.state().session.model.elements.len();
    let alt = Modifiers::ALT;
    let press = |pos, pressed, modifiers| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
    let hand = |h: &mut Harness<BimApp>| {
        let (before, from) = (stand(h), h.state().screen(P));
        window(h, vec![Event::PointerMoved(from)]);
        window(h, vec![press(from, true, alt)]);
        for t in [0.5, 1.0] {
            window(h, vec![Event::PointerMoved(from + vec2(80.0, 40.0) * t)]);
        }
        // Alt let go first: the button is still the middle one.
        window(h, vec![press(from + vec2(80.0, 40.0), false, Modifiers::NONE)]);
        panned(before, stand(h), vec2(80.0, 40.0));
    };
    hand(&mut h);
    assert!(h.state().selection.is_empty(), "nothing picked");
    // With a tool in hand, no wall is begun.
    shortcut(&mut h, "WA");
    let tool = h.state().tool.clone();
    hand(&mut h);
    assert_eq!(h.state().tool, tool, "the wall tool waits for its first point");
    assert_eq!(h.state().session.model.elements.len(), elements);
    // Without Alt the primary button is the tool's again.
    let at = h.state().screen(P);
    window(&mut h, vec![Event::PointerMoved(at)]);
    window(&mut h, vec![press(at, true, Modifiers::NONE), press(at, false, Modifiers::NONE)]);
    assert_ne!(h.state().tool, tool, "a click begins the wall");
}

#[test]
fn alt_and_a_click_on_a_button_is_a_click() {
    let mut h = plan();
    let at = h.get_by_label("Default 3D View").rect().center();
    window(&mut h, vec![Event::PointerMoved(at)]);
    let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::ALT };
    window(&mut h, vec![press(true), press(false)]);
    assert_eq!(h.state().sheet, Sheet::View3D);
}

#[test]
fn what_two_fingers_do_is_kept_in_settings() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = app(BOX);
    h.state_mut().use_settings(file.clone());
    assert_eq!(h.state().two_fingers, TwoFingers::Pan);
    h.state_mut().settings_page = Some(crate::settings::Page::Hand);
    h.run();
    choose(&mut h, "Two fingers on a trackpad", "Zoom");
    assert_eq!(h.state().two_fingers, TwoFingers::Zoom);
    press(&mut h, "Close");
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(kept["two_fingers"], "zoom");
    let mut again = app("");
    again.state_mut().use_settings(file);
    assert_eq!(again.state().two_fingers, TwoFingers::Zoom);
}

/// The page to look at: `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui trackpad_shots -- --ignored`.
#[test]
#[ignore = "writes pictures for people"]
fn trackpad_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for profile in [Profile::BimCraft, Profile::Rev] {
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let mut h = harness(BOX, 0.25, profile);
            h.set_size(vec2(1280.0, 800.0));
            h.ctx.set_theme(theme);
            h.state_mut().settings_page = Some(crate::settings::Page::Hand);
            h.run();
            h.render().unwrap().save(format!("{folder}/{profile:?}-{theme:?}.png")).unwrap();
        }
    }
}

#[test]
fn two_fingers_pan_the_3d_view_and_a_wheel_and_a_pinch_zoom_it() {
    let mut h = app(BOX);
    shortcut(&mut h, "3D");
    let face = [5000.0, -100.0, 1500.0];
    let at = h.state().screen3(face);
    window(&mut h, vec![Event::PointerMoved(at)]);
    let before = h.state().orbit.camera.unwrap();
    window(&mut h, scroll(MouseWheelSource::Trackpad, MouseWheelUnit::Point, vec2(30.0, -20.0)));
    let after = h.state().orbit.camera.unwrap();
    assert_eq!((after.azimuth, after.elevation, after.scale), (before.azimuth, before.elevation, before.scale), "only moved");
    let moved = h.state().screen3(face) - at;
    assert!((moved - vec2(30.0, -20.0)).length() < 1.0, "follows the fingers: {moved:?}");
    for events in [scroll(MouseWheelSource::Unknown, MouseWheelUnit::Line, vec2(0.0, 1.0)), vec![Event::Zoom(1.2)]] {
        let before = h.state().orbit.camera.unwrap();
        window(&mut h, events);
        assert!(h.state().orbit.camera.unwrap().scale > before.scale * 1.05, "closer");
    }
}

#[test]
fn two_fingers_and_alt_with_a_drag_pan_the_other_flat_views() {
    let mut h = app(&format!("{BOX}\nsheet {{\"number\": \"T1\", \"name\": \"Trackpad\"}}\ndrafting_view {{\"name\": \"Detail\"}}"));
    let paper = find(&h, |e| matches!(e, Element::Sheet(s) if s.number == "T1"));
    let detail = find(&h, |e| matches!(e, Element::DraftingView(_)));
    let level = find(&h, |e| matches!(e, Element::Level(_)));
    for (sheet, id) in [(Sheet::Ceiling(level), level), (Sheet::Paper(paper), paper), (Sheet::Drafting(detail), detail)] {
        h.state_mut().open_sheet(sheet);
        h.run();
        let c = h.state().canvas.rect.center();
        window(&mut h, vec![Event::PointerMoved(c)]);
        let middle = |h: &Harness<BimApp>| h.state().canvas.current_view(id).map(|v| (v.cx * v.scale, v.cy * v.scale)).unwrap();
        let (x, y) = middle(&h);
        window(&mut h, scroll(MouseWheelSource::Trackpad, MouseWheelUnit::Point, vec2(30.0, -20.0)));
        let (x1, y1) = middle(&h);
        assert!((x1 - x + 30.0).abs() < 0.5 && (y1 - y + 20.0).abs() < 0.5, "{sheet:?}: {:?}", (x1 - x, y1 - y));
        let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::ALT };
        window(&mut h, vec![press(c, true)]);
        window(&mut h, vec![Event::PointerMoved(c + vec2(30.0, -20.0))]);
        window(&mut h, vec![press(c + vec2(30.0, -20.0), false)]);
        let (x2, y2) = middle(&h);
        assert!((x2 - x1 + 30.0).abs() < 0.5 && (y2 - y1 + 20.0).abs() < 0.5, "{sheet:?}, Alt: {:?}", (x2 - x1, y2 - y1));
    }
}

#[test]
fn shift_and_two_fingers_orbit_the_3d_view_both_ways() {
    let mut h = app(BOX);
    shortcut(&mut h, "3D");
    let face = [5000.0, -100.0, 1500.0];
    let at = h.state().screen3(face);
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    window(&mut h, vec![Event::PointerMoved(at)]);
    let before = h.state().orbit.camera.unwrap();
    let mut fingers = scroll(MouseWheelSource::Trackpad, MouseWheelUnit::Point, vec2(40.0, 20.0));
    for event in &mut fingers {
        if let Event::MouseWheel { modifiers, .. } = event {
            *modifiers = Modifiers::SHIFT;
        }
    }
    window(&mut h, fingers);
    let turned = h.state().orbit.camera.unwrap();
    assert!((turned.azimuth - before.azimuth).abs() > 10.0, "round: {turned:?} from {before:?}");
    assert!((turned.elevation - before.elevation).abs() > 5.0, "and up: {turned:?} from {before:?}");
    assert_eq!(turned.scale, before.scale);
    assert!((h.state().screen3(face) - at).length() < 3.0, "about the point under the pointer");
}

fn mac_wheel(source: MouseWheelSource, phase: TouchPhase, delta: Vec2, modifiers: Modifiers) -> Event {
    Event::MouseWheel { unit: MouseWheelUnit::Point, delta, phase, modifiers, source }
}

fn mac_scroll(h: &mut Harness<BimApp>, source: MouseWheelSource, phase: TouchPhase, delta: Vec2, modifiers: Modifiers) {
    window(h, vec![Event::ModifiersChanged(modifiers), mac_wheel(source, phase, delta, modifiers)]);
}

#[test]
fn shift_trackpad_orbit_keeps_the_selected_wall_at_its_screen_position() {
    let mut h = app(BOX);
    shortcut(&mut h, "3D");
    let wall = *h.state().session.model.elements.iter().find(|(_, element)| element.category() == "wall").unwrap().0;
    let scene = bimcraft_core::view3d::Scene::new(&h.state().session.model);
    let (lo, hi) = scene.extent_of(&[wall]).unwrap();
    let pivot = std::array::from_fn(|i| (lo[i] + hi[i]) / 2.0);
    let at = h.state().orbit.rect.center();
    h.state_mut().selection = vec![wall];
    window(&mut h, vec![Event::PointerMoved(at)]);
    let before = h.state().orbit.camera.unwrap();
    let screen = h.state().screen3(pivot);
    assert!((screen - at).length() > 15.0);
    mac_scroll(&mut h, MouseWheelSource::Trackpad, TouchPhase::Start, Vec2::ZERO, Modifiers::SHIFT);
    mac_scroll(&mut h, MouseWheelSource::Trackpad, TouchPhase::Move, vec2(40.0, 20.0), Modifiers::SHIFT);
    let after = h.state().orbit.camera.unwrap();
    assert!((after.azimuth - before.azimuth).abs() > 10.0);
    assert_eq!(after.scale, before.scale);
    let after_screen = h.state().screen3(pivot);
    assert!((after_screen - screen).length() < 1.0, "the visible pivot moved from {screen:?} to {after_screen:?}");
    assert_eq!(h.state().selection, vec![wall]);
}

#[test]
fn mac_trackpad_orbit_does_not_turn_into_a_pan_after_shift_is_released() {
    let mut h = app(BOX);
    shortcut(&mut h, "3D");
    let at = h.state().orbit.rect.center();
    window(&mut h, vec![Event::PointerMoved(at)]);
    let delta = vec2(40.0, 20.0);
    mac_scroll(&mut h, MouseWheelSource::Trackpad, TouchPhase::Start, Vec2::ZERO, Modifiers::SHIFT);
    mac_scroll(&mut h, MouseWheelSource::Trackpad, TouchPhase::Move, delta, Modifiers::SHIFT);
    let before_release = h.state().orbit.camera.unwrap();
    // Scroll events on both sides of the modifier change can come in one frame.
    window(
        &mut h,
        vec![
            mac_wheel(MouseWheelSource::Trackpad, TouchPhase::Move, delta, Modifiers::SHIFT),
            Event::ModifiersChanged(Modifiers::NONE),
            mac_wheel(MouseWheelSource::Trackpad, TouchPhase::Move, delta, Modifiers::NONE),
        ],
    );
    let turned = h.state().orbit.camera.unwrap();
    assert!((turned.azimuth - before_release.azimuth).abs() > 10.0, "only the scroll with Shift continues the turn");
    mac_scroll(&mut h, MouseWheelSource::Trackpad, TouchPhase::Move, delta, Modifiers::NONE);
    assert_eq!(h.state().orbit.camera.unwrap(), turned, "releasing Shift in the same gesture leaves the view alone");
    lifted(&mut h);
    mac_scroll(&mut h, MouseWheelSource::Momentum, TouchPhase::Move, delta, Modifiers::NONE);
    assert_eq!(h.state().orbit.camera.unwrap(), turned, "an orbit does not coast as a pan");

    window(&mut h, scroll(MouseWheelSource::Trackpad, MouseWheelUnit::Point, delta));
    let panned = h.state().orbit.camera.unwrap();
    assert_ne!(panned.target, turned.target, "the next gesture can pan");
    lifted(&mut h);
    mac_scroll(&mut h, MouseWheelSource::Momentum, TouchPhase::Move, delta, Modifiers::SHIFT);
    let coasted = h.state().orbit.camera.unwrap();
    assert_ne!(coasted.target, panned.target, "pan momentum is preserved");
    assert_eq!((coasted.azimuth, coasted.elevation, coasted.scale), (panned.azimuth, panned.elevation, panned.scale));
}

#[test]
fn two_fingers_pan_a_plan_without_finishing_its_wall_chain() {
    let mut h = plan();
    shortcut(&mut h, "WA");
    click(&mut h, P);
    let Tool::Wall(points) = &h.state().tool else { panic!("wall tool") };
    let points = points.clone();
    assert_eq!(points.len(), 1);
    let model = Arc::clone(&h.state().session.model);
    let before = stand(&h);
    let at = before[0];
    window(&mut h, vec![Event::PointerMoved(at)]);
    let offset = vec2(35.0, 24.0);
    window(&mut h, scroll(MouseWheelSource::Trackpad, MouseWheelUnit::Point, offset));
    lifted(&mut h);
    panned(before, stand(&h), offset);
    assert!(Arc::ptr_eq(&model, &h.state().session.model));
    assert!(matches!(&h.state().tool, Tool::Wall(current) if *current == points));
    assert!(h.state().selection.is_empty());
    let count = walls(&h).len();
    click(&mut h, FAR);
    assert_eq!(walls(&h).len(), count + 1);
}
