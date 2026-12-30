//! T24: a nested family chosen by a family type parameter. A host's parameter of kind `familytype` holds a family it nests
//! (of the parameter's category) and one of its types, `{"family", "type"}`; a nested instance `label`led with it shows that
//! family and type, per type, per component, or as a choice formula picks. Three levels down, a host's parameter associated
//! with a nested family's own picks inside it. The derived element of a shared instance keeps its GUID, and its tags,
//! through a swap.

mod bound_choice_tests;
mod host_cut_choice_tests;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;
use crate::model::{Element, Model};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn err(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} should be refused, not give {v}"),
        Err(e) => e,
    }
}

/// A box `w` by `d` and `h` high, of category `category`, its one type `ty`; `shared` or not.
fn part(category: &str, ty: &str, w: f64, d: f64, h: f64, shared: bool) -> Value {
    json!({"category": category, "shared": shared, "types": {ty: {}},
           "forms": [{"profile": [[0, 0], [w, 0], [w, d], [0, d]], "to": h}]})
}

fn choice(family: &str, ty: &str) -> Value {
    json!({"family": family, "type": ty})
}

/// A cabinet 600 by 400 and 800 high, types Small and Big, with a type parameter `Handle` (a generic family type); it nests a
/// Lever (40 by 20, 30 high) and a Knob (10 by 10, 50 high), shared as `shared` says, and a Shelf of furniture; an instance of
/// the Lever stands on its top at (100, 50), labelled `Handle`.
fn cabinet(shared: bool) -> Session {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "category": "furniture",
               "parameters": [{"name": "Width", "value": 600}, {"name": "Handle", "kind": "familytype", "of": "generic"}],
               "types": {"Small": {"Width": 600}, "Big": {"Width": 900}},
               "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 400], [0, 400]], "to": 800}]}),
    );
    for (name, def) in [
        ("Lever", part("generic", "L", 40.0, 20.0, 30.0, shared)),
        ("Knob", part("generic", "K", 10.0, 10.0, 50.0, shared)),
        ("Shelf", part("furniture", "S", 500.0, 300.0, 20.0, false)),
    ] {
        run(&mut s, "family", json!({"name": "Cabinet", "nest": {"definition": def, "name": name}}));
    }
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "nested_instance": {"family": "Lever", "type": "L", "at": [100, 50], "offset": 800, "label": "Handle"}}),
    );
    s
}

/// The top of what a component of `type_name` builds: 830 for a lever on the cabinet, 850 for a knob.
fn top(s: &mut Session, type_name: &str, params: Value) -> f64 {
    let id = run(s, "component", json!({"family": "Cabinet", "type": type_name, "at": [0, 0], "params": params}))["id"].as_u64().unwrap();
    let top = component_top(&s.model, id);
    run(s, "undo", json!({}));
    top
}

fn component_top(m: &Model, id: Id) -> f64 {
    let Some(Element::Component(c)) = m.elements.get(id) else { panic!("a component") };
    m.component_pieces(c).iter().flat_map(|p| p.tris.iter().flatten()).map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max)
}

fn types(s: &Session) -> Value {
    serde_json::to_value(&s.model.families["Cabinet"].types).unwrap()
}

#[test]
fn labelling_fills_null_values_with_the_instances_type() {
    let s = cabinet(false);
    // The default holds it; the types, set nothing, follow the default.
    let t = types(&s);
    assert!(t["Small"].get("Handle").is_none() && t["Big"].get("Handle").is_none(), "{t}");
    let handle = s.model.families["Cabinet"].parameters.iter().find(|p| p.name == "Handle").unwrap().clone();
    assert_eq!(handle.value, choice("Lever", "L"));
    // The family's reply says what it may pick.
    let mut s = s;
    let r = run(&mut s, "family", json!({"name": "Cabinet"}));
    assert_eq!(r["choices"]["Handle"], json!([choice("Lever", "L"), choice("Knob", "K")]), "{}", r["choices"]);
    assert_eq!(r["values"]["Small"]["Handle"], choice("Lever", "L"));
}

#[test]
fn a_type_value_swaps_the_nested_geometry() {
    let mut s = cabinet(false);
    assert_eq!(top(&mut s, "Big", json!({})), 830.0, "the lever");
    run(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Knob", "K")}}}));
    assert_eq!(top(&mut s, "Big", json!({})), 850.0, "the knob");
    assert_eq!(top(&mut s, "Small", json!({})), 830.0, "Small still the lever");
}

#[test]
fn an_instance_value_in_the_project_swaps_the_component() {
    let mut s = cabinet(false);
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Handle", "instance": true}}));
    let id = run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [0, 0]}))["id"].as_u64().unwrap();
    assert_eq!(component_top(&s.model, id), 830.0);
    run(&mut s, "modify", json!({"id": id, "params": {"Handle": choice("Knob", "K")}}));
    assert_eq!(component_top(&s.model, id), 850.0);
    // One of furniture, one it doesn't nest, a type its family hasn't: refused, the component as it was.
    for (v, says) in [(choice("Shelf", "S"), "Shelf"), (choice("Nope", "K"), "Nope"), (choice("Knob", "Z"), "`Z`")] {
        let e = err(&mut s, "modify", json!({"id": id, "params": {"Handle": v}}));
        assert!(e.contains("Handle") && e.contains(says), "{e}");
    }
    assert_eq!(component_top(&s.model, id), 850.0);
    // Its schedule shows it as Family : Type.
    assert_eq!(crate::schedule::field_text(&s.model, id, "Handle").as_deref(), Some("Knob : K"));
}

