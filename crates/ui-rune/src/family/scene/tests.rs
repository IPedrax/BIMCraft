//! {3D} with no window: the family staged part by part, what Preview Visibility and a void selected and Temporary Hide/Isolate change in it,
//! the marks laid over it, and the document's looks. The thread's job is run here in one go (it is only handed a request).

use bimcraft_core::engine::Session;
use bimcraft_core::family::{CENTER_FRONT_BACK, Category};
use bimcraft_core::graphics::graphics_of;
use bimcraft_core::model::Element;
use serde_json::json;

use super::*;
use crate::family::select::How;
use crate::family::{DocId, FamilyDoc};

/// Two boxes, the second shown only where Show Top is ticked (in type A, not in type B), and a void cutting the first.
fn cabinet() -> FamilyDoc {
    let mut base = Session::new();
    let defined = base.execute(
        "family",
        &json!({"name": "Cabinet", "category": "generic",
            "parameters": [{"name": "Show Top", "kind": "yesno", "group": "visibility", "value": true}],
            "types": {"A": {}, "B": {"Show Top": false}},
            "forms": [
                {"profile": [[0, 0], [1000, 0], [1000, 500], [0, 500]], "to": 500},
                {"profile": [[2000, 0], [3000, 0], [3000, 500], [2000, 500]], "to": 600, "visible": "Show Top"},
                {"profile": [[100, 100], [400, 100], [400, 400], [100, 400]], "to": 300, "void": true}]}),
    );
    assert!(defined.is_ok(), "{defined:?}");
    FamilyDoc::from_project(DocId(1), &base.model, "Cabinet").expect("a document")
}

fn door() -> FamilyDoc {
    let base = Session::new();
    FamilyDoc::blank(DocId(1), &base.model, Category::Door, "Gate").expect("a document")
}

fn request(doc: &FamilyDoc, type_name: &str, display: Display, void: Option<usize>) -> Request {
    Request { model: Arc::clone(doc.model()), name: doc.name(), type_name: type_name.into(), display, void }
}

fn staged(doc: &FamilyDoc, type_name: &str, display: Display, void: Option<usize>) -> Staged3 {
    stage::make(request(doc, type_name, display, void), &|| false).expect("not cancelled").unwrap_or_else(|e| panic!("{type_name}: {e}"))
}

fn parts(s: &Staged3) -> Vec<Part> {
    s.part.values().copied().collect()
}

fn select(items: &[Picked]) -> Selection {
    let mut s = Selection::default();
    s.apply(items, How::Replace);
    s
}

#[test]
fn each_solid_form_is_a_part_of_its_own_and_a_void_only_while_it_is_selected() {
    let doc = cabinet();
    let s = staged(&doc, "A", Display::default(), None);
    assert_eq!(parts(&s), [Part::Form(0), Part::Form(1)], "two solids, and the void is never seen");
    for p in [Part::Form(0), Part::Form(1)] {
        assert!(s.id_of(p).is_some_and(|id| s.model.elements.get(id).is_some()), "{p:?} stands as an element of the scratch model");
    }
    assert!(s.model.default_3d().is_some(), "the view {{3D}} is looked at through is in the model");
    let void = void_of(&select(&[Picked::Form(2)]), doc.family().expect("a family"));
    assert_eq!(void, Some(2));
    assert_eq!(void_of(&select(&[Picked::Form(0)]), doc.family().expect("a family")), None);
    assert_eq!(void_of(&select(&[Picked::Form(2), Picked::Form(0)]), doc.family().expect("a family")), None, "one thing selected alone");
    let s = staged(&doc, "A", Display::default(), void);
    assert_eq!(parts(&s), [Part::Form(0), Part::Form(1), Part::Form(2)]);
    let own = s.model.families.get("Cabinet (part 3)").expect("the void's family");
    assert!(!own.forms[2].void && own.forms[2].material == "(selected void)", "seen through, as a solid in a see-through material");
    assert_eq!(s.model.materials.get("(selected void)").map(|m| m.transparency), Some(55));
}

