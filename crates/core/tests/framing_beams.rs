//! Framing systems that lay beams of one of the project's beam types: what they lay, when they lay it again, and what goes
//! with them. Through the commands every front end uses.

#![allow(clippy::unwrap_used, clippy::panic)]

use bimcraft_core::engine::Session;
use bimcraft_core::framing::beams;
use bimcraft_core::model::{Element, Id, Model, Run};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let (before, was) = (s.model.to_json().unwrap(), p.to_string());
    let e = s.execute(id, &p).err().unwrap_or_else(|| panic!("{id} {was} went through"));
    assert_eq!(s.model.to_json().unwrap(), before, "{id} {was} left something behind");
    e
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap()
}

/// A project with a beam type, `Joist` (40 × 300), and a Framing System type that lays it every metre.
fn project() -> Session {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "beam", "name": "Joist", "width": 40, "depth": 300}));
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Joists", "beam_type": "Joist", "spacing": 1000}));
    s
}

/// A system of `Joists` over 6 m by 4 m of Level 2.
fn system(s: &mut Session) -> Id {
    id(&run(s, "framing_system", json!({"type": "Joists", "level": "Level 2", "outline": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]]})))
}

/// The beams of a system, in the order it holds them.
fn laid(s: &Session, system: Id) -> Vec<(Id, Run)> {
    let Some(Element::FramingSystem(sys)) = s.model.elements.get(system) else { panic!("{system} is no system") };
    let beam = |id: Id| match s.model.elements.get(id) {
        Some(Element::Beam(r)) => (id, r.clone()),
        other => panic!("{other:?}"),
    };
    assert_eq!(beams::beams(&s.model, sys).len(), sys.members.len(), "nothing but beams");
    beams::beams(&s.model, sys).into_iter().map(beam).collect()
}

fn ids(s: &Session, system: Id) -> Vec<Id> {
    laid(s, system).into_iter().map(|(id, _)| id).collect()
}

/// How far north each beam of a system running east stands, to a tenth of a millimetre.
fn rows(s: &Session, system: Id) -> Vec<f64> {
    laid(s, system)
        .iter()
        .map(|(_, r)| {
            assert!((r.start.1 - r.end.1).abs() < 0.01, "{r:?} runs askew");
            (r.start.1 * 10.0).round() / 10.0
        })
        .collect()
}

fn count(m: &Model) -> usize {
    m.elements.values().filter(|e| matches!(e, Element::Beam(_))).count()
}

#[test]
fn a_system_lays_beams_of_its_types_beam_type() {
    let mut s = project();
    let made = run(
        &mut s,
        "framing_system",
        json!({"type": "Joists", "level": "Level 2", "offset": -50, "outline": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]]}),
    );
    assert_eq!(made["generated"]["created"], 3, "{made}");
    let sys = id(&made);
    // The interior axes are one metre apart, measured from the contour.
    assert_eq!(rows(&s, sys), [1000.0, 2000.0, 3000.0]);
    let level = s.model.guid(s.model.levels()[1].0);
    for (beam, r) in laid(&s, sys) {
        assert_eq!((r.start.0, r.end.0), (0.0, 6000.0));
        assert_eq!((r.type_name.as_str(), r.level, r.offset), ("Joist", level, -50.0));
        assert_eq!(beams::system_of(&s.model, beam), Some(sys));
    }
    // They are beams like any other: listed, counted and taken off as beams, and each says what laid it.
    let listed = run(&mut s, "elements", json!({"category": "beam"}));
    let list = listed["elements"].as_array().unwrap();
    assert_eq!(list.len(), 3, "{listed}");
    assert!(list.iter().all(|e| e["type"] == "Joist" && e["framing_system"] == json!(sys)), "{listed}");
    let said = run(&mut s, "elements", json!({"category": "framingsystem"}))["elements"][0].clone();
    let lays = json!({"beam_type": "Joist", "start": null, "spacing": 1000.0, "spacing_rule":"fixed", "end": null, "layout": "start", "direction": "x"});
    assert_eq!(said["beams"], lays, "{said}");
}

#[test]
fn a_system_lays_steel_concrete_or_timber_alike() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "beam", "name": "C30", "width": 300, "depth": 600, "material": "Concrete"}));
    run(&mut s, "type", json!({"category": "beam", "name": "Glulam", "width": 140, "depth": 400, "material": "Pine"}));
    // A steel section comes from the catalogue as it is named.
    for beam_type in ["IPE 200", "C30", "Glulam"] {
        run(&mut s, "type", json!({"category": "framingsystem", "name": beam_type, "beam_type": beam_type, "spacing": 1500}));
        let bay = json!([[0, 0], [6000, 0], [6000, 4500], [0, 4500]]);
        let sys = id(&run(
            &mut s,
            "framing_system",
            json!({"type": beam_type, "level": "Level 2", "outline": bay, "rule": {"start": 0, "end": 0}}),
        ));
        assert_eq!(rows(&s, sys), [1500.0, 3000.0], "{beam_type}");
        assert!(laid(&s, sys).iter().all(|(_, r)| r.type_name == beam_type));
    }
}

#[test]
fn a_project_s_first_system_type_can_lay_its_own_beam_type_at_the_usual_spacing() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Beams", "beam_type": "Beam 200 x 500"}));
    let made = run(&mut s, "framing_system", json!({"type": "Beams", "outline": [[0, 0], [3000, 0], [3000, 3000], [0, 3000]]}));
    // 200 wide, every 1200 mm, on the lowest level where none is given.
    assert_eq!(rows(&s, id(&made)), [1200.0, 2400.0]);
    assert_eq!(made["level"], json!(s.model.guid(s.model.levels()[0].0)), "{made}");
}

