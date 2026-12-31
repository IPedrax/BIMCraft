//! What names a material: every kind of thing that can, held to the one list (`Model::names_mut`) that rename, delete,
//! Purge Unused, the Asset Manager and files read.

#![allow(clippy::unwrap_used, clippy::panic)]

use bimcraft_core::engine::Session;
use bimcraft_core::model::Model;
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn a_type(s: &mut Session, category: &str, mut p: Value) {
    p["category"] = json!(category);
    p["name"] = json!("Mine");
    run(s, "type", p);
}

/// A profile family `Band`, 100 × 200.
fn band(s: &mut Session) {
    let line = |a: [i32; 2], b: [i32; 2]| json!({"start": a, "end": b});
    run(
        s,
        "family",
        json!({"name": "Band", "category": "profile", "types": {"Small": {}},
               "profile": [line([0, 0], [100, 0]), line([100, 0], [100, 200]), line([100, 200], [0, 200]), line([0, 200], [0, 0])]}),
    );
}

fn wall(s: &mut Session) -> Value {
    run(s, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].clone()
}

/// A component of a family `Box` whose own value of its material parameter is `Oak`.
fn finished(s: &mut Session) -> Value {
    run(
        s,
        "family",
        json!({"name": "Box", "category": "generic", "types": {"One": {}},
               "parameters": [{"name": "Finish", "kind": "material", "value": "", "instance": true}],
               "forms": [{"profile": [[0, 0], [500, 0], [500, 500], [0, 500]], "from": 0, "to": 500, "material": "Finish"}]}),
    );
    run(s, "component", json!({"family": "Box", "type": "One", "at": [0, 0], "params": {"Finish": "Oak"}}))["id"].clone()
}

type Make = fn(&mut Session);

