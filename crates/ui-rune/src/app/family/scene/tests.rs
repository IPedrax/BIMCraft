//! The family window's {3D} handlers with no window: the picture is made by the threads, a click picks the part under it, the pointer tints
//! it, the wheel and a drag move the camera, and Detail Level, Preview Visibility and Temporary Hide/Isolate reach every view of the document.

use std::time::Duration;

use bimcraft_core::family::Category;
use bimcraft_core::family::select::Picked;
use bimcraft_core::family::views::{Part, Which};
use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::family::FamilyDoc;

/// Asks and polls until `done` says what the threads made is what a test wants.
fn until(app: &mut App, done: impl Fn(&FamilyDoc) -> bool) {
    for _ in 0..2000 {
        app.ask_family_scene();
        let Some(doc) = app.families.active_doc_mut() else { panic!("no document") };
        doc.scene.poll();
        if !doc.scene.busy() && done(doc) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let doc = app.families.active_doc();
    panic!("{{3D}} was never made: {:?} {:?}", doc.and_then(|d| d.scene.error.clone()), doc.and_then(|d| d.scene.orbit.error.clone()));
}

fn pictured(d: &FamilyDoc) -> bool {
    d.scene.orbit.frame.is_some() && d.scene.staged.is_some()
}

/// A new piece of furniture shown in {3D} on a canvas of 640 x 480, its picture made.
fn shown() -> App {
    let mut app = App::sample();
    assert!(app.new_family(Category::Furniture));
    app.family_scene_resize(640.0, 480.0);
    app.family_show_3d();
    until(&mut app, pictured);
    app
}

fn doc(app: &App) -> &FamilyDoc {
    app.families.active_doc().expect("a document")
}

fn selected(app: &App) -> Vec<Picked> {
    doc(app).selection.items().to_vec()
}

/// Where the middle of the piece is in the picture on screen.
fn middle(app: &App) -> Pt {
    let cam = doc(app).scene.camera().expect("a picture");
    let (x, y, _) = cam.project([0.0, 0.0, 375.0]);
    (x as f32, y as f32)
}

fn type_letters(app: &mut App, letters: &str) {
    for c in letters.chars() {
        let key = KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() };
        app.tick(0.0);
        assert!(app.family_key(&key), "{c} is a shortcut's");
    }
}

#[test]
fn the_picture_is_made_and_a_click_on_the_piece_selects_it_and_one_on_nothing_lets_go() {
    let mut app = shown();
    assert_eq!(doc(&app).scene.staged.as_ref().map(|s| s.part.len()), Some(1), "the piece has one form");
    let (at, nothing) = (middle(&app), (2.0, 2.0));
    app.family_scene_click(at, at, How::Replace);
    assert_eq!(selected(&app), [Picked::Form(0)]);
    app.family_scene_click(nothing, nothing, How::Add);
    assert_eq!(selected(&app), [Picked::Form(0)], "Ctrl on nothing adds nothing");
    app.family_scene_click(nothing, nothing, How::Replace);
    assert!(selected(&app).is_empty(), "a plain click on nothing lets go");
    app.family_scene_click(at, at, How::Add);
    app.family_scene_click(at, at, How::Remove);
    assert!(selected(&app).is_empty());
    app.family_scene_click((f32::NAN, 0.0), at, How::Replace);
    assert!(selected(&app).is_empty(), "a point that is no number picks nothing");
    // A press that travelled is a drag of the camera: it selects nothing.
    app.family_scene_click(at, (at.0 + 40.0, at.1), How::Replace);
    assert!(selected(&app).is_empty());
}

#[test]
fn what_is_selected_is_tinted_in_the_picture_and_so_is_what_the_pointer_is_over() {
    let mut app = shown();
    let at = middle(&app);
    app.family_scene_hover(at.0, at.1);
    assert_eq!(doc(&app).scene.hover, Some(Part::Form(0)));
    assert!(doc(&app).scene.orbit.hovered.is_some(), "the part's element is what the picture tints");
    app.family_scene_hover(2.0, 2.0);
    assert_eq!(doc(&app).scene.hover, None);
    app.family_scene_hover(at.0, at.1);
    app.family_scene_leave();
    assert_eq!((doc(&app).scene.hover, doc(&app).scene.orbit.hovered), (None, None));
    app.family_scene_hover(f32::NAN, 1.0);
    assert_eq!(doc(&app).scene.hover, None);
    // Selected from a plan, the part is lit all the same: the picture is asked for it.
    app.families.active_doc_mut().expect("a document").selection.apply(&[Picked::Form(0)], How::Replace);
    let before = doc(&app).scene.orbit.revision;
    until(&mut app, |d| d.scene.orbit.revision > before);
}