#[test]
fn spacing_is_measured_from_the_start_the_end_or_the_middle() {
    let mut s = project();
    let sys = system(&mut s);
    run(&mut s, "framing_system", json!({"id": sys, "rule": {"start": 200}}));
    let was = ids(&s, sys);
    for (layout, want) in
        [("end", vec![1000.0, 2000.0, 3000.0]), ("centre", vec![600.0, 1600.0, 2600.0, 3600.0]), ("start", vec![1200.0, 2200.0, 3200.0])]
    {
        run(&mut s, "type", json!({"category": "framingsystem", "name": "Joists", "layout": layout}));
        assert_eq!(rows(&s, sys), want, "{layout}");
    }
    assert_eq!(ids(&s, sys), was);
}

#[test]
fn maximum_spacing_divides_the_clear_span_equally_without_edge_beams() {
    let mut s = project();
    let sys = system(&mut s);
    let change = |rule: &str| json!({"category":"framingsystem","name":"Joists","spacing":1500,"spacing_rule":rule});
    run(&mut s, "type", change("fixed"));
    assert_eq!(rows(&s, sys), [1500.0, 3000.0]);
    run(&mut s, "type", change("maximum"));
    assert_eq!(rows(&s, sys), [1333.3, 2666.7]);
    let info = run(&mut s, "elements", json!({"category":"framingsystem"}));
    let effective = &info["elements"][0]["beams"];
    assert_eq!(effective["spacing_rule"], "maximum");
    assert!((effective["actual_spacing"].as_f64().unwrap() - 4000.0 / 3.0).abs() < 1e-6);
    for layout in ["start", "centre", "end"] {
        run(&mut s, "framing_system", json!({"id": sys, "rule":{"start":200,"end":500,"layout":layout}}));
        assert_eq!(rows(&s, sys), [1300.0, 2400.0]);
    }
    run(&mut s, "framing_system", json!({"id":sys,"rule":{"spacing_rule":"fixed"}}));
    assert_eq!(rows(&s, sys), [1500.0, 3000.0]);
    run(&mut s, "framing_system", json!({"id":sys,"rule":{"spacing_rule":null,"spacing":1000}}));
    assert_eq!(rows(&s, sys), [1000.0, 2000.0, 3000.0]);
    assert!(fails(&mut s, "type", change("other")).contains("spacing_rule"));
}

#[test]
fn start_and_end_limit_the_series_without_adding_edge_beams() {
    let mut s = project();
    let sys = system(&mut s);
    // Neither limit receives a beam, even when the spacing divides the span exactly.
    for (given, want) in [
        (json!({"start": 500, "end": 300}), vec![1500.0, 2500.0, 3500.0]),
        (json!({"start": 0, "end": 0}), vec![1000.0, 2000.0, 3000.0]),
        (json!({"end": 500, "layout": "end"}), vec![500.0, 1500.0, 2500.0]),
        (json!({"start": 3000, "end": 3000}), vec![]),
        (json!({"start": null, "end": null, "layout": "start"}), vec![1000.0, 2000.0, 3000.0]),
    ] {
        let mut p = given.clone();
        (p["category"], p["name"]) = (json!("framingsystem"), json!("Joists"));
        run(&mut s, "type", p);
        assert_eq!(rows(&s, sys), want, "{given}");
        assert!(laid(&s, sys).iter().all(|(_, r)| (r.start.0, r.end.0) == (0.0, 6000.0)), "{given}");
    }
    // One system's own, over its type's; and one that leaves no room says so.
    run(&mut s, "framing_system", json!({"id": sys, "rule": {"start": 800}}));
    assert_eq!(rows(&s, sys), [1800.0, 2800.0, 3800.0]);
    let made = run(&mut s, "framing_system", json!({"id": sys, "rule": {"start": 9000}}));
    assert!(laid(&s, sys).is_empty() && made["generated"]["warnings"][0].as_str().unwrap().contains("no room"), "{made}");
}

#[test]
fn a_type_changed_lays_every_system_of_it_again_and_keeps_its_beams() {
    let mut s = project();
    let sys = system(&mut s);
    let other =
        id(&run(&mut s, "framing_system", json!({"type": "Joists", "outline": [[9000, 0], [12000, 0], [12000, 2000], [9000, 2000]]})));
    let was = ids(&s, sys);
    let tag = run(&mut s, "tag", json!({"ids": [was[0]]}))["ids"][0].as_u64().unwrap();

    run(&mut s, "type", json!({"category": "framingsystem", "name": "Joists", "spacing": 2000}));
    assert_eq!(rows(&s, sys), [2000.0]);
    assert!(rows(&s, other).is_empty());
    // The beam still in its place stays, and so do the others there is a place for, with their tags.
    let now = ids(&s, sys);
    assert_eq!(now, [was[1]]);
    assert!(s.model.elements.get(was[0]).is_none() && s.model.elements.get(tag).is_none(), "a tag goes with its beam");

    run(&mut s, "undo", json!({}));
    assert_eq!((ids(&s, sys), rows(&s, sys)), (was, vec![1000.0, 2000.0, 3000.0]));

    // Changing the section keeps the axes fixed.
    run(&mut s, "type", json!({"category": "beam", "name": "Wide", "width": 80, "depth": 200}));
    let was = ids(&s, sys);
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Joists", "beam_type": "Wide"}));
    assert_eq!(rows(&s, sys), [1000.0, 2000.0, 3000.0]);
    assert!(laid(&s, sys).iter().all(|(_, r)| r.type_name == "Wide"));
    assert_eq!(ids(&s, sys), was);
}

