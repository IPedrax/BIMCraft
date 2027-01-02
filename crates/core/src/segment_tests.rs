//! Columns and beams of three kinds (a plain section, a steel one, a family), of several segments and with a finish, through
//! the commands every front end drives (`segments.rs`).

use serde_json::{Value, json};

use crate::element_json;
use crate::engine::Session;
use crate::graphics::testing::run;
use crate::render::{self, Prim, View};
use crate::view3d::Scene;

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

/// An empty project with a second level at 3000 and a third at 6000.
fn levels() -> Session {
    let mut s = Session::new();
    for (name, z) in [("L2", 3000), ("L3", 6000)] {
        if s.execute("level", &json!({"name": name, "elevation": z})).is_err() {
            panic!("level {name}");
        }
    }
    s
}

fn made(s: &mut Session, id: &str, p: Value) -> u64 {
    let r = run(s, id, p);
    r["id"].as_u64().or_else(|| r["ids"][0].as_u64()).unwrap()
}

/// A concrete foot 1 m tall under a steel shaft: the usual stacked column.
fn stacked(s: &mut Session) {
    run(
        s,
        "type",
        json!({"category": "structuralcolumn", "name": "Stack", "segments": [
            {"width": 600, "depth": 600, "material": "Concrete", "length": 1000, "finish": {"thickness": 20, "material": "Metal"}},
            {"profile": "HEB 300"}
        ]}),
    );
}

fn spans(s: &Session, id: u64) -> Vec<(f64, f64)> {
    element_json(&s.model, id)["segments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["from"].as_f64().unwrap(), r["to"].as_f64().unwrap()))
        .collect()
}

/// The box round everything the 3D scene holds.
fn boxed(s: &Session) -> ([f64; 3], [f64; 3]) {
    Scene::new(&s.model).bounds().unwrap()
}

#[test]
fn a_type_of_segments_is_one_element_with_each_section_in_its_place() {
    let mut s = levels();
    stacked(&mut s);
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Stack", "height": 4000}));
    assert_eq!(spans(&s, id), [(0.0, 1000.0), (1000.0, 4000.0)]);
    let rows = element_json(&s.model, id)["segments"].clone();
    assert_eq!((&rows[0]["material"], &rows[1]["profile"], &rows[1]["material"]), (&json!("Concrete"), &json!("HEB 300"), &json!("Metal")));
    // One element, and its scene as wide as the foot in its finish.
    assert_eq!(s.model.elements.values().filter(|e| e.category() == "structuralcolumn").count(), 1);
    let (lo, hi) = boxed(&s);
    assert!((lo[0] + 320.0).abs() < 1e-3 && (hi[0] - 320.0).abs() < 1e-3 && (hi[2] - 4000.0).abs() < 1e-3, "{lo:?} {hi:?}");
    // The type keeps what a change of something else doesn't say.
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "Stack", "length": 1500}));
    assert_eq!(spans(&s, id), [(0.0, 1500.0), (1500.0, 4000.0)]);
    assert!(s.model.types.structural_column["Stack"].finish.is_some());
    // And back to one section.
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "Stack", "segments": null}));
    assert!(element_json(&s.model, id)["segments"].is_null());
}

#[test]
fn a_segment_held_to_a_level_stretches_with_it_and_an_unconnected_one_keeps_its_height() {
    let mut s = levels();
    run(
        &mut s,
        "type",
        json!({"category": "structuralcolumn", "name": "Three", "segments": [
            {"width": 500, "depth": 500}, {"width": 400, "depth": 400}, {"width": 300, "round": true}
        ]}),
    );
    let id = made(
        &mut s,
        "structural_column",
        json!({"at": [0, 0], "type": "Three", "top_level": "L3", "segment_tops": [{"level": "L2", "offset": -200}, {"height": 1200}]}),
    );
    assert_eq!(spans(&s, id), [(0.0, 2800.0), (2800.0, 4000.0), (4000.0, 6000.0)]);
    let l2 = s.model.levels().iter().find(|(_, l)| l.name == "L2").unwrap().0;
    run(&mut s, "modify", json!({"id": l2, "elevation": 3500}));
    assert_eq!(spans(&s, id), [(0.0, 3300.0), (3300.0, 4500.0), (4500.0, 6000.0)]);
    // Let go, the type shares the height out again.
    run(&mut s, "modify", json!({"id": id, "segment_tops": null}));
    assert_eq!(spans(&s, id), [(0.0, 2000.0), (2000.0, 4000.0), (4000.0, 6000.0)]);
    run(&mut s, "modify", json!({"id": id, "segment_tops": [{"level": "L2"}]}));
    assert_eq!(spans(&s, id)[0], (0.0, 3500.0));
    assert!(fails(&mut s, "modify", json!({"id": id, "segment_tops": [{"level": "L2", "height": 5}]})).contains("segment_tops"));
    assert!(fails(&mut s, "modify", json!({"id": id, "segment_tops": [{"height": -5}]})).contains("height"));
}

