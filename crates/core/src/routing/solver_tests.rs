//! The solver (WP9–WP11) driven through commands: fittings placed at joints after every command, the runs cut back to them,
//! tees splitting their mains, what doesn't fit warned of, and `fittings`, `fitting` and `cap_open_ends`.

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

fn part(s: &Session, c: &Component) -> crate::routing::Part {
    s.model.families.get(&c.family).and_then(|f| f.routing.as_ref()).map(|r| r.part).unwrap()
}

fn length(s: &Session, id: Id) -> f64 {
    crate::commands::element_json(&s.model, id)["length"].as_f64().unwrap()
}

/// The places and the ways out of a component's connectors.
fn ports(s: &Session, c: &Component) -> Vec<([f64; 3], [f64; 3])> {
    s.model.component_connectors(c).into_iter().map(|(_, at, d)| (at.unwrap(), d.unwrap())).collect()
}

fn near(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

/// A pipe chain of "PVC Water" at size `dn`, its pipes' ids.
fn pipes(s: &mut Session, points: Value, dn: f64) -> Vec<Id> {
    ids(&run(s, "pipe", json!({"points": points, "type": "PVC Water", "size": dn})))
}

#[test]
fn an_l_of_two_pipes_gets_an_elbow_at_its_corner_and_both_pipes_end_at_its_connectors() {
    let mut s = Session::new();
    let p = pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    assert_eq!(p.len(), 2);
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "one elbow: {f:?}");
    let (_, elbow) = &f[0];
    assert_eq!(part(&s, elbow), crate::routing::Part::Elbow);
    let joins = &elbow.fitting.as_ref().unwrap().joins;
    let guids: Vec<_> = p.iter().map(|id| Some(s.model.guid(*id))).collect();
    assert!(joins.contains(&guids[0]) && joins.contains(&guids[1]), "{joins:?}");
    // R = 1.5 × 50 and a 90° turn: the elbow takes off 75 mm and its socket 35 more along each pipe.
    let takeoff = 75.0 + 50.0 * 0.5 + 10.0;
    assert!((length(&s, p[0]) - (3000.0 - takeoff)).abs() < 1e-6, "{}", length(&s, p[0]));
    assert!((length(&s, p[1]) - (2000.0 - takeoff)).abs() < 1e-6, "{}", length(&s, p[1]));
    // Each connector stands where its pipe ends now, facing along it.
    let c = ports(&s, elbow);
    let z = c[0].0[2];
    assert!(c.iter().any(|(at, d)| near(*at, [3000.0 - takeoff, 0.0, z], 1e-6) && near(*d, [-1.0, 0.0, 0.0], 1e-9)), "{c:?}");
    assert!(c.iter().any(|(at, d)| near(*at, [3000.0, takeoff, z], 1e-6) && near(*d, [0.0, 1.0, 0.0], 1e-9)), "{c:?}");
    // The reply says what was placed.
    let again = run(&mut s, "fittings", json!({}));
    assert_eq!(again["placed"], json!([]), "{again}");
}

#[test]
fn a_45_degree_turn_takes_a_45_degree_elbow_and_a_turn_past_90_is_two_elbows_or_a_warning() {
    // A 45° turn: one elbow set to 45°.
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0], [5000, 2000]]), 50.0);
    let f = fittings(&s);
    assert_eq!(f.len(), 1);
    let angle = s.model.families.get(&f[0].1.family).and_then(|x| x.routing.as_ref()).and_then(|r| r.angle.clone()).unwrap();
    assert!((f[0].1.params[&angle].as_f64().unwrap() - 45.0).abs() < 1e-6, "{:?}", f[0].1.params);
    // Past 90°: no elbow turns that far, so the joint keeps its mitre and says so (we chose the warning over two elbows).
    let mut s = Session::new();
    let r = run(&mut s, "pipe", json!({"points": [[0, 0], [3000, 0], [2000, 1000]], "type": "PVC Water", "size": 50}));
    assert!(fittings(&s).is_empty(), "{:?}", fittings(&s));
    let w = r["fittings"]["warnings"].to_string();
    assert!(w.contains("no elbow rule") && w.contains("PVC Water") && w.contains("135"), "{r}");
    assert!(s.model.warnings().iter().any(|x| x.contains("no elbow rule")), "{:?}", s.model.warnings());
}