fn cabinet_with_recessed_pull() -> Session {
    let mut s = cabinet(false);
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Handle", "instance": true}}));
    let mut pull = part("generic", "Shallow", 40.0, 20.0, 10.0, false);
    pull["parameters"] = json!([{"name": "Height", "value": 10}, {"name": "Recess", "value": 2}]);
    pull["types"]["Deep"] = json!({"Height": 30});
    pull["forms"][0]["to"] = json!("Height - Recess");
    run(&mut s, "family", json!({"name": "Cabinet", "nest": {"name": "Pull", "definition": pull}}));
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Inset", "value": 2, "instance": true}}));
    let guid = s.model.families["Cabinet"].nested_instances[0].guid;
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": guid, "params": {"Recess": "Inset"}}}));
    s
}

#[test]
fn a_binding_that_breaks_an_unselected_family_type_choice_is_refused() {
    let mut s = cabinet_with_recessed_pull();
    let selected = choice("Pull", "Shallow");
    assert_eq!(top(&mut s, "Small", json!({})), 830.0);
    assert_eq!(top(&mut s, "Small", json!({"Handle": selected})), 808.0);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Cabinet.bimf");
    run(&mut s, "family", json!({"name": "Cabinet", "save": path}));
    let lever = run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [0, 0]}))["id"].as_u64().unwrap();
    let guid = s.model.families["Cabinet"].nested_instances[0].guid;
    let overrides = [("Handle".into(), selected.clone())].into();
    let before = s.model.to_json().unwrap();
    let edit = json!({"name": "Cabinet", "nested_instance": {"guid": guid, "params": {"Recess": 10}}});
    let message = match s.execute("family", &edit) {
        Err(e) => e,
        Ok(_) => {
            let f = &s.model.families["Cabinet"];
            let values = f.values("Small", &overrides).unwrap();
            panic!("family accepted the binding; the Shallow Pull preview has {} pieces", f.instance_pieces(0, &values).len());
        }
    };
    assert_eq!(
        message,
        "family `Cabinet`: type `Big`: nested instance 1: parameter `Handle` picks `Pull`'s type `Shallow`: form 1: sweeps nothing: from 0 to 0"
    );
    assert_eq!(s.model.to_json().unwrap(), before, "the previous family and its choices survive the refused edit");
    let f = &s.model.families["Cabinet"];
    assert_eq!(f.instance_pieces(0, &f.values("Small", &overrides).unwrap()).len(), 1, "the Shallow Pull still builds");
    assert_eq!(component_top(&s.model, lever), 830.0, "the placed default Lever survives");
    run(&mut s, "undo", json!({}));
    assert!(s.model.elements.get(lever).is_none(), "the next undo removes the preceding placement");
    let mut reopened = Session::new();
    run(&mut reopened, "family", json!({"path": path}));
    assert_eq!(top(&mut reopened, "Small", json!({"Handle": selected})), 808.0, "the saved family keeps its Shallow Pull");
}

#[test]
fn an_instance_specific_binding_builds_its_chosen_pull_or_reports_it_and_rolls_back() {
    let mut s = cabinet_with_recessed_pull();
    let deep = choice("Pull", "Deep");
    let shallow = choice("Pull", "Shallow");
    let id = run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [0, 0], "params": {"Handle": deep, "Inset": 12}}))
        ["id"]
        .as_u64()
        .unwrap();
    assert_eq!(component_top(&s.model, id), 818.0, "the Deep Pull builds with this component's inset");
    let message = err(&mut s, "modify", json!({"id": id, "params": {"Handle": shallow}}));
    for detail in ["Handle", "Pull", "Shallow", "sweeps nothing"] {
        assert!(message.contains(detail), "{message}");
    }
    assert_eq!(component_top(&s.model, id), 818.0);
    run(&mut s, "modify", json!({"id": id, "params": {"Handle": shallow, "Inset": 4}}));
    assert_eq!(component_top(&s.model, id), 806.0, "the same choice with a valid override");
}

