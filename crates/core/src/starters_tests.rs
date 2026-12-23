//! The starter library (`starters.rs`) through its command: what it lists, what comes in and what stays.

use serde_json::{Value, json};

use crate::bima::Existing;
use crate::engine::Session;
use crate::language::Language;
use crate::library::Kind;
use crate::model::Model;
use crate::starters;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn names(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().filter_map(|x| x["name"].as_str()).collect()
}

/// Entry `name` of `category` as the command lists it, from the library at `from` where given.
fn listed(s: &mut Session, from: Option<&std::path::Path>, category: &str, name: &str) -> Value {
    let r = run(s, "starters", from.map_or(json!({}), |p| json!({"from": p})));
    r["library"][category].as_array().unwrap().iter().find(|i| i["name"] == name).unwrap().clone()
}

/// A project with none of what a new one starts with.
fn emptied(language: Language) -> Session {
    let mut s = Session::new();
    let mut m = Model::new_in("Old", language);
    *m.types = crate::model::Types::default();
    m.families = std::collections::BTreeMap::new().into();
    m.materials = std::collections::BTreeMap::new().into();
    m.images.clear();
    m.fill_patterns.clear();
    m.sync_library();
    s.reset(m, None);
    s
}

#[test]
fn a_new_project_has_all_of_it_but_the_title_blocks_and_listing_changes_nothing() {
    for language in Language::ALL {
        let mut s = Session::new();
        s.reset(Model::new_in("New", language), None);
        let before = s.model.to_json().unwrap();
        let r = run(&mut s, "starters", json!({}));
        let library = r["library"].as_object().unwrap();
        for (category, items) in library {
            for i in items.as_array().unwrap() {
                assert_eq!(i["have"], if category == "title_block" { "no" } else { "same" }, "{language:?} {category}: {i}");
            }
        }
        assert_eq!(library["title_block"].as_array().unwrap().len(), crate::title_starters::names().len());
        for category in ["door", "wall", "curtainpanel", "ramp", "material"] {
            assert!(library.contains_key(category), "{category}");
        }
        assert_eq!(s.model.to_json().unwrap(), before);
    }
}

#[test]
fn everything_comes_into_an_emptied_project_as_a_new_one_has_it_in_every_language() {
    for language in Language::ALL {
        let mut s = emptied(language);
        let from = starters::own(language).model;
        let r = run(&mut s, "starters", json!({}));
        for category in r["library"].as_object().unwrap().keys() {
            let r = run(&mut s, "starters", json!({"category": category}));
            assert_eq!(r["left_out"], json!([]), "{language:?} {category}");
        }
        let count = |m: &Model| {
            let mut n = std::collections::BTreeMap::new();
            for (_, e) in m.library.entries() {
                *n.entry(e.kind.to_string()).or_insert(0) += 1;
            }
            n
        };
        assert_eq!(count(&s.model), count(&from), "{language:?}");
        assert_eq!(s.model.check(), Ok(()), "{language:?}");
        for (name, m) in s.model.materials.iter() {
            assert_eq!(Some(m), from.materials.get(name), "{language:?} {name}");
        }
    }
}

#[test]
fn each_entry_comes_alone_into_a_bare_project_and_the_model_holds() {
    let library = starters::own(Language::English);
    let bare = emptied(Language::English);
    for i in starters::list(&library, &bare.model) {
        let mut m = (*bare.model).clone();
        let made = starters::add(&mut m, &library, &[(i.kind.clone(), i.name.clone())], Existing::Skip).unwrap();
        assert_eq!(made.added, [(i.kind.clone(), i.name.clone())]);
        assert_eq!(made.left_out, Vec::<String>::new(), "{i:?}");
        m.sync_library();
        assert_eq!(m.check(), Ok(()), "{i:?}");
        // Nothing it names is missing.
        let whole = m.clone();
        m.adopt_materials();
        assert_eq!(m.materials, whole.materials, "{i:?}");
    }
}

#[test]
fn a_type_brings_what_it_needs_and_nothing_else_in_one_undo_step() {
    let mut s = emptied(Language::English);
    let before = s.model.to_json().unwrap();
    let r = run(&mut s, "starters", json!({"category": "curtainpanel", "names": [crate::curtain::GLAZED]}));
    assert_eq!((names(&r["added"]), names(&r["with"])), (vec![crate::curtain::GLAZED], vec!["Glass"]));
    assert_eq!((s.model.types.curtain_panel.len(), s.model.materials.len(), s.model.families.len()), (1, 1, 0));
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.to_json().unwrap(), before);
}

#[test]
fn a_material_brings_its_picture_and_pattern() {
    let mut s = emptied(Language::English);
    let r = run(&mut s, "starters", json!({"names": ["Grass"]}));
    let kinds: Vec<&str> = r["with"].as_array().unwrap().iter().filter_map(|x| x["kind"].as_str()).collect();
    assert!(kinds.contains(&"picture") && kinds.contains(&"fill pattern"), "{r}");
}