#[test]
fn the_wheel_zooms_and_a_drag_orbits_and_a_press_that_only_shakes_moves_nothing() {
    let mut app = shown();
    let cam = |app: &App| doc(app).scene.orbit.camera.expect("a camera");
    let (before, at) = (cam(&app), middle(&app));
    app.family_scene_zoom(at.0, at.1, 2.0);
    assert!(cam(&app).scale > before.scale * 1.5, "closer: {} from {}", cam(&app).scale, before.scale);
    let before = cam(&app);
    app.family_scene_grab(at, true);
    app.family_scene_drag(1.0, 1.0, true);
    assert_eq!((cam(&app).azimuth, cam(&app).elevation), (before.azimuth, before.elevation), "a click's travel turns nothing");
    app.family_scene_drag(80.0, 20.0, true);
    app.family_scene_release();
    assert!((cam(&app).azimuth - before.azimuth).abs() > 10.0, "turned: {} from {}", cam(&app).azimuth, before.azimuth);
    // The middle button pans: only moved.
    let before = cam(&app);
    app.family_scene_grab(at, false);
    app.family_scene_drag(30.0, 10.0, false);
    app.family_scene_release();
    assert_eq!((cam(&app).azimuth, cam(&app).scale), (before.azimuth, before.scale));
    assert_ne!(cam(&app).target, before.target);
    // Zoom to Fit frames the family again from where the camera looks.
    app.family_fit();
    until(&mut app, |d| d.scene.orbit.camera.is_some_and(|c| (c.scale - before.scale).abs() > f64::EPSILON));
    app.family_scene_zoom(f32::NAN, 1.0, 2.0);
    app.family_scene_drag(f32::NAN, 1.0, false);
}

#[test]
fn temporary_hide_and_isolate_take_the_selection_and_leave_the_picture_without_it() {
    let mut app = shown();
    assert!(!app.family_temp(Asked::Hide { category: false }), "nothing is selected");
    assert_eq!(app.message.as_deref(), Some("select what to hide or isolate first"));
    let at = middle(&app);
    app.family_scene_click(at, at, How::Replace);
    assert!(app.family_temp(Asked::Hide { category: false }));
    assert!(doc(&app).scene.display.temp.hides() && selected(&app).is_empty(), "the selection goes, as the project's does");
    until(&mut app, |d| d.scene.staged.as_ref().is_some_and(|s| s.part.is_empty()));
    assert!(!doc(&app).unsaved(), "hiding is no change to the family");
    assert!(app.family_temp(Asked::Reset));
    until(&mut app, |d| d.scene.staged.as_ref().is_some_and(|s| s.part.len() == 1));
    assert!(!doc(&app).scene.display.temp.hides());
}

#[test]
fn the_two_letter_shortcuts_are_the_documents_and_the_projects_do_nothing_here() {
    let mut app = shown();
    let at = middle(&app);
    app.family_scene_click(at, at, How::Replace);
    type_letters(&mut app, "HH");
    assert!(doc(&app).scene.display.temp.hides(), "HH hides the form selected");
    type_letters(&mut app, "HR");
    assert!(!doc(&app).scene.display.temp.hides(), "HR resets");
    app.family_scene_click(at, at, How::Replace);
    type_letters(&mut app, "HI");
    assert!(doc(&app).scene.display.temp.hides(), "HI isolates what is selected");
    type_letters(&mut app, "HR");
    // The project's shortcuts do nothing here: WA is the Wall tool there.
    type_letters(&mut app, "WA");
    assert!(app.tool.is_none(), "a tool of the project's is not taken in the document");
}

#[test]
fn detail_level_and_preview_visibility_reach_the_plans_and_the_picture() {
    let mut app = shown();
    assert_eq!(doc(&app).scene.display.detail, Detail::Fine);
    app.family_detail(Detail::Coarse);
    assert_eq!(doc(&app).scene.display.detail, Detail::Coarse);
    app.family_preview_visibility();
    assert!(doc(&app).scene.display.preview);
    // The plans follow: the view made says the detail it was drawn at, once {3D} is put down.
    app.family_show(Which::Plan);
    for _ in 0..2000 {
        app.ask_family_view();
        if app.families.active_doc_mut().is_some_and(|d| d.views.poll() && d.views.current().is_some_and(|m| m.detail == Detail::Coarse)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the plan was never made at Coarse");
}

#[test]
fn showing_a_plan_puts_3d_down_and_with_no_document_shown_the_handlers_do_nothing() {
    let mut app = shown();
    assert!(doc(&app).scene.on);
    app.family_show(Which::Ceiling);
    assert!(!doc(&app).scene.on && doc(&app).views.shown == Which::Ceiling);
    app.family_show_3d();
    assert!(doc(&app).scene.on);
    assert!(!app.family_previous_zoom(), "{{3D}} has no frames to go back to");
    let mut none = App::sample();
    none.family_show_3d();
    none.family_scene_resize(640.0, 480.0);
    none.family_scene_zoom(1.0, 1.0, 2.0);
    none.family_scene_hover(1.0, 1.0);
    none.family_scene_leave();
    none.family_scene_grab((1.0, 1.0), true);
    none.family_scene_drag(10.0, 10.0, true);
    none.family_scene_release();
    none.family_scene_click((1.0, 1.0), (1.0, 1.0), How::Replace);
    none.family_detail(Detail::Medium);
    none.family_preview_visibility();
    assert!(!none.family_temp(Asked::Reset) && none.families.active.is_none());
}