#[test]
fn nested_cut_host_keeps_the_chosen_family_type_in_a_failed_component_override() {
    let mut s = cabinet_with_recessed_pull();
    let placed = run(
        &mut s,
        "component",
        json!({"family": "Cabinet", "type": "Small", "at": [0, 0], "params": {"Handle": choice("Pull", "Deep"), "Inset": 12}}),
    );
    let id = placed["id"].as_u64().unwrap();
    let change = json!({"id": id, "params": {"Handle": choice("Pull", "Shallow")}});
    let expected = err(&mut s, "modify", change.clone());
    for detail in ["Handle", "Pull", "Shallow", "sweeps nothing"] {
        assert!(expected.contains(detail), "{expected}");
    }

    run(&mut s, "family", json!({"name": "Cabinet", "nest": {"name": "Pull", "cut_host": true}}));
    assert_eq!(err(&mut s, "modify", change), expected);
    assert_eq!(component_top(&s.model, id), 818.0, "the failed change preserves the Deep Pull");
    run(&mut s, "modify", json!({"id": id, "params": {"Handle": choice("Pull", "Shallow"), "Inset": 4}}));
    assert_eq!(component_top(&s.model, id), 806.0, "the Shallow Pull still builds with a valid inset");
}

#[test]
fn an_unlabelled_instance_forwarding_a_bad_choice_names_the_host_parameter() {
    let mut s = cabinet_with_recessed_pull();
    let mut cartridge = run(&mut s, "family", json!({"name": "Cabinet"}))["family"].clone();
    cartridge["category"] = json!("casework");
    run(&mut s, "family", json!({"name": "Cabinet", "nest": {"name": "Cartridge", "definition": cartridge}}));
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "parameter": {
            "name": "Accessory", "kind": "familytype", "of": "generic", "instance": true, "value": choice("Lever", "L")
        }}),
    );
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "parameter": {
            "name": "Offered", "kind": "familytype", "of": "generic", "formula": "if(Width > 0, Accessory, Handle)"
        }}),
    );
    // The active branch of Offered forwards Accessory to the Cartridge. A 10 mm inset fits the Lever and the Deep Pull.
    let message = err(
        &mut s,
        "family",
        json!({"name": "Cabinet", "nested_instance": {
            "family": "Cartridge", "type": "Small", "params": {"Handle": "Offered", "Inset": 10}
        }}),
    );
    assert!(message.contains("parameter `Accessory` picks `Pull`'s type `Shallow`"), "{message}");
    assert!(message.contains("sweeps nothing"), "{message}");
}

#[test]
fn a_family_type_value_must_name_a_nested_family_of_its_category() {
    let mut s = cabinet(false);
    let e = err(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Shelf", "S")}}}));
    assert!(e.contains("Handle") && e.contains("Shelf") && e.contains("generic"), "{e}");
    let e = err(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Nope", "K")}}}));
    assert!(e.contains("Handle") && e.contains("Nope"), "{e}");
}

#[test]
fn a_family_type_value_naming_a_missing_type_is_refused() {
    let mut s = cabinet(false);
    let e = err(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Knob", "Round")}}}));
    assert!(e.contains("Handle") && e.contains("Round"), "{e}");
}

#[test]
fn hostile_family_type_values_are_refused_not_panicked() {
    let mut s = cabinet(false);
    let long = "x".repeat(10_000);
    for v in [
        json!(5),
        json!("Knob : K"),
        json!({"family": "Knob"}),
        json!({"family": "Knob", "type": "K", "x": 1}),
        json!({"family": long, "type": "K"}),
        json!({"family": "Kn\nob", "type": "K"}),
        json!({"family": 5, "type": []}),
        json!([1, 2]),
    ] {
        let e = err(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": v}}}));
        assert!(e.contains("Handle"), "{v}: {e}");
    }
    s.model.check().unwrap();
}

#[test]
fn a_label_must_be_a_family_type_parameter_of_the_instances_category() {
    let mut s = cabinet(false);
    let g = s.model.families["Cabinet"].nested_instances[0].guid;
    let e = err(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "label": "Width"}}));
    assert!(e.contains("Width") && e.contains("family type"), "{e}");
    let e = err(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "label": "Nope"}}));
    assert!(e.contains("Nope"), "{e}");
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Unit", "kind": "familytype", "of": "furniture"}}));
    let e = err(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "label": "Unit"}}));
    assert_eq!(
        e,
        "family `Cabinet`: nested instance 1: it is labelled `Unit`, a family type of furniture, and `Lever` is of generic: \
         label it with one of its category",
        "the label's own error, not a value's"
    );
    // Unlabelled, it shows its own family and type, whatever the parameter says.
    run(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Knob", "K")}}}));
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "label": null}}));
    assert_eq!(top(&mut s, "Big", json!({})), 830.0);
    // A label's parameter can't be deleted while it labels.
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "label": "Handle"}}));
    let e = err(&mut s, "family", json!({"name": "Cabinet", "delete_parameter": ["Handle"]}));
    assert!(e.contains("Handle"), "{e}");
}