#[test]
fn a_beam_type_made_wider_or_renamed_is_followed() {
    let mut s = project();
    let sys = system(&mut s);
    let was = ids(&s, sys);
    run(&mut s, "type", json!({"category": "beam", "name": "Joist", "width": 100}));
    assert_eq!(rows(&s, sys), [1000.0, 2000.0, 3000.0]);
    run(&mut s, "rename_type", json!({"category": "beam", "type": "Joist", "name": "LVL"}));
    assert!(laid(&s, sys).iter().all(|(_, r)| r.type_name == "LVL"));
    assert_eq!(s.model.types.framing_system["Joists"].beam_type.as_deref(), Some("LVL"));
    assert_eq!(ids(&s, sys), was);
    let e = fails(&mut s, "delete_type", json!({"category": "beam", "type": "LVL"}));
    assert!(e.contains("used"), "{e}");
}

#[test]
fn a_system_s_own_settings_go_over_its_types() {
    let mut s = project();
    let (sys, other) = (system(&mut s), system(&mut s));
    run(&mut s, "type", json!({"category": "beam", "name": "Wide", "width": 80, "depth": 200}));
    run(
        &mut s,
        "framing_system",
        json!({"id": sys, "rule": {"beam_type": "Wide", "start": 500, "spacing": 2000, "end": 500, "direction": "y"}}),
    );
    let own = laid(&s, sys);
    assert_eq!(own.iter().map(|(_, r)| r.start.0).collect::<Vec<_>>(), [2500.0, 4500.0]);
    assert!(own.iter().all(|(_, r)| r.type_name == "Wide" && r.start.0 == r.end.0 && (r.start.1, r.end.1) == (0.0, 4000.0)));
    assert_eq!(rows(&s, other).len(), 3, "the other system is as its type says");
    // The type's spacing no longer says anything for it, and its own cleared does again.
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Joists", "spacing": 500}));
    assert_eq!(laid(&s, sys).len(), 2);
    assert_eq!(rows(&s, other).len(), 7);
    run(&mut s, "framing_system", json!({"id": sys, "rule": {}}));
    assert_eq!(rows(&s, sys), rows(&s, other));
}

#[test]
fn beams_run_at_any_angle_and_stop_at_the_contour_and_the_holes_drawn_in_it() {
    let mut s = project();
    let sys = id(&run(
        &mut s,
        "framing_system",
        json!({"type": "Joists", "outline": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]],
               "holes": [[[2000, 500], [3000, 500], [3000, 1500], [2000, 1500]]]}),
    ));
    // The one across the hole is in two pieces.
    assert_eq!(rows(&s, sys), [1000.0, 1000.0, 2000.0, 3000.0]);
    let ends: Vec<(f64, f64)> = laid(&s, sys).iter().map(|(_, r)| (r.start.0, r.end.0)).collect();
    assert_eq!(ends[0..2], [(0.0, 2000.0), (3000.0, 6000.0)]);

    run(&mut s, "framing_system", json!({"id": sys, "rule": {"direction": "45"}}));
    let askew = laid(&s, sys);
    assert!(askew.len() > 6, "{}", askew.len());
    for (_, r) in &askew {
        let v = r.end - r.start;
        assert!((v.0 - v.1).abs() < 0.01, "{r:?}");
        assert!([r.start, r.end].iter().all(|p| (-0.01..6000.01).contains(&p.0) && (-0.01..4000.01).contains(&p.1)), "{r:?}");
    }
}

#[test]
fn its_beams_lie_at_its_level_and_offset_or_under_its_floor() {
    let mut s = project();
    let sys = system(&mut s);
    let was = ids(&s, sys);
    run(&mut s, "framing_system", json!({"id": sys, "level": "Level 1", "offset": 2700}));
    let first = s.model.guid(s.model.levels()[0].0);
    assert!(laid(&s, sys).iter().all(|(_, r)| (r.level, r.offset) == (first, 2700.0)));
    run(&mut s, "modify", json!({"id": sys, "level": "Level 2", "offset": 0}));
    let second = s.model.guid(s.model.levels()[1].0);
    assert!(laid(&s, sys).iter().all(|(_, r)| (r.level, r.offset) == (second, 0.0)));
    assert_eq!(ids(&s, sys), was);

    // On a floor they lie across it, under it, and follow it.
    let layers = json!([{"function": "structure", "material": "Concrete", "thickness": 180}]);
    run(&mut s, "type", json!({"category": "floor", "name": "Slab", "layers": layers}));
    let floor = run(&mut s, "floor", json!({"level": "Level 2", "type": "Slab", "boundary": [[0, 0], [5000, 0], [5000, 3000], [0, 3000]]}))
        ["id"]
        .clone();
    let under = id(&run(&mut s, "framing_system", json!({"host": floor, "type": "Joists"})));
    assert_eq!(rows(&s, under), [1000.0, 2000.0]);
    assert!(laid(&s, under).iter().all(|(_, r)| (r.level, r.offset, r.end.0) == (second, -180.0, 5000.0)));
    let was = ids(&s, under);
    run(&mut s, "move", json!({"ids": [floor], "by": [1000, 0]}));
    assert!(laid(&s, under).iter().all(|(_, r)| (r.start.0, r.end.0) == (1000.0, 6000.0)));
    assert_eq!(ids(&s, under), was);
    run(&mut s, "delete", json!({"ids": [floor]}));
    assert!(was.iter().chain([&under]).all(|id| s.model.elements.get(*id).is_none()), "the system and its beams go with the floor");
}

