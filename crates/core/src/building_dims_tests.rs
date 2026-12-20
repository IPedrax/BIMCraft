//! `auto: building_chain`: validation, storage and copies, and the host replanning a chain after commands
//! in the same undo step.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Dimension, Element, Face, Model};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn first(v: &Value) -> u64 {
    v["ids"][0].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

fn level(s: &Session) -> u64 {
    s.model.levels()[0].0
}

/// A 400 mm wall type, outside in: 100 brick, 180 concrete and 120 plaster.
fn composite(s: &mut Session) {
    run(
        s,
        "type",
        json!({"category": "wall", "name": "Composite 400", "function": "exterior", "layers": [
            {"function": "finish", "material": "Brick", "thickness": 100},
            {"function": "structure", "material": "Concrete", "thickness": 180},
            {"function": "finish", "material": "Plaster", "thickness": 120}
        ]}),
    );
}

/// A straight 8000 mm wall of the composite type.
fn wall(s: &mut Session) -> u64 {
    first(&run(s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Composite 400"})))
}

fn plan(s: &mut Session) -> Value {
    let level = level(s);
    run(s, "building_dimension_plan", json!({"level": level}))
}

fn chain<'a>(plan: &'a Value, key: &str) -> &'a Value {
    plan["chains"].as_array().unwrap().iter().find(|c| c["key"] == key).unwrap_or_else(|| panic!("no chain {key} in {plan}"))
}

fn dimension_of(s: &Session, id: u64) -> Dimension {
    match s.model.elements.get(id) {
        Some(Element::Dimension(d)) => d.clone(),
        other => panic!("no dimension {id}: {other:?}"),
    }
}

/// A dimension made from a planned chain, with its rule and some fields of its own.
fn auto_dimension(s: &mut Session, ch: &Value) -> u64 {
    let level = level(s);
    let guid = s.model.guid(level);
    let mut p = json!({
        "level": level,
        "refs": ch["refs"],
        "at": ch["at"],
        "kind": ch["kind"],
        "auto": {"kind": "building_chain", "level": guid, "key": ch["key"]},
        "type": "Diagonal - 2.5mm Arial",
        "prefix": "P",
        "suffix": "S",
        "marker": "test:auto",
    });
    if !ch["orient"].is_null() {
        p["orient"] = ch["orient"].clone();
    }
    run(s, "dimension", p)["id"].as_u64().unwrap()
}

#[test]
fn building_chain_auto_is_stored_listed_copied_and_edited() {
    let mut s = Session::new();
    composite(&mut s);
    let w = wall(&mut s);
    let level = level(&s);
    let p = plan(&mut s);
    let ch = chain(&p, &format!("wall:{}:layers", s.model.guid(w))).clone();
    let auto = json!({"kind": "building_chain", "level": s.model.guid(level), "key": ch["key"]});
    let id = auto_dimension(&mut s, &ch);
    assert_eq!(crate::element_json(&s.model, id)["auto"], auto);
    assert_eq!(dimension_of(&s, id).marker.as_deref(), Some("test:auto"));
    // `elements` lists it with its `auto`, and a plain dimension has none.
    let plain = run(&mut s, "dimension", json!({"level": level, "refs": ch["refs"], "at": ch["at"]}))["id"].as_u64().unwrap();
    let listed = run(&mut s, "elements", json!({"category": "dimension"}));
    let find = |id: u64| {
        listed["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).cloned().unwrap_or_else(|| panic!("no element {id}"))
    };
    assert_eq!(find(id)["auto"], auto);
    assert!(find(plain).get("auto").is_none(), "{:?}", find(plain));
    // A copy keeps its marker and loses its rule.
    let copied = run(&mut s, "copy", json!({"ids": [id], "by": [0, 1000]}));
    let copy = copied["ids"][0].as_u64().unwrap();
    let d = dimension_of(&s, copy);
    assert!(d.auto.is_none(), "{d:?}");
    assert_eq!(d.marker.as_deref(), Some("test:auto"));
    // An edit keeps the rule; null clears it and leaves refs and at; an object sets it again.
    let edited = run(&mut s, "dimension", json!({"id": id, "at": [1000, 1000]}));
    assert_eq!(edited["auto"], auto);
    let before = dimension_of(&s, id);
    run(&mut s, "dimension", json!({"id": id, "auto": null}));
    let cleared = dimension_of(&s, id);
    assert!(cleared.auto.is_none());
    assert_eq!((cleared.refs, cleared.at), (before.refs, before.at));
    let set = run(&mut s, "dimension", json!({"id": id, "auto": {"kind": "building_chain", "level": level, "key": ch["key"]}}));
    assert_eq!(set["auto"], auto);
    // The rule is additive in format 22 and survives a save and read.
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.format, crate::model::FORMAT);
    assert_eq!(crate::element_json(&back, id)["auto"], auto);
}