#[test]
fn a_choice_formula_picks_by_a_yes_no() {
    let mut s = cabinet(false);
    for p in [
        json!({"name": "Round", "kind": "yesno", "value": false}),
        json!({"name": "Long Handle", "kind": "familytype", "of": "generic", "value": choice("Lever", "L")}),
        json!({"name": "Round Handle", "kind": "familytype", "of": "generic", "value": choice("Knob", "K")}),
    ] {
        run(&mut s, "family", json!({"name": "Cabinet", "parameter": p}));
    }
    run(&mut s, "family", json!({"name": "Cabinet", "types": {"Small": {"Round": false}, "Big": {"Round": true}}}));
    // Its formula decides: the types no longer set it.
    let t = json!({"Small": {"Handle": null}, "Big": {"Handle": null}});
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "types": t, "parameter": {"name": "Handle", "formula": "if(Round, Round Handle, Long Handle)"}}),
    );
    assert_eq!(top(&mut s, "Small", json!({})), 830.0);
    assert_eq!(top(&mut s, "Big", json!({})), 850.0);
    // Renamed, the formula and the label follow.
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Round Handle", "rename": "Knobbed"}}));
    let f = &s.model.families["Cabinet"];
    assert_eq!(f.parameters.iter().find(|p| p.name == "Handle").unwrap().formula.as_deref(), Some("if(Round, Knobbed, Long Handle)"));
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Handle", "rename": "Pull"}}));
    assert_eq!(s.model.families["Cabinet"].nested_instances[0].label.as_deref(), Some("Pull"));
    assert_eq!(top(&mut s, "Big", json!({})), 850.0);
}

#[test]
fn a_choice_formula_with_a_literal_or_another_category_or_a_cycle_is_refused() {
    let mut s = cabinet(false);
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Unit", "kind": "familytype", "of": "furniture"}}));
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Other", "kind": "familytype", "of": "generic"}}));
    let t = json!({"Small": {"Handle": null}, "Big": {"Handle": null}});
    for (formula, says) in [
        (
            "if(Width > 700, 5, Other)",
            "parameter `Handle`: a family type's formula picks among family type parameters of its category: another's name, or \
             `if(condition, one, other)`",
        ),
        ("Width", "parameter `Handle`: its formula picks `Width`, which isn't a family type parameter"),
        ("Unit", "parameter `Handle`: its formula picks `Unit`, a family type of another category"),
        ("if(Width > 700, Handle, Other)", "`Handle`'s formula comes back to itself"),
        ("if(Other, Other, Other)", "`Other` isn't a number"),
    ] {
        let e = err(&mut s, "family", json!({"name": "Cabinet", "types": t, "parameter": {"name": "Handle", "formula": formula}}));
        assert!(e.contains(says), "{formula}: {e}");
    }
}

#[test]
fn deleting_a_nested_family_a_value_names_is_refused() {
    let mut s = cabinet(false);
    run(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Knob", "K")}}}));
    let e = err(&mut s, "family", json!({"name": "Cabinet", "delete_nested": ["Knob"]}));
    assert!(e.contains("Knob") && e.contains("Handle"), "{e}");
}

/// The cabinet's definition as a file holds it, `change`d.
fn definition(s: &mut Session, change: impl Fn(&mut Value)) -> Value {
    let mut d = run(s, "family", json!({"name": "Cabinet"}))["family"].clone();
    change(&mut d);
    d
}

#[test]
fn reload_keeps_family_type_values_that_still_exist() {
    let mut s = cabinet(false);
    run(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Knob", "K")}}}));
    // A version that still nests the knob keeps Big's.
    let d = definition(&mut s, |d| d["types"]["Big"]["Handle"] = choice("Lever", "L"));
    run(&mut s, "family", json!({"name": "Cabinet", "definition": d, "overwrite": "version"}));
    assert_eq!(types(&s)["Big"]["Handle"], choice("Knob", "K"));
    // One without the knob takes its own.
    let d = definition(&mut s, |d| {
        d["types"]["Big"]["Handle"] = choice("Lever", "L");
        let nested = d["nested"].as_array_mut().unwrap();
        nested.retain(|n| n["name"] != "Knob");
    });
    run(&mut s, "family", json!({"name": "Cabinet", "definition": d, "overwrite": "version"}));
    assert_eq!(types(&s)["Big"]["Handle"], choice("Lever", "L"));
}

#[test]
fn reload_refuses_an_instance_override_naming_a_vanished_family() {
    let mut s = cabinet(false);
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Handle", "instance": true}}));
    run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [0, 0], "params": {"Handle": choice("Knob", "K")}}));
    let d = definition(&mut s, |d| d["nested"].as_array_mut().unwrap().retain(|n| n["name"] != "Knob"));
    let e = err(&mut s, "family", json!({"name": "Cabinet", "definition": d, "overwrite": "version"}));
    assert!(e.contains("Handle") && e.contains("Knob"), "{e}");
    assert!(s.model.families["Cabinet"].nested.iter().any(|n| n.name == "Knob"), "the reload refused whole");
}