/// How far across the plan's lines of element `id` reach.
fn wide(s: &Session, id: u64) -> f64 {
    let view = View { angle: 0.0, scale: 0.4, cx: 0.0, cy: 0.0, width: 800, height: 800 };
    let d = render::draw(&s.model, s.model.levels()[0].0, view);
    let mut x = (f64::INFINITY, f64::NEG_INFINITY);
    for (p, _) in d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)) {
        for q in p.paint().iter().filter_map(|p| match p {
            Prim::Line { pts, .. } => Some(pts.clone()),
            Prim::Fill { rings, .. } => Some(rings.concat()),
            _ => None,
        }) {
            for p in q {
                let p = d.view.mm(p);
                x = (x.0.min(p.0), x.1.max(p.0));
            }
        }
    }
    x.1 - x.0
}

#[test]
fn a_types_finish_is_its_own_subcategory_and_no_part_of_the_core() {
    let mut s = Session::new();
    let of = |finish: Value| json!({"category": "structuralcolumn", "name": "Clad", "width": 300, "depth": 300, "material": "Concrete", "finish": finish});
    run(&mut s, "type", of(Value::Null));
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Clad", "height": 3000}));
    let bare = run(&mut s, "quantities", json!({}))["total"]["volume_m3"].clone();
    run(&mut s, "type", of(json!({"thickness": 25, "material": "Metal"})));
    let q = run(&mut s, "quantities", json!({}));
    assert_eq!(q["total"]["volume_m3"], bare, "the concrete is the core's");
    assert!(!q["finishes"].as_array().unwrap().is_empty(), "{q}");
    assert!((wide(&s, id) - 350.0).abs() < 1.0, "{}", wide(&s, id));
    let subs: Vec<&str> = crate::graphics::subcategories("structuralcolumn").map(|s| s.key).collect();
    assert!(subs.contains(&"structuralcolumnfinish"), "{subs:?}");
    assert!(crate::graphics::subcategories("beam").any(|s| s.key == "beamfinish"));
    assert!(crate::graphics::subcategories("column").any(|s| s.key == "columnfinish"));
    let level = s.model.levels()[0].1.name.clone();
    run(&mut s, "graphics", json!({"view": level, "categories": {"structuralcolumnfinish": {"hidden": true}}}));
    assert!((wide(&s, id) - 300.0).abs() < 1.0, "{}", wide(&s, id));
    assert!(fails(&mut s, "type", of(json!({"thickness": -5}))).contains("finish"));
    let steel = json!({"category": "beam", "name": "X", "segments": [{"profile": "IPE 300", "finish": {"thickness": 10}}]});
    assert!(fails(&mut s, "type", steel).contains("finish"));
}

#[test]
fn bars_go_in_the_core_of_a_plain_segment_whatever_its_finish() {
    let mut s = Session::new();
    stacked(&mut s);
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Stack", "height": 4000}));
    let r = run(&mut s, "reinforce", json!({"host": id, "cover": 30, "bars": {"diameter": 16, "x": 2, "y": 2}}));
    assert!(!r["ids"].as_array().or(r["bars"].as_array()).unwrap().is_empty(), "{r}");
    for e in s.model.elements.values() {
        if let crate::model::Element::Rebar(b) = e {
            for p in &b.path {
                assert!(p[0].abs() <= 270.0 && p[1].abs() <= 270.0 && p[2] <= 1000.0, "{p:?} is out of the foot's core");
            }
        }
    }
    assert!(s.execute("reinforce", &json!({"host": id, "segment": 2})).unwrap_err().contains("steel"));
}