#[test]
fn what_the_project_has_stays_as_it_is_and_twice_changes_nothing() {
    let mut s = Session::new();
    run(&mut s, "family", json!({"name": "Table", "delete": true}));
    run(&mut s, "material", json!({"name": "Timber", "color": [1, 2, 3]}));
    let r = run(&mut s, "starters", json!({"names": ["Table", "Chair", "Timber"]}));
    assert_eq!((names(&r["added"]), names(&r["skipped"])), (vec!["Table"], vec!["Chair", "Timber"]));
    assert_eq!(s.model.materials["Timber"].color, [1, 2, 3], "the project's Timber, not the library's");
    assert_eq!(listed(&mut s, None, "material", "Timber")["have"], "differs");
    let before = s.model.to_json().unwrap();
    let r = run(&mut s, "starters", json!({"names": ["Table", "Chair", "Timber"]}));
    assert_eq!(names(&r["added"]), Vec::<&str>::new());
    assert_eq!(s.model.to_json().unwrap(), before);
    // Beside the project's own, where it differs.
    let r = run(&mut s, "starters", json!({"names": ["Chair", "Timber"], "existing": "rename"}));
    assert_eq!(r["renamed"], json!([{"kind": "material", "from": "Timber", "to": "Timber 2"}]));
    assert_eq!(names(&r["skipped"]), ["Chair"]);
    assert_eq!(s.model.materials["Timber"].color, [1, 2, 3]);
}

#[test]
fn a_family_whose_spare_types_were_purged_gets_them_back() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"start": [0, 0], "end": [5000, 0]}));
    let wall = s.model.elements.keys().last().copied().unwrap();
    run(&mut s, "window", json!({"wall": wall, "offset": 2000, "type": "Casement Window: 600 x 900"}));
    run(&mut s, "purge", json!({}));
    assert_eq!(s.model.families["Casement Window"].types.keys().collect::<Vec<_>>(), ["600 x 900"]);
    let row = listed(&mut s, None, "window", "Casement Window");
    assert_eq!((&row["have"], &row["types"]["600 x 900"], &row["types"]["1200 x 1500"]), (&json!("partly"), &json!(true), &json!(false)));
    let r = run(&mut s, "starters", json!({"names": ["Casement Window"]}));
    assert_eq!(names(&r["added"]).len(), 2, "{r}");
    assert_eq!(s.model.families["Casement Window"].types.len(), 3);
    assert_eq!(listed(&mut s, None, "window", "Casement Window")["have"], "same");
}