/// Each kind of thing that names a material, made naming `Oak`; and whether a file writes that name as it is, not by GUID, so
/// that a version whose list hadn't it still opens the file.
fn holders() -> Vec<(&'static str, bool, Make)> {
    vec![
        ("wall type's layer", false, |s| {
            a_type(s, "wall", json!({"layers": [{"function": "structure", "material": "Oak", "thickness": 100}]}))
        }),
        ("ramp type's layer", true, |s| {
            a_type(s, "ramp", json!({"thickness": 100, "layers": [{"function": "structure", "material": "Oak", "thickness": 100}]}))
        }),
        ("ramp type", true, |s| a_type(s, "ramp", json!({"thickness": 100, "material": "Oak"}))),
        ("stair type", true, |s| a_type(s, "stair", json!({"waist": 150, "material": "Oak"}))),
        ("stair type's covers", true, |s| a_type(s, "stair", json!({"waist": 150, "tread_cover": 20, "cover_material": "Oak"}))),
        ("stair type's nosing", false, |s| {
            a_type(s, "stair", json!({"tread_thickness": 50, "tread_cover": 20, "nosing": 30, "nosing_material": "Oak"}));
        }),
        ("stair type's cove", false, |s| {
            a_type(
                s,
                "stair",
                json!({"tread_thickness": 50, "tread_cover": 20, "nosing": 40, "riser_thickness": 20, "nosing_cove": 20, "cove_material": "Oak"}),
            );
        }),
        ("floor's composition in a phase", true, |s| {
            let id = run(s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]]}))["id"].clone();
            run(s, "floor_composition", json!({"id": id, "layers": [{"function": "structure", "material": "Oak", "thickness": 120}]}));
        }),
        ("pipe type's insulation", false, |s| {
            a_type(s, "pipe", json!({"width": 50, "round": true, "insulation": {"thickness": 20, "material": "Oak"}}))
        }),
        ("beam type", false, |s| a_type(s, "beam", json!({"width": 100, "depth": 200, "material": "Oak"}))),
        ("railing type's rail", false, |s| {
            a_type(s, "railing", json!({"height": 1000, "rails": [{"name": "Top", "width": 50, "height": 1000, "material": "Oak"}]}))
        }),
        ("framing type", false, |s| a_type(s, "framing", json!({"spacing": 400, "material": "Oak"}))),
        ("mullion type", false, |s| a_type(s, "mullion", json!({"width": 50, "depth": 50, "material": "Oak"}))),
        ("curtain panel type", false, |s| a_type(s, "curtainpanel", json!({"thickness": 25, "material": "Oak"}))),
        ("fascia type", false, |s| {
            band(s);
            a_type(s, "fascia", json!({"profile": "Band", "profile_type": "Small", "material": "Oak"}));
        }),
        ("gutter type", false, |s| {
            band(s);
            a_type(s, "gutter", json!({"profile": "Band", "profile_type": "Small", "material": "Oak"}));
        }),
        ("downspout type", false, |s| a_type(s, "downspout", json!({"width": 80, "depth": 60, "material": "Oak"}))),
        ("truss type's chord", false, |s| a_type(s, "truss", json!({"top_chord": {"width": 40, "depth": 90, "material": "Oak"}}))),
        ("connection type", false, |s| a_type(s, "connection", json!({"kind": "base_plate", "material": "Oak"}))),
        ("soffit type", false, |s| {
            a_type(s, "soffit", json!({"layers": [{"function": "structure", "material": "Oak", "thickness": 12}]}));
        }),
        ("creeper type", false, |s| a_type(s, "creeper", json!({"material": "Oak"}))),
        ("wall sweep", false, |s| {
            band(s);
            let w = wall(s);
            run(s, "wall_sweep", json!({"walls": [w], "profile": "Band", "type": "Small", "height": 1000, "material": "Oak"}));
        }),
        ("painted wall", false, |s| {
            let w = wall(s);
            run(s, "paint", json!({"id": w, "face": "exterior", "material": "Oak"}));
        }),
        ("part", false, |s| {
            let w = wall(s);
            let parts = run(s, "create_parts", json!({"id": w}))["ids"].clone();
            run(s, "part", json!({"id": parts[0], "material": "Oak"}));
        }),
        ("railing's own part", false, |s| {
            let r = run(s, "railing", json!({"path": [[0, 0], [4000, 0]]}));
            let id = r["id"].as_u64().or_else(|| r["ids"][0].as_u64()).unwrap();
            let part = run(s, "railing_part", json!({"id": id}))["parts"][0].clone();
            let at = json!({"kind": part["kind"], "name": part["name"], "index": part["index"]});
            run(s, "railing_part", json!({"id": id, "part": at, "material": "Oak"}));
        }),
        ("ground surface", true, |s| {
            let made = run(s, "toposurface", json!({"points": [[0, 0, 0], [9000, 0, 0], [0, 9000, 500]], "triangles": [[0, 1, 2]]}));
            run(s, "modify", json!({"id": made["id"], "material": "Oak"}));
        }),
        ("path's curb", true, |s| {
            let points = json!([[0, 0, 0], [0, 20000, 0], [20000, 0, 2000], [20000, 20000, 2000]]);
            let square = json!([[0, 0], [20000, 0], [20000, 20000], [0, 20000]]);
            let ground = run(s, "toposolid", json!({"boundary": square, "points": points, "interval": 0}))["id"].clone();
            let line = json!([[2000, 10000], [18000, 10000]]);
            run(s, "path", json!({"host": ground, "centreline": line, "width": 3000, "curbs": {"left": {"material": "Oak"}}}));
        }),
        ("family's form", false, |s| {
            run(
                s,
                "family",
                json!({"name": "Box", "category": "generic", "types": {"One": {}},
                       "forms": [{"profile": [[0, 0], [500, 0], [500, 500], [0, 500]], "from": 0, "to": 500, "material": "Oak"}]}),
            );
        }),
        ("component's own value", false, |s| {
            finished(s);
        }),
        ("group's member's own value", false, |s| {
            let id = finished(s);
            run(s, "create_group", json!({"ids": [id], "name": "Bay"}));
        }),
        ("group's member", false, |s| {
            let w = wall(s);
            run(s, "paint", json!({"id": w, "face": "exterior", "material": "Oak"}));
            run(s, "create_group", json!({"ids": [w], "name": "Bay"}));
        }),
    ]
}

/// A project with a material `Oak` one thing names.
fn holding(make: Make) -> Session {
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Oak", "color": "#a0522d"}));
    make(&mut s);
    s
}