#[test]
fn building_chain_auto_parameters_are_validated() {
    let mut s = Session::new();
    composite(&mut s);
    let w = wall(&mut s);
    let level = level(&s);
    let p = plan(&mut s);
    let ch = chain(&p, &format!("wall:{}:layers", s.model.guid(w))).clone();
    let (refs, at) = (ch["refs"].clone(), ch["at"].clone());
    let make = |s: &mut Session, auto: Value| err(s, "dimension", json!({"level": level, "refs": refs, "at": at, "auto": auto}));
    for (auto, says) in [
        (json!("x"), "`auto`"),
        (json!({"kind": "other", "level": level}), "`auto.kind`"),
        (json!({"kind": "building_chain", "level": level}), "`auto.key`"),
        (json!({"kind": "building_chain", "level": level, "key": "k", "extra": 1}), "extra"),
        (json!({"kind": "building_chain", "key": "k"}), "`auto.level`"),
        (json!({"kind": "building_chain", "level": 999999, "key": "k"}), "unknown element"),
        (json!({"kind": "building_chain", "level": w, "key": "k"}), "must name a level"),
        (json!({"kind": "building_chain", "level": level, "key": ""}), "`auto.key`"),
        (json!({"kind": "building_chain", "level": level, "key": "A B"}), "`auto.key`"),
        (json!({"kind": "building_chain", "level": level, "key": "a".repeat(129)}), "`auto.key`"),
        (json!({"kind": "building_chain", "level": level, "key": 5}), "`auto.key`"),
    ] {
        let e = make(&mut s, auto);
        assert!(e.contains(says), "expected `{says}` in: {e}");
    }
    // The rule's level is the dimension's.
    let level2 = run(&mut s, "level", json!({"elevation": 4000}))["id"].as_u64().unwrap();
    let w2 = first(&run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "level": level2})));
    let e = err(
        &mut s,
        "dimension",
        json!({"level": level2, "refs": [{"id": w2, "face": {"layer": 0}}, {"id": w2, "face": {"layer": 1}}], "at": [2000, 1000],
               "auto": {"kind": "building_chain", "level": level, "key": "k"}}),
    );
    assert!(e.contains("auto.level must be the dimension's level"), "{e}");
    // Only aligned or linear dimensions take a chain.
    let col = run(&mut s, "column", json!({"at": [2000, 3000], "type": "Round 300"}))["id"].as_u64().unwrap();
    let radial = run(&mut s, "dimension", json!({"kind": "radial", "refs": [{"id": col}], "at": [2500, 3500]}))["id"].as_u64().unwrap();
    let e = err(&mut s, "dimension", json!({"id": radial, "auto": {"kind": "building_chain", "level": level, "key": "k"}}));
    assert!(e.contains("aligned or linear"), "{e}");
    // A pair (level, key) is tracked by one dimension.
    let id = run(
        &mut s,
        "dimension",
        json!({"level": level, "refs": ch["refs"], "at": ch["at"], "auto": {"kind": "building_chain", "level": level, "key": ch["key"]}}),
    )["id"]
        .as_u64()
        .unwrap();
    let e = err(
        &mut s,
        "dimension",
        json!({"level": level, "refs": ch["refs"], "at": [0, 0], "auto": {"kind": "building_chain", "level": level, "key": ch["key"]}}),
    );
    assert!(e.contains("already tracks") && e.contains(&format!("dimension {id}")), "{e}");
    // Layer references are references like any other: with a rule of its own, the dimension is made.
    let guid = s.model.guid(level);
    let made = run(
        &mut s,
        "dimension",
        json!({"level": level, "refs": [{"id": w, "face": {"layer": 0}}, {"id": w, "face": {"layer": 1}}], "at": [0, 1000],
               "auto": {"kind": "building_chain", "level": guid, "key": "test:layers"}}),
    );
    assert_eq!(made["auto"], json!({"kind": "building_chain", "level": guid, "key": "test:layers"}));
}