#[test]
fn insert_from_file_keeps_family_type_values() {
    let mut s = cabinet(false);
    run(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Knob", "K")}}}));
    run(&mut s, "component", json!({"family": "Cabinet", "type": "Big", "at": [0, 0]}));
    let path = std::env::temp_dir().join(format!("bimcraft-t24-insert-{}.bimcraft", std::process::id()));
    let path = path.to_string_lossy().into_owned();
    run(&mut s, "save", json!({"path": path}));
    let mut other = Session::new();
    run(&mut other, "insert", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    let id = other.model.elements.iter().find(|(_, e)| matches!(e, Element::Component(_))).map(|(id, _)| *id).unwrap();
    assert_eq!(component_top(&other.model, id), 850.0, "the knob, in the project it came into");
    other.model.check().unwrap();
}

#[test]
fn a_swapped_shared_instance_keeps_its_element_guid_and_tag() {
    let mut s = cabinet(true);
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Handle", "instance": true}}));
    let id = run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [0, 0]}))["id"].as_u64().unwrap();
    let nested = |m: &Model| -> Vec<(Id, crate::nested_elements::NestedElement)> {
        m.elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Nested(n) => Some((*id, n.clone())),
                _ => None,
            })
            .collect()
    };
    let (handle, n) = nested(&s.model).pop().unwrap();
    assert_eq!(n.family, "Lever");
    let guid = s.model.guid(handle);
    assert_eq!(guid, crate::nested_elements::guid_of(s.model.guid(id), &[s.model.families["Cabinet"].nested_instances[0].guid]));
    let tag = run(&mut s, "tag", json!({"ids": [handle]}))["ids"][0].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": id, "params": {"Handle": choice("Knob", "K")}}));
    let after = nested(&s.model);
    assert_eq!(after.len(), 1);
    assert_eq!(s.model.guid(after[0].0), guid, "the same element");
    assert_eq!((after[0].1.family.as_str(), after[0].1.type_name.as_str()), ("Knob", "K"));
    let Some(Element::Tag(t)) = s.model.elements.get(tag) else { panic!("the tag stays") };
    assert_eq!(t.host, guid);
    assert_eq!(s.model.tag_text(t), "K");
    // IFC names it by what it shows now.
    assert!(crate::ifc::export(&s.model).contains("'Knob:K'"));
}

#[test]
fn a_file_with_family_type_values_says_format_22_and_holds_them() {
    let mut s = cabinet(false);
    run(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Knob", "K")}}}));
    // What a build of 22 from before family type values refuses to open: a family type parameter holding one, here its
    // default (filled when the instance was labelled) and a type's.
    let held = |f: &Value| -> Vec<Value> {
        let p = f["parameters"].as_array().unwrap().iter().find(|p| p["name"] == "Handle").unwrap().clone();
        vec![p["value"].clone(), f["types"]["Big"]["Handle"].clone()]
    };
    let f = serde_json::to_value(&s.model.families["Cabinet"]).unwrap();
    assert!(held(&f).iter().all(|v| v.is_object()), "{:?}", held(&f));
    const { assert!(crate::model::FORMAT >= 22) };
    let text = s.model.to_json().unwrap();
    let file: Value = serde_json::from_str(&text).unwrap();
    // Readers through 21 report a newer file before reading any family type values.
    assert_eq!(file["format"], json!(crate::model::FORMAT));
    assert!(text.contains("\"label\": \"Handle\"") || text.contains("\"label\":\"Handle\""), "the label is in the file");
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    back.check().unwrap();
    assert_eq!(serde_json::to_value(&back.families["Cabinet"].types).unwrap()["Big"]["Handle"], choice("Knob", "K"));
    let mut old = file.clone();
    old["format"] = json!(crate::model::FORMAT + 1);
    assert!(Model::read(&old.to_string()).is_err(), "a newer file is refused");
}

/// Three levels: the cabinet's `Handle` is associated, through its instance of a Plate (casework, shared), with the plate's own
/// `Handle`, which labels the plate's instance of the Lever; the cabinet nests the Lever and the Knob too (shared, they come
/// with the plate). The cabinet's type picks what stands on the plate.
#[test]
fn a_host_parameter_associated_into_b_swaps_c_three_levels_deep() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "category": "furniture",
               "parameters": [{"name": "Handle", "kind": "familytype", "of": "generic"}],
               "types": {"Small": {}, "Big": {}},
               "forms": [{"profile": [[0, 0], [600, 0], [600, 400], [0, 400]], "to": 800}]}),
    );
    let mut plate = part("casework", "P", 100.0, 100.0, 10.0, true);
    plate["parameters"] = json!([{"name": "Handle", "kind": "familytype", "of": "generic"}]);
    plate["nested"] = json!([{"name": "Lever", "family": part("generic", "L", 40.0, 20.0, 30.0, true)}, {"name": "Knob", "family": part("generic", "K", 10.0, 10.0, 50.0, true)}]);
    plate["nested_instances"] = json!([{"family": "Lever", "type": "L", "offset": 10, "label": "Handle"}]);
    plate["types"]["P"]["Handle"] = choice("Lever", "L");
    run(&mut s, "family", json!({"name": "Cabinet", "nest": {"definition": plate, "name": "Plate"}}));
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "nested_instance": {"family": "Plate", "type": "P", "offset": 800, "params": {"Handle": "Handle"}}}),
    );
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "types": {"Small": {"Handle": choice("Lever", "L")}, "Big": {"Handle": choice("Knob", "K")}}}),
    );
    let small = run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [0, 0]}))["id"].as_u64().unwrap();
    let big = run(&mut s, "component", json!({"family": "Cabinet", "type": "Big", "at": [2000, 0]}))["id"].as_u64().unwrap();
    assert_eq!(component_top(&s.model, small), 840.0, "a lever on the plate");
    assert_eq!(component_top(&s.model, big), 860.0, "a knob on the plate");
    let on = |m: &Model, host: Id| -> Vec<(Id, crate::nested_elements::NestedElement)> {
        m.elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Nested(n) if n.host == m.guid(host) && n.path.len() == 2 => Some((*id, n.clone())),
                _ => None,
            })
            .collect()
    };
    let (c, n) = on(&s.model, big).pop().expect("the knob, three levels down, an element of its own");
    assert_eq!(n.family, "Knob");
    let guid = s.model.guid(c);
    // The big cabinet's type picks the lever again: the same element, by its GUID.
    run(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Lever", "L")}}}));
    let (c, n) = on(&s.model, big).pop().unwrap();
    assert_eq!((s.model.guid(c), n.family.as_str()), (guid, "Lever"));
    // Associated with a parameter of another category, or with a literal: refused.
    let g = s.model.families["Cabinet"].nested_instances[0].guid;
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Unit", "kind": "familytype", "of": "furniture"}}));
    let e = err(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "params": {"Handle": "Unit"}}}));
    assert!(e.contains("Handle") && e.contains("Unit"), "{e}");
    // A generic family the cabinet nests and the plate doesn't: the cabinet's Handle could pick what the plate can't.
    let e = err(
        &mut s,
        "family",
        json!({"name": "Cabinet", "nest": {"definition": part("generic", "B", 5.0, 5.0, 5.0, false), "name": "Bolt"}}),
    );
    assert!(e.contains("Bolt") && e.contains("Plate"), "{e}");
}

