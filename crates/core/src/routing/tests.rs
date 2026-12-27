//! Routing driven through commands: segments and systems from the building codes, sizes, routing preferences, the ports
//! index.

use serde_json::{Value, json};

use super::Carrier;
use crate::codes::Discipline;
use crate::engine::Session;
use crate::model::Element;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should be refused"));
    assert!(s.model == before, "a refused {id} changes nothing");
    e
}

fn ids(r: &Value) -> Vec<u64> {
    r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

/// A session with a PE pipe type whose preference takes sizes from the PE SDR 11 segment.
fn pe() -> Session {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "pipe", "name": "PE Irrigation", "routing": {"segments": [{"segment": "PE 100 SDR 11"}]}}));
    s
}

#[test]
fn every_carrier_has_segments_and_systems_from_the_codes() {
    let s = Session::new();
    for c in Carrier::ALL {
        assert!(!s.model.segments(c).is_empty(), "{c:?} has segments");
        assert!(!s.model.systems(c).is_empty(), "{c:?} has systems");
        for (name, seg) in s.model.segments(c).iter() {
            seg.check(name, c).unwrap_or_else(|e| panic!("{e}"));
        }
    }
    let pipes = s.model.segments(Carrier::Pipe);
    let pe = &pipes["PE 100 SDR 11"];
    let dn32 = pe.size(32.0).expect("PE comes in 32");
    assert_eq!((dn32.outer, dn32.inner), (32.0, 26.2), "ISO 4427 SDR 11: 32 × 2.9");
    assert!(pe.flexible.is_some(), "PE bends without fittings");
    assert!(s.model.systems(Carrier::Pipe).contains_key("Irrigation"));
}

#[test]
fn cold_water_s_segment_and_the_sewer_pipes_are_the_library_s_under_every_code() {
    // A catalogue: the library's segments stand under any plumbing code, so the one Cold Water names is always there.
    for set in ["nbr", "generic", "hec-22"] {
        let mut s = Session::new();
        run(&mut s, "building_code", json!({"discipline": "plumbing", "set": set}));
        let pipes = s.model.segments(Carrier::Pipe);
        let cold = crate::codes::library_rules::<crate::water::WaterRules>();
        assert!(pipes.contains_key(&cold.segment), "{set}: Cold Water's {}", cold.segment);
        assert!(pipes.contains_key("PE 100 SDR 11"), "{set}");
        let sewer = pipes.get("PVC-U SN4 sewer (EN 1401-1)").map(|p| p.dns()).unwrap_or_default();
        assert_eq!(sewer, [110.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0], "{set}");
        let r = s.model.resolve_code(Discipline::Plumbing, "pipe_segments");
        assert!(r.sources.contains_key("PVC-U SN4 sewer (EN 1401-1)"), "{set}: it says where it is from");
    }
}

#[test]
fn a_project_adds_a_segment_through_building_code() {
    let mut s = Session::new();
    let pex = json!({"material": "PEX", "class": "PN 10", "flexible": 8, "sizes": [{"dn": 16, "inner": 12, "outer": 16}, {"dn": 20, "inner": 16, "outer": 20}]});
    run(&mut s, "building_code", json!({"discipline": "plumbing", "rules": {"pipe_segments": {"PEX": pex}}}));
    assert!(s.model.segments(Carrier::Pipe).contains_key("PEX"));
    assert!(s.model.segments(Carrier::Pipe).contains_key("PE 100 SDR 11"), "the rest stay");
    // And takes one away.
    run(&mut s, "building_code", json!({"discipline": "plumbing", "rules": {"pipe_segments": {"PE 100 SDR 17": null}}}));
    assert!(!s.model.segments(Carrier::Pipe).contains_key("PE 100 SDR 17"));
}