#[test]
fn a_form_the_type_hides_is_drawn_ghosted_unless_preview_visibility_is_on() {
    let doc = cabinet();
    let ghosted = staged(&doc, "B", Display::default(), None);
    assert_eq!(parts(&ghosted), [Part::Form(0), Part::Form(1)], "the form type B hides is still a part, so it can be picked");
    let own = ghosted.model.families.get("Cabinet (part 2)").expect("its family");
    assert_eq!(own.forms[1].material, GHOST);
    assert!(ghosted.model.materials.contains_key(GHOST), "the ghost's material is the scratch project's own");
    let as_placed = staged(&doc, "B", Display { preview: true, ..Display::default() }, None);
    assert_eq!(parts(&as_placed), [Part::Form(0)], "as placed, the form is gone");
    assert_eq!(parts(&staged(&doc, "A", Display { preview: true, ..Display::default() }, None)).len(), 2, "type A shows both");
}

#[test]
fn temporary_hide_leaves_a_part_out_and_isolate_leaves_the_others_out() {
    let doc = cabinet();
    let family = doc.family().expect("a family").clone();
    let mut display = Display::default();
    assert!(!display.temp.hides());
    assert_eq!(
        display.temp.apply(Asked::Hide { category: false }, &family, &Selection::default()),
        Err("select what to hide or isolate first")
    );
    display.temp.apply(Asked::Hide { category: false }, &family, &select(&[Picked::Form(0)])).expect("hidden");
    assert!(display.temp.hides() && display.temp.form(&family, 0) && !display.temp.form(&family, 1));
    assert_eq!(parts(&staged(&doc, "A", display.clone(), None)), [Part::Form(1)], "HH on the first form");
    display.temp.apply(Asked::Reset, &family, &Selection::default()).expect("reset");
    assert!(!display.temp.hides());
    display.temp.apply(Asked::Isolate { category: false }, &family, &select(&[Picked::Form(1)])).expect("isolated");
    assert_eq!(parts(&staged(&doc, "A", display.clone(), None)), [Part::Form(1)], "HI on the second form: it alone");
    display.temp.apply(Asked::Reset, &family, &Selection::default()).expect("reset");
    display.temp.apply(Asked::Hide { category: true }, &family, &select(&[Picked::Form(0)])).expect("hidden");
    assert!(parts(&staged(&doc, "A", display.clone(), None)).is_empty(), "forms are the category: HC takes every form");
    display.temp.apply(Asked::Reset, &family, &Selection::default()).expect("reset");
    assert_eq!(parts(&staged(&doc, "A", display, None)).len(), 2, "HR: as it was");
}

#[test]
fn a_doors_wall_is_a_category_of_its_own() {
    let doc = door();
    let family = doc.family().expect("a family").clone();
    let wall_hidden = |s: &Staged3| {
        let view = s.model.default_3d().expect("the view");
        graphics_of(&s.model, view).is_some_and(|g| g.categories.get("wall").is_some_and(|o| o.hidden))
    };
    let seen = staged(&doc, "900", Display::default(), None);
    assert_eq!(seen.part.len(), 3, "a door's three forms");
    assert!(!wall_hidden(&seen) && seen.model.elements.values().any(|e| matches!(e, Element::Wall(_))), "the wall is there");
    // IC on a form: the forms stay, the wall goes.
    let mut display = Display::default();
    display.temp.apply(Asked::Isolate { category: true }, &family, &select(&[Picked::Form(0)])).expect("isolated");
    let forms = staged(&doc, "900", display, None);
    assert_eq!(forms.part.len(), 3);
    assert!(wall_hidden(&forms), "Isolate Category hides the wall");
    // HC on a form: every form goes, the wall stays.
    let mut display = Display::default();
    display.temp.apply(Asked::Hide { category: true }, &family, &select(&[Picked::Form(0)])).expect("hidden");
    let walls = staged(&doc, "900", display, None);
    assert!(walls.part.is_empty() && !wall_hidden(&walls), "Hide Category leaves the wall");
}