#[test]
fn a_type_may_be_a_family_as_it_was_modelled() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Post", "category": "structuralcolumn", "parameters": [{"name": "Height", "value": 2000, "instance": true}], "types": {"A": {}},
            "forms": [{"code": "box(240, 180, p.Height)"}]}),
    );
    let r = run(&mut s, "type", json!({"category": "structuralcolumn", "name": "Modelled", "family": {"family": "Post"}}));
    assert_eq!((&r["type"]["width"], &r["type"]["family"]["type"]), (&json!(240.0), &json!("A")));
    made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Modelled", "height": 3300}));
    let (lo, hi) = boxed(&s);
    assert!((hi[0] - lo[0] - 240.0).abs() < 1e-3 && (hi[1] - lo[1] - 180.0).abs() < 1e-3 && (hi[2] - 3300.0).abs() < 1e-3, "{lo:?} {hi:?}");
    // As it is: no segments, no finish.
    let more = |k: &str, v: Value| json!({"category": "structuralcolumn", "name": "Modelled", "family": {"family": "Post"}, k: v});
    assert!(fails(&mut s, "type", more("segments", json!([{"width": 1}]))).contains("family"));
    assert!(fails(&mut s, "type", json!({"category": "structuralcolumn", "name": "N", "family": {"family": "None"}})).contains("None"));
    // One of another category isn't a column.
    run(&mut s, "family", json!({"name": "Chair", "category": "furniture", "types": {"A": {}}, "forms": [{"code": "box(9, 9, 9)"}]}));
    assert!(fails(&mut s, "type", json!({"category": "structuralcolumn", "name": "N", "family": {"family": "Chair"}})).contains("Chair"));
    // Back to a plain section.
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "Modelled", "family": null, "width": 200, "depth": 200}));
    let (lo, hi) = boxed(&s);
    assert!((hi[0] - lo[0] - 200.0).abs() < 1e-3, "{lo:?} {hi:?}");
}

#[test]
fn a_beam_of_segments_runs_from_one_to_the_next_under_one_top() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "beam", "name": "Haunched", "segments": [
            {"width": 300, "depth": 800, "length": 1500}, {"width": 300, "depth": 400}, {"width": 300, "depth": 800, "length": 1500}
        ]}),
    );
    let id = made(&mut s, "beam", json!({"points": [[0, 0], [9000, 0]], "type": "Haunched", "offset": 3000}));
    assert_eq!(spans(&s, id), [(0.0, 1500.0), (1500.0, 7500.0), (7500.0, 9000.0)]);
    let (lo, hi) = boxed(&s);
    assert!((lo[2] - 2200.0).abs() < 1e-3 && (hi[2] - 3000.0).abs() < 1e-3 && (hi[0] - 9000.0).abs() < 1e-3, "{lo:?} {hi:?}");
    let v = run(&mut s, "quantities", json!({}))["total"]["volume_m3"].as_f64().unwrap();
    assert!((v - (0.3 * 0.8 * 3.0 + 0.3 * 0.4 * 6.0)).abs() < 1e-6, "{v}");
}

#[test]
fn the_steel_lists_offered_are_the_building_codes() {
    let mut s = Session::new();
    let lists = |s: &mut Session| -> Vec<String> {
        let r = run(s, "steel_library", json!({}));
        r["lists"].as_array().unwrap().iter().map(|l| l["list"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(lists(&mut s), ["EN"], "no code: Europe's, until a region is picked");
    let region = |s: &mut Session, lists: Value| {
        run(s, "building_code", json!({"discipline": "structural", "rules": {"steel": {"lists": lists}}}));
    };
    region(&mut s, json!(["JP"]));
    assert_eq!(lists(&mut s), ["JP"]);
    region(&mut s, json!([]));
    assert_eq!(lists(&mut s).len(), 7, "none named: every list");
    let mut s = Session::new();
    for (code, list) in
        [("eurocode", "EN"), ("aisc-360", "US"), ("csa-s16", "CA"), ("as-4100", "AU/NZ"), ("jp-steel", "JP"), ("gb-50017", "CN")]
    {
        run(&mut s, "building_code", json!({"discipline": "structural", "set": code}));
        assert_eq!(lists(&mut s), [list], "{code}");
    }
    run(&mut s, "building_code", json!({"discipline": "structural", "set": "eurocode", "amendments": ["uk-na"]}));
    assert_eq!(lists(&mut s), ["UK"]);
    let r = run(&mut s, "steel_library", json!({"series": "UB"}));
    assert!(r["sizes"].as_array().unwrap().iter().any(|z| z["name"] == "UB 457x191x67"));
    assert!(fails(&mut s, "steel_library", json!({"series": "HEA"})).contains("PFC"));
    // Whatever the code, a name of any list makes a type; a tapered one is no wider than its box.
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "IPN", "profile": "IPN 300"}));
    assert!(s.model.types.structural_column["IPN"].profile.as_ref().unwrap().slope > 0.1);
}