#[test]
fn a_segment_lists_its_sizes_and_refuses_inner_over_outer() {
    let mut s = Session::new();
    let bad = json!({"material": "PVC", "sizes": [{"dn": 20, "inner": 21, "outer": 20}]});
    let e = fails(&mut s, "building_code", json!({"discipline": "plumbing", "rules": {"pipe_segments": {"Bad": bad}}}));
    assert!(e.contains("inside diameter"), "{e}");
    let down = json!({"material": "PVC", "sizes": [{"dn": 25, "inner": 21, "outer": 25}, {"dn": 20, "inner": 16, "outer": 20}]});
    let e = fails(&mut s, "building_code", json!({"discipline": "plumbing", "rules": {"pipe_segments": {"Bad": down}}}));
    assert!(e.contains("go up"), "{e}");
    let rect = json!({"material": "PVC", "widths": [100], "depths": [50]});
    let e = fails(&mut s, "building_code", json!({"discipline": "plumbing", "rules": {"pipe_segments": {"Bad": rect}}}));
    assert!(e.contains("round"), "{e}");
    let system = json!({"classification": "supply_air"});
    let e = fails(&mut s, "building_code", json!({"discipline": "plumbing", "rules": {"pipe_systems": {"Bad": system}}}));
    assert!(e.contains("classified"), "{e}");
}

#[test]
fn starter_segments_cite_a_source_for_every_row() {
    let s = Session::new();
    for c in Carrier::ALL {
        let r = s.model.resolve_code(c.discipline(), c.segments_key());
        for name in s.model.segments(c).keys() {
            assert!(r.sources.get(name).is_some_and(|src| !src.is_empty()), "{c:?} segment `{name}` says where it is from");
        }
    }
}

#[test]
fn a_pipe_without_a_routing_preference_is_its_types_size_as_before() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "pipe", "name": "Old", "width": 50, "round": true, "routing": null}));
    let id = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "Old"})))[0];
    let e = s.model.elements.get(id).unwrap();
    assert_eq!(s.model.run_geom(e).unwrap().width, 50.0);
    let err = fails(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "Old", "size": 32}));
    assert!(err.contains("no routing preference"), "{err}");
    // A new type takes the standard fittings; of one size, it takes no other.
    run(&mut s, "type", json!({"category": "pipe", "name": "New", "width": 50, "round": true}));
    let elbows = &s.model.types.runs["pipe"]["New"].routing.as_ref().unwrap().elbow;
    assert!(!elbows.is_empty(), "it bends with a standard elbow");
    let err = fails(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "New", "size": 32}));
    assert!(err.contains("from no segment"), "{err}");
}

#[test]
fn a_pipe_takes_a_size_its_segment_lists() {
    let mut s = pe();
    let id = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "PE Irrigation", "size": 32})))[0];
    let e = s.model.elements.get(id).unwrap();
    let sec = s.model.run_section(e.run().unwrap(), s.model.run_type(e).unwrap());
    assert_eq!((sec.width, sec.inner, sec.dn), (32.0, Some(26.2), Some(32.0)));
    assert_eq!(s.model.run_geom(e).unwrap().width, 32.0);
    // Modify takes another, and null gives it back the type's.
    run(&mut s, "modify", json!({"id": id, "size": 63}));
    assert_eq!(s.model.run_geom(s.model.elements.get(id).unwrap()).unwrap().width, 63.0);
    run(&mut s, "modify", json!({"id": id, "size": null}));
    assert!(s.model.elements.get(id).unwrap().run().unwrap().size.is_none());
}

#[test]
fn a_size_the_segment_does_not_list_is_refused_naming_those_it_does() {
    let mut s = pe();
    let e = fails(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "PE Irrigation", "size": 33}));
    assert!(e.contains("DN 33") && e.contains("PE 100 SDR 11 (20, 25, 32"), "{e}");
    let id = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "PE Irrigation", "size": 25})))[0];
    let e = fails(&mut s, "modify", json!({"id": id, "size": 27}));
    assert!(e.contains("DN 27"), "{e}");
}

