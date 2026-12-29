//! Material priorities as commands: a material's number, the project's switch, and what files and IFC keep of them.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::priority;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

#[test]
fn a_material_has_a_priority_from_0_to_999_and_none_counts_as_500() {
    let mut s = Session::new();
    // The starter's: what carries over what fills over what finishes.
    let of = |s: &Session, n: &str| priority::of(&s.model, n);
    assert!(of(&s, "Concrete") > of(&s, "Brick") && of(&s, "Brick") > of(&s, "Insulation") && of(&s, "Insulation") > of(&s, "Plaster"));
    assert_eq!(of(&s, "no such material"), priority::UNSET);
    let made = run(&mut s, "material", json!({"name": "Clad", "color": "#102030"}));
    assert!(made["material"].get("priority").is_none(), "{made}");
    assert_eq!(of(&s, "Clad"), priority::UNSET);
    let made = run(&mut s, "material", json!({"name": "Clad", "priority": 0}));
    assert_eq!(made["material"]["priority"], json!(0));
    run(&mut s, "material", json!({"name": "Clad", "priority": 999}));
    assert_eq!(of(&s, "Clad"), 999);
    for bad in [json!(1000), json!(-1), json!(1.5), json!("strong"), json!([1])] {
        let e = s.execute("material", &json!({"name": "Clad", "priority": bad})).unwrap_err();
        assert!(e.contains("0 to 999"), "{e}");
    }
    assert_eq!(of(&s, "Clad"), 999);
    // A copy is as strong; null takes it away.
    run(&mut s, "material", json!({"name": "Clad", "duplicate": "Clad 2"}));
    assert_eq!(of(&s, "Clad 2"), 999);
    run(&mut s, "material", json!({"name": "Clad", "priority": null}));
    assert_eq!(of(&s, "Clad"), priority::UNSET);
    run(&mut s, "undo", json!({}));
    assert_eq!(of(&s, "Clad"), 999);
}

#[test]
fn a_project_turns_the_intersections_on_and_lists_its_materials_the_strongest_first() {
    let mut s = Session::new();
    let told = run(&mut s, "material_priorities", json!({}));
    assert_eq!(told["on"], json!(false));
    assert!(s.steps(false).is_empty(), "asking changes nothing");
    let list: Vec<u64> = told["materials"].as_array().unwrap().iter().map(|x| x["priority"].as_u64().unwrap()).collect();
    assert!(list.windows(2).all(|w| w[0] >= w[1]), "{list:?}");
    assert_eq!(told["materials"][0]["name"], json!("Metal"));
    let told = run(&mut s, "material_priorities", json!({"on": true, "set": {"Plaster": 960, "Glass": 12}}));
    assert_eq!((told["on"].clone(), told["materials"][0]["name"].clone()), (json!(true), json!("Plaster")));
    assert_eq!(priority::of(&s.model, "Glass"), 12);
    run(&mut s, "undo", json!({}));
    assert!(!s.model.material_priorities);
    for bad in [json!({"on": 1}), json!({"set": {"Nothing": 5}}), json!({"set": {"Glass": 1000}}), json!({"set": 5}), json!({"of": 1})] {
        assert!(s.execute("material_priorities", &bad).is_err(), "{bad}");
        assert!(!s.model.material_priorities);
    }
}

