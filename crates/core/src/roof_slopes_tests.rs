//! A slope for each edge of a roof by footprint (`slopes`, file format 15), through the commands every front end drives.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Roof};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

/// An 8 by 6 m rectangle: its edges are south (0), east (1), north (2) and west (3).
fn rect() -> Value {
    json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]])
}

fn roof_of(s: &Session, id: u64) -> &Roof {
    let Some(Element::Roof(r)) = s.model.elements.get(id) else { panic!("no roof {id}") };
    r
}

/// How steep each face of a roof is, as rise over run, flattest first.
fn pitches(s: &Session, id: u64) -> Vec<f64> {
    let mut g: Vec<f64> = s.model.roof_faces(roof_of(s, id)).unwrap().iter().map(|(_, plane)| plane.g.length()).collect();
    g.sort_by(f64::total_cmp);
    g
}

/// How high roof `id`'s top is over (`x`, `y`), mm above Level 1.
fn top(s: &Session, id: u64, x: f64, y: f64) -> f64 {
    crate::view3d::tops_at(&s.model, P2(x, y)).get(&id).copied().unwrap_or(f64::NAN)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn tan(degrees: f64) -> f64 {
    degrees.to_radians().tan()
}

#[test]
fn roof_faces_keep_their_defining_edge_identity_through_winding_and_joining() {
    for clockwise in [false, true] {
        let mut s = Session::default();
        let mut boundary = vec![P2(0.0, 0.0), P2(8000.0, 0.0), P2(8000.0, 6000.0), P2(0.0, 6000.0)];
        if clockwise {
            boundary.reverse();
        }
        let id = run(&mut s, "roof", json!({"boundary":boundary,"slope":30,"slopes":[20,30,40,50],"overhang":600}))["id"].as_u64().unwrap();
        let r = roof_of(&s, id);
        let indexed = s.model.roof_faces_by_edge(r).unwrap();
        assert_eq!(indexed.len(), 4);
        assert_eq!(indexed.iter().map(|(_, face)| face.clone()).collect::<Vec<_>>(), s.model.roof_faces(r).unwrap());
        for (edge, (_, plane)) in &indexed {
            assert!(near(plane.g.length(), tan(r.edge_slopes()[*edge])));
            let (a, b) = r.edges().nth(*edge).unwrap();
            assert!(near(plane.at(a), s.model.roof_eave_height(r)));
            assert!(near(plane.at(b), s.model.roof_eave_height(r)));
        }
        run(&mut s, "modify", json!({"id":id,"gables":[1,3]}));
        let indexed = s.model.roof_faces_by_edge(roof_of(&s, id)).unwrap();
        assert_eq!(indexed.iter().map(|(edge, _)| *edge).collect::<std::collections::BTreeSet<_>>(), [0, 2].into_iter().collect());
        let host = run(&mut s, "roof", json!({"boundary":[[3000,-1000],[10000,-1000],[10000,7000],[3000,7000]],"slope":25}))["id"]
            .as_u64()
            .unwrap();
        run(&mut s, "modify", json!({"id":id,"join":host}));
        let r = roof_of(&s, id);
        let indexed = s.model.roof_faces_by_edge(r).unwrap();
        assert!(!indexed.is_empty());
        assert_eq!(indexed.iter().map(|(_, face)| face.clone()).collect::<Vec<_>>(), s.model.roof_faces(r).unwrap());
        assert!(indexed.iter().all(|(edge, _)| [0, 2].contains(edge)));
    }
}

#[test]
fn roof_faces_keep_courtyard_edge_numbers_with_opposite_ring_windings() {
    for reverse in [false, true] {
        let mut s = Session::new();
        let mut outer = vec![P2(0.0, 0.0), P2(20000.0, 0.0), P2(20000.0, 20000.0), P2(0.0, 20000.0)];
        let mut inner = vec![P2(8000.0, 8000.0), P2(12000.0, 8000.0), P2(12000.0, 12000.0), P2(8000.0, 12000.0)];
        if reverse {
            outer.reverse();
            inner.reverse();
        }
        let id = run(&mut s, "roof", json!({"boundary":outer,"courtyards":[inner],"slope":30,"slopes":[25,30,35,40,26,31,36,41]}))["id"]
            .as_u64()
            .unwrap();
        let r = roof_of(&s, id);
        let faces = s.model.roof_faces_by_edge(r).unwrap();
        assert_eq!(faces.iter().map(|(i, _)| *i).collect::<std::collections::BTreeSet<_>>(), (0..8).collect());
        for (edge, (_, plane)) in faces {
            let (a, b) = r.edges().nth(edge).unwrap();
            assert!(near(plane.g.length(), tan(r.edge_slopes()[edge])));
            assert!(near(plane.at(a), s.model.roof_eave_height(r)));
            assert!(near(plane.at(b), s.model.roof_eave_height(r)));
        }
    }
}

#[test]
fn an_overall_pitch_edit_cannot_translate_explicit_roof_planes_without_confirmation() {
    let mut moved = Vec::new();
    for (name, slopes, gables) in [
        ("uniform", json!([30, 30, 30, 30]), json!([])),
        ("unequal", json!([30, 45, 30, 45]), json!([])),
        ("mixed", json!([0, 45, 0, 45]), json!([])),
        ("shed", json!([30, 0, 0, 0]), json!([1, 2, 3])),
    ] {
        let mut s = Session::new();
        let id = run(
            &mut s,
            "roof",
            json!({"boundary":rect(), "slope":30, "slopes":slopes,
            "gables":gables, "overhang":600, "offset":250}),
        )["id"]
            .as_u64()
            .unwrap();
        let before = s.model.clone();
        let r = roof_of(&s, id);
        assert_eq!(s.model.roof_pitch_summary(r).unwrap().common, if matches!(name, "uniform" | "shed") { Some(30.0) } else { None });
        let planes = s.model.roof_faces(r).unwrap();
        let base = s.model.elevation(r.level) + r.offset;
        let eave = planes[0].1.at(r.boundary[0]);
        let result = s.execute("modify", &json!({"id":id, "slope":45}));
        let r = roof_of(&s, id);
        let after = s.model.roof_faces(r).unwrap();
        let shifted = planes
            .iter()
            .zip(&after)
            .filter(|((_, a), (_, b))| {
                // The east/west planes are the explicit ones in the mixed fixture.
                (name != "mixed" || a.g.0.abs() > 0.0) && !near(a.z, b.z)
            })
            .count();
        eprintln!(
            "{name}: base={base}, eave_before={eave}, eave_after={}, shifted_explicit={shifted}, accepted={}",
            after[0].1.at(r.boundary[0]),
            result.is_ok()
        );
        assert_eq!(r.offset, 250.0);
        if shifted > 0 {
            moved.push(name);
        }
        if result.is_err() {
            assert_eq!(*s.model, *before);
        }
        assert!(result.is_err(), "an unconfirmed overall edit must be refused");
    }
    assert!(moved.is_empty(), "overall slope translated explicit roof planes: {moved:?}");
}

#[test]
fn overall_roof_pitch_choices_warn_then_apply_atomically_and_reopen() {
    for mode in ["inherited", "all"] {
        let mut s = Session::new();
        let id = run(&mut s, "roof", json!({"boundary":rect(), "slope":30, "slopes":[0,45,0,45], "overhang":600}))["id"].as_u64().unwrap();
        let wall = run(&mut s, "wall", json!({"points":[[7900,1000],[7900,5000]], "attach_top":id}))["ids"][0].as_u64().unwrap();
        let before = s.model.clone();
        let history = s.history().len();
        let error = fails(&mut s, "modify", json!({"id":id, "slope":40, "roof_slope_mode":mode}));
        assert!(error.contains("eave") && error.contains("allow_eave_change"), "{error}");
        assert_eq!(s.history().len(), history);
        run(&mut s, "modify", json!({"id":id, "slope":40, "roof_slope_mode":mode, "allow_eave_change":true}));
        let r = roof_of(&s, id);
        assert_eq!(r.offset, 0.0);
        assert_eq!(r.slopes, if mode == "all" { vec![0.0, 40.0, 0.0, 40.0] } else { vec![0.0, 45.0, 0.0, 45.0] });
        assert_eq!(s.model.guid(id), before.guid(id));
        let faces = s.model.roof_faces(r).unwrap();
        assert!(near(faces[0].1.at(r.boundary[0]), 3000.0 - 600.0 * tan(40.0)));
        let slopes = pitches(&s, id);
        assert!(near(slopes[0], tan(40.0)) && near(slopes[3], tan(if mode == "all" { 40.0 } else { 45.0 })));
        let edited = s.model.clone();
        let (opened, left) = crate::model::Model::read(&edited.to_json().unwrap()).unwrap();
        assert!(left.is_empty());
        assert_eq!(opened.roof_faces(r).unwrap(), faces);
        assert_eq!(opened.elements.get(wall), edited.elements.get(wall));
        assert_eq!(s.history().len(), history + 1);
        run(&mut s, "undo", json!({}));
        assert_eq!(*s.model, *before);
        run(&mut s, "redo", json!({}));
        assert_eq!(*s.model, *edited);
        fails(&mut s, "modify", json!({"id":id,"slope":50,"roof_slope_mode":"secret"}));
        fails(&mut s, "modify", json!({"id":id,"slope":50,"allow_eave_change":"yes"}));
    }
}

#[test]
fn roof_sketch_defines_slope_makes_a_shed_and_edits_in_one_history_step() {
    let mut s = Session::new();
    let id = run(&mut s, "roof", json!({"boundary": [[0,0],[3048,0],[3048,1219.2],[0,1219.2]], "slope": 20}))["id"].as_u64().unwrap();
    let wall = run(&mut s, "wall", json!({"points": [[1524,100],[1524,1119.2]], "attach_top": id}))["ids"][0].as_u64().unwrap();
    let before = s.model.clone();
    let mut lines = run(&mut s, "edit_boundary", json!({"id": id}))["sketch"].clone();
    for (i, line) in lines.as_array_mut().unwrap().iter_mut().enumerate() {
        line["defines_slope"] = json!(i == 0);
        line["slope"] = json!(26.56505117707799);
    }
    let steps = s.history().len();
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": lines}));
    assert_eq!(s.history().len(), steps + 1);
    assert_eq!(roof_of(&s, id).gables, vec![1, 2, 3]);
    let faces = s.model.roof_faces(roof_of(&s, id)).unwrap();
    assert_eq!(faces.len(), 1);
    let plane = faces[0].1;
    assert!(near(plane.at(P2(1524.0, 1219.2)) - plane.at(P2(1524.0, 0.0)), 609.6), "24 inches rise over 48 inches run, south edge low");
    assert!(near(top(&s, wall, 1524.0, 609.6), plane.at(P2(1524.0, 609.6))), "attached wall follows changed underside");
    let after = s.model.clone();
    run(&mut s, "undo", json!({}));
    assert_eq!(*s.model, *before);
    run(&mut s, "redo", json!({}));
    assert_eq!(*s.model, *after);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shed.bimcraft");
    run(&mut s, "save", json!({"path": path}));
    let mut reopened = Session::new();
    run(&mut reopened, "open", json!({"path": path}));
    assert_eq!(reopened.model.roof_faces(roof_of(&reopened, id)).unwrap(), faces);
    assert!(near(top(&reopened, wall, 1524.0, 609.6), plane.at(P2(1524.0, 609.6))));
    let read = run(&mut reopened, "edit_boundary", json!({"id": id}));
    for (i, line) in read["sketch"].as_array().unwrap().iter().enumerate() {
        assert_eq!(line["defines_slope"], json!(i == 0));
    }
    assert!(roof_of(&reopened, id).sketch.iter().all(|l| l.slope.is_none()));
    // Reactivate a former gable through the same command, retaining its independent pitch.
    let mut lines = read["sketch"].clone();
    lines[2]["defines_slope"] = json!(true);
    lines[2]["slope"] = json!(45);
    run(&mut reopened, "edit_boundary", json!({"id": id, "sketch": lines}));
    assert_eq!(roof_of(&reopened, id).gables, vec![1, 3]);
    let slopes = pitches(&reopened, id);
    assert_eq!(slopes.len(), 2);
    assert!(near(slopes[0], 0.5) && near(slopes[1], 1.0));
}

#[test]
fn roof_sketch_defines_slope_creates_a_shed_and_normalizes_automatic_gables() {
    let mut s = Session::new();
    let lines = json!([
        {"start": [0,0], "end": [8000,0], "defines_slope": true, "slope": 30},
        {"start": [8000,0], "end": [8000,6000], "defines_slope": false},
        {"start": [8000,6000], "end": [0,6000], "defines_slope": false},
        {"start": [0,6000], "end": [0,0], "defines_slope": false}
    ]);
    let id = run(&mut s, "roof", json!({"sketch": lines, "overhang": 100}))["id"].as_u64().unwrap();
    assert_eq!(roof_of(&s, id).gables, vec![1, 2, 3]);
    assert_eq!(s.model.roof_faces(roof_of(&s, id)).unwrap().len(), 1);
    assert_eq!(roof_of(&s, id).boundary[0], P2(-100.0, -100.0));
    let id = run(&mut s, "roof", json!({"boundary": rect(), "gable": true}))["id"].as_u64().unwrap();
    let mut lines = run(&mut s, "edit_boundary", json!({"id": id}))["sketch"].clone();
    assert_eq!(lines[1]["defines_slope"], json!(false));
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": lines}));
    assert!(roof_of(&s, id).gable, "an unchanged choice preserves automatic gables");
    lines[1]["defines_slope"] = json!(true);
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": lines}));
    assert!(!roof_of(&s, id).gable);
    assert_eq!(roof_of(&s, id).gables, vec![3]);
    let mut lines = run(&mut s, "edit_boundary", json!({"id": id}))["sketch"].clone();
    for l in lines.as_array_mut().unwrap() {
        l["defines_slope"] = json!(false);
    }
    let steps = s.history().len();
    assert!(fails(&mut s, "edit_boundary", json!({"id": id, "sketch": lines})).contains("none of its edges slopes"));
    assert_eq!(s.history().len(), steps, "invalid draft consumes no history");
}

#[test]
fn a_rectangle_with_two_edges_at_30_degrees_and_two_at_45_has_faces_at_those_pitches() {
    let mut s = Session::new();
    // South and north at 30°, east and west at 45°.
    let id = run(&mut s, "roof", json!({"boundary": rect(), "slope": 30, "slopes": [30, 45, 30, 45]}))["id"].as_u64().unwrap();
    let g = pitches(&s, id);
    let want = [tan(30.0), tan(30.0), tan(45.0), tan(45.0)];
    assert!(g.len() == 4 && g.iter().zip(want).all(|(a, b)| near(*a, b)), "{g:?}");
    // The eaves are level, so the slopes meet along their hips: the south and west faces are one height where they meet.
    let faces = s.model.roof_faces(roof_of(&s, id)).unwrap();
    let plane = |along_y: bool| {
        faces.iter().map(|(_, p)| *p).find(|p| {
            (p.g.length() - tan(if along_y { 30.0 } else { 45.0 })).abs() < 1e-9 && (p.g.1 > 1e-9) == along_y && (p.g.0 > 1e-9) != along_y
        })
    };
    let (south, west) = (plane(true).unwrap(), plane(false).unwrap());
    let hip = P2(500.0, 500.0 * tan(45.0) / tan(30.0));
    assert!(near(south.at(hip), west.at(hip)) && near(south.at(hip), 3000.0 + 500.0), "{} {}", south.at(hip), west.at(hip));
    // The ridge, where the 30° slopes meet, 3 m in from both of them.
    let ridge = 3000.0 + 3000.0 * tan(30.0) + 300.0 / 30f64.to_radians().cos();
    assert!(near(top(&s, id, 4000.0, 3000.0), ridge), "{}", top(&s, id, 4000.0, 3000.0));
    // And near the west end, 500 mm from the eave, the 45° slope.
    assert!(near(top(&s, id, 500.0, 3000.0), 3000.0 + 500.0 + 300.0 / 45f64.to_radians().cos()));
}

#[test]
fn a_roofs_slopes_are_changed_with_modify_and_zero_is_the_roofs_own() {
    let mut s = Session::new();
    let id = run(&mut s, "roof", json!({"boundary": rect(), "slope": 30}))["id"].as_u64().unwrap();
    assert!(roof_of(&s, id).slopes.is_empty(), "every edge at `slope`");
    let flat = pitches(&s, id);
    assert!(flat.iter().all(|g| near(*g, tan(30.0))), "{flat:?}");
    // Zero for an edge is the roof's slope, so a list of zeros is the roof as it was.
    run(&mut s, "modify", json!({"id": id, "slopes": [0, 0, 0, 0]}));
    assert_eq!(pitches(&s, id), flat);
    run(&mut s, "modify", json!({"id": id, "slopes": [0, 45, 0, 45]}));
    let g = pitches(&s, id);
    assert!(near(g[0], tan(30.0)) && near(g[3], tan(45.0)), "{g:?}");
    // Edges with none of their own follow the roof when its slope changes.
    run(&mut s, "modify", json!({"id": id, "slope": 20, "roof_slope_mode": "inherited"}));
    let g = pitches(&s, id);
    assert!(near(g[0], tan(20.0)) && near(g[1], tan(20.0)) && near(g[2], tan(45.0)), "{g:?}");
    // An empty list is every edge at `slope` again.
    run(&mut s, "modify", json!({"id": id, "slopes": []}));
    assert!(pitches(&s, id).iter().all(|g| near(*g, tan(20.0))));
}

#[test]
fn a_gable_edge_stays_upright_whatever_its_slope() {
    let mut s = Session::new();
    for slopes in [json!([]), json!([30, 60, 30, 60]), json!([0, 10, 0, 74])] {
        let id = run(&mut s, "roof", json!({"boundary": rect(), "slope": 30, "slopes": slopes, "gables": [1, 3]}))["id"].as_u64().unwrap();
        // Two slopes only, the 30° ones; the ridge runs out to the upright ends.
        let g = pitches(&s, id);
        assert!(g.len() == 2 && g.iter().all(|g| near(*g, tan(30.0))), "{slopes}: {g:?}");
        let ridge = 3000.0 + 3000.0 * tan(30.0) + 300.0 / 30f64.to_radians().cos();
        assert!(near(top(&s, id, 7999.0, 3000.0), ridge), "{slopes}");
    }
}

#[test]
fn a_list_of_the_wrong_length_or_a_slope_out_of_range_is_refused_saying_which_edge() {
    let mut s = Session::new();
    let e = fails(&mut s, "roof", json!({"boundary": rect(), "slope": 30, "slopes": [30, 45, 30]}));
    assert!(e.contains("slopes") && e.contains("3") && e.contains("4 edges"), "{e}");
    let id = run(&mut s, "roof", json!({"boundary": rect(), "slope": 30}))["id"].as_u64().unwrap();
    let e = fails(&mut s, "modify", json!({"id": id, "slopes": [30, 45, 30, 45, 30]}));
    assert!(e.contains("slopes") && e.contains("5") && e.contains("4 edges"), "{e}");
    let e = fails(&mut s, "modify", json!({"id": id, "slopes": [30, 80, 30, 30]}));
    assert!(e.contains("edge 1") && e.contains("75"), "{e}");
    let e = fails(&mut s, "modify", json!({"id": id, "slopes": [30, 30, -5, 30]}));
    assert!(e.contains("edge 2"), "{e}");
    let e = fails(&mut s, "modify", json!({"id": id, "slopes": [1e300, 30, 30, 30]}));
    assert!(e.contains("edge 0"), "{e}");
    let e = fails(&mut s, "modify", json!({"id": id, "slopes": "steep"}));
    assert!(e.contains("invalid type") && e.contains("sequence"), "{e}");
    // An extrusion has no footprint edges to give slopes to.
    let e = fails(
        &mut s,
        "roof",
        json!({"extrusion": {"line": [[0, 0], [4000, 0]], "profile": [[0, 0], [2000, 1000], [4000, 0]], "to": 3000}, "slopes": [30]}),
    );
    assert!(e.contains("slopes") && e.contains("extrusion"), "{e}");
}

#[test]
fn edges_are_numbered_on_through_the_courtyards() {
    let mut s = Session::new();
    let court = json!([[[2000, 2000], [6000, 2000], [6000, 4000], [2000, 4000]]]);
    let e = fails(&mut s, "roof", json!({"boundary": rect(), "courtyards": court, "slope": 30, "slopes": [30, 30, 30, 30]}));
    assert!(e.contains("8 edges"), "{e}");
    // The courtyard's south edge, number 4, at 45°.
    let id = run(&mut s, "roof", json!({"boundary": rect(), "courtyards": court, "slope": 30, "slopes": [0, 0, 0, 0, 45, 0, 0, 0]}))["id"]
        .as_u64()
        .unwrap();
    let g = pitches(&s, id);
    assert_eq!(g.len(), 8);
    assert_eq!(g.iter().filter(|g| near(**g, tan(45.0))).count(), 1, "{g:?}");
    assert_eq!(g.iter().filter(|g| near(**g, tan(30.0))).count(), 7, "{g:?}");
}

#[test]
fn a_roof_with_slopes_is_saved_and_opened_in_the_current_format() {
    let mut s = Session::new();
    let id = run(&mut s, "roof", json!({"boundary": rect(), "slope": 30, "slopes": [30, 45, 30, 45]}))["id"].as_u64().unwrap();
    let mut v: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(v["format"], crate::model::FORMAT);
    let guid = s.model.guid(id).to_string();
    let saved = v["elements"].as_object().unwrap().values().find(|e| e["guid"] == json!(guid)).unwrap().clone();
    assert_eq!(saved["slopes"], json!([30.0, 45.0, 30.0, 45.0]));
    // Read as it was written, with nothing left out.
    let (m, left_out) = crate::model::Model::read(&v.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(m.elements.get(id), s.model.elements.get(id));
    // A roof of an older file has none, and every edge slopes at the roof's.
    let key = v["elements"].as_object().unwrap().iter().find(|(_, e)| e["guid"] == json!(guid)).map(|(k, _)| k.clone()).unwrap();
    v["elements"][&key].as_object_mut().unwrap().remove("slopes");
    v["format"] = json!(14);
    let (m, left_out) = crate::model::Model::read(&v.to_string()).unwrap();
    assert!(left_out.is_empty() && m.format == crate::model::FORMAT, "{left_out:?}");
    let Some(Element::Roof(r)) = m.elements.get(id) else { panic!() };
    assert!(r.slopes.is_empty());
}

#[test]
fn editing_a_roofs_boundary_keeps_the_slope_of_an_edge_that_stays_or_is_cut_in_two() {
    let mut s = Session::new();
    let id = run(&mut s, "roof", json!({"boundary": rect(), "slope": 30, "slopes": [30, 45, 30, 45]}))["id"].as_u64().unwrap();
    // Edit Boundary hands the lines back with the slope each edge has.
    let now = run(&mut s, "edit_boundary", json!({"id": id}));
    let given: Vec<Option<f64>> = now["sketch"].as_array().unwrap().iter().map(|l| l.get("slope").and_then(Value::as_f64)).collect();
    assert_eq!(given, [Some(30.0), Some(45.0), Some(30.0), Some(45.0)], "{now}");
    // The north edge cut in two lines: both halves keep its slope, and the east and west edges theirs.
    let lines = json!([
        [[0, 0], [8000, 0]],
        [[8000, 0], [8000, 6000]],
        [[8000, 6000], [4000, 6000]],
        [[4000, 6000], [0, 6000]],
        [[0, 6000], [0, 0]]
    ]);
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": lines}));
    assert_eq!(roof_of(&s, id).slopes, [30.0, 45.0, 30.0, 30.0, 45.0]);
    // The south edge moved: a new edge is the roof's, the north edge stays.
    run(&mut s, "undo", json!({}));
    let lines = json!([[[0, -1000], [8000, -1000]], [[8000, -1000], [8000, 6000]], [[8000, 6000], [0, 6000]], [[0, 6000], [0, -1000]]]);
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": lines}));
    assert_eq!(roof_of(&s, id).slopes, [0.0, 0.0, 30.0, 0.0]);
}

#[test]
fn a_sketch_line_gives_its_edges_a_slope_and_none_of_it_is_kept_in_the_roofs_sketch() {
    let mut s = Session::new();
    let line = |a: [i32; 2], b: [i32; 2], slope: Value| json!({"start": a, "end": b, "slope": slope});
    // A new roof drawn as lines: the east and west lines at 45°; a line with no slope is the roof's.
    let lines = json!([
        {"start": [0, 0], "end": [8000, 0]},
        line([8000, 0], [8000, 6000], json!(45)),
        {"start": [8000, 6000], "end": [0, 6000]},
        line([0, 6000], [0, 0], json!(45)),
    ]);
    let id = run(&mut s, "roof", json!({"sketch": lines, "slope": 30}))["id"].as_u64().unwrap();
    assert_eq!(roof_of(&s, id).slopes, [0.0, 45.0, 0.0, 45.0]);
    assert!(roof_of(&s, id).sketch.iter().all(|l| l.slope.is_none()), "the roof's slopes are its own: {:?}", roof_of(&s, id).sketch);
    // Edited: the east line 50°, the west line sent back to the roof's with a slope of 0, which is not "no slope given".
    let lines = json!([
        {"start": [0, 0], "end": [8000, 0]},
        line([8000, 0], [8000, 6000], json!(50)),
        {"start": [8000, 6000], "end": [0, 6000]},
        line([0, 6000], [0, 0], json!(0)),
    ]);
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": lines}));
    assert_eq!(roof_of(&s, id).slopes, [0.0, 50.0, 0.0, 0.0]);
    // Lines that give no slope leave the edges theirs.
    let plain = json!([[[0, 0], [8000, 0]], [[8000, 0], [8000, 6000]], [[8000, 6000], [0, 6000]], [[0, 6000], [0, 0]]]);
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": plain}));
    assert_eq!(roof_of(&s, id).slopes, [0.0, 50.0, 0.0, 0.0]);
    // A slope out of range is refused, saying which edge.
    let e = fails(
        &mut s,
        "edit_boundary",
        json!({"id": id, "sketch": [line([0, 0], [8000, 0], json!(90)), {"start": [8000, 0], "end": [8000, 6000]}, {"start": [8000, 6000], "end": [0, 6000]}, {"start": [0, 6000], "end": [0, 0]}]}),
    );
    assert!(e.contains("edge 0") && e.contains("75"), "{e}");
    // Only a roof has edges to slope: a floor's sketch is refused a line with one.
    let e = fails(&mut s, "floor", json!({"sketch": lines}));
    assert!(e.contains("slope") && e.contains("roof"), "{e}");
}

#[test]
fn a_roof_whose_faces_cannot_be_found_says_its_area_is_unknown() {
    let mut s = Session::new();
    let id = run(&mut s, "roof", json!({"boundary": rect()}))["id"].as_u64().unwrap();
    let mut m = (*s.model).clone();
    let Some(Element::Roof(r)) = m.elements.get_mut(id) else { panic!("no roof {id}") };
    r.gables = vec![99];
    let warnings = m.warnings();
    assert!(warnings.iter().any(|w| w.contains(&format!("roof {id}")) && w.contains("faces")), "{warnings:?}");
    assert!(m.quantities(id).is_none(), "no area is known");
}

#[test]
fn independent_pitches_keep_net_surface_and_plan_quantities_distinct_through_history_and_reopen() {
    let mut s = Session::new();
    let pitch = 0.5_f64.atan().to_degrees();
    let id = run(
        &mut s,
        "roof",
        json!({"boundary": rect(), "slope": pitch, "slopes": [0, 0, 45, 0], "gables": [1, 3], "overhang": 0,
            "openings": [[[1000, 1000], [2000, 1000], [2000, 2000], [1000, 2000]]]}),
    )["id"]
        .as_u64()
        .unwrap();
    let check = |s: &mut Session, rise: f64| {
        // The ridge divides the 6 m span where the two heights meet. The 1 m² skylight is on the south plane.
        let south_run = 6.0 / (1.0 + rise);
        let south_factor = (1.0 + rise * rise).sqrt();
        let surface = 8.0 * (south_run * south_factor + (6.0 - south_run) * 2.0_f64.sqrt()) - south_factor;
        let q = s.model.quantities(id).unwrap();
        assert!(near(q.plan.unwrap() / 1e6, 47.0));
        assert!(near(q.areas.net / 1e6, surface));
        assert!(near(q.areas.openings / 1e6, south_factor));
        let e = run(s, "elements", json!({"category": "roof"}));
        let e = e["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).unwrap();
        assert_eq!(e["plan_area_m2"], json!(47.0));
        assert_eq!(e["area_m2"], json!((surface * 100.0).round() / 100.0));
        assert_eq!(e["openings_area_m2"], json!((south_factor * 100.0).round() / 100.0));
    };
    check(&mut s, 0.5);
    run(&mut s, "modify", json!({"id": id, "slopes": [(2.0_f64 / 3.0).atan().to_degrees(), 0, 45, 0]}));
    check(&mut s, 2.0 / 3.0);
    run(&mut s, "undo", json!({}));
    check(&mut s, 0.5);
    run(&mut s, "redo", json!({}));
    check(&mut s, 2.0 / 3.0);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("independent-pitches.bimcraft");
    run(&mut s, "save", json!({"path": path}));
    run(&mut s, "open", json!({"path": path}));
    check(&mut s, 2.0 / 3.0);
}

#[test]
fn a_roof_edge_without_a_slope_raises_no_plane_and_a_sheds_high_edge_is_level() {
    let mut s = Session::new();
    // Only the south edge slopes: the other three raise none, so the roof is a shed up to its high north edge.
    let id = run(&mut s, "roof", json!({"boundary": rect(), "slope": 30, "no_slope": [1, 2, 3]}))["id"].as_u64().unwrap();
    assert_eq!(roof_of(&s, id).no_slope, [1, 2, 3]);
    let g = pitches(&s, id);
    assert!(g.len() == 1 && near(g[0], tan(30.0)), "{g:?}");
    // The north edge, the high one, is level: the same height at both its ends.
    let high = 3000.0 + 5999.0 * tan(30.0) + 300.0 / 30f64.to_radians().cos();
    assert!(near(top(&s, id, 100.0, 5999.0), high), "{}", top(&s, id, 100.0, 5999.0));
    assert!(near(top(&s, id, 7900.0, 5999.0), high), "{}", top(&s, id, 7900.0, 5999.0));
}

#[test]
fn an_edge_is_a_gable_or_without_a_slope_never_both_and_the_list_is_checked() {
    let mut s = Session::new();
    let e = fails(&mut s, "roof", json!({"boundary": rect(), "slope": 30, "gables": [1], "no_slope": [1]}));
    assert!(e.contains("no_slope") && e.contains("edge 1"), "{e}");
    let id = run(&mut s, "roof", json!({"boundary": rect(), "slope": 30, "no_slope": [2]}))["id"].as_u64().unwrap();
    let e = fails(&mut s, "modify", json!({"id": id, "gables": [2]}));
    assert!(e.contains("no_slope") && e.contains("edge 2"), "{e}");
    let e = fails(&mut s, "modify", json!({"id": id, "no_slope": [2, 2]}));
    assert!(e.contains("twice"), "{e}");
    let e = fails(&mut s, "modify", json!({"id": id, "no_slope": [9]}));
    assert!(e.contains('9') && e.contains("4 edges"), "{e}");
    let e = fails(&mut s, "modify", json!({"id": id, "no_slope": [2], "slopes": [0, 0, 30, 0]}));
    assert!(e.contains("edge 2") && e.contains("no_slope"), "{e}");
    let e = fails(
        &mut s,
        "roof",
        json!({"extrusion": {"line": [[0, 0], [4000, 0]], "profile": [[0, 0], [2000, 1000], [4000, 0]], "to": 3000}, "no_slope": [0]}),
    );
    assert!(e.contains("no_slope") && e.contains("extrusion"), "{e}");
}

#[test]
fn no_slope_is_saved_and_opened_in_the_current_format() {
    let mut s = Session::new();
    let id = run(&mut s, "roof", json!({"boundary": rect(), "slope": 30, "no_slope": [1, 3]}))["id"].as_u64().unwrap();
    let mut v: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(v["format"], crate::model::FORMAT);
    let guid = s.model.guid(id).to_string();
    let saved = v["elements"].as_object().unwrap().values().find(|e| e["guid"] == json!(guid)).unwrap().clone();
    assert_eq!(saved["no_slope"], json!([1, 3]));
    let (m, left_out) = crate::model::Model::read(&v.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(m.elements.get(id), s.model.elements.get(id));
    let key = v["elements"].as_object().unwrap().iter().find(|(_, e)| e["guid"] == json!(guid)).map(|(k, _)| k.clone()).unwrap();
    v["elements"][&key].as_object_mut().unwrap().remove("no_slope");
    v["format"] = json!(21);
    let (m, left_out) = crate::model::Model::read(&v.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let Some(Element::Roof(r)) = m.elements.get(id) else { panic!() };
    assert!(r.no_slope.is_empty());
}

/// Each face's top plane: its underside's plane raised by the roof's plumb rise there (its thickness square to the slope).
fn top_planes(s: &Session, id: u64) -> Vec<crate::walls::Plane> {
    let r = roof_of(s, id);
    s.model.roof_faces(r).unwrap().into_iter().map(|(_, p)| crate::walls::Plane { z: p.z + s.model.roof_rise(r, &p), ..p }).collect()
}

/// Roof `id`'s top over a point, as the 3D view's solids stand: made once, asked many times.
fn tops(s: &Session, id: u64) -> impl Fn(P2) -> f64 {
    let id = s.model.elements.id(id).unwrap();
    let solids: Vec<_> = crate::view3d::solids(&s.model).into_iter().filter(|x| x.owner() == id).collect();
    move |q| solids.iter().filter(|x| x.over(q)).map(|x| x.z_at(q).1).fold(f64::NAN, f64::max)
}

/// The largest step in roof `id`'s top along the line from (`x0`, `y0`) to (`x1`, `y1`), sampled every `step` mm, less what
/// its steepest slope climbs in a step: a top in one piece has none.
fn worst_step(s: &Session, id: u64, (x0, y0): (f64, f64), (x1, y1): (f64, f64), step: f64) -> f64 {
    let steepest = top_planes(s, id).iter().map(|p| p.g.length()).fold(0.0, f64::max);
    let n = (P2(x0, y0).dist(P2(x1, y1)) / step).ceil() as usize;
    let top = tops(s, id);
    let at = |k: usize| {
        let f = k as f64 / n as f64;
        top(P2(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f))
    };
    let heights: Vec<f64> = (0..=n).map(at).collect();
    assert!(heights.iter().all(|z| z.is_finite()), "the roof covers the line from ({x0}, {y0}) to ({x1}, {y1})");
    heights.windows(2).map(|w| (w[1] - w[0]).abs() - steepest * step).fold(f64::NEG_INFINITY, f64::max)
}

/// Issue 918: a hip end steeper than the roof's sides. Each face is its thickness square to its own slope, so the steeper
/// one stands taller plumb; cut plumb on the line the undersides meet along, it stood a spike over the ridge and the hips.
/// Mitred, the faces' tops meet where they cross, as their undersides do: the top is every top plane's lowest.
#[test]
fn faces_of_different_slopes_meet_mitred_at_the_ridge_and_hips_with_no_spike() {
    let mut s = Session::new();
    // A 10 by 6 m rectangle: its sides at 52.4°, its east end hipped at 55°, its west end a gable.
    let id = run(
        &mut s,
        "roof",
        json!({"boundary":[[0,0],[10000,0],[10000,6000],[0,6000]], "slope":52.4, "slopes":[52.4,55,52.4,0], "gables":[3]}),
    )["id"]
        .as_u64()
        .unwrap();
    let (planes, top) = (top_planes(&s, id), tops(&s, id));
    let mut worst: f64 = 0.0;
    for i in 1..100 {
        for j in 1..60 {
            let (x, y) = (f64::from(i) * 100.0 + 0.37, f64::from(j) * 100.0 + 0.21);
            let lowest = planes.iter().map(|p| p.at(P2(x, y))).fold(f64::INFINITY, f64::min);
            worst = worst.max((top(P2(x, y)) - lowest).abs());
        }
    }
    assert!(worst < 1e-6, "the top stands {worst} mm off the lowest top plane");
    // Across the ridge, the hip and where they meet, the top runs on with no step.
    for (from, to) in [((7000.0, 2900.0), (7000.0, 3100.0)), ((9000.0, 1000.0), (8800.0, 1200.0)), ((8200.0, 2900.0), (8400.0, 3100.0))] {
        let step = worst_step(&s, id, from, to, 0.5);
        assert!(step < 1e-6, "a {step} mm step from {from:?} to {to:?}");
    }
    // Its slopes keep their areas; only the sliver along the ridge that stood over the shallower side is gone.
    let r = roof_of(&s, id);
    let plain: f64 = s.model.roof_faces(r).unwrap().iter().map(|(l, p)| crate::geom::area(&l[0]).abs() * s.model.roof_rise(r, p)).sum();
    let volume = s.model.quantities(id).unwrap().volume;
    assert!(volume < plain && volume > plain * 0.999, "{volume} against {plain}");
}

/// The same where a valley takes two faces of different slopes: mitred, they fill the notch a plumb cut left between them.
#[test]
fn faces_of_different_slopes_meet_mitred_in_a_valley_with_no_notch() {
    let mut s = Session::new();
    // An L: 10 m along the south, 4 m wide, its west wing 4 m wide running 10 m north. Its edges go round from the south:
    // the west wing's inner side, edge 3, is the steep one.
    let boundary = json!([[0, 0], [10000, 0], [10000, 4000], [4000, 4000], [4000, 10000], [0, 10000]]);
    let id = run(&mut s, "roof", json!({"boundary":boundary, "slope":30, "slopes":[30,30,30,50,30,30]}))["id"].as_u64().unwrap();
    // The valley runs in from the inside corner (4000, 4000) to the south-west, nearer the steeper edge: it crosses
    // y = 3700 about x = 3855.
    let step = worst_step(&s, id, (3950.0, 3700.0), (3600.0, 3700.0), 0.25);
    assert!(step < 1e-6, "a {step} mm step across the valley");
}

/// Faces all of one slope stand their thickness alike, so their tops already meet over their undersides' lines: nothing in
/// them is cut.
#[test]
fn a_roof_of_one_slope_keeps_one_piece_for_each_face() {
    let mut s = Session::new();
    let id = run(&mut s, "roof", json!({"boundary":rect(), "slope":35}))["id"].as_u64().unwrap();
    let r = roof_of(&s, id);
    let prisms = s.model.roof_prisms(r);
    assert_eq!(prisms.len(), s.model.roof_faces(r).unwrap().len());
    assert!(prisms.iter().all(|(_, bottom, top)| bottom.g == top.g));
}

/// A thick roof's edges move out far (`Model::roof_tops`): past a short edge between two reflex corners, a narrow notch's
/// sides cross and fold its moved footprint over itself, which no skeleton can take. Such a roof is cut plumb, as before:
/// it builds, covers its footprint and no more, and holds what a plumb cut holds.
#[test]
fn a_thick_roof_over_a_narrow_notch_falls_back_to_the_plumb_cut() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "roof", "name": "Thick", "layers": [{"function": "structure", "material": "Timber", "thickness": 600}]}),
    );
    // A 10 by 6 m rectangle with a notch 200 mm wide and 2 m deep in from its north side; the notch's sides at 45°, the rest at
    // 30°. Each edge moves out 600 mm over the sine of its slope, 850 mm or more: the notch's sides cross.
    let boundary = json!([[0, 0], [10000, 0], [10000, 6000], [5100, 6000], [5100, 4000], [4900, 4000], [4900, 6000], [0, 6000]]);
    let id = run(&mut s, "roof", json!({"boundary":boundary, "type":"Thick", "slope":30, "slopes":[30,30,30,45,45,45,30,30]}))["id"]
        .as_u64()
        .unwrap();
    let r = roof_of(&s, id);
    assert!(s.model.roof_tops(r).is_none(), "a moved footprint that folds over itself has no top of its own");
    let q = s.model.quantities(id).unwrap();
    assert!(near(q.plan.unwrap(), 10000.0 * 6000.0 - 200.0 * 2000.0), "{:?}", q.plan);
    let plain: f64 = s.model.roof_faces(r).unwrap().iter().map(|(l, p)| crate::geom::area(&l[0]).abs() * s.model.roof_rise(r, p)).sum();
    assert!((q.volume - plain).abs() < plain * 1e-9, "{} against {plain}", q.volume);
}
