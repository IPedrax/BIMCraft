//! Split by Segments: a stacked column or beam taken apart into elements where its segments stand (`commands/split_segments.rs`).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::graphics::testing::run;
use crate::ids::Id;
use crate::model::Element;
use crate::view3d::Scene;

fn project() -> Session {
    let mut s = Session::new();
    for (name, z) in [("L2", 3000), ("L3", 6000)] {
        run(&mut s, "level", json!({"name": name, "elevation": z}));
    }
    for category in ["structuralcolumn", "beam"] {
        run(
            &mut s,
            "type",
            json!({"category": category, "name": "Concrete", "segments": [
                {"width": 500, "depth": 500, "length": 1500, "finish": {"thickness": 20}}, {"width": 400, "depth": 300, "length": 1000},
                {"width": 300, "round": true}]}),
        );
        run(
            &mut s,
            "type",
            json!({"category": category, "name": "Stack", "segments": [
                {"width": 500, "depth": 500, "material": "Concrete", "length": 1500, "finish": {"thickness": 20}},
                {"profile": "HEB 300", "length": 1000},
                {"width": 300, "depth": 300, "material": "Concrete"}]}),
        );
    }
    s
}

fn made(s: &mut Session, id: &str, p: Value) -> Id {
    let r = run(s, id, p);
    r["id"].as_u64().or_else(|| r["ids"][0].as_u64()).unwrap() as Id
}

fn ids(r: &Value) -> Vec<Id> {
    r["ids"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as Id).collect()
}

/// The box round the scene, to a thousandth.
fn boxed(s: &Session) -> [i64; 6] {
    let (lo, hi) = Scene::new(&s.model).bounds().unwrap();
    let v = [lo, hi].concat();
    std::array::from_fn(|k| (v[k] * 1e3).round() as i64)
}

/// Where each segment of `ids` runs from and to, its width and depth, and its length.
fn stands(s: &Session, ids: &[Id]) -> Vec<f64> {
    let m = &s.model;
    let of = |e: &Element| -> Vec<f64> {
        let ends = m.member_path(e).map(|p| [p.stations[0].at, p.stations[p.stations.len() - 1].at]).unwrap();
        let size = match m.run_geom(e) {
            Some(g) => [g.width, g.depth],
            None => m.column_type(e).map(|t| [t.width, t.depth]).unwrap(),
        };
        [ends.concat(), size.to_vec(), vec![m.member_length(e)]].concat()
    };
    ids.iter().flat_map(|id| m.member_parts(m.elements.get(*id).unwrap())).flat_map(|p| of(&p)).collect()
}

/// How much every solid of `ids` holds, mm³.
fn volume(s: &Session, ids: &[Id]) -> f64 {
    let mut tris = Vec::new();
    ids.iter().flat_map(|id| crate::view3d::solids_of(&s.model, *id)).for_each(|x| x.tris(&mut tris));
    tris.iter().map(|t| crate::view3d::dot(t.p[0], crate::view3d::cross(t.p[1], t.p[2])) / 6.0).sum()
}

#[test]
fn a_stacked_column_becomes_a_column_a_segment_in_place() {
    let mut s = project();
    let id = made(
        &mut s,
        "structural_column",
        json!({"at": [100, 200], "angle": 30, "type": "Stack", "top_level": "L3", "top_offset": -100,
               "segment_tops": [{"level": "L2", "offset": 50}]}),
    );
    let guid = s.model.guid(id);
    let (before, box_before, whole) = (s.model.clone(), boxed(&s), volume(&s, &[id]));
    let parts = ids(&run(&mut s, "split_segments", json!({"id": id})));
    assert_eq!((parts.len(), parts[0], s.model.guid(parts[0])), (3, id, guid));
    assert_eq!(boxed(&s), box_before);
    assert!((volume(&s, &parts) / whole - 1.0).abs() < 1e-9);
    let spans: Vec<_> = parts.iter().map(|i| s.model.column_span(s.model.elements.get(*i).unwrap())).collect();
    assert_eq!(spans, [(0.0, 3050.0), (3050.0, 4050.0), (4050.0, 5900.0)]);
    let types: Vec<_> = parts.iter().map(|i| s.model.elements.get(*i).unwrap().column().unwrap().type_name.clone()).collect();
    assert_eq!(types, ["Stack - 1", "HEB 300", "Stack - 3"]);
    let first = &s.model.types.structural_column["Stack - 1"];
    assert!(first.segments.is_empty() && first.finish.is_some() && first.length == 0.0);
    // What was held to a level still is: the first's top and the second's base, and the last's top.
    let l2 = s.model.levels().iter().find(|(_, l)| l.name == "L2").unwrap().0;
    run(&mut s, "modify", json!({"id": l2, "elevation": 3200}));
    let spans: Vec<_> = parts.iter().map(|i| s.model.column_span(s.model.elements.get(*i).unwrap())).collect();
    assert_eq!((spans[0], spans[1].0, spans[2].1), ((0.0, 3250.0), 3250.0, 5900.0));
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.elements, before.elements);
    // Another of the type uses the types the first one made.
    let two = made(&mut s, "structural_column", json!({"at": [5000, 0], "type": "Stack", "height": 5000}));
    let r = run(&mut s, "split_segments", json!({"ids": [id, two]}));
    assert_eq!((ids(&r).len(), r["split"].as_array().unwrap().len()), (6, 2));
    assert_eq!(s.model.types.structural_column.keys().filter(|k| k.starts_with("Stack - ")).count(), 2);
}