#[test]
fn filling_happens_only_when_a_label_is_set_or_changed() {
    let mut s = cabinet(false);
    let g = s.model.families["Cabinet"].nested_instances[0].guid;
    let handle = |s: &Session| s.model.families["Cabinet"].parameters.iter().find(|p| p.name == "Handle").unwrap().value.clone();
    // Taken back to none after labelling: it stays none through later edits, and the instance shows its own.
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Handle", "value": null}}));
    run(&mut s, "family", json!({"name": "Cabinet", "parameter": {"name": "Width", "value": 650}}));
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "at": [120, 50]}}));
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "label": "Handle"}}));
    assert_eq!(handle(&s), Value::Null, "the same label again changes nothing");
    let r = run(&mut s, "family", json!({"name": "Cabinet"}));
    assert_eq!(r["values"]["Big"]["Handle"], Value::Null);
    assert_eq!(top(&mut s, "Big", json!({})), 830.0, "its own lever");
    // A type set to the knob keeps it, and one set back to none follows the default again.
    run(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": choice("Knob", "K")}}}));
    run(&mut s, "family", json!({"name": "Cabinet", "types": {"Big": {"Handle": null}}}));
    assert!(types(&s)["Big"].get("Handle").is_none());
    // Labelled anew (taken off, then on), it fills again.
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "label": null}}));
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "label": "Handle"}}));
    assert_eq!(handle(&s), choice("Lever", "L"));
}

#[test]
fn a_swap_between_a_shared_and_an_unshared_family_takes_the_element_away_and_brings_it_back() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "category": "furniture",
               "parameters": [{"name": "Handle", "kind": "familytype", "of": "generic", "instance": true}],
               "types": {"Small": {}}, "forms": [{"profile": [[0, 0], [600, 0], [600, 400], [0, 400]], "to": 800}]}),
    );
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "nest": {"definition": part("generic", "L", 40.0, 20.0, 30.0, true), "name": "Lever"}}),
    );
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "nest": {"definition": part("generic", "K", 10.0, 10.0, 50.0, false), "name": "Knob"}}),
    );
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "nested_instance": {"family": "Lever", "type": "L", "at": [100, 50], "offset": 800, "label": "Handle"}}),
    );
    let id = run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [0, 0]}))["id"].as_u64().unwrap();
    let nested = |m: &Model| -> Vec<Id> { m.elements.iter().filter(|(_, e)| matches!(e, Element::Nested(_))).map(|(id, _)| *id).collect() };
    let tags = |m: &Model| m.elements.values().filter(|e| matches!(e, Element::Tag(_))).count();
    let lever = nested(&s.model)[0];
    let guid = s.model.guid(lever);
    run(&mut s, "tag", json!({"ids": [lever]}));
    // To the knob, which isn't shared: no element, no tag.
    run(&mut s, "modify", json!({"id": id, "params": {"Handle": choice("Knob", "K")}}));
    assert!(nested(&s.model).is_empty());
    assert_eq!(tags(&s.model), 0);
    // Undone, both are back, by the same GUID.
    run(&mut s, "undo", json!({}));
    assert_eq!(nested(&s.model).iter().map(|id| s.model.guid(*id)).collect::<Vec<_>>(), [guid]);
    assert_eq!(tags(&s.model), 1);
    // To the knob and back to the lever: the element comes back by the same GUID; the tag went with it.
    run(&mut s, "modify", json!({"id": id, "params": {"Handle": choice("Knob", "K")}}));
    run(&mut s, "modify", json!({"id": id, "params": {"Handle": choice("Lever", "L")}}));
    assert_eq!(nested(&s.model).iter().map(|id| s.model.guid(*id)).collect::<Vec<_>>(), [guid]);
    assert_eq!(tags(&s.model), 0);
}

