//! The pipe layer (R-7) driven through commands: drains drawn and re-graded at a slope, the plumbing code's fittings by
//! direction choosing a drain's junctions, and the sizing commands on a system of the model, applying their sizes.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Component, Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should be refused"));
    assert!(s.model == before, "a refused {id} changes nothing");
    e
}

fn ids(r: &Value) -> Vec<Id> {
    r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

/// The fittings in the model: id, component.
fn fittings(s: &Session) -> Vec<(Id, Component)> {
    s.model
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Component(c) if c.fitting.is_some() => Some((*id, c.clone())),
            _ => None,
        })
        .collect()
}

/// A pipe's heights at its start and end, mm over its level.
fn heights(s: &Session, id: Id) -> (f64, f64) {
    let r = s.model.elements.get(id).and_then(|e| e.run()).unwrap();
    (r.offset, r.end_offset.unwrap_or(r.offset))
}

/// A fixture family of `kind` with one pipe connector of `domain` at its origin, facing down, placed at `at` and `offset`.
fn fixture(s: &mut Session, name: &str, kind: &str, domain: &str, at: [f64; 2], offset: f64) -> Id {
    let name = &format!("Test {name}");
    if !s.model.families.contains_key(name) {
        run(
            s,
            "family",
            json!({
                "name": name, "category": if kind == "roof_drain" { "drain" } else { "plumbing" }, "kind": kind,
                "types": {"A": {}},
                "connectors": [{"kind": "pipe", "domain": domain, "flow": "out", "size": 20, "at": [0, 0, 0], "direction": [0, 0, -1]}]
            }),
        );
    }
    run(s, "component", json!({"family": name, "at": at, "offset": offset}))["id"].as_u64().unwrap()
}

#[test]
fn a_horizontal_drain_branch_takes_a_wye_and_a_stack_branch_a_sanitary_tee() {
    let mut s = Session::new();
    let w = |m: &crate::model::Model, e: &str| m.language.word(e).to_string();
    // A horizontal drain, and a branch drawn square onto its side: the code refuses a tee from horizontal to horizontal, so
    // the combination wye (a wye and an eighth bend) takes the square branch.
    run(&mut s, "pipe", json!({"points": [[0, 0], [4000, 0]], "type": "PVC Sewer", "size": 100, "system": "Sanitary"}));
    run(&mut s, "pipe", json!({"points": [[2000, 2000], [2000, 0]], "type": "PVC Sewer", "size": 100, "system": "Sanitary"}));
    let level_joint: Vec<String> = fittings(&s).into_iter().map(|(_, c)| c.family).collect();
    assert_eq!(level_joint, vec![w(&s.model, "Pipe Combination Wye")], "{level_joint:?}");
    // A stack, and a branch falling at 2 % into its side: from horizontal to vertical, a sanitary tee, its sweep turning down.
    run(
        &mut s,
        "pipe",
        json!({"points": [[8000, 0], [8000, 0]], "type": "PVC Sewer", "size": 100, "system": "Sanitary", "offset": 3000, "end_offset": -500}),
    );
    run(
        &mut s,
        "pipe",
        json!({"points": [[10000, 0], [8000, 0]], "type": "PVC Sewer", "size": 100, "system": "Sanitary", "offset": 1540, "slope": 2}),
    );
    let stack: Vec<Component> =
        fittings(&s).into_iter().map(|(_, c)| c).filter(|c| c.family != w(&s.model, "Pipe Combination Wye")).collect();
    assert_eq!(stack.len(), 1, "{stack:?}");
    assert_eq!(stack[0].family, w(&s.model, "Pipe Sanitary Tee"));
    // Its inlet (connector 1) faces up the stack: the flow comes down into it.
    let ports = s.model.component_connectors(&stack[0]);
    let up = ports[0].2.unwrap();
    assert!(up[2] > 0.99, "the sanitary tee's inlet faces up the stack: {up:?}");
    assert!(s.model.warnings().iter().all(|w| !w.contains("fittings by direction")), "{:?}", s.model.warnings());
}