#[test]
fn a_branch_drawn_onto_a_pipe_splits_it_at_a_tee() {
    let mut s = Session::new();
    let main = pipes(&mut s, json!([[0, 0], [4000, 0]]), 50.0)[0];
    let r = run(&mut s, "pipe", json!({"points": [[2000, 0], [2000, 1500]], "type": "PVC Water", "size": 50}));
    let branch = ids(&r)[0];
    let split = r["fittings"]["split"].as_array().unwrap().clone();
    assert_eq!(split.len(), 1, "{r}");
    let second = split[0].as_u64().unwrap();
    // The main ends at the tee and the new run goes on, with its type, size and system.
    let a = s.model.elements.get(main).and_then(Element::run).unwrap().clone();
    let b = s.model.elements.get(second).and_then(Element::run).unwrap().clone();
    assert_eq!((a.end.0, b.start.0, b.end.0), (2000.0, 2000.0, 4000.0));
    assert_eq!((b.type_name.as_str(), b.size), (a.type_name.as_str(), a.size));
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(part(&s, &f[0].1), crate::routing::Part::Tee);
    let joins = &f[0].1.fitting.as_ref().unwrap().joins;
    for id in [main, second, branch] {
        assert!(joins.contains(&Some(s.model.guid(id))), "{joins:?}");
    }
    // The branch on connector 3, square to the main.
    assert_eq!(joins[2], Some(s.model.guid(branch)));
}

#[test]
fn a_duct_branch_with_tap_preferred_leaves_the_main_whole() {
    let mut s = Session::new();
    let mut t = s.model.types.runs["duct"]["Round Duct"].routing.clone().unwrap();
    t.preferred_junction = crate::routing::Junction::Tap;
    run(&mut s, "type", json!({"category": "duct", "name": "Round Duct", "routing": t}));
    let main = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [4000, 0]], "type": "Round Duct", "size": 200, "offset": 2800})))[0];
    let r = run(&mut s, "duct", json!({"points": [[2000, 0], [2000, 1500]], "type": "Round Duct", "size": 100, "offset": 2800}));
    let branch = ids(&r)[0];
    assert_eq!(r["fittings"]["split"], json!([]), "{r}");
    let main_run = s.model.elements.get(main).and_then(Element::run).unwrap();
    assert_eq!((main_run.start.0, main_run.end.0), (0.0, 4000.0), "the main stays whole");
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(part(&s, &f[0].1), crate::routing::Part::Tap);
    assert_eq!(f[0].1.fitting.as_ref().unwrap().joins, vec![Some(s.model.guid(branch))]);
    // Its origin on the main's side, the branch cut back past it; the main's length stays its line's.
    let (at, d) = ports(&s, &f[0].1)[0];
    assert!(at[1] > 101.0 / 2.0 && near(d, [0.0, 1.0, 0.0], 1e-9), "{at:?} {d:?}");
    assert!((length(&s, branch) - (1500.0 - at[1])).abs() < 1e-6);
    assert!((length(&s, main) - 4000.0).abs() < 1e-9);
}

#[test]
fn a_change_of_size_in_line_takes_a_reducer() {
    let mut s = Session::new();
    let a = pipes(&mut s, json!([[0, 0], [2000, 0]]), 75.0)[0];
    let b = pipes(&mut s, json!([[2000, 0], [4000, 0]]), 50.0)[0];
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(part(&s, &f[0].1), crate::routing::Part::Transition);
    // The larger run on connector 1.
    assert_eq!(f[0].1.fitting.as_ref().unwrap().joins, vec![Some(s.model.guid(a)), Some(s.model.guid(b))]);
    // One size in line: nothing at all.
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [2000, 0]]), 50.0);
    pipes(&mut s, json!([[2000, 0], [4000, 0]]), 50.0);
    assert!(fittings(&s).is_empty());
}

#[test]
fn four_pipes_in_two_lines_take_a_cross() {
    let mut s = Session::new();
    for p in [[[0, 0], [2000, 0]], [[2000, 0], [4000, 0]], [[2000, 0], [2000, 2000]], [[2000, 0], [2000, -2000]]] {
        pipes(&mut s, json!(p), 50.0);
    }
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(part(&s, &f[0].1), crate::routing::Part::Cross);
    assert!(f[0].1.fitting.as_ref().unwrap().joins.iter().all(Option::is_some));
}

