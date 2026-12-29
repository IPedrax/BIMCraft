//! Section and elevation markers by phase, and names by the plan they were cut in: a cut is tied to its plan of
//! creation and named for it, as a ceiling plan follows its plan's name until it is renamed itself; its phase is
//! inherited from that plan and then its own, and the cut still shows the whole section.
use bimcraft_core::engine::Session;
use bimcraft_core::model::{Element, FORMAT, Model};
use serde_json::{Value, json};

fn name(s: &Session, id: u64) -> String {
    s.model.view_name(id).unwrap().to_string()
}

fn member(s: &Session, id: u64) -> bimcraft_core::model::Section {
    match s.model.elements.get(id) {
        Some(Element::Section(v) | Element::Elevation(v)) => v.clone(),
        _ => panic!("not a section or elevation"),
    }
}

#[test]
fn a_cut_is_named_for_its_plan_and_follows_its_rename_not_its_phase() {
    let mut s = Session::new();
    // Renaming the level's own plan makes it a view; the cut made in it is tied to it.
    let plan = s.execute("rename", &json!({"level": 100000, "plan": "floor", "rename": "Casa-Atual"})).unwrap()["id"].as_u64().unwrap();
    s.execute("graphics", &json!({"view": plan, "phase": "Existing", "phase_filter": "Show Complete"})).unwrap();
    let r = s.execute("section", &json!({"start": [0, 3000], "end": [8000, 3000], "view": plan})).unwrap();
    let first = r["id"].as_u64().unwrap();
    assert_eq!(r["name"], "Section 1 - Casa-Atual");
    assert_eq!(member(&s, first).graphics.phase.as_deref(), Some("Existing"), "the phase is inherited");
    assert_eq!(member(&s, first).origin, Some(s.model.guid(plan)));

    // Renaming the plan renames its sections, in the same step; the phase is untouched.
    s.execute("rename", &json!({"id": plan, "rename": "Casa-Reforma"})).unwrap();
    assert_eq!(name(&s, first), "Section 1 - Casa-Reforma");
    assert_eq!(member(&s, first).graphics.phase.as_deref(), Some("Existing"));

    // Changing the section's phase, or renaming the phase, does not rename it: the name is the plan's, not the phase's.
    s.execute("graphics", &json!({"view": first, "phase": "Demolition"})).unwrap();
    assert_eq!(name(&s, first), "Section 1 - Casa-Reforma");
    s.execute("phase", &json!({"name": "Demolition", "rename": "Strip-out"})).unwrap();
    assert_eq!(name(&s, first), "Section 1 - Casa-Reforma");
    assert_eq!(member(&s, first).graphics.phase.as_deref(), Some("Strip-out"));

    // Duplicating the section takes the next of its plan's names.
    let copy = s.execute("duplicate_view", &json!({"view": first, "mode": "duplicate"})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(name(&s, copy), "Section 2 - Casa-Reforma");
    assert_eq!(member(&s, copy).origin, Some(s.model.guid(plan)));

    // Duplicating the plan copies its tied sections under the new plan's name, tied to the copy.
    let reply = s.execute("duplicate_view", &json!({"view": plan, "name": "Casa-Demolicao"})).unwrap();
    assert_eq!(reply["sections"], 2);
    let plan_copy = reply["id"].as_u64().unwrap();
    let copied: Vec<String> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Section(v) if v.origin == Some(s.model.guid(plan_copy)) => Some(v.name.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(copied, ["Section 1 - Casa-Demolicao", "Section 2 - Casa-Demolicao"]);

    // A dependent view copies none: it shows its parent's.
    let reply = s.execute("duplicate_view", &json!({"view": plan, "mode": "dependent"})).unwrap();
    assert_eq!(reply["sections"], 0);
}

#[test]
fn a_name_written_by_hand_is_never_touched_and_an_untied_cut_is_as_before() {
    let mut s = Session::new();
    let plan = s.execute("duplicate_view", &json!({"view": 100000, "name": "Casa-Atual"})).unwrap()["id"].as_u64().unwrap();
    let manual = s.execute("section", &json!({"name": "Cut", "start": [0, 1000], "end": [8000, 1000], "view": plan})).unwrap()["id"]
        .as_u64()
        .unwrap();
    assert_eq!(member(&s, manual).origin, Some(s.model.guid(plan)), "tied, though named by hand");
    s.execute("rename", &json!({"id": plan, "rename": "Casa-Reforma"})).unwrap();
    assert_eq!(name(&s, manual), "Cut", "a name written by hand stays");

    // Duplicating that plan copies it under a Copy name, tied to the copy.
    let reply = s.execute("duplicate_view", &json!({"view": plan, "name": "Casa-Demolicao"})).unwrap();
    assert_eq!(reply["sections"], 1);
    assert!(s.model.view_named("Cut Copy 1").is_some());

    // No view: born as before, tied to none, showing everywhere.
    let r = s.execute("section", &json!({"start": [0, 500], "end": [8000, 500]})).unwrap();
    assert_eq!(r["name"], "Section 1");
    assert_eq!(member(&s, r["id"].as_u64().unwrap()).origin, None);
    assert_eq!(member(&s, r["id"].as_u64().unwrap()).graphics.phase, None);

    // A plan naming no phase still ties and names; only the phase inheritance is absent.
    let r = s.execute("elevation", &json!({"start": [0, -2000], "end": [8000, -2000], "view": 100000})).unwrap();
    assert_eq!(r["name"], "Elevation 1 - Level 1");
    assert_eq!(member(&s, r["id"].as_u64().unwrap()).graphics.phase, None);

    // `view` must be a plan.
    let e = s.execute("section", &json!({"start": [0, 0], "end": [8000, 0], "view": manual})).unwrap_err();
    assert!(e.contains("plan"), "{e}");

    // The plan going leaves its sections standing, tied to none, name and phase kept.
    s.execute("delete", &json!({"ids": [plan]})).unwrap();
    assert_eq!(name(&s, manual), "Cut");
    assert_eq!(member(&s, manual).origin, None);
}

#[test]
fn a_file_of_before_the_tie_opens_with_its_sections_untied() {
    let mut s = Session::new();
    let plan = s.execute("duplicate_view", &json!({"view": 100000, "name": "Casa-Atual"})).unwrap()["id"].as_u64().unwrap();
    let id = s.execute("section", &json!({"start": [0, 3000], "end": [8000, 3000], "view": plan})).unwrap()["id"].as_u64().unwrap();
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(file["format"], FORMAT);
    file["format"] = json!(FORMAT - 1);
    file["elements"][id.to_string()].as_object_mut().unwrap().remove("origin");
    let (m, left_out) = Model::read(&file.to_string()).unwrap();
    assert_eq!(left_out.len(), 0);
    assert_eq!(m.section(id).unwrap().origin, None);
    assert_eq!(m.section(id).unwrap().name, "Section 1 - Casa-Atual", "the name it had is kept");
}