/// How many times the model says `name`, as it holds it (by name), its library's own entry aside.
fn said(m: &Model, name: &str) -> usize {
    fn count(v: &Value, name: &str) -> usize {
        match v {
            Value::String(s) => usize::from(s == name),
            Value::Array(a) => a.iter().map(|v| count(v, name)).sum(),
            Value::Object(o) => o.iter().filter(|(k, _)| *k != "library").map(|(_, v)| count(v, name)).sum(),
            _ => 0,
        }
    }
    count(&serde_json::to_value(m).unwrap(), name)
}

/// Every holder `why` finds a fault with, all told at once.
fn all(why: impl Fn(&str, bool, Make) -> Result<(), String>) {
    let faults: Vec<String> =
        holders().into_iter().filter_map(|(what, by_name, make)| why(what, by_name, make).err().map(|e| format!("{what}: {e}"))).collect();
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
}

#[test]
fn a_material_renamed_is_renamed_in_everything_that_names_it() {
    all(|_, _, make| {
        let mut s = holding(make);
        let was = said(&s.model, "Oak");
        assert!(was > 0);
        s.execute("material", &json!({"name": "Oak", "rename": "Walnut"}))?;
        match (said(&s.model, "Oak"), said(&s.model, "Walnut")) {
            (0, now) if now == was => Ok(()),
            (left, now) => Err(format!("{left} still say Oak, {now} of {was} say Walnut")),
        }
    });
}

#[test]
fn a_material_something_names_is_neither_deleted_nor_purged_and_the_refusal_says_what_names_it() {
    all(|_, _, make| {
        let mut s = holding(make);
        for (id, p) in [("material", json!({"name": "Oak", "delete": true})), ("delete_assets", json!({"materials": ["Oak"]}))] {
            match s.execute(id, &p) {
                Ok(_) => return Err(format!("{id} deleted it")),
                Err(e) if e.contains("isn't") => return Err(format!("{id}: {e}")),
                Err(_) => {}
            }
        }
        s.execute("purge", &json!({"kinds": ["material"]}))?;
        if s.model.materials.contains_key("Oak") { Ok(()) } else { Err("purged".into()) }
    });
}

#[test]
fn the_asset_manager_says_what_uses_a_material() {
    all(|_, _, make| {
        let mut s = holding(make);
        let v = run(&mut s, "assets", json!({"kind": "materials"}));
        let oak = v["materials"].as_array().unwrap().iter().find(|r| r["name"] == "Oak").unwrap().clone();
        if oak["uses"].as_u64() > Some(0) { Ok(()) } else { Err("0 uses".into()) }
    });
}

#[test]
fn a_file_opens_with_every_material_and_an_older_version_opens_it_too() {
    all(|_, by_name, make| {
        let s = holding(make);
        let text = s.model.to_json()?;
        let again = Model::from_json(&text)?;
        if said(&again, "Oak") != said(&s.model, "Oak") {
            return Err("read back otherwise".into());
        }
        // Its library's entry says Oak once; anything more is a name written as it is.
        let file: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let library = file["library"].to_string().matches("\"Oak\"").count();
        let written = text.matches("\"Oak\"").count() - library - usize::from(file["materials"].get("Oak").is_some());
        match (by_name, written > 0) {
            (true, false) => Err("written by GUID, which a version without it on its list can't read".into()),
            (false, true) => Err("written by name".into()),
            _ => Ok(()),
        }
    });
}

#[test]
fn what_insert_from_file_brings_names_a_material_as_this_project_does() {
    all(|what, _, make| {
        // Both projects have the one material; this one has renamed it since.
        let mut there = holding(|_| {});
        let mut here = Session::new();
        here.model = Model::from_json(&there.model.to_json()?)?.into();
        run(&mut here, "material", json!({"name": "Oak", "rename": "Walnut"}));
        make(&mut there);
        let was = said(&there.model, "Oak");
        let file = format!("bimcraft-names-{}-{}.bimc", std::process::id(), what.replace(|c: char| !c.is_ascii_alphanumeric(), "-"));
        let path = std::env::temp_dir().join(file);
        run(&mut there, "save", json!({"path": path.to_string_lossy()}));
        let made = here.execute("insert", &json!({"path": path.to_string_lossy()}));
        let _ = std::fs::remove_file(&path);
        made?;
        match (said(&here.model, "Oak"), said(&here.model, "Walnut")) {
            (0, now) if now == was => Ok(()),
            (left, now) => Err(format!("{left} say Oak, {now} of {was} say Walnut")),
        }
    });
}