#[test]
fn a_rolling_offset_takes_a_tilted_elbow_whose_connectors_meet_both_pipes() {
    let mut s = Session::new();
    let a = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "PVC Water", "size": 50, "offset": 1000})))[0];
    // Off at 45° across and up at once: the bend's plane is neither level nor upright.
    let b = ids(&run(
        &mut s,
        "pipe",
        json!({"points": [[2000, 0], [3000, 1000]], "type": "PVC Water", "size": 50, "offset": 1000, "end_offset": 2000}),
    ))[0];
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    let elbow = &f[0].1;
    assert!(elbow.tilt.is_some(), "tilted: {elbow:?}");
    for id in [a, b] {
        let g = s.model.run_geom(s.model.elements.get(id).unwrap()).unwrap();
        let u = crate::view3d::unit(crate::view3d::sub(g.b, g.a));
        // A connector on the pipe's line, facing along it.
        let on = ports(&s, elbow).into_iter().any(|(at, d)| {
            let t = crate::view3d::sub(at, g.a);
            let along = t[0] * u[0] + t[1] * u[1] + t[2] * u[2];
            let off: f64 = (0..3).map(|i| (t[i] - u[i] * along).powi(2)).sum::<f64>().sqrt();
            off < 1e-6 && (d[0] * u[0] + d[1] * u[1] + d[2] * u[2]).abs() > 1.0 - 1e-9
        });
        assert!(on, "pipe {id}: {:?}", ports(&s, elbow));
    }
}

#[test]
fn a_segment_too_short_for_its_fittings_keeps_a_mitre_and_warns_how_much_it_lacks() {
    let mut s = Session::new();
    // A 150 mm leg between two turns: each elbow of DN 110 takes off 165 + 65 mm.
    let r = run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0], [2000, 150], [4000, 150]], "type": "PVC Water", "size": 110}));
    let f = fittings(&s);
    assert!(f.len() < 2, "{f:?}");
    let w = r["fittings"]["warnings"].to_string();
    assert!(w.contains("needs") && w.contains("mm"), "{r}");
    assert!(s.model.warnings().iter().any(|x| x.contains("needs")), "{:?}", s.model.warnings());
}

#[test]
fn no_rule_for_the_size_warns_naming_the_preference_and_the_size() {
    let mut s = Session::new();
    let mut t = s.model.types.runs["pipe"]["PVC Water"].routing.clone().unwrap();
    for rule in &mut t.elbow {
        rule.max = Some(40.0);
    }
    run(&mut s, "type", json!({"category": "pipe", "name": "PVC Water", "routing": t}));
    let r = run(&mut s, "pipe", json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "type": "PVC Water", "size": 50}));
    assert!(fittings(&s).is_empty());
    let w = r["fittings"]["warnings"].to_string();
    assert!(w.contains("PVC Water") && w.contains("DN 50"), "{r}");
}

#[test]
fn a_flexible_pe_pipe_bends_without_an_elbow_under_its_radius() {
    let mut s = Session::new();
    // PE bends round 25 diameters: 20 × 25 = 500 mm, so over 2 m it bends round 229° and needs no elbow at 30°.
    run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0], [3732, 1000]], "type": "PE Irrigation", "size": 20}));
    assert!(fittings(&s).is_empty(), "{:?}", fittings(&s));
    // Over 100 mm it bends round 11°: a 30° turn takes an elbow.
    let mut s = Session::new();
    run(&mut s, "pipe", json!({"points": [[0, 0], [100, 0], [100 + 1732, 1000]], "type": "PE Irrigation", "size": 20}));
    assert_eq!(fittings(&s).len(), 1);
}

