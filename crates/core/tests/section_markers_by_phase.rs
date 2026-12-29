//! Section and elevation markers by phase: a cut made in a plan inherits its phase and name,
//! and changing its phase renames a generated name and no other.
use bimcraft_core::engine::Session;
use bimcraft_core::model::Element;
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

#[test]
fn a_cut_inherits_the_phase_and_name_of_the_plan_it_is_made_in() {
    let mut s = Session::new();
    s.execute("graphics", &json!({"view": 100000, "phase": "Existing", "phase_filter": "Show Complete"})).unwrap();
    let r = s.execute("section", &json!({"start": [0, 3000], "end": [8000, 3000], "view": 100000})).unwrap();
    let first = r["id"].as_u64().unwrap();
    assert_eq!(r["name"], "Section 1 - Existing");
    assert_eq!(phase(&s, first).as_deref(), Some("Existing"));

    // The next cut, in another phase's plan, takes the next number across phases.
    s.execute("graphics", &json!({"view": 100000, "phase": "Demolition"})).unwrap();
    let r = s.execute("section", &json!({"start": [0, 3000], "end": [8000, 3000], "view": 100000})).unwrap();
    assert_eq!(r["name"], "Section 2 - Demolition");
    assert_eq!(phase(&s, r["id"].as_u64().unwrap()).as_deref(), Some("Demolition"));

    // A name given wins; the phase is still inherited.
    let r = s.execute("section", &json!({"name": "Cut", "start": [0, 1000], "end": [8000, 1000], "view": 100000})).unwrap();
    assert_eq!(r["name"], "Cut");
    assert_eq!(phase(&s, r["id"].as_u64().unwrap()).as_deref(), Some("Demolition"));

    // No view, or a plan naming no phase: born as before, showing everywhere.
    let r = s.execute("section", &json!({"start": [0, 500], "end": [8000, 500]})).unwrap();
    assert_eq!(r["name"], "Section 3");
    assert_eq!(phase(&s, r["id"].as_u64().unwrap()), None);
    s.execute("graphics", &json!({"view": 100000, "phase": null})).unwrap();
    let r = s.execute("elevation", &json!({"start": [0, -2000], "end": [8000, -2000], "view": 100000})).unwrap();
    assert_eq!(r["name"], "Elevation 1");
    assert_eq!(phase(&s, r["id"].as_u64().unwrap()), None);

    // `view` must be a plan.
    let e = s.execute("section", &json!({"start": [0, 0], "end": [8000, 0], "view": first})).unwrap_err();
    assert!(e.contains("plan"), "{e}");
}

#[test]
fn changing_the_phase_renames_a_generated_name_and_no_other() {
    let mut s = Session::new();
    let id = s.execute("section", &json!({"start": [0, 3000], "end": [8000, 3000]})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(name(&s, id), "Section 1");
    let r = s.execute("graphics", &json!({"view": id, "phase": "Existing"})).unwrap();
    assert_eq!(r["name"], "Section 1 - Existing");
    s.execute("graphics", &json!({"view": id, "phase": "Demolition"})).unwrap();
    assert_eq!(name(&s, id), "Section 1 - Demolition");

    // The duplicate's generated name follows too, in one step with the phase.
    let copy = s.execute("duplicate_view", &json!({"view": id, "mode": "duplicate"})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(name(&s, copy), "Section 1 - Demolition Copy 1");
    s.execute("graphics", &json!({"view": copy, "phase": "New Construction"})).unwrap();
    assert_eq!(name(&s, copy), "Section 1 - New Construction");

    // A name written by hand is never touched.
    let manual = s.execute("section", &json!({"name": "Section 9 - Reforma", "start": [0, 1000], "end": [8000, 1000]})).unwrap()["id"]
        .as_u64()
        .unwrap();
    s.execute("graphics", &json!({"view": manual, "phase": "Existing"})).unwrap();
    assert_eq!(name(&s, manual), "Section 9 - Reforma");

    // Renaming the phase itself carries the generated name with it.
    s.execute("phase", &json!({"name": "Demolition", "rename": "Strip-out"})).unwrap();
    assert_eq!(name(&s, id), "Section 1 - Strip-out");
    assert_eq!(phase(&s, id).as_deref(), Some("Strip-out"));
}
