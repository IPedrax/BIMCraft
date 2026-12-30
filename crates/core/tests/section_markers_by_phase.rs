//! Section and elevation markers by phase. Nothing ties a section to a view name or to a
//! phase: name and phase are the user's, set by hand. The system guarantees only the marker
//! rule — a section or elevation with a phase declared marks only plans of that phase, and
//! changing its phase moves the marker. With no phase declared anywhere, every cut marks
//! the plan, as today. No mandatory order: cuts first and views duplicated after, or views
//! duplicated first and cuts after, behave the same.
#![allow(clippy::unwrap_used, clippy::panic)] // A test: a fixture that fails is the test failing.

use bimcraft_core::engine::Session;
use bimcraft_core::model::Element;
use bimcraft_core::render::{self, Drawing, View};
use serde_json::json;

fn name(s: &Session, id: u64) -> String {
    s.model.view_name(id).unwrap().to_string()
}

fn phase(s: &Session, id: u64) -> Option<String> {
    match s.model.elements.get(id) {
        Some(Element::Section(v) | Element::Elevation(v)) => v.graphics.phase.clone(),
        _ => panic!("not a section or elevation"),
    }
}

fn marks(d: &Drawing, id: u64) -> bool {
    d.owners.contains(&Some(id))
}

fn plan(s: &Session, view: u64) -> Drawing {
    render::plan(&s.model, view, 1600, 1000)
}

#[test]
fn without_phase_control_every_cut_marks_the_plan() {
    let mut s = Session::new();
    let a = s.execute("section", &json!({"start": [-1000, 3000], "end": [9000, 3000]})).unwrap()["id"].as_u64().unwrap();
    let b = s.execute("section", &json!({"start": [4000, -1000], "end": [4000, 7000]})).unwrap()["id"].as_u64().unwrap();
    let e = s.execute("elevation", &json!({"start": [0, -2000], "end": [8000, -2000]})).unwrap()["id"].as_u64().unwrap();
    let d = plan(&s, 100000);
    assert!(marks(&d, a) && marks(&d, b) && marks(&d, e), "all the cuts in the same view, as today");
    // A duplicated plan, still naming no phase, marks them all too.
    let copy = s.execute("duplicate_view", &json!({"view": 100000})).unwrap()["id"].as_u64().unwrap();
    let d = plan(&s, copy);
    assert!(marks(&d, a) && marks(&d, b) && marks(&d, e));
}