#[test]
fn a_piece_is_called_by_its_segments_name_and_keeps_the_line_over_a_plans_cut() {
    let mut s = project();
    let stack = json!({"category": "structural_column", "name": "Named", "above_cut": "Long Dash", "segments": [
        {"name": "Base", "width": 600, "length": 1000}, {"name": "Shaft", "profile": "HEB 300"}, {"width": 500}]});
    run(&mut s, "type", stack);
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Named", "height": 4000}));
    let parts = ids(&run(&mut s, "split_segments", json!({"id": id})));
    let types: Vec<_> = parts.iter().map(|i| s.model.elements.get(*i).unwrap().column().unwrap().type_name.clone()).collect();
    assert_eq!(types, ["Named - Base", "Named - Shaft", "Named - 3"]);
    for name in &types {
        let t = &s.model.types.structural_column[name];
        assert_eq!((t.segment_name.as_str(), t.above_cut.as_deref()), ("", Some("Long Dash")), "{name}");
    }
}

#[test]
fn a_beam_and_shaped_members_split_where_they_are() {
    for (command, p) in [
        ("beam", json!({"points": [[0, 0], [6000, 1000]], "type": "Stack", "offset": 3000})),
        ("beam", json!({"points": [[0, 0], [6000, 0]], "type": "Stack", "offset": 3000, "end_offset": 4500})),
        ("beam", json!({"points": [[0, 0], [6000, 0]], "type": "Stack", "offset": 3000, "curve": {"bow": 80, "end": "square"}})),
        ("beam", json!({"points": [[0, 0], [6000, 0]], "type": "Stack", "offset": 3000, "curve": {"bow": {"turn": 80, "upright": true}}})),
        (
            "structural_column",
            json!({"at": [0, 0], "type": "Stack", "height": 5000, "slant": {"angle": 25, "toward": 40, "top": "square"}}),
        ),
    ] {
        for of in ["Stack", "Concrete"] {
            let mut s = project();
            let mut p = p.clone();
            p["type"] = json!(of);
            let id = made(&mut s, command, p.clone());
            let (was, whole) = (boxed(&s), volume(&s, &[id]));
            let stood = stands(&s, &[id]);
            let parts = ids(&run(&mut s, "split_segments", json!({"id": id})));
            assert_eq!(parts.len(), 3, "{p}");
            assert_eq!(boxed(&s), was, "{p}");
            // Each piece lies where its segment lay, of its section and as long.
            let stand = stands(&s, &parts);
            assert_eq!(stand.len(), stood.len(), "{p}");
            assert!(stand.iter().zip(&stood).all(|(a, b)| (a - b).abs() < 1e-6), "{p}: {stand:?} {stood:?}");
            // Flat beams that meet are cut at their joint, an end's cap drawn twice there: their triangles don't measure them.
            let now = volume(&s, &parts);
            assert!(p.get("curve").is_none() || (now / whole - 1.0).abs() < 1e-6, "{p}: {now} {whole}");
        }
    }
}