/// A choice formula whose condition is no number a float holds, an `if` picking itself on the branch not taken, and an
/// association three levels down, all past reading: worked out or refused, never a panic, the model as it was.
#[test]
fn a_hostile_choice_formula_and_association_are_worked_out_or_refused() {
    let mut s = cabinet(false);
    let before = s.model.families["Cabinet"].clone();
    for p in [
        json!({"name": "Cabinet", "parameter": {"name": "Other", "kind": "familytype", "of": "generic", "value": choice("Knob", "K")}}),
        json!({"name": "Cabinet", "types": {"Small": {"Handle": null}, "Big": {"Handle": null}},
               "parameter": {"name": "Handle", "formula": "if(1e308 * 1e308 - 1e308 * 1e308, Other, if(0 / 0, Handle, Other))"}}),
    ] {
        let _ = s.execute("family", &p);
    }
    s.model.check().unwrap();
    let mut plate = part("casework", "P", 100.0, 100.0, 10.0, false);
    plate["parameters"] = json!([{"name": "Pick", "kind": "familytype", "of": "generic"}]);
    plate["nested"] = json!([{"name": "Lever", "family": part("generic", "L", 40.0, 20.0, 30.0, false)},
                             {"name": "Knob", "family": part("generic", "K", 10.0, 10.0, 50.0, false)}]);
    plate["nested_instances"] = json!([{"family": "Lever", "type": "L", "label": "Pick"}]);
    plate["types"]["P"]["Pick"] = choice("Knob", "Z");
    let _ = s.execute("family", &json!({"name": "Cabinet", "nest": {"definition": plate, "name": "Plate"}}));
    plate["types"]["P"]["Pick"] = choice("Knob", "K");
    let _ = s.execute("family", &json!({"name": "Cabinet", "nest": {"definition": plate, "name": "Plate"}}));
    let _ = s.execute(
        "family",
        &json!({"name": "Cabinet", "nested_instance": {"family": "Plate", "type": "P", "params": {"Pick": "Other", "Nope": "Width / 0"}}}),
    );
    let _ =
        s.execute("family", &json!({"name": "Cabinet", "nested_instance": {"family": "Plate", "type": "P", "params": {"Pick": "Handle"}}}));
    s.model.check().unwrap();
    assert_ne!(s.model.families["Cabinet"], before, "something got past reading");
    top(&mut s, "Big", json!({}));
}

fn host_with_labelled_pull_choices() -> Value {
    let mut leaf = part("generic", "One", 20.0, 20.0, 10.0, false);
    leaf["types"] = json!({"One": {}, "Two": {}, "Three": {}});
    leaf["parameters"] = json!([{"name": "Depth", "value": 10}]);
    leaf["forms"][0]["to"] = json!("Depth");
    let types = (0..342)
        .map(|i| {
            let settings = if i % 2 == 0 { json!({}) } else { json!({"Pick": choice("Pull", "One")}) };
            (format!("Host {i:03}"), settings)
        })
        .collect::<serde_json::Map<_, _>>();
    json!({"name": "Cabinet", "types": types,
        "parameters": [{"name": "Pick", "kind": "familytype", "of": "generic", "value": choice("Pull", "One")}],
        "nested": [{"name": "Pull", "family": leaf}],
        "nested_instances": [{"family": "Pull", "type": "One", "label": "Pick"}]})
}

#[test]
fn identical_host_types_reuse_the_labelled_instances_bound_choice_checks() {
    use crate::family::nested::take_validation_build_peak;

    let mut host = host_with_labelled_pull_choices();
    let validate = |host: &Value| {
        take_validation_build_peak();
        Session::new().execute("family", host).unwrap();
        take_validation_build_peak()
    };
    let base = validate(&host);
    host["nested_instances"][0]["params"] = json!({"Depth": 10});
    let bound = validate(&host);
    println!("342 labelled host types: {base} nested builds without the binding, {bound} with it");
    assert!(bound <= base + 6, "{base} builds without a binding, {bound} for the same three choices across 342 host types");
}

