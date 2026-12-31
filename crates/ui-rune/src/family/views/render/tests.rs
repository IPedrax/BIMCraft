//! What the views' job makes, run here in one go (the thread only hands it a request): every view of every kind of family, and what a
//! click, a hover and a box find in the Front elevation of a blank piece of furniture.

use bimcraft_core::engine::Session;
use bimcraft_core::family::Category;
use bimcraft_core::family::select::Picked;
use bimcraft_core::family::views::{Side, Which};

use super::*;
use crate::family::category::CATEGORIES;
use crate::family::scene::Asked;
use crate::family::select::{How, Selection};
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

#[test]
fn a_form_the_type_hides_is_a_component_of_its_own_unless_preview_visibility_is_on() {
    let mut base = Session::new();
    let defined = base.execute(
        "family",
        &json!({"name": "Cabinet", "category": "generic",
            "parameters": [{"name": "Show Top", "kind": "yesno", "group": "visibility", "value": true}],
            "types": {"A": {}, "B": {"Show Top": false}},
            "forms": [
                {"profile": [[0, 0], [1000, 0], [1000, 500], [0, 500]], "to": 500},
                {"profile": [[2000, 0], [3000, 0], [3000, 500], [2000, 500]], "to": 600, "visible": "Show Top"}]}),
    );
    assert!(defined.is_ok(), "{defined:?}");
    let doc = FamilyDoc::from_project(DocId(1), &base.model, "Cabinet").expect("a document");
    let ask = |type_name: &str, display: Display| Request {
        model: Arc::clone(doc.model()),
        name: doc.name(),
        type_name: type_name.into(),
        display,
        which: Which::Plan,
        size: [640, 480],
        zoom: 1.0,
        pan: P2(0.0, 0.0),
        kept: None,
    };
    let ghost = made_of(ask("B", Display::default()));
    let at = ghost.lines.view.px(ghost.staged.to_view(ghost.which, [2500.0, 250.0, 600.0]));
    assert_eq!(ghost.scene().pick(at), Some(Picked::Form(1)), "the halftone copy picks the original form");
    assert!(!ghost.scene().pieces(Picked::Form(1)).is_empty());
    let has_ghost = |type_name: &str, display: Display| {
        let m = make(ask(type_name, display), &|| false).expect("not cancelled").unwrap_or_else(|e| panic!("{type_name}: {e}"));
        m.staged.model.families.contains_key("Cabinet (hidden in type)")
    };
    assert!(has_ghost("B", Display::default()), "the form type B hides is drawn halftone, a component beside the family");
    assert!(!has_ghost("B", Display { preview: true, ..Display::default() }), "as placed, it is left out");
    assert!(!has_ghost("A", Display::default()), "type A hides nothing");
}

#[test]
fn a_form_hidden_for_now_is_left_out_of_the_view_and_of_what_a_click_finds() {
    let which = Which::Elevation(Side::Front);
    let shown = request(Category::Furniture, which);
    let family = shown.model.families.get(shown.name.as_str()).expect("the family").clone();
    let mut selection = Selection::default();
    selection.apply(&[Picked::Form(0)], How::Replace);
    let mut hiding = shown.clone();
    hiding.display.temp.apply(Asked::Hide { category: false }, &family, &selection).expect("hidden");
    let (shown, hidden) = (made_of(shown), made_of(hiding));
    // Off the Center (Left/Right) plane the elevation draws through x = 0, so only the piece is there to find.
    let at = |m: &Made| m.lines.view.px(m.staged.to_view(m.which, [250.0, 0.0, 375.0]));
    assert_eq!((shown.hidden.as_slice(), hidden.hidden.as_slice()), (&[false][..], &[true][..]));
    assert_eq!(shown.scene().pick(at(&shown)), Some(Picked::Form(0)));
    assert_eq!(hidden.scene().pick(at(&hidden)), None, "no click finds a form that is hidden for now");
}

fn made_of(request: Request) -> Made {
    make(request, &|| false).expect("not cancelled").unwrap_or_else(|e| panic!("{e}"))
}