#[test]
fn a_floors_openings_cut_none_of_the_beams_under_it() {
    let mut s = project();
    let (slab, well) =
        (json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]), json!([[[2000, 500], [4000, 500], [4000, 2500], [2000, 2500]]]));
    let floor = run(&mut s, "floor", json!({"level": "Level 2", "boundary": slab, "openings": well}))["id"].clone();
    let sys = id(&run(&mut s, "framing_system", json!({"host": floor, "type": "Joists"})));
    let whole = |s: &Session| laid(s, sys).iter().filter(|(_, r)| (r.start.0, r.end.0) == (0.0, 6000.0)).count();
    assert_eq!((rows(&s, sys).len(), whole(&s)), (3, 3));
    // The opening is made by hand: one beam out, one cut short, and the floor lifted takes them as they are.
    let was = ids(&s, sys);
    run(&mut s, "delete", json!({"ids": [was[1]]}));
    run(&mut s, "modify", json!({"id": was[0], "end": [2000, 1000]}));
    let top = laid(&s, sys)[0].1.offset;
    run(&mut s, "modify", json!({"id": floor, "offset": 100}));
    assert_eq!((rows(&s, sys), whole(&s)), (vec![1000.0, 3000.0], 1));
    assert!(laid(&s, sys).iter().all(|(_, r)| r.offset == top + 100.0));
}

#[test]
fn a_rectangle_in_the_system_splits_two_beams_into_four_without_cutting_the_floor() {
    let mut s = project();
    let floor = id(&run(
        &mut s,
        "floor",
        json!({"level": "Level 2", "boundary": [[0,0],[7200,0],[7200,4500],[5400,4500],[5400,6000],[0,6000]],
               "openings": [[[800,800],[1500,800],[1500,1500],[800,1500]]]}),
    ));
    let slab = s.model.elements.get(floor).unwrap().clone();
    let sys = id(&run(&mut s, "framing_system", json!({"host":floor,"type":"Joists","rule":{"direction":"y","spacing":1200}})));
    let old = ids(&s, sys);
    assert_eq!(old.len(), 5);
    run(&mut s, "delete", json!({"ids":[old[3]]}));
    run(&mut s, "move", json!({"ids":[old[0]],"by":[150,0]}));
    let before = laid(&s, sys);
    let mut sketch = run(&mut s, "edit_boundary", json!({"id":sys}))["sketch"].as_array().unwrap().clone();
    assert_eq!(sketch.len(), 6, "the actual outline, without the floor's own opening");
    let hole = [[1800, 2000], [4200, 2000], [4200, 3500], [1800, 3500]];
    sketch.extend((0..4).map(|i| json!([hole[i], hole[(i + 1) % 4]])));
    run(&mut s, "edit_boundary", json!({"id":sys,"sketch":sketch}));
    let cut = laid(&s, sys);
    assert_eq!(cut.len(), 6, "two intact beams and four pieces");
    assert_eq!((&cut[0], &cut[5]), (&before[0], &before[3]), "unaffected beams stay as edited");
    assert_eq!(cut[0].1.start.0, 1350.0);
    assert_eq!(cut[5].1.end.1, 4500.0);
    let pieces = &cut[1..5];
    assert_eq!(pieces.iter().map(|(beam, _)| *beam).collect::<std::collections::BTreeSet<_>>().len(), 4);
    for ((beam, r), (x, y0, y1)) in pieces.iter().zip([(2400, 0, 2000), (2400, 3500, 6000), (3600, 0, 2000), (3600, 3500, 6000)]) {
        assert_eq!((r.start.0, r.start.1, r.end.0, r.end.1), (f64::from(x), f64::from(y0), f64::from(x), f64::from(y1)));
        assert_eq!(beams::system_of(&s.model, *beam), Some(sys));
    }
    assert_eq!(s.model.elements.get(floor), Some(&slab));
    run(&mut s, "delete", json!({"ids":[pieces[0].0]}));
    assert_eq!(laid(&s, sys)[1..], cut[2..]);
    run(&mut s, "framing_system", json!({"id":sys,"rule":{"direction":"y","spacing":1000}}));
    let fresh = laid(&s, sys);
    assert_eq!(fresh.len(), 10, "seven interior axes, three crossing the opening");
    assert!(fresh.iter().all(|(_, r)| !(1800.0..4200.0).contains(&r.start.0) || r.end.1 <= 2000.0 || r.start.1 >= 3500.0));
    assert_eq!(s.model.elements.get(floor), Some(&slab));
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(laid(&s, sys), cut);
    run(&mut s, "undo", json!({}));
    assert_eq!(laid(&s, sys), before);
}

/// Where each beam of a system stands, how far it runs east and its type.
fn state(s: &Session, system: Id) -> Vec<(f64, f64, String)> {
    let to = |x: f64| (x * 10.0).round() / 10.0;
    laid(s, system).into_iter().map(|(_, r)| (to(r.start.1), to(r.start.dist(r.end)), r.type_name)).collect()
}

fn states(of: &[(f64, f64, &str)]) -> Vec<(f64, f64, String)> {
    of.iter().map(|(y, long, name)| (*y, *long, name.to_string())).collect()
}