#[test]
fn a_tee_the_plumbing_code_refuses_keeps_its_mitre_and_says_what_the_code_allows() {
    let mut s = Session::new();
    // A drain type whose junctions are plain tees only.
    let mut t = s.model.types.runs["pipe"]["PVC Sewer"].clone();
    let pref = t.routing.as_mut().unwrap();
    pref.junction = vec![crate::routing::FittingRule { family: s.model.language.word("Pipe Tee").to_string(), ..Default::default() }];
    let routing = serde_json::to_value(&t.routing).unwrap();
    run(&mut s, "type", json!({"category": "pipe", "name": "Tee Drain", "width": 110, "routing": routing}));
    run(&mut s, "pipe", json!({"points": [[0, 0], [4000, 0]], "type": "Tee Drain", "size": 100, "system": "Sanitary"}));
    run(&mut s, "pipe", json!({"points": [[2000, 2000], [2000, 0]], "type": "Tee Drain", "size": 100, "system": "Sanitary"}));
    assert!(fittings(&s).is_empty(), "no tee in a horizontal drain");
    let warnings = s.model.warnings();
    let w = warnings.iter().find(|w| w.contains("fittings by direction")).unwrap_or_else(|| panic!("{warnings:?}"));
    assert!(w.contains("waste") && w.contains("a wye") && w.contains("horizontal to horizontal"), "{w}");
    // The same branch on a cold water pipe is free of the drainage table.
    run(&mut s, "pipe", json!({"points": [[0, 5000], [4000, 5000]], "type": "PVC Water", "size": 50, "system": "Domestic Cold Water"}));
    run(&mut s, "pipe", json!({"points": [[2000, 7000], [2000, 5000]], "type": "PVC Water", "size": 50, "system": "Domestic Cold Water"}));
    assert_eq!(fittings(&s).len(), 1, "the water branch takes its tee");
}

#[test]
fn a_rule_applies_only_when_its_condition_holds_and_a_bad_domain_is_refused() {
    let mut s = Session::new();
    let mut t = s.model.types.runs["pipe"]["PVC Sewer"].clone();
    let pref = t.routing.as_mut().unwrap();
    pref.junction[1].when.as_mut().unwrap().domain = vec!["air".into()];
    let routing = serde_json::to_value(&t.routing).unwrap();
    let e = fails(&mut s, "type", json!({"category": "pipe", "name": "Bad", "width": 110, "routing": routing}));
    assert!(e.contains("`air`") && e.contains("waste"), "{e}");
    // The starter drain's sanitary tee holds only where a branch drops into a stack.
    let when = &s.model.types.runs["pipe"]["PVC Sewer"].routing.as_ref().unwrap().junction[1].when;
    let when = when.as_ref().unwrap();
    use crate::routing::dwv::Orientation::{Horizontal, Vertical};
    assert!(when.holds(Some("waste"), Horizontal, Vertical, false));
    assert!(!when.holds(Some("waste"), Horizontal, Horizontal, false));
    assert!(!when.holds(Some("waste"), Vertical, Horizontal, false));
}

#[test]
fn a_drain_drawn_at_a_slope_falls_along_each_segment_from_its_start() {
    let mut s = Session::new();
    let r = run(
        &mut s,
        "pipe",
        json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "type": "PVC Sewer", "size": 100, "system": "Sanitary", "offset": 0, "slope": 2}),
    );
    let made = ids(&r);
    assert_eq!(heights(&s, made[0]), (0.0, -60.0));
    assert_eq!(heights(&s, made[1]), (-60.0, -100.0));
    assert_eq!(r["warnings"], json!([]), "DN 100 at 2 % is over the code's 1 %: {r}");
    let (fall, _, _) = crate::routing::slope::of(&s.model, made[1]).unwrap();
    assert!((fall - 0.02).abs() < 1e-9);
    // Not with `end_offset`, and only a pipe.
    let e = fails(&mut s, "pipe", json!({"points": [[0, 0], [1000, 0]], "slope": 2, "end_offset": 10}));
    assert!(e.contains("`slope` or `end_offset`"), "{e}");
    let e = fails(&mut s, "duct", json!({"points": [[0, 0], [1000, 0]], "slope": 2}));
    assert!(e.contains("slope"), "{e}");
    let e = fails(&mut s, "pipe", json!({"points": [[0, 0], [1000, 0]], "slope": 500}));
    assert!(e.contains("-100 to 100"), "{e}");
}

