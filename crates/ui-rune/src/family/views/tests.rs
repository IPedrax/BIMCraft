//! The views' state with no window: zoom about the pointer, pan, Zoom to Fit and the 20 frames Previous Pan/Zoom keeps, and the thread
//! (asked once for the same ask, answering with the view for the model it was asked about).

use std::time::Duration;

use bimcraft_core::engine::Session;
use bimcraft_core::family::Category;
use bimcraft_core::family::views::Side;

use super::*;
use crate::family::{DocId, FamilyDoc};

fn doc() -> FamilyDoc {
    let base = Session::new();
    FamilyDoc::blank(DocId(1), &base.model, Category::Furniture, "Family1").expect("a document")
}

/// Asks for the view shown of `doc` and waits for the thread's answer.
fn made(doc: &mut FamilyDoc) {
    let (model, name, type_name) = (Arc::clone(doc.model()), doc.name(), doc.preview_type());
    doc.views.ask(&model, &name, &type_name, &doc.scene.display);
    for _ in 0..1000 {
        if doc.views.poll() && doc.views.current().is_some() {
            // The thread says it is through a moment after it answers.
            while doc.views.busy() {
                std::thread::sleep(Duration::from_millis(1));
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no view was made: {:?}", doc.views.error);
}

/// The view as the thread draws it for the zoom and pan the state holds now.
fn drawn(views: &Views) -> View {
    let fitted = views.made.as_ref().map(|m| m.fitted).expect("a view");
    let (zoom, pan) = views.frame();
    View { scale: fitted.scale * zoom, cx: fitted.cx + pan.0, cy: fitted.cy + pan.1, ..fitted }
}

fn near(a: P2, b: P2) -> bool {
    (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
}

#[test]
fn the_thread_makes_the_view_asked_for_once_and_again_when_the_ask_changes() {
    let mut d = doc();
    assert!(d.views.current().is_none() && !d.views.busy());
    made(&mut d);
    assert_eq!((d.views.revision, d.views.shown), (1, Which::Plan));
    // The same ask is not made again: nothing is busy and nothing new comes.
    let (model, name, type_name) = (Arc::clone(d.model()), d.name(), d.preview_type());
    d.views.ask(&model, &name, &type_name, &d.scene.display);
    assert!(!d.views.busy() && !d.views.poll());
    // Another view is another ask; the made one is of the view shown only once it is of it.
    d.views.show(Which::Elevation(Side::Front));
    assert!(d.views.current().is_none(), "the plan made is not the elevation shown");
    made(&mut d);
    assert!(d.views.current().is_some_and(|m| m.lines.picture.is_some()), "the elevation has its picture");
    assert_eq!(d.views.revision, 2);
    // An edit is another model, so another ask, answered with the family as it is now.
    d.edit(serde_json::json!({"rename": "Table"})).expect("a rename");
    made(&mut d);
    assert_eq!(d.views.revision, 3);
}

#[test]
fn the_wheel_zooms_about_the_pointer_and_the_point_under_it_stays_under_it() {
    let mut d = doc();
    made(&mut d);
    let (before, at) = (drawn(&d.views), (200.0, 130.0));
    let under = before.mm(at);
    assert!(d.views.zoom_about(at, 2.0));
    assert_eq!(d.views.frame().0, 2.0);
    assert!(near(drawn(&d.views).mm(at), under), "the point under the pointer did not move");
    assert!(d.views.zoom_about(at, 1e9) && d.views.frame().0 <= 50.0, "it zooms no closer than the core draws");
    assert!(d.views.zoom_about(at, 1e-9) && d.views.frame().0 >= 0.05, "nor farther");
    assert!(!d.views.zoom_about(at, f64::NAN) && !d.views.zoom_about((f32::NAN, 0.0), 2.0) && !d.views.zoom_about(at, -1.0));
}

#[test]
fn a_pan_moves_what_is_under_the_pointer_along_with_it() {
    let mut d = doc();
    made(&mut d);
    let before = drawn(&d.views);
    assert!(d.views.pan_by(30.0, -12.0));
    assert!(near(drawn(&d.views).mm((30.0, -12.0)), before.mm((0.0, 0.0))), "the point at the press follows the pointer");
    assert!(!d.views.pan_by(f32::INFINITY, 0.0));
    let mut empty = doc();
    assert!(!empty.views.pan_by(1.0, 1.0) && !empty.views.zoom_about((1.0, 1.0), 2.0), "with nothing shown there is nothing to move");
}

#[test]
fn zoom_to_fit_and_previous_pan_zoom_walk_back_through_the_last_twenty_frames() {
    let mut d = doc();
    made(&mut d);
    assert!(!d.views.previous(), "nothing to go back to");
    d.views.zoom_about((100.0, 100.0), 2.0);
    let zoomed = d.views.frame();
    d.views.fit();
    assert_eq!(d.views.frame(), (1.0, P2(0.0, 0.0)), "fitted afresh");
    assert!(d.views.previous());
    assert_eq!(d.views.frame(), zoomed, "back to the frame before the fit");
    for k in 1..=25 {
        d.views.zoom_about((100.0, 100.0), 1.0 + f64::from(k) / 100.0);
        d.views.fit();
    }
    let mut back = 0;
    while d.views.previous() {
        back += 1;
    }
    assert_eq!(back, HISTORY, "only the last twenty are kept");
}

#[test]
fn a_size_that_is_no_size_or_the_one_it_has_asks_for_nothing() {
    let mut v = Views::new();
    assert!(!v.resize(f32::NAN, 100.0) && !v.resize(1.0, 100.0) && !v.resize(900.0, 640.0));
    assert!(v.resize(500.0, 300.0) && !v.resize(500.2, 300.0));
    assert_eq!(v.size, (500.0, 300.0));
    assert_eq!(label(Which::Plan), "Floor Plan");
    assert_eq!(label(Which::Elevation(Side::Left)), "Left");
}
