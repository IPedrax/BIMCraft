//! The family window's {3D} driven as a person drives it, headless: Rune's `Runtime` on the app's real state and view, with the window's
//! poll and frames of 0.2 s so the threads' answers come in. The picture arrives, a click on the piece selects it, the view control bars
//! reach the document, and the two letters of a shortcut are the document's.

use std::time::Duration;

use bimcraft_core::family::Category;
use bimcraft_core::family::select::Picked;
use bimcraft_core::graphics::Detail;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::App;
use crate::ui::family::tests::find_on_ribbon;
use crate::ui::{on_key, poll, view};

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 900.0), Env::new(true, 1.0));
    rt.on_key = Some(on_key);
    rt.poll = Some(poll);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt.update(|s, _| {
        s.new_family(Category::Furniture);
    });
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let at = find_on_ribbon(rt, key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.2);
    }
}

/// Frames of 0.2 s, with a moment between them for the threads, until `done` says what was made is what a test wants.
fn until(rt: &mut Runtime<App>, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..1000 {
        rt.frame(0.2);
        if done(&rt.state) {
            for _ in 0..3 {
                rt.frame(0.2);
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{what} never happened: {:?}", rt.state.families.active_doc().map(|d| (d.scene.error.clone(), d.scene.orbit.error.clone())));
}

fn pictured(s: &App) -> bool {
    s.families.active_doc().is_some_and(|d| d.scene.orbit.frame.is_some() && d.scene.staged.is_some() && !d.scene.busy())
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

/// A window with {3D} shown and its picture made.
fn shown() -> Runtime<App> {
    let mut rt = window();
    tap(&mut rt, "family-view-3d");
    until(&mut rt, "the picture", pictured);
    rt
}

/// The point `q` of the picture as a window point: the canvas's middle is what `find` gives, and its size is what the layout told the camera.
fn on_canvas(rt: &Runtime<App>, q: (f32, f32)) -> (f32, f32) {
    let (cx, cy) = rt.find("family3d").expect("the canvas");
    let (w, h) = rt.state.families.active_doc().map_or((0.0, 0.0), |d| d.scene.orbit.size);
    (cx - w / 2.0 + q.0, cy - h / 2.0 + q.1)
}

fn middle(rt: &Runtime<App>) -> (f32, f32) {
    let cam = rt.state.families.active_doc().and_then(|d| d.scene.camera()).expect("a picture");
    let (x, y, _) = cam.project([0.0, 0.0, 375.0]);
    on_canvas(rt, (x as f32, y as f32))
}

fn click(rt: &mut Runtime<App>, at: (f32, f32)) {
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.2);
    }
}

#[test]
fn the_seventh_view_shows_the_picture_and_a_click_on_the_piece_selects_it() {
    let mut rt = window();
    assert!(rt.find("family-view-3d").is_some() && rt.find("family3d").is_none() && rt.find("family-canvas").is_some());
    tap(&mut rt, "family-view-3d");
    assert!(rt.find("family3d").is_some() && rt.find("family-canvas").is_none(), "{{3D}} takes the canvas's place");
    until(&mut rt, "the picture", pictured);
    assert!(rt.find("family3d-note").is_none() && rt.find("family3d-picture").is_some());
    let at = middle(&rt);
    click(&mut rt, at);
    assert_eq!(rt.state.families.active_doc().map(|d| d.selection.items().to_vec()), Some(vec![Picked::Form(0)]));
    assert_eq!(text_of(&rt, "family-selected-value").as_deref(), Some("1"));
    let nothing = on_canvas(&rt, (2.0, 2.0));
    click(&mut rt, nothing);
    assert_eq!(text_of(&rt, "family-selected-value").as_deref(), Some("0"), "a click on nothing lets go");
    // A plan is one button away, and {3D} again.
    tap(&mut rt, "family-view-1");
    assert!(rt.find("family-canvas").is_some() && rt.find("family3d").is_none());
}

#[test]
fn the_pointer_over_the_piece_tints_it_and_a_drag_turns_the_camera_and_selects_nothing() {
    let mut rt = shown();
    let at = middle(&rt);
    rt.pointer_move(at.0, at.1);
    rt.frame(0.2);
    assert_eq!(rt.state.families.active_doc().and_then(|d| d.scene.hover), Some(bimcraft_core::family::views::Part::Form(0)));
    let before = rt.state.families.active_doc().and_then(|d| d.scene.orbit.camera).expect("a camera");
    rt.pointer_down(at.0, at.1);
    for k in 1..=4 {
        rt.pointer_move(at.0 + 20.0 * k as f32, at.1 + 5.0 * k as f32);
        rt.frame(0.2);
    }
    rt.pointer_up(at.0 + 80.0, at.1 + 20.0);
    rt.frame(0.2);
    let after = rt.state.families.active_doc().and_then(|d| d.scene.orbit.camera).expect("a camera");
    assert!((after.azimuth - before.azimuth).abs() > 10.0, "turned: {} from {}", after.azimuth, before.azimuth);
    assert_eq!(text_of(&rt, "family-selected-value").as_deref(), Some("0"), "a drag selects nothing");
}

#[test]
fn the_control_bars_set_the_detail_level_preview_visibility_and_what_is_hidden_for_now() {
    let mut rt = shown();
    for d in Detail::ALL {
        assert!(find_on_ribbon(&mut rt, &format!("family-detail-{}", d.name().to_lowercase())).is_some(), "{d:?}");
    }
    tap(&mut rt, "family-detail-coarse");
    assert_eq!(rt.state.families.active_doc().map(|d| d.scene.display.detail), Some(Detail::Coarse));
    assert!(rt.find("family-frame-preview").is_none() && rt.find("family-frame-temp").is_none());
    tap(&mut rt, "family-preview");
    assert!(rt.find("family-frame-preview").is_some() && rt.find("family-banner-preview").is_some(), "the orange frame and its name");
    // Nothing selected: the status bar says why, and nothing is hidden.
    tap(&mut rt, "family-hide-element");
    assert_eq!(rt.state.message.as_deref(), Some("select what to hide or isolate first"));
    assert!(rt.find("family-frame-temp").is_none());
    let at = middle(&rt);
    click(&mut rt, at);
    tap(&mut rt, "family-isolate-element");
    assert!(rt.find("family-frame-temp").is_some() && rt.find("family-temp-note").is_some(), "the cyan frame and its note");
    assert_eq!(text_of(&rt, "family-temp-note").as_deref(), Some("Temporary Hide/Isolate (HR resets)"));
    tap(&mut rt, "family-temp-reset");
    assert!(rt.find("family-frame-temp").is_none() && rt.find("family-temp-note").is_none());
    assert!(rt.find("family-frame-preview").is_some(), "Preview Visibility stays on");
    tap(&mut rt, "family-preview");
    assert!(rt.find("family-frame-preview").is_none());
}

#[test]
fn hh_and_hr_typed_in_the_document_hide_the_selected_form_and_bring_it_back() {
    let mut rt = shown();
    let at = middle(&rt);
    click(&mut rt, at);
    for c in ['H', 'H'] {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
        rt.frame(0.0);
    }
    assert!(rt.find("family-frame-temp").is_some(), "HH hid the form: the view wears the cyan frame");
    until(&mut rt, "the form gone", |s| {
        s.families.active_doc().is_some_and(|d| d.scene.staged.as_ref().is_some_and(|s| s.part.is_empty()))
    });
    for c in ['H', 'R'] {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
        rt.frame(0.0);
    }
    assert!(rt.find("family-frame-temp").is_none(), "HR reset it");
    until(&mut rt, "the form back", |s| {
        s.families.active_doc().is_some_and(|d| d.scene.staged.as_ref().is_some_and(|s| s.part.len() == 1))
    });
}