#[test]
fn a_drain_under_the_codes_least_slope_is_warned_of() {
    let mut s = Session::new();
    // NBR 8160: a branch of DN 75 or less falls 2 % at the least.
    let r = run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "PVC Sewer", "size": 50, "system": "Sanitary", "slope": 1}));
    let w = r["warnings"].as_array().unwrap();
    assert_eq!(w.len(), 1, "{r}");
    let w = w[0].as_str().unwrap();
    assert!(w.contains("falls 1 %") && w.contains("least slope for it is 2 %"), "{w}");
    // Cold water has no least slope.
    let r = run(
        &mut s,
        "pipe",
        json!({"points": [[0, 5000], [2000, 5000]], "type": "PVC Water", "size": 25, "system": "Domestic Cold Water", "slope": 0.1}),
    );
    assert_eq!(r["warnings"], json!([]));
    // The IPC's least slope reads the same section.
    let ipc = crate::codes::find(crate::codes::Discipline::Plumbing, "ipc").unwrap();
    let rows: crate::routing::dwv::PipeSlopes =
        serde_json::from_value(serde_json::Value::Object(ipc.section("pipe_slopes").unwrap().clone())).unwrap();
    assert_eq!(rows.least("waste", 50.0), Some(0.0208));
    assert_eq!(rows.least("waste", 100.0), Some(0.0104));
}

#[test]
fn slope_regrades_connected_pipes_toward_the_anchor() {
    let mut s = Session::new();
    let made = ids(&run(
        &mut s,
        "pipe",
        json!({"points": [[0, 0], [2000, 0], [2000, 1000], [5000, 1000]], "type": "PVC Sewer", "size": 100, "system": "Sanitary", "offset": 500}),
    ));
    let branch = ids(&run(
        &mut s,
        "pipe",
        json!({"points": [[4000, 3000], [4000, 1000]], "type": "PVC Sewer", "size": 100, "system": "Sanitary", "offset": 500}),
    ));
    // The branch split the last pipe at its tee: every pipe of the drain, graded to fall 1 % toward the first.
    let all: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.category() == "pipe").map(|(id, _)| *id).collect();
    assert_eq!(all.len(), 5, "{all:?}");
    let r = run(&mut s, "slope", json!({"ids": all, "percent": 1, "from": made[0]}));
    assert_eq!(r["not_reached"], json!([]), "{r}");
    assert_eq!(heights(&s, made[0]), (500.0, 520.0), "the anchor keeps its start, the lower end once level");
    assert_eq!(heights(&s, made[1]), (520.0, 530.0));
    let (a, b) = heights(&s, made[2]);
    assert!((a - 530.0).abs() < 1e-6 && (b - 550.0).abs() < 1e-6, "{a} {b}");
    // The branch rises away from where it meets the drain.
    let (top, foot) = heights(&s, branch[0]);
    assert!((foot - 550.0).abs() < 1e-6 && (top - 570.0).abs() < 1e-6, "{top} {foot}");
    // Its fittings stand where the graded pipes meet.
    for (_, c) in fittings(&s) {
        let z = c.offset;
        assert!(z > 500.0 && z < 600.0, "{c:?}");
    }
    let e = fails(&mut s, "slope", json!({"ids": all, "percent": 1, "from": 1}));
    assert!(e.contains("no element") || e.contains("isn't among"), "{e}");
}

/// A cold water L of PVC Water at DN 32 from an open end at the origin to a lavatory, an elbow at its corner.
fn cold_l(s: &mut Session) -> (Vec<Id>, Id) {
    let made = ids(&run(
        s,
        "pipe",
        json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "type": "PVC Water", "size": 32, "system": "Domestic Cold Water", "offset": 500}),
    ));
    let lav = fixture(s, "Lav", "lav", "cold", [3000.0, 2000.0], 500.0);
    (made, lav)
}