#[test]
fn what_was_changed_by_hand_stays_until_the_beams_are_laid_otherwise() {
    let mut s = project();
    let sys = id(&run(
        &mut s,
        "framing_system",
        json!({"type": "Joists", "level": "Level 2", "outline": [[0, 0], [6000, 0], [6000, 6000], [0, 6000]]}),
    ));
    let was = ids(&s, sys);
    run(&mut s, "type", json!({"category": "beam", "name": "Double", "width": 80, "depth": 300}));
    run(&mut s, "type", json!({"category": "beam", "name": "Deep", "width": 60, "depth": 400}));
    // One deleted, one cut short, one of another type.
    run(&mut s, "delete", json!({"ids": [was[3]]}));
    run(&mut s, "modify", json!({"id": was[1], "end": [2500, 2000]}));
    run(&mut s, "modify", json!({"id": was[2], "type": "Double"}));
    let by_hand = states(&[(1000.0, 6000.0, "Joist"), (2000.0, 2500.0, "Joist"), (3000.0, 6000.0, "Double"), (5000.0, 6000.0, "Joist")]);
    assert_eq!(state(&s, sys), by_hand);
    // Something else in the model changed, or the system's name.
    run(&mut s, "wall", json!({"points": [[0, -3000], [4000, -3000]]}));
    run(&mut s, "framing_system", json!({"id": sys, "name": "East bay"}));
    assert_eq!(state(&s, sys), by_hand);
    // The system lowered, moved to another level, and moved and turned with them.
    run(&mut s, "framing_system", json!({"id": sys, "offset": -20}));
    assert_eq!(state(&s, sys), by_hand);
    assert!(laid(&s, sys).iter().all(|(_, r)| r.offset == -20.0));
    run(&mut s, "modify", json!({"id": sys, "level": "Level 1"}));
    assert_eq!(state(&s, sys), by_hand);
    let first = s.model.guid(s.model.levels()[0].0);
    assert!(laid(&s, sys).iter().all(|(_, r)| (r.level, r.offset) == (first, -20.0)));
    run(&mut s, "move", json!({"ids": [sys], "by": [1000, 500]}));
    let north: Vec<f64> = state(&s, sys).iter().map(|x| x.0).collect();
    assert_eq!(north, [1500.0, 2500.0, 3500.0, 5500.0]);
    run(&mut s, "undo", json!({}));
    for (command, p) in [
        ("rotate", json!({"ids": [sys], "about": [0, 0], "angle": 30})),
        ("rotate", json!({"ids": [sys], "about": [3000, 2000], "angle": 90})),
        ("mirror", json!({"ids": [sys], "axis": [[0, 0], [1000, 0]]})),
    ] {
        run(&mut s, command, p.clone());
        let mut long: Vec<(f64, String)> = state(&s, sys).into_iter().map(|(_, long, name)| (long, name)).collect();
        long.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
        let want = [(2500.0, "Joist"), (6000.0, "Joist"), (6000.0, "Joist"), (6000.0, "Double")].map(|(x, n)| (x, n.to_string()));
        assert_eq!(long, want, "{command} {p}");
        run(&mut s, "undo", json!({}));
        assert_eq!(state(&s, sys), by_hand);
    }
    // Changing the system section keeps manual edits and the axes of all remaining beams.
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Joists", "beam_type": "Deep"}));
    let deep = [(1000.0, 6000.0, "Deep"), (2000.0, 2500.0, "Deep"), (3000.0, 6000.0, "Double"), (5000.0, 6000.0, "Deep")];
    assert_eq!(state(&s, sys), states(&deep));
    // Another spacing lays them all again, as the system says.
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Joists", "spacing": 2000}));
    assert_eq!(state(&s, sys), states(&[(2000.0, 6000.0, "Deep"), (4000.0, 6000.0, "Deep")]));
}

#[test]
fn a_narrow_bay_can_be_empty_and_a_new_spacing_restores_only_inner_beams() {
    let mut s = project();
    let sys = id(&run(&mut s, "framing_system", json!({"type": "Joists", "outline": [[0, 0], [6000, 0], [6000, 800], [0, 800]]})));
    assert!(rows(&s, sys).is_empty());
    let spacing = |mm: i32| json!({"category": "framingsystem", "name": "Joists", "spacing": mm});
    run(&mut s, "type", spacing(800));
    assert!(rows(&s, sys).is_empty());
    run(&mut s, "type", spacing(400));
    assert_eq!(rows(&s, sys), [400.0]);
    let beam = ids(&s, sys)[0];
    run(&mut s, "delete", json!({"ids": [beam]}));
    run(&mut s, "type", spacing(400));
    assert!(rows(&s, sys).is_empty());
    run(&mut s, "type", spacing(500));
    assert_eq!(rows(&s, sys), [500.0]);
    run(&mut s, "undo", json!({}));
    assert!(rows(&s, sys).is_empty());
    run(&mut s, "framing_system", json!({"id": sys, "rule": {"spacing": 200}}));
    assert_eq!(rows(&s, sys), [200.0, 400.0, 600.0]);
}

#[test]
fn beams_drawn_at_both_limits_are_independent_of_the_system() {
    let mut s = project();
    let edges = [0, 4000].map(|y| {
        let made = run(&mut s, "beam", json!({"type": "Joist", "points": [[0, y], [6000, y]], "level": "Level 2"}));
        let beam = made["ids"][0].as_u64().unwrap();
        (beam, s.model.elements.get(beam).unwrap().clone())
    });
    let sys = system(&mut s);
    assert_eq!(rows(&s, sys), [1000.0, 2000.0, 3000.0]);
    assert_eq!(count(&s.model), 5);
    run(&mut s, "framing_system", json!({"id": sys, "rule": {"spacing": 500}}));
    assert_eq!(rows(&s, sys), [500.0, 1000.0, 1500.0, 2000.0, 2500.0, 3000.0, 3500.0]);
    for (beam, _) in &edges {
        assert_eq!(beams::system_of(&s.model, *beam), None);
    }
    run(&mut s, "delete", json!({"ids": [sys]}));
    assert_eq!(count(&s.model), 2);
    for (beam, original) in edges {
        assert_eq!(s.model.elements.get(beam), Some(&original));
    }
}