#[test]
fn bound_choice_trials_share_equivalent_yesno_inputs() {
    use crate::family::nested::take_validation_build_peak;

    let mut host = host_with_labelled_pull_choices();
    host["nested_instances"][0]["params"] = json!({"Depth": 10});
    for bit in 0..9 {
        let name = format!("Flag{bit}");
        host["parameters"].as_array_mut().unwrap().push(json!({"name":name,"kind":"yesno","value":true}));
        for (mask, settings) in host["types"].as_object_mut().unwrap().values_mut().enumerate() {
            settings[&name] = if mask & (1 << bit) == 0 { json!(true) } else { json!(1) };
        }
    }
    take_validation_build_peak();
    Session::new().execute("family", &host).unwrap();
    let built = take_validation_build_peak();
    println!("342 host types with mixed Yes/No encodings: {built} nested builds");
    assert_eq!(built, 688);
}

#[test]
fn bound_choice_trials_distinguish_signed_zero_in_symbol_text() {
    let mut safe = part("generic", "Normal", 4.0, 4.0, 3.0, false);
    safe["parameters"] = json!([{"name":"Amount","kind":"number","value":0.0}]);
    let mut lettered = safe.clone();
    lettered["parameters"].as_array_mut().unwrap().push(json!({"name":"Prefix","kind":"text","value":"a".repeat(255)}));
    lettered["symbols"] = json!([{"text":{"at":[0,0],"height":10,"value":"{Prefix}{Amount}"}}]);
    let mut host = json!({"name":"Labelled symbol", "types":{"A-positive":{"Amount":0.0}},
        "parameters":[{"name":"Pick","kind":"familytype","of":"generic","value":choice("Safe","Normal")},
                      {"name":"Amount","kind":"number","value":0.0}],
        "nested":[{"name":"Safe","family":safe},{"name":"Lettered","family":lettered}],
        "nested_instances":[{"family":"Safe","type":"Normal","label":"Pick","params":{"Amount":"Amount"}}]});
    Session::new().execute("family", &host).unwrap();
    host["types"]["B-negative"] = json!({"Amount":-0.0_f64});
    let error = Session::new().execute("family", &host).expect_err("the alternate lettered choice spells negative zero with a sign");
    assert!(error.contains("B-negative") && error.contains("its text is longer than 256 characters"), "{error}");
}

/// The association check compares every choice of the host with the nested family's once: four families of `n` types each,
/// checked at two sizes, grow as the choices do, not as their square.
#[test]
fn the_association_check_grows_with_the_choices_not_their_square() {
    fn with_types(n: usize) -> Session {
        let names: serde_json::Map<String, Value> = (0..n).map(|i| (format!("T{i}"), json!({}))).collect();
        let leaf = json!({"category": "generic", "types": names});
        let fams: Vec<Value> = (0..4).map(|k| json!({"name": format!("F{k}"), "family": leaf})).collect();
        let mut s = Session::new();
        let mut plate = json!({"category": "casework", "types": {"P": {}}, "nested": fams,
                               "parameters": [{"name": "Pick", "kind": "familytype", "of": "generic"}]});
        plate["nested_instances"] = json!([{"family": "F0", "type": "T0", "label": "Pick"}]);
        run(
            &mut s,
            "family",
            json!({"name": "Cabinet", "category": "furniture", "types": {"A": {}}, "nested": fams.iter().cloned().chain([json!({"name": "Plate", "family": plate})]).collect::<Vec<_>>(),
                   "parameters": [{"name": "Pick", "kind": "familytype", "of": "generic"}],
                   "nested_instances": [{"family": "Plate", "type": "P", "params": {"Pick": "Pick"}}]}),
        );
        s
    }
    let timed = |n: usize| {
        use crate::family::nested::{MAX_NESTED_BUILDS, take_validation_build_peak};

        take_validation_build_peak();
        let mut s = with_types(n);
        let seconds = (0..3)
            .map(|i| {
                let t = std::time::Instant::now();
                run(
                    &mut s,
                    "family",
                    json!({"name": "Cabinet", "parameter": {"name": "Pick", "group": if i % 2 == 0 { "data" } else { "other" }}}),
                );
                t.elapsed().as_secs_f64()
            })
            .fold(f64::INFINITY, f64::min);
        let builds = take_validation_build_peak();
        println!("4 × {n} types: peak {builds} nested builds per validation, {} below {MAX_NESTED_BUILDS}", MAX_NESTED_BUILDS - builds);
        run(&mut s, "family", json!({"name":"Cabinet","parameter":{"name":"Pick","value":choice("F0","T0")}}));
        let named_builds = take_validation_build_peak();
        println!("4 × {n} types and a named default: peak {named_builds} nested builds with the empty choice checked");
        assert!(named_builds <= builds * 2, "one extra empty trial is sufficient");
        (seconds, builds, named_builds)
    };
    let ((small, small_builds, small_named), (large, large_builds, large_named)) = (timed(250), timed(1000));
    assert_eq!(small_named, large_named, "the empty trial does not enumerate the other named choices");
    assert!(small_builds > 0, "the fixture validates a nested instance");
    assert_eq!(large_builds, small_builds, "extra choices forwarded without geometric overrides need no more nested builds");
    assert!(large < 20.0, "4 × 1000 types took {large} s a command");
    assert!(large < small * 9.0 + 0.05, "four times the choices took {:.1} times as long ({small} s, {large} s)", large / small);
}