#[test]
fn water_size_on_a_system_counts_the_elbows_the_solver_placed() {
    let mut s = Session::new();
    let (made, lav) = cold_l(&mut s);
    assert_eq!(fittings(&s).len(), 1, "the elbow at the corner");
    let r = run(&mut s, "water_size", json!({"system": "Domestic Cold Water", "pressure": 100}));
    let critical = &r["critical"];
    assert_eq!(critical["to"], json!(lav), "{r}");
    assert_eq!(critical["fittings"], json!({"elbow90": 1.0}), "{r}");
    assert!(critical["equivalent_length_m"].as_f64().unwrap() > 0.0, "{r}");
    assert!((critical["length_m"].as_f64().unwrap() - 5.0).abs() < 0.01, "{r}");
    let pipes = r["pipes"].as_array().unwrap();
    assert_eq!(pipes.len(), 2, "{r}");
    // A lavatory alone: the smallest PVC soldável keeps the speed.
    for p in pipes {
        assert_eq!(p["dn"], json!(20.0), "{p}");
        assert!(made.contains(&p["id"].as_u64().unwrap()));
    }
    assert_eq!(r["applied"], json!([]), "nothing set without `apply`");
    // A system the model hasn't is refused, naming what to do.
    let e = fails(&mut s, "water_size", json!({"system": "Nothing"}));
    assert!(e.contains("no pipe belongs to system"), "{e}");
}