#[test]
fn a_rectangular_duct_elbow_turning_up_is_tilted_so_its_width_stays_level() {
    let mut s = Session::new();
    let size = json!({"width": 400, "depth": 200});
    let a = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [3000, 0]], "type": "Rectangular Duct", "size": size, "offset": 2500})))[0];
    run(
        &mut s,
        "duct",
        json!({"points": [[3000, 0], [3000, 0]], "type": "Rectangular Duct", "size": size, "offset": 2500, "end_offset": 4500}),
    );
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    let elbow = &f[0].1;
    assert!(elbow.tilt.is_some(), "{elbow:?}");
    // The connector on the level duct: its width (400) level across it, its depth (200) up.
    let placed = s.model.component_connectors(elbow);
    let on_a = placed.iter().find(|(_, _, d)| d.is_some_and(|d| d[0] < -0.99)).unwrap();
    let _ = a;
    let (w, d) = (on_a.0.width.unwrap(), on_a.0.depth.unwrap());
    // The family's width runs in its bend's plane, upright here: it takes the duct's depth, and its depth the duct's width.
    assert_eq!((w, d), (200.0, 400.0), "{:?}", elbow.params);
}

#[test]
fn a_tray_turning_up_takes_a_vertical_inside_bend_and_down_an_outside_one() {
    let size = json!({"width": 300, "depth": 100});
    for (end, want) in [(4500, crate::routing::TrayOrientation::VerticalInside), (500, crate::routing::TrayOrientation::VerticalOutside)] {
        let mut s = Session::new();
        run(&mut s, "cable_tray", json!({"points": [[0, 0], [3000, 0]], "type": "Ladder Tray", "size": size, "offset": 2500}));
        run(
            &mut s,
            "cable_tray",
            json!({"points": [[3000, 0], [3000, 0]], "type": "Ladder Tray", "size": size, "offset": 2500, "end_offset": end}),
        );
        let f = fittings(&s);
        assert_eq!(f.len(), 1, "{f:?}");
        let role = s.model.families.get(&f[0].1.family).and_then(|x| x.routing.clone()).unwrap();
        assert_eq!(role.orientation, Some(want), "{}", f[0].1.family);
    }
    // Level, a horizontal bend.
    let mut s = Session::new();
    run(&mut s, "cable_tray", json!({"points": [[0, 0], [3000, 0], [3000, 3000]], "type": "Ladder Tray", "size": size, "offset": 2500}));
    let f = fittings(&s);
    let role = s.model.families.get(&f[0].1.family).and_then(|x| x.routing.clone()).unwrap();
    assert_eq!(role.orientation, Some(crate::routing::TrayOrientation::Horizontal));
}

#[test]
fn the_3d_view_of_an_elbow_joint_has_no_gap_or_overlap() {
    let mut s = Session::new();
    let p = pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    let solids = crate::view3d::solids(&s.model);
    let reach = |owner: Id| -> Vec<[f64; 3]> { solids.iter().filter(|x| x.owner() == owner).flat_map(|x| x.corners()).collect() };
    let takeoff = 75.0 + 50.0 * 0.5 + 10.0;
    // The first pipe's tube ends square at the connector plane, x = 3000 − take-off.
    let first = reach(p[0]);
    let far = first.iter().map(|q| q[0]).fold(f64::MIN, f64::max);
    assert!((far - (3000.0 - takeoff)).abs() < 1e-6, "{far}");
    // The elbow's mesh starts there: nothing of it short of the plane, its socket's end on it.
    let elbow = fittings(&s)[0].0;
    let mesh = reach(elbow);
    let near_end = mesh.iter().map(|q| q[0]).fold(f64::MAX, f64::min);
    assert!((near_end - (3000.0 - takeoff)).abs() < 1e-6, "{near_end}");
    // The second pipe's starts at y = take-off.
    let second = reach(p[1]);
    let low = second.iter().map(|q| q[1]).fold(f64::MAX, f64::min);
    assert!((low - takeoff).abs() < 1e-6, "{low}");
}

#[test]
fn moving_a_pipe_moves_its_elbow_and_stretches_the_next_pipe() {
    let mut s = Session::new();
    let p = pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    let elbow = fittings(&s)[0].0;
    run(&mut s, "move", json!({"ids": [p[0]], "by": [0, -500]}));
    let b = s.model.elements.get(p[1]).and_then(Element::run).unwrap();
    assert_eq!((b.start.0, b.start.1, b.end.1), (3000.0, -500.0, 2000.0), "the next pipe stretches");
    let f = fittings(&s);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].0, elbow, "the same elbow, moved");
    let o = crate::routing::fitting::origin(&s.model, &f[0].1);
    assert!(near(o, [3000.0, -500.0, o[2]], 1e-6), "{o:?}");
}