#[test]
fn a_wider_section_preserves_manual_edits_and_the_original_grid() {
    let mut s = project();
    // Keep the bays apart: coincident beam ends would join and move together.
    let bay = |x: i32| json!({"type": "Joists", "outline": [[x, 0], [x + 6000, 0], [x + 6000, 4200], [x, 4200]]});
    let edited = id(&run(&mut s, "framing_system", bay(0)));
    let plain = id(&run(&mut s, "framing_system", bay(9000)));
    let original = rows(&s, plain);
    let was = ids(&s, edited);
    run(&mut s, "delete", json!({"ids": [was[2]]}));
    run(&mut s, "move", json!({"ids": [was[3]], "by": [0, 200]}));
    assert_eq!(rows(&s, plain), original);
    let kept = ids(&s, edited);
    run(&mut s, "type", json!({"category": "beam", "name": "Wide", "width": 300, "depth": 400}));
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Joists", "beam_type": "Wide"}));
    assert_eq!(rows(&s, plain), [1000.0, 2000.0, 3000.0, 4000.0]);
    assert_eq!(ids(&s, edited), kept);
    assert_eq!(rows(&s, edited), [1000.0, 2000.0, 4200.0]);
    assert!(laid(&s, edited).iter().all(|(_, r)| r.type_name == "Wide"));
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Joists", "spacing": 1300}));
    assert_eq!(rows(&s, edited), [1300.0, 2600.0, 3900.0]);
}

#[test]
fn a_system_is_laid_afresh_when_asked_or_when_its_contour_is_drawn_again() {
    let mut s = project();
    let sys = system(&mut s);
    let was = ids(&s, sys);
    run(&mut s, "delete", json!({"ids": [was[1]]}));
    let made = run(&mut s, "framing_system", json!({"id": sys, "generate": true}));
    assert_eq!((made["generated"]["created"].clone(), rows(&s, sys).len()), (json!(1), 3), "{made}");
    run(&mut s, "delete", json!({"ids": [was[2]]}));
    run(&mut s, "framing_system", json!({"id": sys, "outline": [[0, 0], [5000, 0], [5000, 4300], [0, 4300]]}));
    assert_eq!(rows(&s, sys), [1000.0, 2000.0, 3000.0, 4000.0]);
    assert!(laid(&s, sys).iter().all(|(_, r)| r.end.0 == 5000.0));
    // Turned the other way on the same contour, or measured from its other end, too.
    let third = ids(&s, sys)[2];
    run(&mut s, "delete", json!({"ids": [third]}));
    run(&mut s, "framing_system", json!({"id": sys, "rule": {"layout": "end"}}));
    assert_eq!(rows(&s, sys), [300.0, 1300.0, 2300.0, 3300.0]);
    let third = ids(&s, sys)[2];
    run(&mut s, "delete", json!({"ids": [third]}));
    run(&mut s, "framing_system", json!({"id": sys, "rule": {"direction": "y"}}));
    assert_eq!(laid(&s, sys).len(), 4);
}

#[test]
fn a_system_moved_turned_or_mirrored_takes_its_beams_along() {
    let mut s = project();
    let sys = system(&mut s);
    let was = ids(&s, sys);
    run(&mut s, "move", json!({"ids": [sys], "by": [1000, 500, 100]}));
    assert_eq!(rows(&s, sys), [1500.0, 2500.0, 3500.0]);
    assert!(laid(&s, sys).iter().all(|(_, r)| (r.start.0, r.end.0, r.offset) == (1000.0, 7000.0, 100.0)));
    run(&mut s, "undo", json!({}));

    // Across a line running east, what was its south edge is its north one, and the spacing is still measured from it.
    run(&mut s, "mirror", json!({"ids": [sys], "axis": [[0, 0], [1000, 0]]}));
    let mut mirrored = rows(&s, sys);
    mirrored.sort_by(f64::total_cmp);
    assert_eq!(mirrored, [-3000.0, -2000.0, -1000.0]);
    run(&mut s, "undo", json!({}));
    // Its start is its end there.
    run(&mut s, "framing_system", json!({"id": sys, "rule": {"start": 500}}));
    run(&mut s, "mirror", json!({"ids": [sys], "axis": [[0, 0], [1000, 0]]}));
    let Some(Element::FramingSystem(mirrored)) = s.model.elements.get(sys) else { panic!("{sys} is gone") };
    let lays: Vec<f64> = beams::laid(&s.model, mirrored).unwrap().unwrap().lines.iter().map(|(a, _)| a.1).collect();
    assert_eq!(lays, [-3500.0, -2500.0, -1500.0]);
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));

    run(&mut s, "rotate", json!({"ids": [sys], "about": [0, 0], "angle": 30}));
    let turned = laid(&s, sys);
    assert_eq!(turned.len(), 3);
    for (_, r) in &turned {
        let v = r.end - r.start;
        assert!((v.1.atan2(v.0).to_degrees() - 30.0).abs() < 1e-3 && (v.0.hypot(v.1) - 6000.0).abs() < 0.1, "{r:?}");
    }
    let mut now: Vec<Id> = turned.iter().map(|(id, _)| *id).collect();
    now.sort_unstable();
    assert_eq!(now, was, "the same beams");
    // Turned back, they are where they were.
    run(&mut s, "rotate", json!({"ids": [sys], "about": [0, 0], "angle": -30}));
    assert_eq!(rows(&s, sys), [1000.0, 2000.0, 3000.0]);
}