/// A profile family is named by a railing's rails and a stair's nosing, a baluster family by posts, a framing type by a floor's
/// composition: each is said to use it, and follows its new name.
#[test]
fn a_family_and_a_framing_type_named_by_a_railing_a_stair_or_a_floors_composition_are_followed() {
    use bimcraft_core::model::Element;
    let mut s = Session::new();
    band(&mut s);
    let band_of = json!({"family": "Band", "type": "Small"});
    a_type(&mut s, "railing", json!({"height": 1000, "rails": [{"name": "Top", "height": 1000, "profile": band_of}]}));
    let square = |a: i32, b: i32| json!({"profile": [[-20, -20], [20, -20], [20, 20], [-20, 20]], "from": a, "to": b});
    run(
        &mut s,
        "family",
        json!({"name": "Turned", "category": "baluster", "parameters": [{"name": "Height", "value": 900}], "types": {"Std": {}},
               "forms": [square(0, 900)]}),
    );
    let mut t = serde_json::to_value(&s.model.types.railing["Mine"]).unwrap();
    t["posts"] = json!([{"name": "Newel", "family": {"family": "Turned", "type": "Std"}}]);
    a_type(&mut s, "railing", json!({"posts": t["posts"]}));
    a_type(&mut s, "framing", json!({"spacing": 400}));
    let floor = run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]]}))["id"].as_u64().unwrap();
    run(&mut s, "floor_composition", json!({"id": floor, "layers": [{"function": "structure", "thickness": 150, "framed": true}]}));
    let mut m = (*s.model).clone();
    let Some(Element::Floor(f)) = m.elements.get_mut(floor) else { panic!("a floor") };
    f.compositions[0].framing = Some("Mine".into());
    s.model = m.into();
    let uses = |s: &mut Session, kind: &str, name: &str| {
        let v = run(s, "assets", json!({"kind": kind}));
        v[kind].as_array().unwrap().iter().filter(|r| r["name"] == name).map(|r| r["uses"].as_u64().unwrap()).max().unwrap()
    };
    assert!(uses(&mut s, "families", "Band") > 0 && uses(&mut s, "families", "Turned") > 0 && uses(&mut s, "types", "Mine") > 0);
    for (from, to) in [("Band", "Strip"), ("Turned", "Lathed")] {
        run(&mut s, "family", json!({"name": from, "rename": to}));
    }
    run(&mut s, "rename_type", json!({"category": "framing", "type": "Mine", "name": "Joists"}));
    let r = &s.model.types.railing["Mine"];
    assert_eq!(r.rails[0].profile.as_ref().unwrap().family, "Strip");
    assert_eq!(r.posts[0].family.as_ref().unwrap().family, "Lathed");
    let again = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    for m in [&*s.model, &again] {
        let Some(Element::Floor(f)) = m.elements.get(floor) else { panic!("a floor") };
        assert_eq!(f.compositions[0].framing.as_deref(), Some("Joists"));
        assert_eq!(m.types.railing["Mine"].posts[0].family.as_ref().unwrap().family, "Lathed");
    }
}

type Place = fn(&mut Session, &str) -> Value;