#[test]
fn bars_go_with_the_segment_they_are_in() {
    let mut s = project();
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Stack", "height": 5000}));
    run(
        &mut s,
        "reinforce",
        json!({"host": id, "cover": 30, "bars": {"diameter": 16, "x": 2, "y": 2}, "stirrup": {"diameter": 8, "spacing": 200}}),
    );
    let count = |s: &Session, id: Id| {
        let host = Some(s.model.guid(id));
        s.model.elements.values().filter(|e| matches!(e, Element::Rebar(r) if r.host == host)).count()
    };
    let all = count(&s, id);
    let parts = ids(&run(&mut s, "split_segments", json!({"id": id})));
    let each: Vec<_> = parts.iter().map(|i| count(&s, *i)).collect();
    assert!(each[0] > 4 && each[1] == 0 && each[2] > 4, "{each:?}");
    assert_eq!(each.iter().sum::<usize>(), all);
}

#[test]
fn what_has_one_segment_or_is_pinned_is_refused() {
    let mut s = project();
    run(&mut s, "type", json!({"category": "beam", "name": "One", "width": 200, "depth": 400}));
    let one = made(&mut s, "beam", json!({"points": [[0, 0], [3000, 0]], "type": "One"}));
    let stack = made(&mut s, "beam", json!({"points": [[0, 2000], [6000, 2000]], "type": "Stack"}));
    let before = s.model.clone();
    assert!(s.execute("split_segments", &json!({"ids": [stack, one]})).unwrap_err().contains("nothing to split"));
    assert_eq!(*s.model, *before);
    run(&mut s, "pin", json!({"ids": [stack]}));
    assert!(s.execute("split_segments", &json!({"id": stack})).unwrap_err().contains("pinned"));
}

/// Pictures of each kind before and after, and what each solid holds, to look at:
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-core split_shots -- --ignored --nocapture`.
#[test]
#[ignore]
fn split_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for (n, p) in [
        json!({"points": [[0, 0], [6000, 1000]], "type": "Concrete", "offset": 3000}),
        json!({"points": [[0, 0], [6000, 1000]], "type": "Stack", "offset": 3000}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut s = project();
        let id = made(&mut s, "beam", p);
        let shot = |s: &mut Session, what: &str| {
            let path = std::path::Path::new(&folder).join(format!("split-{n}-{what}.png"));
            run(s, "render", json!({"view": "{3D}", "path": path, "azimuth": -60}));
        };
        shot(&mut s, "before");
        let parts = ids(&run(&mut s, "split_segments", json!({"id": id})));
        shot(&mut s, "after");
        parts.iter().for_each(|i| println!("{n}: {}", volume(&s, &[*i])));
    }
}

/// What stood before the phase being worked in still did, all of it: a split is no new work.
#[test]
fn the_pieces_of_an_existing_column_are_existing_whatever_phase_it_is_split_in() {
    let mut s = project();
    let (first, last) = (s.model.phases.first().unwrap().clone(), s.model.phases.last().unwrap().clone());
    assert_ne!(first, last);
    s.phase = Some(first);
    let column = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Stack", "height": 6000}));
    s.phase = Some(last);
    let made = ids(&run(&mut s, "split_segments", json!({"id": column})));
    let status = |id: &Id| crate::phasing::status(&s.model, s.model.elements.get(*id).unwrap(), s.model.phases.len() - 1);
    let all: Vec<_> = made.iter().map(status).collect();
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|x| *x == all[0]), "{all:?}");
}

/// A beam a framing system laid stays the system's in all its pieces: they go when it does, and laid again it is whole beams.
#[test]
fn the_pieces_of_a_systems_beam_are_the_systems() {
    let mut s = project();
    let r = run(
        &mut s,
        "framing_system",
        json!({"kind": "manual", "outline": [[0, 0], [6000, 0], [6000, 5000], [0, 5000]], "rule": {"beam_type": "Stack", "spacing": 1500, "direction": "0"}}),
    );
    let system = r["id"].as_u64().unwrap() as Id;
    let laid = |s: &Session| {
        let Some(Element::FramingSystem(sys)) = s.model.elements.get(system) else { panic!("{r}") };
        crate::framing::beams::beams(&s.model, sys)
    };
    let before = laid(&s);
    assert!(before.len() > 1, "{r}");
    let pieces = ids(&run(&mut s, "split_segments", json!({"id": before[1]})));
    assert_eq!(pieces.len(), 3);
    assert!(pieces.iter().all(|id| crate::framing::beams::system_of(&s.model, *id) == Some(system)));
    // In the beam's own place among them.
    let mut want = before.clone();
    want.splice(1..2, pieces.iter().copied());
    assert_eq!(laid(&s), want);
    run(&mut s, "delete", json!({"ids": [system]}));
    assert!(want.iter().all(|id| s.model.elements.get(*id).is_none()));
}