#[test]
fn dragging_an_elbow_moves_the_ends_of_both_its_pipes() {
    let mut s = Session::new();
    let p = pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    let elbow = fittings(&s)[0].0;
    // Back along the first pipe: the second turns 76° off it now.
    let r = run(&mut s, "move", json!({"ids": [elbow], "by": [-500, 0]}));
    let a = s.model.elements.get(p[0]).and_then(Element::run).unwrap();
    let b = s.model.elements.get(p[1]).and_then(Element::run).unwrap();
    assert_eq!((a.end.0, b.start.0), (2500.0, 2500.0));
    assert_eq!(b.end.0, 3000.0, "the far end stays");
    assert_eq!(fittings(&s).len(), 1, "{r}");
}

#[test]
fn deleting_a_branch_turns_its_tee_into_an_elbow_or_nothing() {
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [4000, 0]]), 50.0);
    let branch = pipes(&mut s, json!([[2000, 0], [2000, 1500]]), 50.0)[0];
    assert_eq!(part(&s, &fittings(&s)[0].1), crate::routing::Part::Tee);
    // The branch gone, the two halves of the main are in line: no fitting.
    run(&mut s, "delete", json!({"ids": [branch]}));
    assert!(fittings(&s).is_empty(), "{:?}", fittings(&s));
    // A tee at a corner with its straight run's other half deleted: an elbow.
    let mut s = Session::new();
    let main = pipes(&mut s, json!([[0, 0], [4000, 0]]), 50.0)[0];
    let r = run(&mut s, "pipe", json!({"points": [[2000, 0], [2000, 1500]], "type": "PVC Water", "size": 50}));
    let second = r["fittings"]["split"][0].as_u64().unwrap();
    let _ = main;
    run(&mut s, "delete", json!({"ids": [second]}));
    let f = fittings(&s);
    assert_eq!(f.len(), 1);
    assert_eq!(part(&s, &f[0].1), crate::routing::Part::Elbow);
}

#[test]
fn keep_after_a_command_equals_solving_all() {
    // The engine holds this after every command in the suite; one explicit case, a run of edits.
    let mut s = Session::new();
    let p = pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000], [5000, 2000]]), 50.0);
    pipes(&mut s, json!([[1500, 0], [1500, -1500]]), 40.0);
    run(&mut s, "move", json!({"ids": [p[2]], "by": [0, 300]}));
    run(&mut s, "modify", json!({"id": p[1], "size": 75}));
    let mut whole = (*s.model).clone();
    let more = crate::routing::solve::solve_all(&mut whole);
    assert!(more.is_empty(), "{more:?}");
    assert!(whole.elements.iter().eq(s.model.elements.iter()));
}

#[test]
fn opening_an_old_project_places_no_fittings() {
    let mut s = Session::new();
    let p = pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    // A project saved before fittings: the same runs, none between them.
    let mut v = serde_json::to_value(&*s.model).unwrap();
    let elbow = fittings(&s)[0].0;
    v["elements"].as_object_mut().unwrap().remove(&elbow.to_string());
    v["format"] = json!(crate::model::FORMAT);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.json");
    std::fs::write(&path, v.to_string()).unwrap();
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path.to_string_lossy()}));
    assert!(fittings(&t).is_empty(), "opening changes nothing");
    assert!((length(&t, p[0]) - 3000.0).abs() < 1e-9);
    // `fittings` places them on request.
    let r = run(&mut t, "fittings", json!({}));
    assert_eq!(r["placed"].as_array().unwrap().len(), 1, "{r}");
}