#[test]
fn segments_a_finish_and_their_tops_come_back_from_ifc_as_one_product() {
    let mut s = levels();
    stacked(&mut s);
    let c = made(
        &mut s,
        "structural_column",
        json!({"at": [500, 700], "angle": 30, "type": "Stack", "top_level": "L3", "segment_tops": [{"level": "L2"}]}),
    );
    run(
        &mut s,
        "type",
        json!({"category": "beam", "name": "Two", "segments": [{"width": 300, "depth": 600, "length": 2000}, {"profile": "UPN 200"}]}),
    );
    let b = made(&mut s, "beam", json!({"points": [[0, 0], [6000, 0]], "type": "Two", "offset": 3000}));
    let path = std::env::temp_dir().join(format!("bimcraft-segments-{}.ifc", std::process::id()));
    run(&mut s, "save", json!({"path": path}));
    let text = crate::bimc::read_to_string(&path).unwrap();
    std::fs::remove_file(path).ok();
    assert_eq!((text.matches("=IFCCOLUMN(").count(), text.matches("=IFCBEAM(").count()), (1, 1));
    let read = crate::import::ifc(text.as_bytes(), "x").unwrap();
    assert!(read.skipped.is_empty(), "{:?}", read.skipped);
    let back = read.model;
    let of = |cat: &str| back.elements.iter().find(|(_, e)| e.category() == cat).map(|(id, _)| *id).unwrap_or_else(|| panic!("no {cat}"));
    let (c2, b2) = (of("structuralcolumn"), of("beam"));
    let (was, now) = (element_json(&s.model, c), element_json(&back, c2));
    assert_eq!(now["segments"].as_array().unwrap().len(), 2, "{now}");
    assert_eq!((spans_of(&was), &was["angle"]), (spans_of(&now), &now["angle"]));
    assert_eq!(back.types.structural_column["Stack"], s.model.types.structural_column["Stack"]);
    let (was, now) = (element_json(&s.model, b), element_json(&back, b2));
    assert_eq!((spans_of(&was), &was["offset"]), (spans_of(&now), &now["offset"]), "{now}");
    assert_eq!(back.types.runs["beam"]["Two"], s.model.types.runs["beam"]["Two"]);
}

fn spans_of(e: &Value) -> Vec<[f64; 2]> {
    e["segments"].as_array().unwrap().iter().map(|r| ["from", "to"].map(|k| r[k].as_f64().unwrap())).collect()
}

#[test]
fn a_file_with_them_reads_back_the_same() {
    let mut s = levels();
    stacked(&mut s);
    made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Stack", "segment_tops": [{"level": "L2", "offset": 5}]}));
    let text = serde_json::to_string(&*s.model).unwrap();
    let back = crate::model::Model::from_json(&text).unwrap();
    assert_eq!(back.types.structural_column["Stack"], s.model.types.structural_column["Stack"]);
    assert_eq!(back.elements, s.model.elements);
}

/// A name of the steel library is a type wherever a column or a beam is placed, a round tube's as a round one.
#[test]
fn a_library_size_named_in_place_makes_its_type_round_tubes_too() {
    let tube = crate::steel_library::lists()
        .iter()
        .flat_map(|l| &l.sizes)
        .find(|z| z.profile.shape == crate::profiles::Shape::Chs)
        .map(|z| z.profile.name.clone())
        .expect("a round tube");
    for command in ["column", "structural_column"] {
        for name in [tube.as_str(), "HEB 300"] {
            let mut s = Session::new();
            s.execute(command, &json!({"at": [0, 0], "type": name})).unwrap_or_else(|e| panic!("{command} {name}: {e}"));
        }
    }
    let mut s = Session::new();
    s.execute("beam", &json!({"points": [[0, 0], [3000, 0]], "type": tube})).expect("a tube for a beam");
}

