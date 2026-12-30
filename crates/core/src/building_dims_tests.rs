//! `auto: building_chain`: validation, storage and copies, and the host replanning a chain after commands
//! in the same undo step.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{AutoDimension, Dimension, Element, Face, Model};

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

/// A wall's layer boundary as the JSON a command takes: `layer` is a GUID in file format 22.
fn boundary(s: &Session, wall: u64, k: u32) -> Value {
    let face = crate::commands::building_plan::boundary_face(&s.model, s.model.guid(wall), k);
    serde_json::to_value(face).unwrap()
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
    let (f0, f1) = (boundary(&s, w2, 0), boundary(&s, w2, 1));
    let e = err(
        &mut s,
        "dimension",
        json!({"level": level2, "refs": [{"id": w2, "face": f0}, {"id": w2, "face": f1}], "at": [2000, 1000],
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
    let (f0, f1) = (boundary(&s, w, 0), boundary(&s, w, 1));
    let made = run(
        &mut s,
        "dimension",
        json!({"level": level, "refs": [{"id": w, "face": f0}, {"id": w, "face": f1}], "at": [0, 1000],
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
    let expected: Vec<Face> = (0..=2).map(|k| crate::commands::building_plan::boundary_face(&s.model, s.model.guid(w), k)).collect();
    assert_eq!(faces, expected);
    run(&mut s, "undo", json!({}));
    assert_eq!(dimension_of(&s, id).refs.len(), 4);
}

// ---------- axes (TZ-078.15) ----------

fn grid(s: &mut Session, start: [f64; 2], end: [f64; 2]) -> u64 {
    run(s, "grid", json!({"start": start, "end": end}))["id"].as_u64().unwrap()
}

fn plan_axes(s: &mut Session) -> Value {
    let level = level(s);
    run(s, "building_dimension_plan", json!({"level": level, "axes": true}))
}

fn dimension_count(s: &mut Session) -> usize {
    run(s, "elements", json!({"category": "dimension", "count_only": true}))["count"].as_u64().unwrap() as usize
}

fn values_of(s: &Session, id: u64) -> Value {
    crate::element_json(&s.model, id)["values"].clone()
}

/// An 8000 x 6000 house of the composite type with a room, and three vertical grids X=0, 3000 and 8000.
fn axes_house(s: &mut Session) -> [u64; 3] {
    composite(s);
    run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "type": "Composite 400"}));
    run(s, "room", json!({"point": [4000, 3000], "name": "Inside"}));
    [grid(s, [0.0, -1000.0], [0.0, 7000.0]), grid(s, [3000.0, -1000.0], [3000.0, 7000.0]), grid(s, [8000.0, -1000.0], [8000.0, 7000.0])]
}

fn make_auto(s: &mut Session, level_id: u64, ch: &Value, key: &str) -> u64 {
    let guid = s.model.guid(level_id);
    let made = run(
        s,
        "dimension",
        json!({
            "level": level_id,
            "refs": ch["refs"],
            "at": ch["at"],
            "kind": ch["kind"],
            "auto": {"kind": "building_chain", "level": guid, "key": key},
        }),
    );
    assert_eq!(made["values"], ch["values"], "{key}: {made}");
    made["id"].as_u64().unwrap()
}

#[test]
fn axis_chains_make_automatic_dimensions_and_one_per_key() {
    let mut s = Session::new();
    let axes = axes_house(&mut s);
    let level_id = level(&s);
    let level_guid = s.model.guid(level_id);
    let guids = axes.map(|id| s.model.guid(id));
    let p = plan_axes(&mut s);
    let key = format!("axis:{}:{}", guids[0], guids[1]);
    let ch = chain(&p, &key).clone();
    assert_eq!(ch["ok"], json!(true), "{ch}");
    let auto = json!({"kind": "building_chain", "level": level_guid, "key": key});
    let made = run(&mut s, "dimension", json!({"level": level_id, "refs": ch["refs"], "at": ch["at"], "kind": ch["kind"], "auto": auto}));
    assert_eq!(made["auto"], auto);
    assert_eq!(made["values"], json!([3000.0]));
    let id = made["id"].as_u64().unwrap();
    assert_eq!(crate::element_json(&s.model, id)["auto"], auto);
    assert_eq!(dimension_of(&s, id).auto, Some(AutoDimension::BuildingChain { level: level_guid, key: key.clone() }));
    // One automatic dimension per (level, key), axes included.
    let e = err(&mut s, "dimension", json!({"level": level_id, "refs": ch["refs"], "at": ch["at"], "kind": ch["kind"], "auto": auto}));
    assert!(e.contains("already tracks") && e.contains(&format!("dimension {id}")), "{e}");
}

#[test]
fn moving_a_grid_updates_axis_chains_and_undo_returns_them() {
    let mut s = Session::new();
    let axes = axes_house(&mut s);
    let level_id = level(&s);
    let guids = axes.map(|id| s.model.guid(id));
    let p = plan_axes(&mut s);
    let keys = [
        format!("axis:{}:{}", guids[0], guids[1]),
        format!("axis:{}:{}", guids[1], guids[2]),
        format!("axis:overall:{}:{}", guids[0], guids[2]),
    ];
    let mut ids = Vec::new();
    for key in &keys {
        let ch = chain(&p, key).clone();
        ids.push(make_auto(&mut s, level_id, &ch, key));
    }
    let (id12, id23, id13) = (ids[0], ids[1], ids[2]);
    assert_eq!((values_of(&s, id12), values_of(&s, id23), values_of(&s, id13)), (json!([3000.0]), json!([5000.0]), json!([8000.0])));
    let before: Vec<Dimension> = ids.iter().map(|id| dimension_of(&s, *id)).collect();
    let axis0 = crate::element_json(&s.model, axes[1]);
    // Move the middle grid from X = 3000 to X = 2500.
    run(&mut s, "move", json!({"ids": [axes[1]], "by": [-500, 0]}));
    assert_eq!((values_of(&s, id12), values_of(&s, id23), values_of(&s, id13)), (json!([2500.0]), json!([5500.0]), json!([8000.0])));
    let after: Vec<Dimension> = ids.iter().map(|id| dimension_of(&s, *id)).collect();
    for (was, now) in before.iter().zip(&after) {
        assert_eq!(now.refs, was.refs, "the same axis lines");
        assert_eq!((&now.kind, &now.orient), (&was.kind, &was.orient));
        assert_eq!(now.auto, was.auto);
        assert_eq!(now.marker, was.marker);
        assert_eq!(now.type_name, was.type_name);
        assert_eq!(now.prefix, was.prefix);
        assert_eq!(now.suffix, was.suffix);
        assert_eq!(now.level, was.level);
    }
    assert_ne!(after[0].at, before[0].at, "the middle of the pair moved");
    assert_ne!(after[1].at, before[1].at);
    assert!(s.model.check().is_ok(), "{:?}", s.model.check());
    // One undo brings back the grid and every dimension.
    run(&mut s, "undo", json!({}));
    assert_eq!(crate::element_json(&s.model, axes[1]), axis0);
    for (id, was) in ids.iter().zip(&before) {
        assert_eq!(&dimension_of(&s, *id), was, "auto dimension {id} came back");
    }
    assert_eq!((values_of(&s, id12), values_of(&s, id23), values_of(&s, id13)), (json!([3000.0]), json!([5000.0]), json!([8000.0])));
}

#[test]
fn a_grid_change_updates_axis_chains_on_every_level() {
    let mut s = Session::new();
    let axes = axes_house(&mut s);
    let level1 = level(&s);
    let level2 = run(&mut s, "level", json!({"elevation": 6000}))["id"].as_u64().unwrap();
    // The same house on a second level: grids are project-wide, so moving one touches both levels' chains.
    run(
        &mut s,
        "wall",
        json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "type": "Composite 400", "level": level2}),
    );
    run(&mut s, "room", json!({"level": level2, "point": [4000, 3000], "name": "Upper"}));
    let guids = axes.map(|id| s.model.guid(id));
    let key = format!("axis:{}:{}", guids[0], guids[1]);
    let p1 = plan_axes(&mut s);
    let p2 = run(&mut s, "building_dimension_plan", json!({"level": level2, "axes": true}));
    let ch1 = chain(&p1, &key).clone();
    let ch2 = chain(&p2, &key).clone();
    let id1 = make_auto(&mut s, level1, &ch1, &key);
    let id2 = make_auto(&mut s, level2, &ch2, &key);
    let was2 = dimension_of(&s, id2);
    run(&mut s, "move", json!({"ids": [axes[1]], "by": [-500, 0]}));
    assert_eq!(values_of(&s, id1), json!([2500.0]));
    assert_eq!(values_of(&s, id2), json!([2500.0]));
    assert_ne!(dimension_of(&s, id2).at, was2.at);
    assert!(s.model.check().is_ok(), "{:?}", s.model.check());
}

#[test]
fn adding_a_grid_replans_existing_axis_chains_only() {
    let mut s = Session::new();
    let axes = axes_house(&mut s);
    let level_id = level(&s);
    let guids = axes.map(|id| s.model.guid(id));
    let p = plan_axes(&mut s);
    let keys = [
        format!("axis:{}:{}", guids[0], guids[1]),
        format!("axis:{}:{}", guids[1], guids[2]),
        format!("axis:overall:{}:{}", guids[0], guids[2]),
    ];
    let mut ids = Vec::new();
    for key in &keys {
        let ch = chain(&p, key).clone();
        ids.push(make_auto(&mut s, level_id, &ch, key));
    }
    let (id12, id23, id13) = (ids[0], ids[1], ids[2]);
    let before: Vec<Dimension> = ids.iter().map(|id| dimension_of(&s, *id)).collect();
    // A new grid at X = 6000 makes `axis:X2:X3` no longer adjacent: its chain leaves the plan and its dimension
    // stays as it was. `axis:X1:X2` and the overall `axis:X1:X3` stay and are replanned; the new keys are not
    // created automatically.
    let x4 = grid(&mut s, [6000.0, -1000.0], [6000.0, 7000.0]);
    let x4g = s.model.guid(x4);
    assert_eq!(dimension_of(&s, id23), before[1], "a chain gone from the plan leaves its dimension as it was");
    assert_ne!(dimension_of(&s, id12).at, before[0].at);
    assert_ne!(dimension_of(&s, id13).at, before[2].at);
    assert_eq!(values_of(&s, id12), json!([3000.0]));
    assert_eq!(values_of(&s, id13), json!([8000.0]));
    assert_eq!(dimension_count(&mut s), 3, "no dimension is created automatically");
    let planned = plan_axes(&mut s);
    let new_key = format!("axis:{}:{}", guids[1], x4g);
    assert_eq!(chain(&planned, &new_key)["ok"], json!(true), "{planned}");
    assert_eq!(values(chain(&planned, &new_key)), vec![3000.0]);
    let listed = run(&mut s, "elements", json!({"category": "dimension"}));
    assert!(
        listed["elements"].as_array().unwrap().iter().all(|e| e["auto"]["key"] != json!(new_key)),
        "the new adjacent key has no automatic dimension: {listed}"
    );
    assert!(s.model.check().is_ok(), "{:?}", s.model.check());
}

#[test]
fn deleting_a_grid_leaves_the_command_and_surviving_dimensions_sound() {
    let mut s = Session::new();
    let axes = axes_house(&mut s);
    let x3 = grid(&mut s, [6000.0, -1000.0], [6000.0, 7000.0]);
    let level_id = level(&s);
    let p = plan_axes(&mut s);
    let guids = [axes[0], axes[1], x3, axes[2]].map(|id| s.model.guid(id));
    // Axes in offset order: X1 (0), X2 (3000), X3 (6000), X4 (8000).
    let keys = [
        format!("axis:{}:{}", guids[0], guids[1]),
        format!("axis:{}:{}", guids[1], guids[2]),
        format!("axis:{}:{}", guids[2], guids[3]),
        format!("axis:overall:{}:{}", guids[0], guids[3]),
    ];
    let mut ids = Vec::new();
    for key in &keys {
        let ch = chain(&p, key).clone();
        ids.push(make_auto(&mut s, level_id, &ch, key));
    }
    let (id12, id23, id34, id14) = (ids[0], ids[1], ids[2], ids[3]);
    let before34 = dimension_of(&s, id34);
    let before14 = dimension_of(&s, id14);
    // Removing X2 (X = 3000) drops the dimensions that pointed at it (now too few references); the surviving
    // pair X3:X4 and the overall X1:X4 stay and are replanned, the overall key staying valid.
    run(&mut s, "delete", json!({"ids": [axes[1]]}));
    assert!(s.model.elements.get(id12).is_none(), "the dimension with one reference left is gone");
    assert!(s.model.elements.get(id23).is_none());
    assert_eq!(dimension_count(&mut s), 2);
    assert_ne!(dimension_of(&s, id34).at, before34.at);
    assert_ne!(dimension_of(&s, id14).at, before14.at);
    assert_eq!(values_of(&s, id34), json!([2000.0]));
    assert_eq!(values_of(&s, id14), json!([8000.0]));
    // The new adjacent pair X1:X3 does not get an automatic dimension implicitly.
    let planned = plan_axes(&mut s);
    let new_key = format!("axis:{}:{}", guids[0], guids[2]);
    assert_eq!(values(chain(&planned, &new_key)), vec![6000.0], "{planned}");
    let listed = run(&mut s, "elements", json!({"category": "dimension"}));
    assert!(
        listed["elements"].as_array().unwrap().iter().all(|e| e["auto"]["key"] != json!(new_key)),
        "no automatic dimension is created for a new key: {listed}"
    );
    assert!(s.model.check().is_ok(), "{:?}", s.model.check());
}

#[test]
fn locked_axis_dimension_is_not_replanned() {
    let mut s = Session::new();
    let axes = axes_house(&mut s);
    let level_id = level(&s);
    let guids = axes.map(|id| s.model.guid(id));
    let p = plan_axes(&mut s);
    let keys = [
        format!("axis:{}:{}", guids[0], guids[1]),
        format!("axis:{}:{}", guids[1], guids[2]),
        format!("axis:overall:{}:{}", guids[0], guids[2]),
    ];
    let mut ids = Vec::new();
    for key in &keys {
        let ch = chain(&p, key).clone();
        ids.push(make_auto(&mut s, level_id, &ch, key));
    }
    let (id12, id23, id13) = (ids[0], ids[1], ids[2]);
    run(&mut s, "dimension_constraint", json!({"id": id13, "locked": [0]}));
    let (before12, before23, locked0) = (dimension_of(&s, id12), dimension_of(&s, id23), dimension_of(&s, id13));
    // Moving the middle axis X2 by -500 keeps all three axes crossing the building: the locked overall
    // dimension keeps its 8000 and its place, while both adjacent chains are replanned from the plan.
    run(&mut s, "move", json!({"ids": [axes[1]], "by": [-500, 0]}));
    assert_eq!(dimension_of(&s, id13), locked0, "a locked dimension is never replanned");
    assert_eq!(values_of(&s, id13), json!([8000.0]));
    assert_ne!(dimension_of(&s, id12).at, before12.at);
    assert_ne!(dimension_of(&s, id23).at, before23.at);
    assert_eq!(values_of(&s, id12), json!([2500.0]));
    assert_eq!(values_of(&s, id23), json!([5500.0]));
    assert!(s.model.check().is_ok(), "{:?}", s.model.check());
}

#[test]
fn equal_axis_dimension_is_not_replanned() {
    let mut s = Session::new();
    composite(&mut s);
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "type": "Composite 400"}));
    run(&mut s, "room", json!({"point": [4000, 3000], "name": "Inside"}));
    let ys = [
        grid(&mut s, [-1000.0, 0.0], [9000.0, 0.0]),
        grid(&mut s, [-1000.0, 3000.0], [9000.0, 3000.0]),
        grid(&mut s, [-1000.0, 6000.0], [9000.0, 6000.0]),
    ];
    let level_id = level(&s);
    let level_guid = s.model.guid(level_id);
    let guids = ys.map(|id| s.model.guid(id));
    let p = plan_axes(&mut s);
    let mut adjacent = Vec::new();
    for key in [format!("axis:{}:{}", guids[0], guids[1]), format!("axis:{}:{}", guids[1], guids[2])] {
        let ch = chain(&p, &key).clone();
        adjacent.push(make_auto(&mut s, level_id, &ch, &key));
    }
    let overall_key = format!("axis:overall:{}:{}", guids[0], guids[2]);
    let overall = chain(&p, &overall_key).clone();
    // An equal dimension across the three axes, carrying the overall chain's key. Its segments are already
    // 3000 mm each, so turning equality on moves nothing.
    let eq = run(
        &mut s,
        "dimension",
        json!({
            "level": level_id,
            "kind": "aligned",
            "at": overall["at"],
            "refs": [{"id": ys[0]}, {"id": ys[1]}, {"id": ys[2]}],
        }),
    )["id"]
        .as_u64()
        .unwrap();
    assert_eq!(values_of(&s, eq), json!([3000.0, 3000.0]));
    run(&mut s, "dimension_constraint", json!({"id": eq, "equal": true}));
    run(&mut s, "dimension", json!({"id": eq, "auto": {"kind": "building_chain", "level": level_guid, "key": overall_key}}));
    let eq0 = dimension_of(&s, eq);
    assert!(eq0.equal && eq0.auto.is_some(), "{eq0:?}");
    let (adj0, adj1) = (dimension_of(&s, adjacent[0]), dimension_of(&s, adjacent[1]));
    // Moving the outer axis by 100 keeps all three axes crossing the building; equality spreads the middle
    // one by 50, the equal automatic dimension stays as it was, and the adjacent automatic chains are replanned.
    run(&mut s, "move", json!({"ids": [ys[2]], "by": [0, 100]}));
    assert_eq!(dimension_of(&s, eq), eq0, "an equal dimension is never replanned");
    assert_eq!(values_of(&s, eq), json!([3050.0, 3050.0]));
    assert_ne!(dimension_of(&s, adjacent[0]).at, adj0.at);
    assert_ne!(dimension_of(&s, adjacent[1]).at, adj1.at);
    assert_eq!(values_of(&s, adjacent[0]), json!([3050.0]));
    assert_eq!(values_of(&s, adjacent[1]), json!([3050.0]));
    assert!(s.model.check().is_ok(), "{:?}", s.model.check());
}

fn values(c: &Value) -> Vec<f64> {
    c["values"].as_array().unwrap_or_else(|| panic!("no values in {c}")).iter().map(|v| v.as_f64().unwrap()).collect()
}