#[test]
fn a_type_with_a_preference_takes_sizes_from_its_segments() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "pipe", "name": "Mixed", "routing": {"segments": [{"segment": "Copper R250", "max": 54}, {"segment": "Steel EN 10255 M", "min": 65}]}}),
    );
    let t = &s.model.types.runs["pipe"]["Mixed"];
    assert_eq!(t.width, 15.0, "a new routed type is its first segment's smallest");
    run(&mut s, "pipe", json!({"points": [[0, 0], [1000, 0]], "type": "Mixed", "size": 22}));
    run(&mut s, "pipe", json!({"points": [[0, 0], [1000, 0]], "type": "Mixed", "size": 80}));
    let e = fails(&mut s, "pipe", json!({"points": [[0, 0], [1000, 0]], "type": "Mixed", "size": 50}));
    assert!(e.contains("DN 50"), "steel's 50 is out of its range: {e}");
    // A duct type takes a rectangular size.
    run(
        &mut s,
        "type",
        json!({"category": "duct", "name": "Rect", "routing": {"segments": [{"segment": "Galvanised Steel Rectangular"}]}}),
    );
    let id = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [3000, 0]], "type": "Rect", "size": {"width": 400, "depth": 200}})))[0];
    let g = s.model.run_geom(s.model.elements.get(id).unwrap()).unwrap();
    assert_eq!((g.width, g.depth, g.round), (400.0, 200.0, false));
    let e = fails(&mut s, "duct", json!({"points": [[0, 0], [3000, 0]], "type": "Rect", "size": {"width": 410, "depth": 200}}));
    assert!(e.contains("410 × 200"), "{e}");
}

#[test]
fn overlapping_segment_ranges_are_refused() {
    let mut s = Session::new();
    let e = fails(
        &mut s,
        "type",
        json!({"category": "pipe", "name": "X", "routing": {"segments": [{"segment": "Copper R250"}, {"segment": "Steel EN 10255 M"}]}}),
    );
    assert!(e.contains("overlap"), "{e}");
    let e = fails(&mut s, "type", json!({"category": "beam", "name": "X", "width": 100, "depth": 200, "routing": {"segments": []}}));
    assert!(e.contains("no routing preference"), "{e}");
}

#[test]
fn a_preference_naming_a_segment_the_codes_lack_is_refused() {
    let mut s = Session::new();
    let e = fails(&mut s, "type", json!({"category": "pipe", "name": "X", "routing": {"segments": [{"segment": "Unobtainium"}]}}));
    assert!(e.contains("Unobtainium") && e.contains("PE 100 SDR 11"), "{e}");
    // A tray type can't take a pipe segment.
    let e = fails(&mut s, "type", json!({"category": "cabletray", "name": "X", "routing": {"segments": [{"segment": "PE 100 SDR 11"}]}}));
    assert!(e.contains("Ladder Tray"), "{e}");
}

#[test]
fn a_segment_a_type_uses_is_not_taken_away() {
    let mut s = pe();
    let e = fails(&mut s, "building_code", json!({"discipline": "plumbing", "rules": {"pipe_segments": {"PE 100 SDR 11": null}}}));
    assert!(e.contains("PE Irrigation") && e.contains("PE 100 SDR 11"), "{e}");
    // A size a run has is kept too: a change that drops it is refused.
    run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "PE Irrigation", "size": 160}));
    let mut fewer = serde_json::to_value(&s.model.segments(Carrier::Pipe)["PE 100 SDR 11"]).unwrap();
    fewer["sizes"].as_array_mut().unwrap().retain(|z| z["dn"] != json!(160.0));
    let e = fails(&mut s, "building_code", json!({"discipline": "plumbing", "rules": {"pipe_segments": {"PE 100 SDR 11": fewer}}}));
    assert!(e.contains("DN 160"), "{e}");
}

