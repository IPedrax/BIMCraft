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
    let r = run(s, "starters", from.map_or(json!({}), |p| json!({"path": p})));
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
    m.region_types.clear();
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
        assert_eq!(library["title_block"].as_array().unwrap().len(), 1, "the plain one");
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
            // The filled region types and the patterns nothing in it uses are not offered.
            for (_, e) in m.library.entries().filter(|(_, e)| !matches!(e.kind, Kind::FilledRegionType | Kind::FillPattern)) {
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
    run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]}));
    let wall = s.model.elements.keys().last().copied().unwrap();
    run(&mut s, "window", json!({"wall": wall, "offset": 2000, "family": "Casement Window", "type": "600 x 900"}));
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
    let r = run(&mut s, "starters", json!({"path": path}));
    // Beside the fascia types every new project starts with, which this one has too.
    let new: Vec<&Value> = r["library"]["fascia"].as_array().unwrap().iter().filter(|i| i["have"] != "same").collect();
    assert_eq!(new, [&json!({"name": "House Fascia", "what": "type", "have": "no"})]);
    let r = run(&mut s, "starters", json!({"path": path, "category": "fascia"}));
    assert_eq!(names(&r["added"]), ["House Fascia"]);
    let mut with = names(&r["with"]);
    with.sort();
    assert_eq!(with, ["House Board", "Painted Cedar"]);
    assert_eq!(s.model.materials["Painted Cedar"].color, [240, 240, 235]);
    // Renamed here, it is still known: by its GUID.
    run(&mut s, "rename", json!({"family": "House Board", "rename": "Eave Board"}));
    let r = run(&mut s, "starters", json!({"path": path, "names": ["House Board"]}));
    assert_eq!((names(&r["added"]).len(), s.model.families.contains_key("House Board")), (0, false));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_type_follows_what_the_project_calls_its_profile() {
    let (folder, path) = library_file("renamed");
    let mut s = Session::new();
    run(&mut s, "starters", json!({"path": path, "names": ["House Board"]}));
    run(&mut s, "rename", json!({"family": "House Board", "rename": "Eave : Board"}));
    run(&mut s, "starters", json!({"path": path, "names": ["House Fascia"]}));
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
    let e = s.execute("starters", &json!({"path": path, "category": "fascia"})).unwrap_err();
    assert!(e.contains("House Board") && e.contains("6 in") && e.contains("rename"), "{e}");
    assert_eq!(s.model.to_json().unwrap(), before);
    // Beside it, on the other hand.
    let r = run(&mut s, "starters", json!({"path": path, "category": "fascia", "existing": "rename"}));
    assert_eq!(r["renamed"], json!([{"kind": "family", "from": "House Board", "to": "House Board 2"}]));
    assert_eq!(s.model.types.fascia["House Fascia"].profile, "House Board 2");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_profile_less_its_type_gets_it_with_the_type_that_needs_it() {
    let (folder, path) = library_file("row");
    let mut s = Session::new();
    run(&mut s, "starters", json!({"path": path, "names": ["House Board"]}));
    run(&mut s, "family", json!({"name": "House Board", "types": {"8 in": {}, "6 in": null}}));
    let r = run(&mut s, "starters", json!({"path": path, "category": "fascia"}));
    assert!(names(&r["with"]).contains(&"House Board: 6 in"), "{r}");
    assert_eq!(s.model.families["House Board"].types.keys().collect::<Vec<_>>(), ["6 in", "8 in"]);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn what_a_type_uses_of_the_projects_own_that_differs_is_said() {
    let (folder, path) = library_file("uses");
    let mut s = Session::new();
    // Nothing to say of what is the same.
    run(&mut s, "starters", json!({"path": path, "names": ["House Board", "Painted Cedar"]}));
    let r = run(&mut s, "starters", json!({"path": path, "category": "fascia"}));
    assert_eq!(r["uses_yours"], json!([]));
    // A bigger board of the same family, type and parameters, and a cedar painted otherwise.
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Painted Cedar", "color": [10, 10, 10]}));
    run(
        &mut s,
        "family",
        json!({"name": "House Board", "category": "profile", "types": {"6 in": {}},
               "profile": [{"start": [0, 0], "end": [0, -200]}, {"start": [0, -200], "end": [25, -200]},
                           {"start": [25, -200], "end": [25, 0]}, {"start": [25, 0], "end": [0, 0]}]}),
    );
    let mut both = s.clone();
    let r = run(&mut s, "starters", json!({"path": path, "category": "fascia"}));
    let mut uses = r["uses_yours"].as_array().unwrap().clone();
    uses.sort_by_key(|u| u["uses"].to_string());
    assert_eq!(
        uses,
        [
            json!({"name": "House Fascia", "kind": "family type", "uses": "House Board: 6 in"}),
            json!({"name": "House Fascia", "kind": "material", "uses": "Painted Cedar"}),
        ]
    );
    // Asked for with it, the library's own come in beside, and it uses those.
    let names = json!(["House Fascia", "House Board", "Painted Cedar"]);
    let r = run(&mut both, "starters", json!({"path": path, "names": names, "existing": "rename"}));
    assert_eq!(r["uses_yours"], json!([]), "{r}");
    let t = &both.model.types.fascia["House Fascia"];
    assert_eq!((t.profile.as_str(), t.material.as_str()), ("House Board 2", "Painted Cedar 2"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_type_brings_its_values_of_project_parameters_and_the_projects_own_types_keep_theirs() {
    let (folder, path) = library_file("values");
    let mut other = Session::new();
    run(&mut other, "open", json!({"path": path}));
    run(&mut other, "parameter", json!({"name": "Fire Rating", "kind": "text", "scope": "type", "categories": ["wall"]}));
    for name in ["Generic - 200mm", "House Wall"] {
        let p = json!({"category": "wall", "name": name, "thickness": 200});
        run(&mut other, "type", p);
        run(&mut other, "type_parameter", json!({"category": "wall", "type": name, "values": {"Fire Rating": "60 min"}}));
    }
    run(&mut other, "save", json!({"path": path}));
    let mut s = Session::new();
    run(&mut s, "starters", json!({"path": path, "names": ["House Wall"]}));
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
    run(&mut t, "starters", json!({"path": template, "category": "fascia"}));
    assert!(t.model.types.fascia.contains_key("House Fascia"));
    let newer = folder.join("newer.json");
    std::fs::write(&newer, r#"{"format": 9999, "name": "x"}"#).unwrap();
    let e = t.execute("starters", &json!({"path": newer})).unwrap_err();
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
        (json!({"path": "/nowhere/house.ifc"}), ".bimc"),
        (json!({"kind": "x"}), "kind"),
        (json!({"path": "/nowhere/library.bimc"}), "nowhere"),
    ] {
        let e = s.execute("starters", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
}

#[test]
fn an_entry_is_pictured_by_what_it_looks_like() {
    let (folder, path) = library_file("picture");
    let mut other = Session::new();
    run(&mut other, "open", json!({"path": path}));
    let library = starters::Library { model: other.model.clone(), own: false };
    let items = starters::list(&library, &Model::new("P"));
    let of = |category: &str, name: &str| items.iter().find(|i| i.category == category && i.name == name).unwrap();
    // A profile is its shape in ink: a board 19 by 140, up the middle of the square with a margin round it.
    let board = starters::picture(&library, of("profile", "House Board"), 48).unwrap();
    assert_eq!((board.side, board.rgba.len(), board.on), (48, 48 * 48 * 4, starters::On::Ink));
    let inked = |x: usize, y: usize| board.rgba[(y * 48 + x) * 4 + 3] > 127;
    assert!((5..43).all(|y| inked(24, y)) && !inked(24, 2) && !inked(24, 45) && !inked(15, 24) && !inked(33, 24));
    // A type made with a profile shows it; a wall type has nothing of its own to show, nor has a material (it is its colour).
    let fascia = starters::picture(&library, of("fascia", "House Fascia"), 48).unwrap();
    assert!(fascia.on == starters::On::Ink && fascia.rgba == board.rgba);
    let wall = items.iter().find(|i| i.category == "wall").unwrap();
    assert!(starters::picture(&library, wall, 48).is_none());
    assert!(starters::picture(&library, of("material", "Painted Cedar"), 48).is_none());
    std::fs::remove_dir_all(folder).unwrap();
    // A window stands on the canvas, clear round it, and a title block on its paper: neither is blank.
    let own = starters::own(Language::English);
    let items = starters::list(&own, &Model::new("P"));
    for (category, on) in [("window", starters::On::Canvas), ("title_block", starters::On::Paper)] {
        let i = items.iter().find(|i| i.category == category).unwrap();
        let p = starters::picture(&own, i, 48).unwrap_or_else(|| panic!("{}", i.name));
        let clear = p.rgba.as_chunks::<4>().0.iter().filter(|c| c[3] == 0).count();
        assert!(p.on == on && clear > 48 && clear < 48 * 44, "{}: {clear}", i.name);
        assert!(p.rgba.as_chunks::<4>().0.iter().any(|c| c[3] == 255 && c[..3] != [255; 3]), "{}", i.name);
    }
}

#[test]
fn names_say_their_category_when_two_share_one() {
    let mut lib = Session::new();
    run(&mut lib, "material", json!({"name": "Slate"}));
    run(&mut lib, "type", json!({"category": "wall", "name": "Slate", "thickness": 100}));
    let path = std::env::temp_dir().join(format!("bimcraft-starters-names-{}.bimc", std::process::id()));
    run(&mut lib, "save", json!({"path": path}));
    let mut s = Session::new();
    let r = run(&mut s, "starters", json!({"path": path, "names": [{"category": "material", "name": "Slate"}]}));
    assert_eq!(r["added"], json!([{"kind": "material", "name": "Slate"}]));
    assert!(!s.model.types.wall.contains_key("Slate"));
    run(&mut s, "starters", json!({"path": path, "names": ["Slate"]}));
    assert!(s.model.types.wall.contains_key("Slate"));
    for wrong in [json!("Slate"), json!([1]), json!([{"name": "Slate"}])] {
        assert!(s.execute("starters", &json!({"path": path, "names": wrong})).unwrap_err().contains("each `name` or"));
    }
    let _ = std::fs::remove_file(path);
}

/// What an entry says it brings is what `add` brings with it.
#[test]
fn what_an_entry_brings_is_told_before_it_is_added() {
    let library = starters::own(Language::English);
    let mut emptied = (*library.model).clone();
    emptied.types = crate::model::Types::default().into();
    emptied.families = std::collections::BTreeMap::new().into();
    emptied.materials = std::collections::BTreeMap::new().into();
    emptied.elements = crate::ids::Elements::new();
    emptied.sync_library();
    let items = starters::list(&library, &emptied);
    let mut said = 0;
    for i in items.iter().filter(|i| ["wall", "floor"].contains(&i.category.as_str())) {
        let category = &i.category;
        let told = starters::brings(&library, &emptied, &i.kind, &i.name);
        assert!(told.uses.is_empty(), "{category} {}: {told:?}", i.name);
        let mut to = emptied.clone();
        let made = starters::add(&mut to, &library, &[(i.kind.clone(), i.name.clone())], crate::bima::Existing::Skip).unwrap();
        let with: std::collections::BTreeSet<_> = made.with.into_iter().collect();
        assert_eq!(told.with, with, "{category} {}", i.name);
        assert_eq!(starters::brings(&library, &library.model, &i.kind, &i.name), starters::Brings::default(), "a project that has them");
        // A material of that name that the project has otherwise is used in the library's place, and said.
        let Some(name) = with.iter().find(|(k, _)| *k == Kind::Material).map(|(_, n)| n.clone()) else { continue };
        let mut other = emptied.clone();
        let mut changed = library.model.materials[&name].clone();
        changed.color = [1, 2, 3];
        other.materials.insert(name.clone(), changed);
        other.sync_library();
        let told = starters::brings(&library, &other, &i.kind, &i.name);
        assert!(told.uses.contains(&(Kind::Material, name.clone())) && !told.with.contains(&(Kind::Material, name)), "{told:?}");
        said += 1;
    }
    assert!(said > 1, "walls of layers bring their materials");
}

/// The plain title block goes on a sheet of each of its papers, letters what the sheet and the project say, and keeps its
/// strip clear of the views.
#[test]
fn the_plain_title_block_is_lettered_on_every_paper_it_has() {
    let mut s = Session::new();
    run(&mut s, "starters", json!({"names": ["Plain Title Block"]}));
    let types: Vec<String> = s.model.families["Plain Title Block"].types.keys().cloned().collect();
    assert_eq!(types, ["ANSI B", "ARCH B", "ARCH C", "ARCH D", "ARCH E", "ARCH E1"]);
    for (i, ty) in types.iter().enumerate() {
        let number = format!("A{}", 201 + i);
        let made = run(&mut s, "sheet", json!({"number": number, "name": "Floor Plan", "title_block": format!("Plain Title Block: {ty}")}));
        let id = made["id"].as_u64().unwrap();
        assert_eq!(s.model.families["Plain Title Block"].paper(ty), crate::model::paper(ty), "{ty}");
        let said = format!("{:?}", crate::family::title_block::lettered(&s.model, id).unwrap());
        assert!(said.contains(&number) && said.contains("Floor Plan"), "{ty}: {said}");
    }
    // Every label is in a text type the family has, without which a long name runs out of its cell.
    let f = &s.model.families["Plain Title Block"];
    assert!(f.symbols.iter().filter_map(|y| y.text.as_ref()).all(|l| l.text_type.as_ref().is_some_and(|t| f.text_types.contains_key(t))));
}