/// Each category of type, as a project holds it: the word a command takes for it, what a type of it is made with, and how
/// something is made of type `name` of it.
fn categories() -> Vec<(&'static str, &'static str, Value, Place)> {
    fn square(at: f64) -> Value {
        json!([[at, 20000], [at + 4000.0, 20000], [at + 4000.0, 24000], [at, 24000]])
    }
    fn glazed(s: &mut Session, curtain: Value) -> Value {
        run(s, "type", json!({"category": "wall", "name": "Glazed", "curtain": curtain}));
        run(s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": "Glazed"}))
    }
    let layered = json!({"layers": [{"function": "structure", "thickness": 100}]});
    let run_type = json!({"width": 100, "depth": 200});
    vec![
        ("wall", "wall", layered.clone(), |s, t| run(s, "wall", json!({"points": [[0, 9000], [4000, 9000]], "type": t}))),
        ("floor", "floor", layered.clone(), |s, t| run(s, "floor", json!({"boundary": square(0.0), "type": t}))),
        ("floor", "hardscape", layered.clone(), |s, t| run(s, "hardscape", json!({"boundary": square(0.0), "type": t}))),
        ("door", "door", json!({"width": 900, "height": 2100}), |s, t| {
            let w = wall(s);
            run(s, "door", json!({"wall": w, "at": [2000, 0], "type": t}))
        }),
        ("window", "window", json!({"width": 900, "height": 1200}), |s, t| {
            let w = wall(s);
            run(s, "window", json!({"wall": w, "at": [2000, 0], "type": t}))
        }),
        ("column", "column", run_type.clone(), |s, t| run(s, "column", json!({"at": [0, 0], "type": t}))),
        ("roof", "roof", layered.clone(), |s, t| run(s, "roof", json!({"boundary": square(0.0), "slope": 30, "type": t}))),
        ("ceiling", "ceiling", layered.clone(), |s, t| run(s, "ceiling", json!({"boundary": square(0.0), "type": t}))),
        ("railing", "railing", json!({"height": 1000}), |s, t| run(s, "railing", json!({"path": [[0, 0], [4000, 0]], "type": t}))),
        ("toposolid", "toposolid", layered.clone(), |s, t| run(s, "toposolid", json!({"boundary": square(0.0), "type": t}))),
        ("room", "room", json!({}), |s, t| {
            run(s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "closed": true}));
            run(s, "room", json!({"point": [2000, 2000], "type": t}))
        }),
        ("stair", "stair", json!({"waist": 150}), |s, t| run(s, "stair", json!({"start": [0, 0], "end": [4000, 0], "type": t}))),
        ("ramp", "ramp", json!({"thickness": 100}), |s, t| {
            run(s, "ramp", json!({"start": [0, 0], "end": [9000, 0], "height": 300, "type": t}))
        }),
        ("structural_column", "structuralcolumn", run_type.clone(), |s, t| run(s, "structural_column", json!({"at": [0, 0], "type": t}))),
        ("footing", "footing", run_type.clone(), |s, t| run(s, "footing", json!({"at": [0, 0], "type": t}))),
        ("runs", "beam", run_type.clone(), |s, t| run(s, "beam", json!({"points": [[0, 0], [4000, 0]], "type": t}))),
        ("curtain_panel", "curtainpanel", json!({"thickness": 25}), |s, t| {
            glazed(s, json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}, "panel": t}))
        }),
        ("mullion", "mullion", json!({"width": 50, "depth": 50}), |s, t| {
            glazed(s, json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}, "mullion": t}))
        }),
        ("corner_mullion", "cornermullion", json!({"width": 50, "depth": 50}), |s, t| {
            glazed(s, json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}, "corner": t}))
        }),
        ("fascia", "fascia", json!({"profile": "Band", "profile_type": "Small"}), |s, t| {
            let roof = run(s, "roof", json!({"boundary": square(0.0), "slope": 30}))["id"].clone();
            run(s, "fascia", json!({"roof": roof, "type": t}))
        }),
        ("gutter", "gutter", json!({"profile": "Band", "profile_type": "Small"}), |s, t| {
            let roof = run(s, "roof", json!({"boundary": square(0.0), "slope": 30}))["id"].clone();
            run(s, "gutter", json!({"roof": roof, "edges": [0], "type": t}))
        }),
        ("downspout", "downspout", json!({"width": 80, "depth": 60}), |s, t| {
            let roof = run(s, "roof", json!({"boundary": square(0.0), "slope": 30}))["id"].clone();
            run(s, "type", json!({"category": "gutter", "name": "Plain", "profile": "Band", "profile_type": "Small"}));
            run(s, "gutter", json!({"roof": roof, "edges": [0], "type": "Plain"}));
            run(s, "downspout", json!({"roof": roof, "at": [2000, 20000], "type": t}))
        }),
        ("truss", "truss", json!({"family": "Howe Truss"}), |s, t| run(s, "truss", json!({"start": [0, 0], "end": [6000, 0], "type": t}))),
        ("connection", "connection", json!({"kind": "base_plate"}), |s, t| {
            run(s, "type", json!({"category": "structuralcolumn", "name": "Post", "profile": "HEA 200"}));
            let post = run(s, "structural_column", json!({"at": [0, 0], "type": "Post"}))["id"].clone();
            run(s, "connection", json!({"member": post, "type": t}))
        }),
        ("soffit", "soffit", layered.clone(), |s, t| run(s, "soffit", json!({"boundary": square(0.0), "offset": 2500, "type": t}))),
        ("framing", "framing", json!({"spacing": 400}), |s, t| {
            let framed = json!([{"function": "structure", "thickness": 90, "framed": true}]);
            run(s, "type", json!({"category": "wall", "name": "Framed", "layers": framed}));
            let w = run(s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": "Framed"}))["ids"][0].clone();
            run(s, "frame", json!({"ids": [w], "type": t}))
        }),
        ("framing_system", "framingsystem", json!({"kind": "wall", "framing_type": "Studs"}), |s, t| {
            let w = wall(s);
            run(s, "framing_system", json!({"kind": "wall", "host": w, "type": t}))
        }),
        ("creeper", "creeper", json!({"leaves": "low_poly"}), |s, t| run(s, "creeper", json!({"boundary": square(0.0), "type": t}))),
        ("sheet", "sheet", json!({}), |s, t| run(s, "sheet", json!({"number": "A101", "name": "Plans", "type": t}))),
    ]
}

