//! Advanced Duplicate…: the box from a view's right-click menu, its ticks, and the copy it makes.

use super::planviews::in_browser;
use super::*;

const NOTED: &str = r#"wall {"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}
text {"text": "Note", "at": [3000, 3000]}
tag {"id": 100002}
scale {"view": 100000, "scale": 20}"#;

/// The box over the row `view` of the Project Browser.
fn ask(h: &mut Harness<BimApp>, view: &str) {
    in_browser(h, view).scroll_to_me();
    h.run();
    in_browser(h, view).click_secondary();
    h.run();
    press(h, "Advanced Duplicate…");
}

/// The tags and the other annotation in view `id`.
fn held(h: &Harness<BimApp>, id: Id) -> (usize, usize) {
    let m = &h.state().session.model;
    let here: Vec<_> = m.elements.values().filter(|e| m.annotation_plan(e) == Some(m.guid(id))).collect();
    let tags = here.iter().filter(|e| matches!(e, Element::Tag(_))).count();
    (tags, here.len() - tags)
}

fn open_plan(h: &Harness<BimApp>) -> Id {
    match h.state().sheet {
        Sheet::Plan(id) => id,
        other => panic!("{other:?} is on screen"),
    }
}

#[test]
fn the_box_says_what_the_copy_takes_along_and_opens_it() {
    let mut h = app(NOTED);
    ask(&mut h, "Level 1");
    assert!(h.state().duplicate_dialog.is_some());
    press(&mut h, "Tags");
    press(&mut h, "View Settings");
    press(&mut h, "Duplicate");
    assert!(h.state().duplicate_dialog.is_none());
    let copy = open_plan(&h);
    assert_ne!(copy, 100000);
    assert_eq!(held(&h, copy), (0, 1), "the note and not the tag");
    assert_eq!(h.state().graphics_for(copy).scale, None);
    // The next one starts with the same ticks.
    ask(&mut h, "Level 1");
    press(&mut h, "Tags");
    press(&mut h, "Duplicate");
    let second = open_plan(&h);
    assert_ne!(second, copy);
    assert_eq!(held(&h, second), (1, 1));
}

#[test]
fn cancel_makes_nothing() {
    let mut h = app(NOTED);
    let before = h.state().session.model.elements.len();
    ask(&mut h, "Level 1");
    press(&mut h, "Cancel");
    assert!(h.state().duplicate_dialog.is_none());
    assert_eq!(h.state().session.model.elements.len(), before);
}

#[test]
fn a_3d_view_offers_no_tags_or_notes() {
    let mut h = app(NOTED);
    h.state_mut().ask_duplicate(None);
    h.run();
    let off = |label: &str| h.get_by_label(label).accesskit_node().is_disabled();
    assert!(off("Tags") && off("Other Annotations") && !off("Dimensions"));
    press(&mut h, "Duplicate");
    assert_eq!(h.state().sheet, Sheet::View3D);
    assert!(h.state().active_3d().is_some());
}