#[test]
fn apply_sets_sizes_and_the_fittings_follow() {
    let mut s = Session::new();
    let (made, _) = cold_l(&mut s);
    let d = s.model.language.word("Nominal Diameter").to_string();
    let elbow = |s: &Session| fittings(s).into_iter().next().unwrap().1;
    assert_eq!(elbow(&s).params[&d], json!(32.0));
    let r = run(&mut s, "water_size", json!({"system": "Domestic Cold Water", "apply": true}));
    let mut applied: Vec<u64> = r["applied"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    applied.sort();
    assert_eq!(applied, made, "{r}");
    for id in &made {
        let size = s.model.elements.get(*id).and_then(|e| e.run()).unwrap().size;
        assert_eq!(size, Some(crate::routing::Size::Round { dn: 20.0 }));
    }
    assert_eq!(fittings(&s).len(), 1);
    assert_eq!(elbow(&s).params[&d], json!(20.0), "the elbow follows its pipes' size");
    // One undo takes the sizes and the fitting's back.
    run(&mut s, "undo", json!({}));
    assert_eq!(elbow(&s).params[&d], json!(32.0));
}

/// A drain of PVC Sewer falling 2 % to an open end at the origin, a water closet, a lavatory and a shower at its joints.
fn bathroom(s: &mut Session) -> Vec<Id> {
    let made = ids(&run(
        s,
        "pipe",
        json!({"points": [[3000, 0], [2000, 0], [1000, 0], [0, 0]], "type": "PVC Sewer", "size": 100, "system": "Sanitary", "offset": 0, "slope": 2}),
    ));
    fixture(s, "WC", "wc", "waste", [3000.0, 0.0], 0.0);
    fixture(s, "Basin", "lav", "waste", [2000.0, 0.0], -20.0);
    fixture(s, "Shower", "shower", "waste", [1000.0, 0.0], -40.0);
    made
}

#[test]
fn drain_size_on_a_system_gives_a_bathroom_what_its_fixtures_counted_give() {
    let mut s = Session::new();
    let made = bathroom(&mut s);
    let r = run(&mut s, "drain_size", json!({"system": "Sanitary"}));
    let pipes = r["pipes"].as_array().unwrap();
    let at_outlet = pipes.iter().find(|p| p["id"] == made[2]).unwrap();
    let by_hand = run(&mut s, "drain_size", json!({"fixtures": {"wc": 1, "lav": 1, "shower": 1}, "role": "main", "slope": 0.02}));
    assert_eq!(at_outlet["units"], by_hand["units"], "{r}");
    assert_eq!(at_outlet["code_dn"], by_hand["dn"], "{r}");
    assert_eq!(at_outlet["role"], json!("main"));
    // The far pipe carries the water closet alone, a branch never smaller than its DN 100.
    let far = pipes.iter().find(|p| p["id"] == made[0]).unwrap();
    assert_eq!(far["role"], json!("branch"), "{r}");
    assert_eq!(far["code_dn"], json!(100.0), "{r}");
    let r = run(&mut s, "drain_size", json!({"system": "Sanitary", "apply": true}));
    assert_eq!(r["not_applied"], json!([]), "{r}");
}

#[test]
fn vent_size_on_a_system_takes_the_units_of_the_drain_it_joins() {
    let mut s = Session::new();
    bathroom(&mut s);
    // A vent standing up from the water closet's joint.
    let vent = ids(&run(
        &mut s,
        "pipe",
        json!({"points": [[3000, 0], [3000, 0]], "type": "PVC Sewer", "size": 50, "system": "Vent", "offset": 0, "end_offset": 3000}),
    ));
    let r = run(&mut s, "vent_size", json!({"system": "Vent"}));
    assert_eq!(r["drain"], json!("Sanitary"), "{r}");
    let p = &r["pipes"][0];
    assert_eq!(p["id"], json!(vent[0]), "{r}");
    assert_eq!(p["units"], json!(6.0), "the water closet's units: {r}");
    assert!(p["code_dn"].as_f64().is_some(), "{r}");
}

#[test]
fn storm_size_on_a_system_sizes_its_downpipe_and_its_drain() {
    let mut s = Session::new();
    // A roof drain on a downpipe, and a drain falling 1 % from its foot to the outlet.
    run(
        &mut s,
        "pipe",
        json!({"points": [[0, 0], [0, 0]], "type": "PVC Sewer", "size": 100, "system": "Storm", "offset": 6000, "end_offset": 0}),
    );
    run(
        &mut s,
        "pipe",
        json!({"points": [[0, 0], [5000, 0]], "type": "PVC Sewer", "size": 100, "system": "Storm", "offset": 0, "slope": 1}),
    );
    fixture(&mut s, "Roof Drain", "roof_drain", "storm", [0.0, 0.0], 6000.0);
    let r = run(&mut s, "storm_size", json!({"system": "Storm", "area": 50, "gutter": 50}));
    let pipes = r["pipes"].as_array().unwrap();
    assert_eq!(pipes.len(), 2, "{r}");
    let kinds: Vec<&str> = pipes.iter().map(|p| p["kind"].as_str().unwrap_or("")).collect();
    assert!(kinds.contains(&"downpipe") && kinds.contains(&"horizontal"), "{r}");
    for p in pipes {
        assert_eq!(p["flow_lpm"], json!(125.0), "150 mm/h on 50 m²: {p}");
        assert!(p["dn"].as_f64().is_some(), "{p}");
    }
}

#[test]
fn a_sloped_drain_draws_its_slope_arrow_in_plan() {
    let mut s = Session::new();
    let made = ids(&run(
        &mut s,
        "pipe",
        json!({"points": [[0, 0], [4000, 0]], "type": "PVC Sewer", "size": 100, "system": "Sanitary", "offset": 500, "slope": 2}),
    ));
    let flat = ids(&run(
        &mut s,
        "pipe",
        json!({"points": [[0, 3000], [4000, 3000]], "type": "PVC Sewer", "size": 100, "system": "Sanitary", "offset": 500}),
    ));
    let level = s.model.levels()[0].0;
    let view = crate::render::View { angle: 0.0, scale: 0.1, cx: 2000.0, cy: 1500.0, width: 800, height: 600 };
    let d = crate::render::draw(&s.model, level, view);
    let count = |id: Id, text: bool| {
        d.prims
            .iter()
            .enumerate()
            .filter(|(i, _)| d.owners.get(*i) == Some(&Some(id)) && d.subs.get(*i).copied().flatten() == Some("pipeslope"))
            .filter(|(i, _)| (d.parts.get(*i) == Some(&crate::render::Part::Text)) == text)
            .count()
    };
    assert_eq!(count(made[0], false), 2, "the arrow's shaft and head");
    assert!(count(made[0], true) > 0, "its slope written");
    assert_eq!(count(flat[0], false) + count(flat[0], true), 0, "a level pipe has none");
    // Hidden with its subcategory.
    run(&mut s, "graphics", json!({"view": level, "hide": ["pipeslope"]}));
    let d = crate::render::draw(&s.model, level, view);
    assert!(d.subs.iter().all(|x| *x != Some("pipeslope")));
}