/// The categories of type a project holds, as `Types` names them: read from what it says it expects.
fn held_categories() -> Vec<String> {
    let e = serde_json::from_value::<bimcraft_core::model::Types>(json!({"no such": {}})).unwrap_err().to_string();
    let (_, expected) = e.split_once("expected one of ").unwrap();
    expected.split('`').skip(1).step_by(2).map(String::from).collect()
}

#[test]
fn a_type_something_is_of_is_renamed_with_it_inserted_with_it_and_neither_deleted_nor_purged() {
    let rows = categories();
    let missing: Vec<String> = held_categories().into_iter().filter(|c| !rows.iter().any(|(held, ..)| held == c)).collect();
    assert!(missing.is_empty(), "a new category of type: give `categories` (and `holders`, if it names a material) a row for {missing:?}");
    let mut faults = Vec::new();
    for (_, word, made, place) in rows {
        let try_it = || -> Result<(), String> {
            let mut s = Session::new();
            band(&mut s);
            if word == "framingsystem" {
                run(&mut s, "type", json!({"category": "framing", "name": "Studs", "spacing": 400}));
            }
            a_type(&mut s, word, made.clone());
            place(&mut s, "Mine");
            let was = said(&s.model, "Mine");
            if was == 0 {
                return Err("nothing is of it: the row's own fault".into());
            }
            match s.execute("delete_type", &json!({"category": word, "type": "Mine"})) {
                Ok(_) => return Err("deleted".into()),
                Err(e) if !e.contains("used") => return Err(format!("delete: {e}")),
                Err(_) => {}
            }
            let path = std::env::temp_dir().join(format!("bimcraft-types-{}-{word}.bimc", std::process::id()));
            run(&mut s, "save", json!({"path": path.to_string_lossy()}));
            let mut other = Session::new();
            let brought = other.execute("insert", &json!({"path": path.to_string_lossy()}));
            let _ = std::fs::remove_file(&path);
            brought.map_err(|e| format!("insert: {e}"))?;
            if said(&other.model, "Mine") != was {
                return Err("not brought by Insert from File".into());
            }
            s.execute("purge", &json!({"kinds": ["type"]}))?;
            if said(&s.model, "Mine") != was {
                return Err("purged".into());
            }
            let again = Model::from_json(&s.model.to_json()?)?;
            if said(&again, "Mine") != was {
                return Err("read back otherwise".into());
            }
            s.execute("rename_type", &json!({"category": word, "type": "Mine", "name": "Yours"}))?;
            match (said(&s.model, "Mine"), said(&s.model, "Yours")) {
                (0, now) if now == was => Ok(()),
                (left, now) => Err(format!("{left} still say Mine, {now} of {was} say Yours")),
            }
        };
        if let Err(e) = try_it() {
            faults.push(format!("{word}: {e}"));
        }
    }
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
}