#[test]
fn an_imported_run_is_never_resolved() {
    let mut s = Session::new();
    let p = pipes(&mut s, json!([[0, 0], [3000, 0]]), 50.0);
    // As a Revit file brings it: with its own shape.
    let shape = crate::model::ImportedShape { key: 1, parts: Vec::new() };
    let mut m = (*s.model).clone();
    if let Some(r) = m.elements.get_mut(p[0]).and_then(Element::run_mut) {
        r.imported = Some(shape);
    }
    s.model = std::sync::Arc::new(m);
    // A pipe drawn on to its end: no elbow, the imported one is left alone.
    pipes(&mut s, json!([[3000, 0], [3000, 2000]]), 50.0);
    assert!(fittings(&s).is_empty());
    assert!(s.model.elements.get(p[0]).and_then(Element::run).unwrap().imported.is_some());
    // `fittings {imported: true}` takes it over.
    let r = run(&mut s, "fittings", json!({"imported": true}));
    assert_eq!(r["placed"].as_array().unwrap().len(), 1, "{r}");
    assert!(s.model.elements.get(p[0]).and_then(Element::run).unwrap().imported.is_none());
}

#[test]
fn fittings_twice_changes_nothing() {
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000], [5000, 2000]]), 50.0);
    pipes(&mut s, json!([[1500, 0], [1500, -1500]]), 50.0);
    let before = s.model.clone();
    let r = run(&mut s, "fittings", json!({}));
    assert_eq!((r["placed"].clone(), r["updated"].clone(), r["removed"].clone()), (json!([]), json!([]), json!([])), "{r}");
    run(&mut s, "fittings", json!({}));
    assert!(s.model.elements.iter().eq(before.elements.iter()));
}

#[test]
fn prune_removes_a_fitting_whose_node_is_gone() {
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    let (_, mut c) = fittings(&s).remove(0);
    // A file with an elbow standing off any joint, naming a pipe that is elsewhere: stale.
    c.at = crate::geom::P2(9000.0, 9000.0);
    let p = pipes(&mut s, json!([[20000, 0], [21000, 0]]), 50.0)[0];
    c.fitting = Some(crate::routing::FittingOf { joins: vec![Some(s.model.guid(p)), None], auto: true, kept_type: false });
    let mut m = (*s.model).clone();
    let elbow = m.insert(Element::Component(c));
    s.model = std::sync::Arc::new(m);
    let r = run(&mut s, "fittings", json!({"carrier": "pipe", "ids": [p]}));
    assert_eq!(r["stale"], json!([elbow]), "{r}");
    assert!(s.model.elements.get(elbow).is_some(), "listed, not taken away");
    let r = run(&mut s, "fittings", json!({"ids": [p], "prune": true}));
    assert!(r["removed"].as_array().unwrap().contains(&json!(elbow)), "{r}");
    assert!(s.model.elements.get(elbow).is_none());
}

#[test]
fn deleting_the_run_a_stale_fitting_names_takes_the_fitting_with_it() {
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    let (_, mut c) = fittings(&s).remove(0);
    // An elbow off any joint, naming a pipe that is elsewhere, as in a file.
    c.at = crate::geom::P2(9000.0, 9000.0);
    let p = pipes(&mut s, json!([[20000, 0], [21000, 0]]), 50.0)[0];
    c.fitting = Some(crate::routing::FittingOf { joins: vec![Some(s.model.guid(p)), None], auto: true, kept_type: false });
    let mut m = (*s.model).clone();
    let elbow = m.insert(Element::Component(c));
    s.model = std::sync::Arc::new(m);
    // (Tests hold what a command solves to solving every joint of the model.)
    run(&mut s, "delete", json!({"ids": [p]}));
    assert!(s.model.elements.get(elbow).is_none());
}

#[test]
fn an_elbow_between_ends_a_hair_apart_goes_with_them_when_one_is_raised() {
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0]]), 50.0);
    let up = pipes(&mut s, json!([[3000.0004, 0], [3000.0004, 2000]]), 50.0)[0];
    let elbow = fittings(&s)[0].0;
    run(&mut s, "modify", json!({"id": up, "offset": 900}));
    assert_eq!(fittings(&s).iter().map(|f| f.0).collect::<Vec<_>>(), [elbow], "the same elbow, and none left behind");
}