#[test]
fn what_is_selected_is_lit_by_its_parts_element_and_the_pointer_tints_the_part_it_is_over() {
    let doc = cabinet();
    let mut scene = Scene::new();
    let s = staged(&doc, "A", Display::default(), None);
    let (first, second) = (s.id_of(Part::Form(0)).expect("an element"), s.id_of(Part::Form(1)).expect("an element"));
    assert_ne!(first, second);
    scene.staged = Some(s);
    let selection = select(&[Picked::Form(1), Picked::Plane(CENTER_FRONT_BACK), Picked::Symbol(0), Picked::Form(9)]);
    assert_eq!(scene.lit(&selection), [second], "only a form or a nested instance the staging has lights a part");
    assert!(Scene::new().lit(&selection).is_empty(), "nothing staged, nothing lit");
    assert_eq!(
        (part_of(Picked::Form(3)), part_of(Picked::Nested(1)), part_of(Picked::Line(CENTER_FRONT_BACK))),
        (Some(Part::Form(3)), Some(Part::Nested(1)), None)
    );
    assert_eq!((picked_of(Part::Form(3)), picked_of(Part::Nested(1))), (Picked::Form(3), Picked::Nested(1)));
    // No picture yet: the pointer is over nothing, and says so once.
    assert!(!scene.hover_at(Some((10.0, 10.0))) && scene.hover.is_none());
    scene.hover = Some(Part::Form(0));
    assert!(scene.hover_at(None) && scene.hover.is_none() && scene.orbit.hovered.is_none());
}

#[test]
fn a_reference_plane_selected_is_a_patch_laid_on_it_round_what_the_family_takes_up() {
    let doc = door();
    let s = staged(&doc, "900", Display::default(), None);
    let marks = datums(&s, &select(&[Picked::Plane(CENTER_FRONT_BACK), Picked::Form(0), Picked::Plane(bimcraft_core::ids::Guid::new())]));
    let [Mark::Patch(corners)] = marks.as_slice() else { panic!("one patch for the one plane the family has: {marks:?}") };
    // Center (Front/Back) is the family's xz plane: every corner stands on y = 0, and the four are the corners of a rectangle.
    assert!(corners.iter().all(|c| c[1].abs() < 1e-6 && c.iter().all(|v| v.is_finite())), "{corners:?}");
    let (xs, zs): (Vec<f64>, Vec<f64>) = corners.iter().map(|c| (c[0], c[2])).unzip();
    let (lo, hi) = s.extents;
    assert!(
        xs.iter().any(|x| *x <= lo[0] - MARGIN + 1e-6) && xs.iter().any(|x| *x >= hi[0] + MARGIN - 1e-6),
        "a margin round the width: {xs:?}"
    );
    assert!(zs.iter().any(|z| *z <= lo[2] - MARGIN + 1e-6) && zs.iter().any(|z| *z >= hi[2] + MARGIN - 1e-6), "and the height: {zs:?}");
    assert!(
        datums(&s, &select(&[Picked::Line(bimcraft_core::ids::Guid::new())])).is_empty(),
        "a line the family does not have has no strip"
    );
}

#[test]
fn the_insertion_point_is_where_the_planes_that_define_the_origin_cross() {
    assert_eq!(origin(door().family().expect("a family")), Some([0.0; 3]));
    assert_eq!(origin(cabinet().family().expect("a family")), Some([0.0; 3]));
}

#[test]
fn the_same_ask_is_not_made_twice_and_a_cancelled_job_and_a_missing_family_say_why() {
    let doc = cabinet();
    let asked = request(&doc, "A", Display::default(), None);
    assert!(asked.same(&request(&doc, "A", Display::default(), None)));
    assert!(!asked.same(&request(&doc, "B", Display::default(), None)));
    assert!(!asked.same(&request(&doc, "A", Display { preview: true, ..Display::default() }, None)));
    assert!(!asked.same(&request(&doc, "A", Display { detail: Detail::Coarse, ..Display::default() }, None)));
    assert!(!asked.same(&request(&doc, "A", Display::default(), Some(2))));
    assert!(stage::make(asked.clone(), &|| true).is_none(), "cancelled: it says nothing");
    let mut missing = asked.clone();
    missing.name = "Nothing".into();
    assert!(stage::make(missing, &|| false).is_some_and(|r| r.is_err()));
    let mut missing = asked;
    missing.type_name = "No such type".into();
    assert!(stage::make(missing, &|| false).is_some_and(|r| r.is_err()));
}

#[test]
fn every_kind_of_family_is_staged() {
    let base = Session::new();
    for category in crate::family::category::CATEGORIES {
        let doc = FamilyDoc::blank(DocId(1), &base.model, category, "Family1").expect("a document");
        let s = staged(&doc, &doc.preview_type(), Display::default(), None);
        assert!(!s.part.is_empty(), "{category:?} stages a part for each of its forms");
    }
}