#[test]
fn a_ramp_type_comes_with_its_ramp_from_another_file() {
    let folder = std::env::temp_dir().join(format!("bimcraft-starters-ramp-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("ramp.bimc");
    let mut other = Session::new();
    let first = other.model.types.ramp.keys().next().cloned().unwrap();
    run(&mut other, "rename_type", json!({"category": "ramp", "type": first, "name": "Garden Ramp"}));
    run(&mut other, "save", json!({"path": path}));
    let mut s = Session::new();
    run(&mut s, "insert", json!({"path": path}));
    assert!(s.model.types.ramp.contains_key("Garden Ramp"));
    std::fs::remove_dir_all(folder).unwrap();
}

/// A library file of the user's own: a profile family, its material, and a fascia type of both.
fn library_file(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let folder = std::env::temp_dir().join(format!("bimcraft-starters-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("library.bimc");
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Painted Cedar", "color": [240, 240, 235]}));
    run(
        &mut s,
        "family",
        json!({"name": "House Board", "category": "profile", "types": {"6 in": {}},
               "profile": [{"start": [0, 0], "end": [0, -140]}, {"start": [0, -140], "end": [19, -140]},
                           {"start": [19, -140], "end": [19, 0]}, {"start": [19, 0], "end": [0, 0]}]}),
    );
    run(
        &mut s,
        "type",
        json!({"category": "fascia", "name": "House Fascia", "profile": "House Board", "profile_type": "6 in", "material": "Painted Cedar"}),
    );
    run(&mut s, "save", json!({"path": path}));
    (folder, path)
}

#[test]
fn a_project_file_is_a_library_and_its_types_bring_their_profile_and_material() {
    let (folder, path) = library_file("whole");
    let mut s = Session::new();
    let r = run(&mut s, "starters", json!({"from": path}));
    assert_eq!(r["library"]["fascia"], json!([{"name": "House Fascia", "what": "type", "have": "no"}]));
    let r = run(&mut s, "starters", json!({"from": path, "category": "fascia"}));
    assert_eq!(names(&r["added"]), ["House Fascia"]);
    let mut with = names(&r["with"]);
    with.sort();
    assert_eq!(with, ["House Board", "Painted Cedar"]);
    assert_eq!(s.model.materials["Painted Cedar"].color, [240, 240, 235]);
    // Renamed here, it is still known: by its GUID.
    run(&mut s, "rename", json!({"family": "House Board", "rename": "Eave Board"}));
    let r = run(&mut s, "starters", json!({"from": path, "names": ["House Board"]}));
    assert_eq!((names(&r["added"]).len(), s.model.families.contains_key("House Board")), (0, false));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_type_follows_what_the_project_calls_its_profile() {
    let (folder, path) = library_file("renamed");
    let mut s = Session::new();
    run(&mut s, "starters", json!({"from": path, "names": ["House Board"]}));
    run(&mut s, "rename", json!({"family": "House Board", "rename": "Eave : Board"}));
    run(&mut s, "starters", json!({"from": path, "names": ["House Fascia"]}));
    let t = &s.model.types.fascia["House Fascia"];
    assert_eq!((t.profile.as_str(), t.profile_type.as_str()), ("Eave : Board", "6 in"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn another_family_of_the_profiles_name_is_refused_in_words_and_nothing_comes_in() {
    let (folder, path) = library_file("clash");
    let mut s = Session::new();
    run(&mut s, "family", json!({"name": "House Board", "category": "generic", "types": {"T": {}}, "forms": []}));
    let before = s.model.to_json().unwrap();
    let e = s.execute("starters", &json!({"from": path, "category": "fascia"})).unwrap_err();
    assert!(e.contains("House Board") && e.contains("6 in") && e.contains("rename"), "{e}");
    assert_eq!(s.model.to_json().unwrap(), before);
    // Beside it, on the other hand.
    let r = run(&mut s, "starters", json!({"from": path, "category": "fascia", "existing": "rename"}));
    assert_eq!(r["renamed"], json!([{"kind": "family", "from": "House Board", "to": "House Board 2"}]));
    assert_eq!(s.model.types.fascia["House Fascia"].profile, "House Board 2");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_profile_less_its_type_gets_it_with_the_type_that_needs_it() {
    let (folder, path) = library_file("row");
    let mut s = Session::new();
    run(&mut s, "starters", json!({"from": path, "names": ["House Board"]}));
    run(&mut s, "family", json!({"name": "House Board", "types": {"8 in": {}}}));
    let r = run(&mut s, "starters", json!({"from": path, "category": "fascia"}));
    assert_eq!(names(&r["with"]).contains(&"House Board: 6 in"), true, "{r}");
    assert_eq!(s.model.families["House Board"].types.keys().collect::<Vec<_>>(), ["6 in", "8 in"]);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_type_brings_its_values_of_project_parameters_and_the_projects_own_types_keep_theirs() {
    let (folder, path) = library_file("values");
    let mut other = Session::new();
    run(&mut other, "open", json!({"path": path}));
    run(&mut other, "parameter", json!({"name": "Fire Rating", "kind": "text", "scope": "type", "categories": ["wall"]}));
    for name in ["Generic - 200mm", "House Wall"] {
        let p = json!({"category": "wall", "name": name, "thickness": 200, "params": {"Fire Rating": "60 min"}});
        run(&mut other, "type", p);
    }
    run(&mut other, "save", json!({"path": path}));
    let mut s = Session::new();
    run(&mut s, "starters", json!({"from": path, "names": ["House Wall"]}));
    let q = &s.model.parameters["Fire Rating"];
    let guid = |n: &str| s.model.library.guid(&Kind::Type("wall".into()), n).unwrap();
    assert_eq!(q.type_values.get(&guid("House Wall")), Some(&json!("60 min")));
    assert_eq!(q.type_values.get(&guid("Generic - 200mm")), None);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_open_file_and_a_template_are_libraries_and_a_newer_file_is_refused() {
    let (folder, path) = library_file("kinds");
    let mut s = Session::new();
    run(&mut s, "open", json!({"path": path}));
    assert_eq!(listed(&mut s, Some(&path), "fascia", "House Fascia")["have"], "same");
    let template = folder.join("office.bimt");
    run(&mut s, "save", json!({"path": template}));
    let mut t = Session::new();
    run(&mut t, "starters", json!({"from": template, "category": "fascia"}));
    assert!(t.model.types.fascia.contains_key("House Fascia"));
    let newer = folder.join("newer.json");
    std::fs::write(&newer, r#"{"format": 9999, "name": "x"}"#).unwrap();
    let e = t.execute("starters", &json!({"from": newer})).unwrap_err();
    assert!(e.contains("newer"), "{e}");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn what_it_hasnt_is_said() {
    let mut s = Session::new();
    for (p, says) in [
        (json!({"category": "spaceship"}), "title_block"),
        (json!({"names": ["Nothing"]}), "Nothing"),
        (json!({"category": "wall", "names": ["Table"]}), "Table"),
        (json!({"names": "Table"}), "names"),
        (json!({"names": ["Table"], "existing": "replace"}), "rename"),
        (json!({"from": "/nowhere/house.ifc"}), ".bimc"),
        (json!({"kind": "x"}), "kind"),
        (json!({"from": "/nowhere/library.bimc"}), "nowhere"),
    ] {
        let e = s.execute("starters", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
}