#[test]
fn automatic_chains_follow_a_wall_and_its_openings_and_come_back_with_undo() {
    let mut s = Session::new();
    composite(&mut s);
    let w = wall(&mut s);
    let door = run(&mut s, "door", json!({"wall": w, "offset": 2000, "type": "Single 900 x 2100"}))["id"].as_u64().unwrap();
    let p = plan(&mut s);
    let g = s.model.guid(w);
    let layers_key = format!("wall:{g}:layers");
    let openings_key = format!("wall:{g}:openings");
    let id_layers = auto_dimension(&mut s, chain(&p, &layers_key));
    let id_openings = auto_dimension(&mut s, chain(&p, &openings_key));
    let id_overall = auto_dimension(&mut s, chain(&p, "overall:horizontal"));
    let (l0, o0, g0) = (dimension_of(&s, id_layers), dimension_of(&s, id_openings), dimension_of(&s, id_overall));
    let wall0 = crate::element_json(&s.model, w);
    // Moving the wall replans every chain of its level: references stay, places move.
    run(&mut s, "move", json!({"ids": [w], "by": [0, -500]}));
    let (l1, o1, g1) = (dimension_of(&s, id_layers), dimension_of(&s, id_openings), dimension_of(&s, id_overall));
    assert_eq!(l1.refs, l0.refs, "the same layer boundaries");
    assert_ne!(l1.at, l0.at);
    assert_ne!(o1.at, o0.at);
    assert_ne!(g1.at, g0.at);
    assert_eq!(l1.type_name, l0.type_name);
    assert_eq!(
        (l1.prefix.as_str(), l1.suffix.as_str(), l1.marker.as_deref()),
        (l0.prefix.as_str(), l0.suffix.as_str(), l0.marker.as_deref())
    );
    assert_eq!((&l1.level, &l1.kind, &l1.orient), (&l0.level, &l0.kind, &l0.orient));
    assert_eq!(l1.auto, l0.auto);
    assert!(s.model.check().is_ok(), "{:?}", s.model.check());
    // Undo brings back the geometry and the dimensions in one step.
    run(&mut s, "undo", json!({}));
    assert_eq!(crate::element_json(&s.model, w), wall0);
    assert_eq!(dimension_of(&s, id_layers), l0);
    assert_eq!(dimension_of(&s, id_openings), o0);
    assert_eq!(dimension_of(&s, id_overall), g0);
    // An opening added joins the openings chain...
    let before = dimension_of(&s, id_openings);
    let window = run(&mut s, "window", json!({"wall": w, "offset": 6000, "type": "Fixed 1200 x 1500"}))["id"].as_u64().unwrap();
    let after = dimension_of(&s, id_openings);
    assert_eq!(after.refs.len(), before.refs.len() + 2);
    let p = plan(&mut s);
    assert_eq!(json!(after.refs), chain(&p, &openings_key)["refs"]);
    // ... and deleted leaves it again.
    run(&mut s, "delete", json!({"ids": [window]}));
    assert_eq!(dimension_of(&s, id_openings).refs.len(), before.refs.len());
    // The last opening gone, the chain is no longer planned: the dimension stays as it was.
    let last = dimension_of(&s, id_openings);
    run(&mut s, "delete", json!({"ids": [door]}));
    let d = dimension_of(&s, id_openings);
    assert_eq!(d.refs.len(), 2);
    assert!(d.auto.is_some());
    assert_eq!(d.at, last.at);
    assert!(s.model.check().is_ok());
}