#[test]
fn a_file_from_before_priorities_is_off_and_turning_it_on_gives_the_starters_theirs() {
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Our own", "color": "#102030"}));
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    file["format"] = json!(40);
    for x in file["materials"].as_object_mut().unwrap().values_mut() {
        x.as_object_mut().unwrap().remove("priority");
    }
    let (m, left_out) = crate::model::Model::read(&file.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert!(!m.material_priorities && m.materials.values().all(|x| x.priority.is_none()));
    let mut t = Session::new();
    t.model = m.into();
    // One set by hand first is left as it is.
    run(&mut t, "material", json!({"name": "Brick", "priority": 5}));
    let told = run(&mut t, "material_priorities", json!({"on": true}));
    assert!(told["given"].as_u64().unwrap() > 10, "{told}");
    assert_eq!(priority::of(&t.model, "Brick"), 5);
    assert_eq!(priority::of(&t.model, "Concrete"), priority::starter("Concrete").unwrap());
    assert_eq!(t.model.materials["Our own"].priority, None);
    // Kept in the file; a file that gives one past the most is refused, saying which.
    let text = t.model.to_json().unwrap();
    let (kept, _) = crate::model::Model::read(&text).unwrap();
    assert!(kept.material_priorities && kept.materials["Brick"].priority == Some(5));
    let mut wrong: Value = serde_json::from_str(&text).unwrap();
    let brick = wrong["materials"].as_object_mut().unwrap().values_mut().find(|x| x["priority"] == json!(5)).unwrap();
    brick["priority"] = json!(1000);
    let e = crate::model::Model::read(&wrong.to_string()).and_then(|(m, _)| m.check().map(|()| m)).map(|_| ()).unwrap_err();
    assert!(e.contains("priority") && e.contains("999"), "{e}");
}

#[test]
fn a_starter_in_the_projects_language_is_as_strong_as_the_english_one() {
    for l in crate::language::Language::ALL {
        assert_eq!(priority::starter(l.word("Concrete")), priority::starter("Concrete"), "{l:?}");
    }
    assert_eq!(priority::starter("Unobtainium"), None);
}

#[test]
fn an_ifc_layer_says_its_priority_out_of_100_once_the_project_uses_them() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Exterior - 300mm"}));
    let layers = |s: &mut Session| -> Vec<String> {
        crate::face_void_tests::ifc(s).lines().filter(|l| l.contains("=IFCMATERIALLAYER(")).map(str::to_string).collect()
    };
    let off = layers(&mut s);
    assert!(!off.is_empty() && off.iter().all(|l| l.ends_with(",$);")), "{off:?}");
    run(&mut s, "material_priorities", json!({"on": true}));
    let on = layers(&mut s);
    assert!(on.iter().any(|l| l.ends_with(",70);")) && on.iter().any(|l| l.ends_with(",40);")), "{on:?}");
}

#[test]
fn a_columns_and_a_footings_type_is_of_a_material_seen_in_3d_schedules_and_ifc() {
    let mut s = Session::new();
    let t = run(&mut s, "type", json!({"category": "structural column", "name": "Oak post", "width": 200, "material": "Timber"}));
    assert_eq!(t["type"]["material"], json!("Timber"), "{t}");
    let id = run(&mut s, "structural_column", json!({"at": [0, 0], "type": "Oak post"}))["id"].as_u64().unwrap();
    assert_eq!(crate::schedule::material_of(&s.model, id).as_deref(), Some("Timber"));
    let of = |s: &Session| crate::view3d::solids_of(&s.model, id)[0].color();
    let [r, g, b] = s.model.materials["Timber"].color;
    assert_eq!(of(&s), crate::render::Rgb(r, g, b));
    // The IFC says it, and reading it back does.
    let text = crate::face_void_tests::ifc(&mut s);
    assert!(text.contains("IFCMATERIALPROFILE('Oak post',$,#") && text.contains("=IFCMATERIAL('Timber'"), "{text}");
    // It is used, so it can't be deleted; renamed, the type follows.
    assert!(s.execute("material", &json!({"name": "Timber", "delete": true})).is_err());
    run(&mut s, "material", json!({"name": "Timber", "rename": "Oak"}));
    assert_eq!(s.model.types.structural_column["Oak post"].material, "Oak");
    run(&mut s, "type", json!({"category": "structural column", "name": "Oak post", "width": 250}));
    assert_eq!(s.model.types.structural_column["Oak post"].material, "Oak");
    run(&mut s, "type", json!({"category": "structural column", "name": "Oak post", "material": null}));
    assert_eq!(s.model.types.structural_column["Oak post"].material, "");
    assert!(s.execute("type", &json!({"category": "footing", "name": "F", "width": 900, "material": "Nothing"})).is_err());
}

#[test]
fn turning_it_on_says_what_the_starters_columns_and_footings_are_made_of() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "structural column", "name": "IPE 300", "profile": "IPE 300", "material": null}));
    let told = run(&mut s, "material_priorities", json!({"on": true}));
    assert_eq!(told["types"], json!(6), "{told}");
    let t = &s.model.types;
    assert_eq!(t.structural_column["Concrete 300 x 300"].material, "Concrete");
    assert_eq!(t.structural_column["IPE 300"].material, "Metal");
    assert!(t.footing.values().all(|t| t.material == "Concrete"));
    assert!(t.column.values().all(|t| t.material.is_empty()));
}