#[test]
fn a_routed_type_refuses_a_change_that_strands_its_runs_sizes() {
    let mut s = pe();
    run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "PE Irrigation", "size": 20}));
    let e = fails(
        &mut s,
        "type",
        json!({"category": "pipe", "name": "PE Irrigation", "routing": {"segments": [{"segment": "PE 100 SDR 17"}]}}),
    );
    assert!(e.contains("DN 20"), "SDR 17 starts at 32: {e}");
}

#[test]
fn a_sized_pipe_round_trips_through_a_file() {
    let mut s = pe();
    let id = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "PE Irrigation", "size": 50})))[0];
    let text = serde_json::to_string(&s.model).unwrap();
    let (back, _) = crate::model::Model::read(&text).unwrap();
    let Some(Element::Pipe(r)) = back.elements.get(id) else { panic!("a pipe") };
    assert_eq!(r.size, Some(super::Size::Round { dn: 50.0 }));
    assert!(back.types.runs["pipe"]["PE Irrigation"].routing.is_some());
}

/// A session with a pipe of `n` segments, a long zig-zag, and its ports found; of a type that takes no fittings, so its ports
/// are its pipes' ends alone.
fn zigzag(n: usize) -> Session {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "pipe", "name": "Bare", "width": 50, "round": true, "routing": null}));
    let points: Vec<[f64; 2]> = (0..=n).map(|i| [i as f64 * 1000.0, if i % 2 == 0 { 0.0 } else { 500.0 }]).collect();
    run(&mut s, "pipe", json!({"points": points, "type": "Bare"}));
    s.model.ports();
    s
}

#[test]
fn the_ports_index_brought_up_to_date_is_the_one_made_of_every_element() {
    // `Model::ports` holds the two equal after every command under test; this is one explicit case of each kind of edit.
    let mut s = zigzag(10);
    let pipes: Vec<u64> = s.model.elements.iter().filter(|(_, e)| e.category() == "pipe").map(|(id, _)| *id).collect();
    run(&mut s, "move", json!({"ids": [pipes[3]], "by": [0, 300]}));
    let made = super::ports::Ports::new(&s.model);
    assert!(s.model.ports().same(&made));
    run(&mut s, "delete", json!({"ids": [pipes[5]]}));
    assert!(s.model.ports().same(&super::ports::Ports::new(&s.model)));
    run(&mut s, "pipe", json!({"points": [[0, 0], [0, 4000]], "type": "Bare"}));
    assert!(s.model.ports().same(&super::ports::Ports::new(&s.model)));
    assert_eq!(s.model.ports().len(), 2 * 10, "ten pipes again, two ends each");
}

#[test]
fn moving_one_pipe_dirties_only_its_two_joints() {
    let mut s = zigzag(20);
    let pipes: Vec<u64> = s.model.elements.iter().filter(|(_, e)| e.category() == "pipe").map(|(id, _)| *id).collect();
    let before = s.model.clone();
    // Its start moves off the joint with the pipe before it; its end stays on the next one's.
    let r = s.model.elements.get(pipes[4]).unwrap().run().unwrap().clone();
    run(&mut s, "modify", json!({"id": pipes[4], "start": [r.start.0, r.start.1 + 200.0]}));
    let joints = super::ports::dirty(&before, &s.model).expect("an edit of one element says what it touched");
    // The old joint (now only the pipe before's end), the new open start, and the end it kept.
    assert_eq!(joints.len(), 3, "{joints:?}");
    let sizes: Vec<usize> = joints.iter().map(|j| j.ports.len()).collect();
    assert_eq!(sizes.iter().sum::<usize>(), 4, "the pipe before's end, its own two, the next one's start: {sizes:?}");
}