#[test]
fn a_copy_has_beams_of_its_own() {
    let mut s = project();
    let sys = system(&mut s);
    let was = ids(&s, sys);
    run(&mut s, "copy", json!({"ids": [sys], "by": [0, 10000]}));
    let copy = *s.model.lookup().rare("framingsystem").collect::<Vec<Id>>().iter().find(|id| **id != sys).unwrap();
    assert_eq!(rows(&s, copy), [11000.0, 12000.0, 13000.0]);
    assert!(ids(&s, copy).iter().all(|id| !was.contains(id)));
    let name = |id: Id| match s.model.elements.get(id) {
        Some(Element::FramingSystem(sys)) => sys.name.clone(),
        other => panic!("{other:?}"),
    };
    assert_ne!(name(copy), name(sys));
    assert_eq!(ids(&s, sys), was);
    // Each goes with its own.
    run(&mut s, "delete", json!({"ids": [sys]}));
    assert_eq!((count(&s.model), rows(&s, copy).len()), (3, 3));

    // Pasted on another level, and into another project, with its types.
    let clip = run(&mut s, "copy_to_clipboard", json!({"ids": [copy]}))["clipboard"].clone();
    run(&mut s, "paste", json!({"clipboard": clip, "mode": "levels", "levels": ["Level 1"]}));
    assert_eq!(count(&s.model), 6);
    let mut to = Session::new();
    run(&mut to, "paste", json!({"clipboard": clip, "by": [0, 0], "view": "Level 1"}));
    let pasted: Vec<Id> = to.model.lookup().rare("framingsystem").collect();
    assert_eq!((pasted.len(), rows(&to, pasted[0]).len(), count(&to.model)), (1, 3, 3));
    run(&mut to, "type", json!({"category": "framingsystem", "name": "Joists", "spacing": 2000}));
    assert_eq!(rows(&to, pasted[0]).len(), 1);
}

#[test]
fn a_system_on_a_floor_copied_alone_stands_by_itself() {
    let mut s = project();
    let square = json!([[0, 0], [5000, 0], [5000, 3000], [0, 3000]]);
    let floor = run(&mut s, "floor", json!({"level": "Level 2", "boundary": square}))["id"].clone();
    let sys = id(&run(&mut s, "framing_system", json!({"kind": "joists", "host": floor, "type": "Joists"})));
    let drop = laid(&s, sys)[0].1.offset;
    run(&mut s, "copy", json!({"ids": [sys], "by": [0, 8000]}));
    let copy = *s.model.lookup().rare("framingsystem").collect::<Vec<Id>>().iter().find(|id| **id != sys).unwrap();
    assert_eq!(rows(&s, copy), [9000.0, 10000.0]);
    assert!(laid(&s, copy).iter().all(|(_, r)| r.offset == drop));
    // With its floor it is on the floor's copy.
    run(&mut s, "copy", json!({"ids": [floor, sys], "by": [20000, 0]}));
    let on: Vec<_> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::FramingSystem(sys) => sys.host,
            _ => None,
        })
        .collect();
    assert_eq!(on.len(), 2);
    assert_ne!(on[0], on[1]);
}

#[test]
fn a_type_goes_from_a_framing_rule_to_beams_and_back() {
    let mut s = project();
    run(&mut s, "type", json!({"category": "framing", "name": "Studs", "spacing": 1000, "thickness": 38}));
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Ruled", "framing_type": "Studs"}));
    let square = json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]);
    let sys = id(&run(&mut s, "framing_system", json!({"kind": "manual", "type": "Ruled", "outline": square, "generate": true})));
    let framed = |s: &Session| s.model.elements.values().filter(|e| matches!(e, Element::FramingMember(_))).count();
    assert_eq!((framed(&s), count(&s.model)), (5, 0));

    run(&mut s, "type", json!({"category": "framingsystem", "name": "Ruled", "beam_type": "Joist"}));
    assert_eq!(s.model.types.framing_system["Ruled"].framing_type, None, "one or the other");
    assert_eq!((framed(&s), rows(&s, sys)), (0, vec![1200.0, 2400.0, 3600.0]), "every 1200 mm until it says");
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Ruled", "framing_type": "Studs"}));
    assert_eq!(s.model.types.framing_system["Ruled"].beam_type, None);
    assert_eq!((framed(&s), count(&s.model)), (5, 0));

    // One system taken from the one type to the other.
    run(&mut s, "modify", json!({"id": sys, "type": "Joists"}));
    assert_eq!((framed(&s), rows(&s, sys).len()), (0, 3));
    run(&mut s, "framing_system", json!({"id": sys, "type": "Ruled"}));
    assert_eq!((framed(&s), count(&s.model)), (5, 0));
}

#[test]
fn a_rule_lays_a_contours_joists_from_where_its_layout_measures() {
    let mut s = project();
    let square = json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]);
    let mut sys = None;
    // 38 wide, the first and the last 19 in from the edges: 3962 between them, 962 more than three spacings.
    for (layout, at) in [
        ("start", [19.0, 1019.0, 2019.0, 3019.0, 3981.0]),
        ("end", [19.0, 981.0, 1981.0, 2981.0, 3981.0]),
        ("centre", [19.0, 500.0, 1500.0, 2500.0, 3500.0]),
    ] {
        run(&mut s, "type", json!({"category": "framing", "name": "Studs", "spacing": 1000, "thickness": 38, "layout": layout}));
        run(&mut s, "type", json!({"category": "framingsystem", "name": "Ruled", "framing_type": "Studs"}));
        let made = match sys {
            None => run(&mut s, "framing_system", json!({"kind": "manual", "type": "Ruled", "outline": square, "generate": true})),
            Some(id) => run(&mut s, "framing_system", json!({"id": id, "generate": true})),
        };
        sys = Some(id(&made));
        let mut north: Vec<f64> = s
            .model
            .elements
            .values()
            .filter_map(|e| if let Element::FramingMember(mb) = e { Some((mb.start[1] * 10.0).round() / 10.0) } else { None })
            .collect();
        north.sort_by(f64::total_cmp);
        assert_eq!(north[..5], at, "{layout}: {north:?}");
    }
}

