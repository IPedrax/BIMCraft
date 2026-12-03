//! What the views' job makes, run here in one go (the thread only hands it a request): every view of every kind of family, and what a
//! click, a hover and a box find in the Front elevation of a blank piece of furniture.

use bimcraft_core::engine::Session;
use bimcraft_core::family::Category;
use bimcraft_core::family::select::Picked;
use bimcraft_core::family::views::{Side, Which};

use super::*;
use crate::family::category::CATEGORIES;
use crate::family::{DocId, FamilyDoc};

fn request(category: Category, which: Which) -> Request {
    let base = Session::new();
    let doc = FamilyDoc::blank(DocId(1), &base.model, category, "Family1").expect("a document");
    Request {
        model: Arc::clone(doc.model()),
        name: doc.name(),
        type_name: doc.preview_type(),
        display: crate::family::scene::Display::default(),
        which,
        size: [640, 480],
        zoom: 1.0,
        pan: P2(0.0, 0.0),
        kept: None,
    }
}

fn made(category: Category, which: Which) -> Made {
    make(request(category, which), &|| false).expect("not cancelled").unwrap_or_else(|e| panic!("{category:?} {which:?}: {e}"))
}

#[test]
fn every_view_of_every_kind_of_family_is_made_at_the_size_asked() {
    for category in CATEGORIES {
        for which in Which::ALL {
            let m = made(category, which);
            assert_eq!((m.lines.view.width, m.lines.view.height), (640, 480), "{category:?} {which:?}");
            assert!(!m.lines.drawing.prims.is_empty(), "{category:?} {which:?} draws something");
            assert_eq!(m.lines.picture.is_some(), matches!(which, Which::Elevation(_)), "an elevation has its picture under the drawing");
        }
    }
}

#[test]
fn a_cancelled_job_says_nothing_and_a_missing_family_or_type_says_why() {
    assert!(make(request(Category::Furniture, Which::Plan), &|| true).is_none());
    let mut asked = request(Category::Furniture, Which::Plan);
    asked.name = "Nothing".into();
    assert!(make(asked, &|| false).is_some_and(|r| r.is_err()));
    let mut asked = request(Category::Furniture, Which::Plan);
    asked.type_name = "No such type".into();
    assert!(make(asked, &|| false).is_some_and(|r| r.is_err()));
}

#[test]
fn a_kept_frame_holds_while_the_room_fits_in_it_and_is_fitted_again_when_it_does_not() {
    let fitted = made(Category::Furniture, Which::Plan).fitted;
    let mut asked = request(Category::Furniture, Which::Plan);
    asked.kept = Some(fitted);
    assert_eq!(make(asked.clone(), &|| false).and_then(Result::ok).map(|m| m.fitted), Some(fitted), "the frame it had is kept");
    let far = View { cx: fitted.cx + 1.0e6, ..fitted };
    asked.kept = Some(far);
    assert_eq!(
        make(asked, &|| false).and_then(Result::ok).map(|m| m.fitted),
        Some(fitted),
        "one that no longer holds the room is fitted afresh"
    );
    assert!(holds(&fitted, &fitted) && !holds(&far, &fitted));
}

/// Where the middle of the piece of furniture's front face is on the canvas, off the Center (Left/Right) plane the elevation draws through x = 0, in the Front elevation.
fn middle(m: &Made) -> (f32, f32) {
    m.lines.view.px(m.staged.to_view(m.which, [250.0, 0.0, 375.0]))
}

#[test]
fn a_click_on_the_front_of_the_piece_takes_the_form_and_one_on_nothing_takes_nothing() {
    let m = made(Category::Furniture, Which::Elevation(Side::Front));
    let scene = m.scene();
    assert_eq!(scene.pick(middle(&m)), Some(Picked::Form(0)));
    assert_eq!(scene.pick((2.0, 2.0)), None, "the corner of the canvas is nothing");
    assert!(!scene.pieces(Picked::Form(0)).is_empty(), "a form is drawn with edges, which light it");
}

#[test]
fn a_box_left_to_right_takes_what_it_holds_and_right_to_left_what_it_touches() {
    let m = made(Category::Furniture, Which::Elevation(Side::Front));
    let scene = m.scene();
    let (x, y) = middle(&m);
    // Small, inside the form's face: a window holds none of its edges, a crossing touches its face.
    assert!(!scene.in_box((x - 3.0, y - 3.0), (x + 3.0, y + 3.0)).contains(&Picked::Form(0)));
    assert!(scene.in_box((x + 3.0, y + 3.0), (x - 3.0, y - 3.0)).contains(&Picked::Form(0)));
    // The whole canvas, a window, holds the piece.
    assert!(scene.in_box((0.0, 0.0), (640.0, 480.0)).contains(&Picked::Form(0)));
    // A crossing box away from it takes nothing of the form.
    assert!(!scene.in_box((10.0, 10.0), (4.0, 4.0)).contains(&Picked::Form(0)));
}
