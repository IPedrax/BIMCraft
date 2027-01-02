//! A 3D view's section box hidden in it, as Revit hides one: the frame and its grips go, by element or with the Section Boxes
//! category, and what the box cuts away stays cut.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // A test: a fixture that fails is the test failing.

use bimcraft_core::engine::Session;
use bimcraft_core::graphics::{self, ANNOTATION, Look, SECTION_BOX, section_box_frame};
use bimcraft_core::model::{Element, Id, Model};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A wall, and the default 3D view cut to a box halfway up it.
fn boxed() -> (Session, Id) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000}));
    let r = run(&mut s, "section_box", json!({"min": [-1000, -1000, -1000], "max": [7000, 1000, 1500]}));
    assert_eq!(r["hidden"], false);
    let view = s.model.default_3d().expect("the command makes the default 3D view");
    (s, view)
}

const CUT: Option<([f64; 3], [f64; 3])> = Some(([-1000.0, -1000.0, -1000.0], [7000.0, 1000.0, 1500.0]));

fn shown(s: &Session, view: Id) -> bool {
    section_box_frame(&s.model, view).is_some()
}

#[test]
fn a_section_box_hidden_in_its_view_goes_and_the_cut_stays() {
    let (mut s, view) = boxed();
    assert!(ANNOTATION.contains(&SECTION_BOX));
    for (hide, show) in [
        (json!({"hide_elements": [view]}), json!({"show_elements": [view]})),
        (json!({"hide_elements": [s.model.guid(view)]}), json!({"show_elements": [s.model.guid(view)]})),
        (json!({"hide": ["sectionbox"]}), json!({"show": ["sectionbox"]})),
        (json!({"hide": ["Section Boxes"]}), json!({"show": ["section boxes"]})),
    ] {
        for (p, there) in [(hide, false), (show, true)] {
            let mut p = p;
            p["view"] = json!("{3D}");
            run(&mut s, "graphics", p.clone());
            assert_eq!(shown(&s, view), there, "{p}");
            assert_eq!(s.model.section_box(view), CUT, "{p}: the view is cut as before");
            assert_eq!(Look::of_3d(&s.model).section_box(), CUT, "{p}: and so is its picture");
        }
    }
    // Hidden, its faces are still the command's to move, which says that nobody sees them.
    run(&mut s, "graphics", json!({"view": view, "hide_elements": [view]}));
    let r = run(&mut s, "section_box", json!({"view": view, "max": [7000, 1000, 1200]}));
    assert_eq!(r["hidden"], true);
    assert_eq!(s.model.section_box(view).map(|b| b.1[2]), Some(1200.0));
    // Turned off and on again it stays hidden, as an element does.
    run(&mut s, "section_box", json!({"view": view, "on": false}));
    run(&mut s, "section_box", json!({"view": view, "on": true}));
    assert!(!shown(&s, view));
    // The view's own settings taken away, it is back; undone, gone again.
    run(&mut s, "graphics", json!({"view": view, "reset": true}));
    assert!(shown(&s, view));
    run(&mut s, "undo", json!({}));
    assert!(!shown(&s, view));
}

#[test]
fn a_section_box_is_overridden_as_an_element_over_its_category() {
    let (mut s, view) = boxed();
    let frame = |s: &Session| section_box_frame(&s.model, view).expect("shown").projection.color;
    assert_eq!(frame(&s), None);
    run(&mut s, "graphics", json!({"view": view, "categories": {"sectionbox": {"projection": {"color": [200, 0, 0]}}}}));
    assert_eq!(frame(&s), Some([200, 0, 0]));
    run(&mut s, "graphics", json!({"view": view, "elements": {view.to_string(): {"projection": {"color": [0, 0, 200]}}}}));
    assert_eq!(frame(&s), Some([0, 0, 200]), "its own goes before the category's");
}

#[test]
fn a_view_template_hides_the_section_boxes_of_the_views_that_follow_it() {
    let (mut s, view) = boxed();
    run(&mut s, "template", json!({"name": "Presentation", "hide": ["sectionbox"]}));
    run(&mut s, "graphics", json!({"view": view, "template": "Presentation"}));
    assert!(!shown(&s, view));
    assert_eq!(s.model.section_box(view), CUT);
}

#[test]
fn a_section_box_is_hidden_in_its_own_view_alone() {
    let (mut s, view) = boxed();
    let copy = run(&mut s, "duplicate_view", json!({"view": view}))["id"].as_u64().unwrap();
    run(&mut s, "graphics", json!({"view": view, "hide_elements": [view]}));
    assert!(!shown(&s, view) && shown(&s, copy), "the copy has a box of its own");
    // A copy of a view that hides its box hides its own, and holds nothing of the source's.
    let second = run(&mut s, "duplicate_view", json!({"view": view}))["id"].as_u64().unwrap();
    assert!(!shown(&s, second));
    let Some(Element::View3D(v)) = s.model.elements.get(second) else { panic!("a 3D view") };
    assert_eq!(v.graphics.elements.keys().copied().collect::<Vec<_>>(), [s.model.guid(second)]);
    run(&mut s, "graphics", json!({"view": second, "show_elements": [second]}));
    assert!(shown(&s, second) && !shown(&s, view));
    // Elsewhere it's nothing a view draws: another 3D view, a plan, or a 3D view that has no box.
    for (of, id) in [(json!(copy), view), (json!("Level 1"), view)] {
        let e = s.execute("graphics", &json!({"view": of, "hide_elements": [id]})).unwrap_err();
        assert!(e.contains("views don't draw those"), "{e}");
    }
    let mut plain = Session::new();
    run(&mut plain, "graphics", json!({"view": "{3D}", "hide": ["rooms"]}));
    let none = plain.model.default_3d().unwrap();
    assert!(plain.execute("graphics", &json!({"view": none, "hide_elements": [none]})).is_err());
    assert!(!graphics::draws_in(&plain.model, Some(none), none));
}

#[test]
fn a_hidden_section_box_is_kept_in_the_file_and_an_undo_brings_it_back() {
    let (mut s, view) = boxed();
    run(&mut s, "graphics", json!({"view": view, "hide_elements": [view]}));
    let (back, _) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(section_box_frame(&back, view).is_none());
    assert_eq!(back.section_box(view), CUT);
    run(&mut s, "undo", json!({}));
    assert!(shown(&s, view));
}