#[test]
fn reapply_takes_a_changed_preference_but_keeps_a_type_chosen_by_hand() {
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    pipes(&mut s, json!([[0, 5000], [3000, 5000], [3000, 7000]]), 50.0);
    let f = fittings(&s);
    // A type of the elbow family chosen by hand on the second.
    let name = f[0].1.family.clone();
    let mut m = (*s.model).clone();
    let mut fam = m.families.get(&name).cloned().unwrap();
    let standard = fam.types["Standard"].clone();
    fam.types.insert("Long".into(), standard);
    let mut other = fam.clone();
    other.types.retain(|k, _| k != "Long");
    m.families.insert(name.clone(), fam);
    m.families.insert("My Elbow".into(), other);
    m.sync_library();
    s.model = std::sync::Arc::new(m);
    run(&mut s, "fitting", json!({"id": f[1].0, "type": "Long"}));
    // A second elbow family, first in the rules.
    let mut t = s.model.types.runs["pipe"]["PVC Water"].routing.clone().unwrap();
    t.elbow.insert(0, crate::routing::FittingRule { family: "My Elbow".into(), ..Default::default() });
    run(&mut s, "type", json!({"category": "pipe", "name": "PVC Water", "routing": t}));
    run(&mut s, "fittings", json!({"reapply": true}));
    let f = fittings(&s);
    let by_id: std::collections::BTreeMap<Id, Component> = f.into_iter().collect();
    let families: Vec<(&str, &str)> = by_id.values().map(|c| (c.family.as_str(), c.type_name.as_str())).collect();
    assert!(families.contains(&("My Elbow", "Standard")), "{families:?}");
    assert!(families.contains(&(name.as_str(), "Long")), "{families:?}");
}

#[test]
fn an_elbow_upgraded_is_a_tee_open_on_its_outside() {
    let mut s = Session::new();
    let p = pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    let elbow = fittings(&s)[0].0;
    let r = run(&mut s, "fitting", json!({"id": elbow, "upgrade": true}));
    assert_eq!(r["part"], json!("tee"), "{r}");
    let f = fittings(&s);
    assert_eq!(f.len(), 1);
    let (id, tee) = &f[0];
    assert_eq!(*id, elbow, "the same fitting");
    assert_eq!(part(&s, tee), crate::routing::Part::Tee);
    let fit = tee.fitting.as_ref().unwrap();
    assert!(fit.kept_type);
    assert_eq!(fit.joins.iter().filter(|j| j.is_none()).count(), 1, "{:?}", fit.joins);
    // The open connector faces on past the corner, away from both pipes.
    let open = fit.joins.iter().position(Option::is_none).unwrap();
    let (_, d) = ports(&s, tee)[open];
    assert!(near(d, [1.0, 0.0, 0.0], 1e-9) || near(d, [0.0, -1.0, 0.0], 1e-9), "{d:?}");
    // It stays a tee after the next edit, and downgrades back to an elbow.
    run(&mut s, "modify", json!({"id": p[1], "size": 40}));
    assert_eq!(part(&s, &fittings(&s)[0].1), crate::routing::Part::Tee);
    run(&mut s, "fitting", json!({"id": elbow, "downgrade": true}));
    assert_eq!(part(&s, &fittings(&s)[0].1), crate::routing::Part::Elbow);
    // A tee whose every connector joins a pipe doesn't downgrade.
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [4000, 0]]), 50.0);
    pipes(&mut s, json!([[2000, 0], [2000, 1500]]), 50.0);
    let tee = fittings(&s)[0].0;
    let e = fails(&mut s, "fitting", json!({"id": tee, "downgrade": true}));
    assert!(e.contains("joins a run"), "{e}");
}

#[test]
fn cap_open_ends_caps_each_open_end_once() {
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    let r = run(&mut s, "cap_open_ends", json!({}));
    assert_eq!(r["placed"].as_array().unwrap().len(), 2, "{r}");
    let caps = fittings(&s).into_iter().filter(|(_, c)| part(&s, c) == crate::routing::Part::Cap).count();
    assert_eq!(caps, 2);
    let r = run(&mut s, "cap_open_ends", json!({}));
    assert_eq!(r["placed"], json!([]), "once: {r}");
    // A pipe drawn on from a capped end takes an elbow there instead.
    pipes(&mut s, json!([[0, 0], [0, -1000]]), 50.0);
    let caps = fittings(&s).into_iter().filter(|(_, c)| part(&s, c) == crate::routing::Part::Cap).count();
    assert_eq!(caps, 1);
}