#[test]
fn changing_a_sections_phase_moves_its_marker_to_the_new_phases_plan() {
    let mut s = Session::new();
    // Two plans, one per phase, declared by hand; a cut declared for Existing.
    s.execute("graphics", &json!({"view": 100000, "phase": "Existing"})).unwrap();
    let demolition_plan = s.execute("duplicate_view", &json!({"view": 100000})).unwrap()["id"].as_u64().unwrap();
    s.execute("graphics", &json!({"view": demolition_plan, "phase": "Demolition"})).unwrap();
    let cut = s.execute("section", &json!({"start": [-1000, 3000], "end": [9000, 3000]})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(phase(&s, cut), None, "born tied to no phase");
    assert!(marks(&plan(&s, 100000), cut) && marks(&plan(&s, demolition_plan), cut), "undeclared, it marks both");
    s.execute("graphics", &json!({"view": cut, "phase": "Existing"})).unwrap();
    // Both plans drawn and kept, as the screen keeps them.
    let view = View { cx: 4000., cy: 3000., scale: 0.1, angle: 0., width: 1600, height: 1000 };
    let (d, kept_existing) = render::draw_near_kept(&s.model, 100000, view, false, None);
    assert!(marks(&d, cut), "the existing plan marks its cut");
    let (d, kept_demolition) = render::draw_near_kept(&s.model, demolition_plan, view, false, None);
    assert!(!marks(&d, cut), "the demolition plan does not");
    // The section's phase is changed: the marker leaves the old plan and appears
    // in the new phase's, in the kept draws drawn again.
    s.execute("graphics", &json!({"view": cut, "phase": "Demolition"})).unwrap();
    let (d, _) = render::draw_near_kept(&s.model, 100000, view, false, Some(kept_existing));
    assert!(!marks(&d, cut), "gone from the existing plan");
    let (d, _) = render::draw_near_kept(&s.model, demolition_plan, view, false, Some(kept_demolition));
    assert!(marks(&d, cut), "and marking the demolition plan");
    // A whole draw agrees, both ways; elevations likewise.
    assert!(!marks(&plan(&s, 100000), cut));
    assert!(marks(&plan(&s, demolition_plan), cut));
    let elev = s.execute("elevation", &json!({"start": [0, -2000], "end": [8000, -2000]})).unwrap()["id"].as_u64().unwrap();
    s.execute("graphics", &json!({"view": elev, "phase": "Existing"})).unwrap();
    assert!(marks(&plan(&s, 100000), elev) && !marks(&plan(&s, demolition_plan), elev));
    s.execute("graphics", &json!({"view": elev, "phase": "Demolition"})).unwrap();
    assert!(!marks(&plan(&s, 100000), elev) && marks(&plan(&s, demolition_plan), elev));
}

#[test]
fn name_and_phase_are_the_users_and_nothing_renames() {
    let mut s = Session::new();
    let id = s.execute("section", &json!({"start": [0, 3000], "end": [8000, 3000]})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(name(&s, id), "Section 1");
    s.execute("graphics", &json!({"view": id, "phase": "Existing"})).unwrap();
    assert_eq!(name(&s, id), "Section 1");
    s.execute("graphics", &json!({"view": id, "phase": "Demolition"})).unwrap();
    assert_eq!(name(&s, id), "Section 1");
    let copy = s.execute("duplicate_view", &json!({"view": id, "mode": "duplicate"})).unwrap()["id"].as_u64().unwrap();
    let copy_name = name(&s, copy);
    s.execute("graphics", &json!({"view": copy, "phase": "New Construction"})).unwrap();
    assert_eq!(name(&s, copy), copy_name);
    s.execute("phase", &json!({"name": "Demolition", "rename": "Strip-out"})).unwrap();
    assert_eq!(name(&s, id), "Section 1");
    assert_eq!(phase(&s, id).as_deref(), Some("Strip-out"));
}

#[test]
fn cuts_first_then_views_duplicated_behaves_as_views_first_then_cuts() {
    // Cuts first: one cut, duplicated per phase afterwards.
    let mut s = Session::new();
    s.execute("graphics", &json!({"view": 100000, "phase": "Existing"})).unwrap();
    let cut = s.execute("section", &json!({"start": [-1000, 3000], "end": [9000, 3000]})).unwrap()["id"].as_u64().unwrap();
    s.execute("graphics", &json!({"view": cut, "phase": "Existing"})).unwrap();
    let twin = s.execute("duplicate_view", &json!({"view": cut, "mode": "duplicate"})).unwrap()["id"].as_u64().unwrap();
    s.execute("graphics", &json!({"view": twin, "phase": "Demolition"})).unwrap();
    let demolition_plan = s.execute("duplicate_view", &json!({"view": 100000})).unwrap()["id"].as_u64().unwrap();
    s.execute("graphics", &json!({"view": demolition_plan, "phase": "Demolition"})).unwrap();
    assert!(marks(&plan(&s, 100000), cut) && !marks(&plan(&s, 100000), twin));
    assert!(!marks(&plan(&s, demolition_plan), cut) && marks(&plan(&s, demolition_plan), twin));

    // Views first: the plans duplicated and set to their phases, the cuts made after.
    let mut s = Session::new();
    s.execute("graphics", &json!({"view": 100000, "phase": "Existing"})).unwrap();
    let demolition_plan = s.execute("duplicate_view", &json!({"view": 100000})).unwrap()["id"].as_u64().unwrap();
    s.execute("graphics", &json!({"view": demolition_plan, "phase": "Demolition"})).unwrap();
    let cut = s.execute("section", &json!({"start": [-1000, 3000], "end": [9000, 3000]})).unwrap()["id"].as_u64().unwrap();
    s.execute("graphics", &json!({"view": cut, "phase": "Existing"})).unwrap();
    let twin = s.execute("section", &json!({"start": [-1000, 3000], "end": [9000, 3000]})).unwrap()["id"].as_u64().unwrap();
    s.execute("graphics", &json!({"view": twin, "phase": "Demolition"})).unwrap();
    assert!(marks(&plan(&s, 100000), cut) && !marks(&plan(&s, 100000), twin));
    assert!(!marks(&plan(&s, demolition_plan), cut) && marks(&plan(&s, demolition_plan), twin));
}