#[test]
fn what_a_system_cant_lay_is_refused_with_what_to_do() {
    let mut s = project();
    run(&mut s, "type", json!({"category": "framing", "name": "Studs", "spacing": 400}));
    let sys = system(&mut s);
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].clone();
    let of = |p: Value| {
        let mut p = p;
        p["category"] = json!("framingsystem");
        p["name"] = json!("Mine");
        p
    };
    for (command, p, says) in [
        ("type", of(json!({})), "needs a beam type"),
        ("type", of(json!({"beam_type": "Joist", "framing_type": "Studs"})), "not both"),
        ("type", of(json!({"beam_type": "No such"})), "there's no beam type `No such`"),
        ("type", of(json!({"beam_type": "Joist", "spacing": 0})), "above zero"),
        ("type", of(json!({"beam_type": "Joist", "direction": "north"})), "x, y or degrees"),
        ("type", of(json!({"beam_type": "Joist", "layout": "middle"})), "start, end or centre"),
        ("type", of(json!({"beam_type": "Joist", "start": -1})), "`start`"),
        ("framing_system", json!({"id": sys, "rule": {"end": -1}}), "`end`"),
        ("framing_system", json!({"id": sys, "rule": {"offset": 100}}), "`start` and `end`"),
        ("framing_system", json!({"id": sys, "rule": {"beam_type": "No such"}}), "there's no beam type `No such`"),
        ("framing_system", json!({"id": sys, "rule": {"spacing": -1}}), "above zero"),
        ("framing_system", json!({"id": sys, "rule": {"spacing": 0.5}}), "wider spacing"),
        ("framing_system", json!({"id": sys, "rule": {"beam_type": "Joist", "framing_type": "Studs"}}), "Framing Rule"),
        ("framing_system", json!({"id": sys, "members": []}), "lays its own"),
        ("framing_system", json!({"kind": "wall", "host": wall, "type": "Joists"}), "follows a Framing Rule"),
        ("framing_system", json!({"id": sys, "level": "Level 9"}), "Level 9"),
    ] {
        let e = fails(&mut s, command, p.clone());
        assert!(e.contains(says), "{command} {p}: {e}");
    }
    let beam = ids(&s, sys)[0];
    let e = fails(&mut s, "create_group", json!({"ids": [beam], "name": "G"}));
    assert!(e.contains("framing system"), "{e}");
}

#[test]
fn a_system_without_a_contour_says_so_and_lays_none() {
    let mut s = project();
    let made = run(&mut s, "framing_system", json!({"type": "Joists", "at": [1000, 1000]}));
    assert_eq!(made["generated"]["created"], 0, "{made}");
    assert!(made["generated"]["warnings"][0].as_str().unwrap().contains("no contour"), "{made}");
    // Given one by its grips, it lays them across it.
    run(&mut s, "framing_system", json!({"id": id(&made), "envelope": [[0, 0, 0], [3000, 2000, 300]]}));
    assert_eq!(rows(&s, id(&made)), [1000.0]);
    // One made as a box, with no level of its own, lays them at the top of it.
    let (level, up) = (s.model.guid(s.model.levels()[1].0), s.model.elevation(s.model.levels()[1].0));
    let made = run(&mut s, "framing_system", json!({"type": "Joists", "envelope": [[0, 0, 0], [3000, 2000, up + 150.0]]}));
    assert!(laid(&s, id(&made)).iter().all(|(_, r)| (r.level, r.offset) == (level, 150.0)));
}

#[test]
fn its_contour_shows_on_the_plan_of_its_level_alone() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "framingsystem", "name": "Beams", "beam_type": "Beam 200 x 500", "spacing": 1000}));
    let sys = id(&run(
        &mut s,
        "framing_system",
        json!({"type": "Beams", "level": "Level 2", "outline": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]]}),
    ));
    let drawn = |level: usize| {
        let level = s.model.levels()[level].0;
        let d = bimcraft_core::render::plan(&s.model, level, 800, 600);
        d.owners.contains(&Some(sys))
    };
    assert!(drawn(1) && !drawn(0));
}

#[test]
fn a_project_with_a_system_opens_as_it_was_saved() {
    let mut s = project();
    let sys = system(&mut s);
    run(&mut s, "framing_system", json!({"id": sys, "rule": {"layout": "centre", "direction": "90"}}));
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("system.bimc");
    run(&mut s, "save", json!({"path": path}));
    let mut again = Session::new();
    let opened = run(&mut again, "open", json!({"path": path}));
    assert!(opened.get("left_out").is_none(), "{opened}");
    assert_eq!(laid(&again, sys), laid(&s, sys));
    // Nothing it lays has changed, so nothing is laid again.
    let was = laid(&again, sys);
    run(&mut again, "wall", json!({"points": [[0, -3000], [4000, -3000]]}));
    assert_eq!(laid(&again, sys), was);
}

#[test]
fn its_beams_are_made_in_the_systems_phase() {
    for (made, then) in [("Existing", "New Construction"), ("New Construction", "Existing")] {
        let mut s = project();
        run(&mut s, "phase", json!({"now": made}));
        let sys = system(&mut s);
        run(&mut s, "phase", json!({"now": then}));
        run(&mut s, "framing_system", json!({"id": sys, "rule": {"spacing": 500}}));
        // What was made in the first phase says none.
        let of = |r: Run| r.params.get("Phase Created").and_then(Value::as_str).unwrap_or("Existing").to_string();
        assert_eq!(laid(&s, sys).into_iter().map(|(_, r)| of(r)).collect::<Vec<_>>(), vec![made; 7]);
    }
}