#[test]
fn a_beams_type_finish_goes_on_its_sides_and_soffit_and_leaves_its_top_bare() {
    use crate::model::MemberSide;
    let mut s = levels();
    for (name, round, y) in [("Clad", false, 0), ("Clad round", true, 5000)] {
        run(
            &mut s,
            "type",
            json!({"category": "beam", "name": name, "width": 300, "depth": 300, "round": round, "material": "Concrete",
                "finish": {"thickness": 20, "material": "Metal"}}),
        );
        let id = made(&mut s, "beam", json!({"points": [[0, y], [4000, y]], "type": name, "offset": 3000}));
        let e = s.model.elements.get(id).unwrap();
        for (side, thick) in [(MemberSide::Left, 20.0), (MemberSide::Right, 20.0), (MemberSide::Bottom, 20.0), (MemberSide::Top, 0.0)] {
            assert_eq!(s.model.member_side_thickness(e, None, side), thick, "{name} {side:?}");
            assert_eq!(s.model.member_max_side_thickness(e, side), thick, "{name} {side:?}");
        }
        let bands = s.model.member_bands(id, None);
        assert_eq!(bands.len(), 3, "{name}");
        // Round a round one it still goes all the way about, in three bands.
        if round {
            let ring = std::f64::consts::PI * (170.0_f64.powi(2) - 150.0_f64.powi(2)) * 4000.0;
            let volume: f64 = bands.iter().map(|b| b.volume()).sum();
            assert!((volume / ring - 1.0).abs() < 0.02, "{volume} of {ring}");
        }
    }
}

#[test]
fn setting_one_side_of_a_member_keeps_its_types_finish_on_the_others() {
    use crate::member_finish::MemberCompositionDraft;
    use crate::model::MemberSide;
    let mut s = levels();
    let finish = json!({"thickness": 20, "material": "Metal"});
    run(
        &mut s,
        "type",
        json!({"category": "structuralcolumn", "name": "Clad", "width": 300, "depth": 300, "material": "Concrete", "finish": finish}),
    );
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Clad"}));
    let e = s.model.elements.get(id).unwrap();
    let (phases, sides) = (s.model.phases.clone(), s.model.member_sides(e));
    let (first, last) = (phases.first().unwrap(), phases.last().unwrap());

    // The editor opens on what stands: the type's finish, in every phase and on every side.
    let mut draft = MemberCompositionDraft::over(&s.model, e);
    for side in sides {
        assert_eq!(draft.enter(&[], &phases, sides, last, *side), s.model.member_layers_at(e, Some(last), *side).into_owned(), "{side:?}");
    }
    // Looked at and left, nothing is held.
    let shown = draft.enter(&[], &phases, sides, first, MemberSide::Left);
    draft.leave(sides, first, MemberSide::Left, shown, false, &[]);
    assert!(draft.edited_in_phase_order(&phases).is_empty());

    // One side made thicker: the others keep the type's.
    let mut layers = draft.enter(&[], &phases, sides, last, MemberSide::Left);
    layers[0].thickness = 45.0;
    draft.leave(sides, last, MemberSide::Left, layers, false, &[]);
    let edited = draft.edited_in_phase_order(&phases);
    let composition = edited[0].1.as_ref().unwrap();
    let thick = |side: MemberSide| composition.sides.iter().find(|s| s.side == side).map_or(0.0, |s| s.layers[0].thickness);
    assert_eq!(sides.iter().map(|side| thick(*side)).fold(0.0, |a, b| a + b), 45.0 + 3.0 * 20.0);

    // Taken off again, the type's is what stands.
    draft.clear(last);
    assert_eq!(draft.enter(&[], &phases, sides, last, MemberSide::Left)[0].thickness, 20.0);
}

#[test]
fn a_segment_has_a_name_which_a_type_keeps_shows_and_loses() {
    let mut s = levels();
    run(
        &mut s,
        "type",
        json!({"category": "structuralcolumn", "name": "Named", "segments": [
            {"name": " Base ", "width": 600, "depth": 600, "length": 1000}, {"width": 400, "depth": 400}, {"name": "Head", "profile": "HEB 300"}
        ]}),
    );
    let t = s.model.types.structural_column["Named"].clone();
    assert_eq!((t.segment_name.as_str(), t.segments[0].segment_name.as_str(), t.segments[1].segment_name.as_str()), ("Base", "", "Head"));
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Named", "height": 6000}));
    let rows = element_json(&s.model, id)["segments"].clone();
    assert_eq!((&rows[0]["name"], &rows[1]["name"], &rows[2]["name"]), (&json!("Base"), &Value::Null, &json!("Head")));
    // The type's own name is its own, and what isn't said of its first segment stays.
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "Named", "material": "Concrete"}));
    assert_eq!(s.model.types.structural_column["Named"].segment_name, "Base");
    // A beam's, saved and read back.
    run(
        &mut s,
        "type",
        json!({"category": "beam", "name": "Named", "segments": [{"name": "Haunch", "width": 300, "depth": 700, "length": 900}, {"width": 300, "depth": 500}]}),
    );
    let read = crate::model::Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(read.types.runs["beam"]["Named"].segment_name, "Haunch");
    assert_eq!(read.types.structural_column["Named"], s.model.types.structural_column["Named"]);
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "Named", "segments": null}));
    assert_eq!(s.model.types.structural_column["Named"].segment_name, "");
    let long = "x".repeat(crate::model::MAX_TEXT + 1);
    let e = fails(&mut s, "type", json!({"category": "beam", "name": "Long", "segments": [{"name": long, "width": 300}]}));
    assert!(e.contains("name` must be text of at most"), "{e}");
}