#[test]
fn locked_equal_and_unrelated_changes_leave_chains_alone() {
    let mut s = Session::new();
    composite(&mut s);
    let a = wall(&mut s);
    let p = plan(&mut s);
    let key = format!("wall:{}:layers", s.model.guid(a));
    let id_a = auto_dimension(&mut s, chain(&p, &key));
    run(&mut s, "dimension_constraint", json!({"id": id_a, "locked": [0]}));
    // Three walls 2000 apart with a dimension across them kept equal: nothing moves, and it holds.
    let mut across = Vec::new();
    for x in [0.0, 2000.0, 4000.0] {
        across.push(first(&run(&mut s, "wall", json!({"points": [[x, 6000], [x, 9000]]}))));
    }
    let id_b =
        run(&mut s, "dimension", json!({"refs": [{"id": across[0]}, {"id": across[1]}, {"id": across[2]}], "at": [2000, 10000]}))["id"]
            .as_u64()
            .unwrap();
    run(&mut s, "dimension_constraint", json!({"id": id_b, "equal": true}));
    // A rule on it: an equal dimension is never replanned.
    let level = level(&s);
    let guid = s.model.guid(level);
    let p = plan(&mut s);
    let overall = chain(&p, "overall:horizontal").clone();
    run(&mut s, "dimension", json!({"id": id_b, "auto": {"kind": "building_chain", "level": guid, "key": overall["key"]}}));
    let (a0, b0) = (dimension_of(&s, id_a), dimension_of(&s, id_b));
    // Moving the wall would replan both chains, but a locked or an equal dimension is left alone.
    run(&mut s, "move", json!({"ids": [a], "by": [0, -400]}));
    assert_eq!(dimension_of(&s, id_a), a0);
    assert_eq!(dimension_of(&s, id_b), b0);
    // A note, and another level's wall, change neither.
    run(&mut s, "text", json!({"text": "Note", "at": [1000, 1000]}));
    let level2 = run(&mut s, "level", json!({"elevation": 6000}))["id"].as_u64().unwrap();
    let w2 = first(&run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "level": level2})));
    run(&mut s, "move", json!({"ids": [w2], "by": [100, 0]}));
    assert_eq!(dimension_of(&s, id_a), a0);
    assert_eq!(dimension_of(&s, id_b), b0);
    assert!(s.model.check().is_ok());
}

#[test]
fn a_type_change_replans_the_chains_it_changes() {
    let mut s = Session::new();
    composite(&mut s);
    let w = wall(&mut s);
    let p = plan(&mut s);
    let key = format!("wall:{}:layers", s.model.guid(w));
    let id = auto_dimension(&mut s, chain(&p, &key));
    assert_eq!(dimension_of(&s, id).refs.len(), 4);
    // Two layers instead of three: three boundaries.
    run(&mut s, "type", json!({"category": "wall", "name": "Composite 400", "layers": [{"thickness": 150}, {"thickness": 250}]}));
    let d = dimension_of(&s, id);
    assert_eq!(d.refs.len(), 3, "{d:?}");
    let faces: Vec<Face> = d.refs.iter().map(|r| r.face).collect();
    assert_eq!(faces, vec![Face::Layer(0), Face::Layer(1), Face::Layer(2)]);
    run(&mut s, "undo", json!({}));
    assert_eq!(dimension_of(&s, id).refs.len(), 4);
}