#[test]
fn dirty_joints_cost_the_same_however_big_the_building() {
    // The cost is counted, not timed: how many elements' ports an edit brings up to date, and whether it ever makes them all
    // again. Timing would hold too in a release build, but a test build also checks every index against its twin.
    let mut work = Vec::new();
    for n in [100, 2_000] {
        let mut s = zigzag(n);
        let pipe = s.model.elements.iter().find(|(_, e)| e.category() == "pipe").map(|(id, _)| *id).unwrap();
        let before = s.model.clone();
        super::ports::WORK.with(|w| w.set((0, 0)));
        run(&mut s, "move", json!({"ids": [pipe], "by": [0, 100]}));
        let joints = super::ports::dirty(&before, &s.model).unwrap();
        let (made, updated) = super::ports::WORK.with(|w| w.get());
        assert_eq!(made, 0, "{n} pipes: the ports were brought up to date, never made again");
        assert!(updated <= 2, "{n} pipes: the moved pipe's ports, and no more than one other's: {updated}");
        assert!(joints.len() <= 6, "{n} pipes: {} joints", joints.len());
        work.push((updated, joints.len()));
    }
    assert_eq!(work[0], work[1], "the same work at 100 pipes and at 2,000");
}

#[test]
fn a_change_of_types_or_codes_says_everything_changed() {
    let mut s = zigzag(3);
    let before = s.model.clone();
    run(&mut s, "type", json!({"category": "pipe", "name": "Other", "width": 40, "round": true}));
    assert!(super::ports::dirty(&before, &s.model).is_none());
    assert_eq!(super::ports::all_joints(&s.model).len(), 4, "three pipes in a line: two open ends and two joints");
}

/// A duct elbow of `reach` mm from its middle to each end: rectangular, 400 by 200.
fn elbow(reach: f64) -> Value {
    json!({
        "name": "Rect Elbow", "category": "ductfitting", "kind": "bend", "types": {"A": {}},
        "connectors": [
            {"kind": "duct", "shape": "rect", "width": 400, "depth": 200, "at": [-reach, 0, 0], "direction": [-1, 0, 0]},
            {"kind": "duct", "shape": "rect", "width": 400, "depth": 200, "at": [0, reach, 0], "direction": [0, 1, 0]}
        ]
    })
}

#[test]
fn a_fittings_connectors_are_ports_and_a_family_edit_brings_them_up_to_date() {
    let mut s = Session::new();
    run(&mut s, "family", elbow(300.0));
    let id = run(&mut s, "component", json!({"family": "Rect Elbow", "at": [1000, 0], "offset": 2700}))["id"].as_u64().unwrap();
    let ports = s.model.ports();
    let mine = ports.of(id);
    assert_eq!(mine.len(), 2, "{mine:?}");
    assert!(mine.iter().all(|p| p.carrier == Carrier::Duct));
    assert_eq!(mine[0].end, super::ports::End::Connector(0));
    let at = mine[0].at;
    assert!((at[0] - 700.0).abs() < 1e-6 && at[1].abs() < 1e-6 && (at[2] - 2700.0).abs() < 1e-6, "{at:?}");
    // The way out of the fitting, as a run's end's is the way out of the run.
    assert!((mine[0].dir[0] + 1.0).abs() < 1e-9, "{:?}", mine[0].dir);
    // A duct drawn to it meets it there: one joint of two ports.
    run(&mut s, "duct", json!({"points": [[-2000, 0], [700, 0]], "offset": 2700}));
    let joint = s.model.ports().near([700.0, 0.0, 2700.0]);
    assert_eq!(joint.len(), 2, "{joint:?}");
    // The family's ends moved out: its component's ports move with them (the index is held to its twin after each command).
    let bigger = elbow(500.0);
    run(&mut s, "family", bigger);
    let mine = s.model.ports().of(id).to_vec();
    assert!((mine[0].at[0] - 500.0).abs() < 1e-6, "{mine:?}");
    assert_eq!(s.model.ports().near([700.0, 0.0, 2700.0]).len(), 1, "the duct's end alone now");
    // A component with no routed connectors has no ports.
    let wc = run(&mut s, "component", json!({"family": "Outlet", "at": [0, 0]}))["id"].as_u64().unwrap();
    assert!(s.model.ports().of(wc).is_empty());
}