#[test]
fn a_project_names_steel_sections_of_its_own_in_its_structural_code() {
    let mut s = levels();
    let rules = |rows: Value| json!({"discipline": "structural", "rules": {"steel": {"sections": rows}}});
    let girder = json!({"name": "PG 900", "shape": "i", "width": 300, "depth": 900, "web": 12, "flange": 25});
    let tube = json!({"name": "Mast", "shape": "chs", "width": 219.1, "thickness": 8});
    run(&mut s, "building_code", rules(json!([girder, tube])));
    let own = run(&mut s, "steel_library", json!({}))["own"].clone();
    assert_eq!((&own[0]["name"], &own[1]["name"]), (&json!("PG 900"), &json!("Mast")));
    assert_eq!(run(&mut s, "steel_library", json!({"series": "Project"}))["sizes"].as_array().unwrap().len(), 2);
    // A type takes them by name as it does a standard one, in any case and spacing; so does a segment, and a beam placed of it.
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "G", "profile": "pg900"}));
    let t = s.model.types.structural_column["G"].clone();
    assert_eq!((t.width, t.depth, t.profile.unwrap().name.as_str()), (300.0, 900.0, "PG 900"));
    run(
        &mut s,
        "type",
        json!({"category": "beam", "name": "Two", "segments": [{"profile": "PG 900", "length": 1000}, {"profile": "Mast"}]}),
    );
    assert!(s.model.types.runs["beam"]["Two"].segments[0].round);
    run(&mut s, "beam", json!({"points": [[0, 0], [5000, 0]], "type": "Mast"}));
    assert_eq!(s.model.types.runs["beam"]["Mast"].width, 219.1);
    for (rows, why) in [
        (json!([{"name": " ", "shape": "i", "width": 300, "depth": 900, "web": 12, "flange": 25}]), "needs a name"),
        (json!([{"name": "HEA 200", "shape": "i", "width": 300, "depth": 900, "web": 12, "flange": 25}]), "standard size"),
        (json!([girder, {"name": "pg 900", "shape": "l", "width": 90, "depth": 90, "thickness": 8}]), "two are named"),
        (json!([{"name": "Thin", "shape": "i", "width": 300, "depth": 900, "flange": 25}]), "`web`"),
        (json!([{"name": "Curb", "shape": "splayed", "width": 300, "depth": 900, "web": 5, "flange": 5}]), "curb"),
        (json!([{"name": "Wide", "shape": "l", "width": 1e300, "depth": 90, "thickness": 8}]), "width"),
    ] {
        let e = fails(&mut s, "building_code", rules(rows));
        assert!(e.contains(why), "{e}");
    }
    // Changed there, the types made of it follow, a segment too; one whose plates were typed over since is its own.
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "Mine", "profile": "PG 900"}));
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "Mine", "web": 14}));
    let wider = json!({"name": "PG 900", "shape": "i", "width": 350, "depth": 900, "web": 12, "flange": 30});
    run(&mut s, "building_code", rules(json!([wider])));
    let t = s.model.types.structural_column["G"].clone();
    assert_eq!((t.width, t.profile.unwrap().flange), (350.0, 30.0));
    assert_eq!(s.model.types.runs["beam"]["Two"].width, 350.0);
    assert_eq!(s.model.types.structural_column["Mine"].width, 300.0);
    assert_eq!(s.model.types.runs["beam"]["Mast"].width, 219.1, "one taken out stays");
    // Taken out of the code, the types made of them stay as they are.
    run(&mut s, "building_code", rules(json!([])));
    assert_eq!(s.model.types.structural_column["G"].profile.as_ref().unwrap().name, "PG 900");
    assert!(fails(&mut s, "type", json!({"category": "beam", "name": "N", "profile": "PG 900"})).contains("steel_library"));
}
