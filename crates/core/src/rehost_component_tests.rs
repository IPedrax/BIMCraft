//! Pick New Host for a component of a work plane-based family: `pick_new_host {id, host, at?}` puts it on another face,
//! reference plane or level at the point given, keeping all else of it; what it refuses, and that a refusal changes nothing;
//! the voids, tags and dimensions that follow it; and the pick itself in a plan and in the 3D view.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::face_void_tests::{id_of, ifc, run, triangles, voided};
use crate::geom::P2;
use crate::graphics::Look;
use crate::model::{Component, Element, FaceRole, HostRef, Id};
use crate::view3d::{Camera, P3, Scene};

const SIN30: f64 = 0.5;
const COS30: f64 = 0.866_025_403_784_438_6;

fn near(a: P3, b: P3) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

fn face(element: Id, face: &str) -> Value {
    json!({"face": {"element": element, "face": face}})
}

/// A light: a box 400 by 300, 100 tall over its insertion point, work plane-based, with an instance length.
fn light(s: &mut Session, always_vertical: bool) {
    run(
        s,
        "family",
        json!({"name": "Light", "category": "generic", "types": {"A": {}, "B": {}},
               "options": {"work_plane_based": true, "always_vertical": always_vertical},
               "parameters": [{"name": "Depth", "instance": true, "value": 100}],
               "forms": [{"profile": [[-200, -150], [200, -150], [200, 150], [-200, 150]], "to": "Depth"}]}),
    );
}

/// A floor 6000 by 4000 whose top is 500 up.
fn floor(s: &mut Session) -> Id {
    id_of(&run(s, "floor", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "offset": 500})))
}

/// A wall 200 thick and 3000 tall; east, its exterior to the north.
fn wall(s: &mut Session, from: [f64; 2], to: [f64; 2]) -> Id {
    run(s, "wall", json!({"points": [from, to], "height": 3000}))["ids"][0].as_u64().unwrap()
}

fn put(s: &mut Session, params: Value) -> Id {
    let mut p = json!({"family": "Light", "type": "A"});
    p.as_object_mut().unwrap().extend(params.as_object().unwrap().clone());
    id_of(&run(s, "component", p))
}

fn component(s: &Session, id: Id) -> &Component {
    match s.model.elements.get(id) {
        Some(Element::Component(c)) => c,
        other => panic!("{id} is no component: {other:?}"),
    }
}

/// Its insertion point.
fn point(s: &Session, id: Id) -> P3 {
    s.model.component_placement(component(s, id)).insertion
}

fn axes(s: &Session, id: Id) -> [P3; 3] {
    s.model.component_placement(component(s, id)).axes
}

fn hosted_on(s: &Session, id: Id) -> Option<(Id, FaceRole)> {
    match component(s, id).host.map(|h| h.host) {
        Some(HostRef::Face { element, face }) => Some((s.model.elements.id(element).unwrap(), face)),
        _ => None,
    }
}

/// What a rehost keeps: the component with its place taken out.
fn kept(c: &Component) -> Component {
    Component { host: None, at: P2(0.0, 0.0), offset: 0.0, ..c.clone() }
}

fn refused(s: &mut Session, params: Value, message: &str) {
    let before = Arc::clone(&s.model);
    let history: Vec<_> = s.history().into_iter().map(str::to_owned).collect();
    let e = match s.execute("pick_new_host", &params) {
        Ok(r) => panic!("{params} should have been refused, and did {r}"),
        Err(e) => e,
    };
    assert!(e.contains(message), "{params}: {e}; wanted {message}");
    assert!(Arc::ptr_eq(&before, &s.model), "refusal changes no model");
    assert_eq!(s.history(), history);
}

#[test]
fn rehost_moves_a_component_from_a_floor_to_a_walls_side_and_keeps_the_rest() {
    let mut s = Session::new();
    light(&mut s, false);
    let f = floor(&mut s);
    let w = wall(&mut s, [0.0, 6000.0], [6000.0, 6000.0]);
    run(&mut s, "parameter", json!({"name": "Owner Note", "categories": ["component"]}));
    let c = put(
        &mut s,
        json!({"at": [2000, 1000], "host": face(f, "top"), "offset": 40, "angle": 30, "mirrored": true, "params": {"Depth": 250}}),
    );
    run(&mut s, "modify", json!({"id": c, "params": {"Owner Note": "keep me"}}));
    let (guid, before) = (s.model.guid(c), component(&s, c).clone());
    let steps = s.history().len();
    let r = run(&mut s, "pick_new_host", json!({"id": guid, "host": face(w, "interior"), "at": [2500, 5900, 1200]}));
    assert_eq!(r["id"], json!(c));
    assert_eq!(s.history().len(), steps + 1);
    let after = component(&s, c).clone();
    assert_eq!((s.model.guid(c), kept(&after)), (guid, kept(&before)));
    assert_eq!(after.params["Owner Note"], json!("keep me"));
    assert_eq!(after.host.map(|h| h.offset), Some(40.0));
    assert_eq!(hosted_on(&s, c), Some((w, FaceRole::Interior)));
    // At the point given, lifted by its Offset from Host along the wall's normal, which is its z.
    assert!(near(point(&s, c), [2500.0, 5860.0, 1200.0]), "{:?}", point(&s, c));
    assert!(near(axes(&s, c)[2], [0.0, -1.0, 0.0]));
    run(&mut s, "undo", json!({}));
    assert_eq!(component(&s, c), &before);
    run(&mut s, "redo", json!({}));
    assert_eq!(component(&s, c), &after);
    // Saved and read back the same.
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("rehosted.bimc");
    run(&mut s, "save", json!({"path": path}));
    let mut read = Session::new();
    run(&mut read, "open", json!({"path": path}));
    assert_eq!((read.model.guid(c), component(&read, c)), (guid, &after));
}

#[test]
fn rehost_goes_between_levels_planes_and_faces_as_edit_work_plane_does_and_to_the_point_given() {
    let hosts = |s: &mut Session| -> Vec<(Value, Value, P3)> {
        light(s, false);
        let f = floor(s);
        let w = wall(s, [0.0, 0.0], [6000.0, 0.0]);
        let ramp = run(s, "reference_plane", json!({"name": "Ramp", "start": [0, 0, 0], "end": [10000, 0, 0], "up": [0, COS30, SIN30]}));
        let side = run(s, "reference_plane", json!({"name": "Side", "start": [0, 3000, 0], "end": [9000, 3000, 0]}));
        vec![
            (json!({"level": "Level 2"}), json!([1000, 1500]), [1000.0, 1500.0, s.model.levels()[1].1.elevation]),
            (json!({"plane": id_of(&ramp)}), json!([1000, 1500]), [1000.0, 1500.0, 1500.0 * SIN30 / COS30]),
            (json!({"plane": id_of(&side)}), json!([1000, 3000, 800]), [1000.0, 3000.0, 800.0]),
            (face(f, "top"), json!([1000, 1500]), [1000.0, 1500.0, 500.0]),
            (face(f, "bottom"), json!([1000, 1500]), [1000.0, 1500.0, 300.0]),
            (face(w, "exterior"), json!([1000, 100, 700]), [1000.0, 100.0, 700.0]),
        ]
    };
    let count = hosts(&mut Session::new()).len();
    for from in 0..count {
        for to in 0..count {
            let mut s = Session::new();
            let all = hosts(&mut s);
            let c = put(&mut s, json!({"at": [3000, 2000]}));
            run(&mut s, "pick_new_host", json!({"id": c, "host": all[from].0, "at": all[from].1}));
            assert!(near(point(&s, c), all[from].2), "on {}: {:?}", all[from].0, point(&s, c));
            run(&mut s, "pick_new_host", json!({"id": c, "host": all[to].0, "at": all[to].1}));
            assert!(near(point(&s, c), all[to].2), "{} to {}: {:?}", all[from].0, all[to].0, point(&s, c));
            if from == to {
                continue;
            }
            // With no point, as Edit Work Plane: the nearest place on it.
            run(&mut s, "undo", json!({}));
            run(&mut s, "pick_new_host", json!({"id": c, "host": all[to].0}));
            let mine = component(&s, c).clone();
            run(&mut s, "undo", json!({}));
            run(&mut s, "edit_work_plane", json!({"ids": [c], "host": all[to].0}));
            assert_eq!(component(&s, c), &mine, "{} to {}", all[from].0, all[to].0);
        }
    }
    // A level becomes its Schedule Level; a face leaves it as it is.
    let mut s = Session::new();
    let all = hosts(&mut s);
    let c = put(&mut s, json!({"at": [3000, 2000]}));
    let (one, two) = (component(&s, c).level, s.model.guid(s.model.levels()[1].0));
    run(&mut s, "pick_new_host", json!({"id": c, "host": all[3].0, "at": all[3].1}));
    assert_eq!(component(&s, c).level, one);
    run(&mut s, "pick_new_host", json!({"id": c, "host": all[0].0, "at": all[0].1}));
    assert_eq!((component(&s, c).level, component(&s, c).offset, component(&s, c).host), (two, 0.0, None));
}

#[test]
fn rehost_takes_the_other_side_of_a_wall_and_another_slope_of_a_roof() {
    let mut s = Session::new();
    light(&mut s, false);
    let w = wall(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let c = put(&mut s, json!({"at": [2000, 100, 1000], "host": face(w, "exterior")}));
    run(&mut s, "pick_new_host", json!({"id": c, "host": face(w, "interior"), "at": [2000, -100, 1000]}));
    assert!(near(point(&s, c), [2000.0, -100.0, 1000.0]) && near(axes(&s, c)[2], [0.0, -1.0, 0.0]));
    let r = id_of(&run(&mut s, "roof", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "overhang": 0})));
    run(&mut s, "pick_new_host", json!({"id": c, "host": face(r, "top"), "at": [4000, 1000]}));
    let south = point(&s, c);
    assert!(near(axes(&s, c)[2], [0.0, -SIN30, COS30]), "{:?}", axes(&s, c)[2]);
    // The same face `top`, another slope: a change all the same.
    let steps = s.history().len();
    run(&mut s, "pick_new_host", json!({"id": c, "host": face(r, "top"), "at": [4000, 5000]}));
    assert_eq!(s.history().len(), steps + 1);
    assert!(near(point(&s, c), [4000.0, 5000.0, south[2]]), "{:?} {south:?}", point(&s, c));
    assert!(near(axes(&s, c)[2], [0.0, SIN30, COS30]), "{:?}", axes(&s, c)[2]);
}

#[test]
fn rehost_to_the_same_place_is_no_step() {
    let mut s = Session::new();
    light(&mut s, true);
    let f = floor(&mut s);
    let on_face = put(&mut s, json!({"at": [2000, 1000], "host": face(f, "top"), "offset": 30}));
    let on_level = put(&mut s, json!({"at": [3000, 1000]}));
    let before = Arc::clone(&s.model);
    let steps = s.history().len();
    for params in [
        json!({"id": on_face, "host": face(f, "top"), "at": [2000, 1000]}),
        json!({"id": on_face, "host": face(f, "top")}),
        json!({"id": on_level, "host": {"level": "Level 1"}, "at": [3000, 1000]}),
        json!({"id": on_level, "host": {"level": "Level 1"}}),
    ] {
        assert!(run(&mut s, "pick_new_host", params.clone())["id"].is_u64());
        assert!(Arc::ptr_eq(&before, &s.model), "{params}");
        assert_eq!(s.history().len(), steps, "{params}");
    }
}

#[test]
fn rehost_makes_it_follow_the_new_host_and_leaves_the_old_one() {
    let mut s = Session::new();
    light(&mut s, true);
    let f = floor(&mut s);
    let w = wall(&mut s, [0.0, 6000.0], [6000.0, 6000.0]);
    let c = put(&mut s, json!({"at": [2000, 1000], "host": face(f, "top")}));
    run(&mut s, "pick_new_host", json!({"id": c, "host": face(w, "exterior"), "at": [2500, 6100, 1200]}));
    let at = point(&s, c);
    run(&mut s, "modify", json!({"id": f, "offset": 900}));
    assert!(near(point(&s, c), at), "the old host moves nothing");
    run(&mut s, "move", json!({"ids": [w], "by": [300, 500]}));
    assert!(near(point(&s, c), [2800.0, 6600.0, 1200.0]), "{:?}", point(&s, c));
    let ty = s.model.wall(w).unwrap().type_name.clone();
    run(&mut s, "type", json!({"category": "wall", "name": ty, "thickness": 400}));
    assert!(near(point(&s, c), [2800.0, 6700.0, 1200.0]), "thicker: {:?}", point(&s, c));
    run(&mut s, "delete", json!({"ids": [f]}));
    assert!(s.model.elements.get(c).is_some(), "the old host deleted leaves it");
    run(&mut s, "delete", json!({"ids": [w]}));
    assert!(s.model.elements.get(c).is_none(), "the new one takes it along");
}

#[test]
fn rehost_keeps_the_angle_from_the_new_face_mirrored_or_not() {
    for always_vertical in [true, false] {
        for mirrored in [true, false] {
            let mut s = Session::new();
            light(&mut s, always_vertical);
            let f = floor(&mut s);
            // A wall heading north: its exterior faces west, and its level direction there, seen from outside, runs south.
            let w = wall(&mut s, [9000.0, 0.0], [9000.0, 6000.0]);
            let c = put(&mut s, json!({"at": [2000, 1000], "host": face(f, "top"), "angle": 25, "mirrored": mirrored}));
            run(&mut s, "pick_new_host", json!({"id": c, "host": face(w, "exterior"), "at": [8900, 2000, 1500]}));
            assert_eq!((component(&s, c).angle, component(&s, c).mirrored), (25.0, mirrored));
            let (sin, cos) = 25f64.to_radians().sin_cos();
            let [x, _, z] = axes(&s, c);
            if always_vertical {
                assert!(near(z, [0.0, 0.0, 1.0]) && near(x, [sin, -cos, 0.0]), "{x:?} {z:?}");
            } else {
                assert!(near(z, [-1.0, 0.0, 0.0]) && near(x, [0.0, -cos, sin]), "{x:?} {z:?}");
            }
            // Onto a floor sloped 20 degrees, rising east: from east again, tilted with it unless Always Vertical.
            let g = id_of(&run(
                &mut s,
                "floor",
                json!({"boundary": [[0, 9000], [6000, 9000], [6000, 13000], [0, 13000]], "slope": 20, "arrow": [[0, 11000], [6000, 11000]]}),
            ));
            run(&mut s, "pick_new_host", json!({"id": c, "host": face(g, "top"), "at": [3000, 11000]}));
            let (sin20, cos20) = 20f64.to_radians().sin_cos();
            let [x, _, z] = axes(&s, c);
            if always_vertical {
                assert!(near(z, [0.0, 0.0, 1.0]) && near(x, [cos, sin, 0.0]), "{x:?} {z:?}");
            } else {
                assert!(near(z, [-sin20, 0.0, cos20]) && near(x, [cos * cos20, sin, cos * sin20]), "{x:?} {z:?}");
            }
            assert_eq!((component(&s, c).angle, component(&s, c).mirrored), (25.0, mirrored));
        }
    }
}

#[test]
fn rehost_keeps_the_offset_from_a_face_and_drops_the_height_over_a_level() {
    let mut s = Session::new();
    light(&mut s, true);
    let f = floor(&mut s);
    let w = wall(&mut s, [0.0, 6000.0], [6000.0, 6000.0]);
    let c = put(&mut s, json!({"at": [2000, 1000], "offset": 700}));
    run(&mut s, "pick_new_host", json!({"id": c, "host": face(f, "bottom"), "at": [2000, 1000]}));
    assert_eq!(component(&s, c).host.map(|h| h.offset), Some(0.0));
    run(&mut s, "modify", json!({"id": c, "offset_from_host": 60}));
    assert!(near(point(&s, c), [2000.0, 1000.0, 240.0]), "down from the underside: {:?}", point(&s, c));
    run(&mut s, "pick_new_host", json!({"id": c, "host": face(w, "exterior"), "at": [2000, 6100, 900]}));
    assert!(near(point(&s, c), [2000.0, 6160.0, 900.0]), "out of the wall: {:?}", point(&s, c));
}

#[test]
fn rehost_refuses_what_a_component_cannot_stand_on_and_changes_nothing() {
    let mut s = Session::new();
    light(&mut s, true);
    let f = floor(&mut s);
    let w = wall(&mut s, [0.0, 6000.0], [6000.0, 6000.0]);
    let ceiling = id_of(&run(
        &mut s,
        "ceiling",
        json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "openings": [[[1000, 1000], [2000, 1000], [2000, 2000], [1000, 2000]]]}),
    ));
    let slanted = wall(&mut s, [0.0, 9000.0], [6000.0, 9000.0]);
    run(&mut s, "modify", json!({"id": slanted, "slant": 10}));
    let in_group = wall(&mut s, [0.0, 12000.0], [6000.0, 12000.0]);
    run(&mut s, "create_group", json!({"ids": [in_group]}));
    let window = id_of(&run(&mut s, "window", json!({"wall": w, "offset": 4500})));
    let c = put(&mut s, json!({"at": [3000, 3000], "host": face(f, "top")}));
    for (params, message) in [
        (json!({"id": c, "host": face(w, "exterior"), "at": [6500, 6100, 1000]}), "off the face"),
        (json!({"id": c, "host": face(w, "exterior"), "at": [3000, 6100, 3500]}), "off the face"),
        (json!({"id": c, "host": face(w, "exterior"), "at": [3000, 6100, -10]}), "off the face"),
        (json!({"id": c, "host": face(f, "top"), "at": [7000, 1000]}), "off the face"),
        (json!({"id": c, "host": face(ceiling, "bottom"), "at": [1500, 1500]}), "off the face"),
        (json!({"id": c, "host": face(slanted, "exterior"), "at": [3000, 9100, 1000]}), "slanted"),
        (json!({"id": c, "host": face(in_group, "exterior"), "at": [3000, 12100, 1000]}), "group"),
        (json!({"id": c, "host": face(w, "top"), "at": [3000, 6100, 1000]}), "exterior and interior"),
        (json!({"id": c, "host": face(c, "top"), "at": [3000, 3000]}), "has no faces to host on"),
        (json!({"id": c, "host": face(crate::ids::LINKED, "top"), "at": [3000, 3000]}), "no element"),
        (json!({"id": c, "host": face(w, "exterior"), "at": [3000, 6100]}), "upright"),
        (json!({"id": c, "host": {"level": "Level 1"}, "at": [0, 0, 0]}), "point in plan"),
        (json!({"id": c}), "`host`"),
        (json!({"id": c, "host": {"wall": w}}), "`host` is"),
        (json!({"id": c, "wall": w, "offset": 1000}), "`host` and `at`"),
        (json!({"id": c, "host": face(w, "exterior"), "at": [3000, 6100, 1000], "offset": 5}), "`host` and `at`"),
        (json!({"id": window, "host": face(f, "top"), "at": [1000, 1000]}), "`wall` and `offset`"),
        (json!({"id": window, "wall": w, "offset": 1000, "at": [1000, 1000]}), "`wall` and `offset`"),
        (json!({"id": c, "host": face(f, "top"), "att": [1000, 1000]}), "att"),
        (json!({"id": c, "host": face(f, "top"), "at": [1e300, 0]}), "`at`"),
        (json!({"id": c, "host": face(f, "top"), "at": ["NaN", 0]}), "`at`"),
        (json!({"id": 999, "host": face(f, "top")}), "no element"),
    ] {
        refused(&mut s, params, message);
    }
    run(&mut s, "pin", json!({"ids": [c]}));
    refused(&mut s, json!({"id": c, "host": face(f, "top"), "at": [1000, 1000]}), "pinned");
    run(&mut s, "unpin", json!({"ids": [c]}));
    // Only a component on a level goes in a group.
    run(&mut s, "pick_new_host", json!({"id": c, "host": {"level": "Level 1"}}));
    let group = run(&mut s, "create_group", json!({"ids": [c]}))["id"].clone();
    refused(&mut s, json!({"id": c, "host": face(f, "top"), "at": [1000, 1000]}), "group");
    run(&mut s, "edit_group", json!({"id": group}));
    refused(&mut s, json!({"id": c, "host": face(f, "top"), "at": [1000, 1000]}), "group");
}

#[test]
fn rehost_refuses_families_that_stand_otherwise() {
    let mut s = Session::new();
    let f = floor(&mut s);
    let body = json!([{"profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "to": 100}]);
    run(&mut s, "family", json!({"name": "Box", "types": {"A": {}}, "forms": body}));
    let c = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [1000, 1000]})));
    refused(&mut s, json!({"id": c, "host": face(f, "top"), "at": [1000, 1000]}), "work plane-based");
    run(&mut s, "family", json!({"name": "Points", "types": {"A": {}}, "options": {"work_plane_based": true}, "adaptive": {"nodes": []}}));
    let c = id_of(&run(&mut s, "component", json!({"family": "Points", "at": [1000, 1000]})));
    refused(&mut s, json!({"id": c, "host": face(f, "top"), "at": [1000, 1000]}), "adaptive");
    let knob = json!({"category": "generic", "shared": true, "types": {"K": {}}, "forms": body});
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "types": {"A": {}}, "options": {"work_plane_based": true}, "forms": body,
               "nested": [{"name": "Knob", "family": knob}], "nested_instances": [{"family": "Knob", "type": "K", "at": [500, 0]}]}),
    );
    let c = id_of(&run(&mut s, "component", json!({"family": "Cabinet", "at": [1000, 1000]})));
    let own = crate::rehost::own(&s.model, c);
    assert_eq!(own.len(), 2, "itself and its knob: {own:?}");
    refused(&mut s, json!({"id": own[1], "host": face(f, "top"), "at": [1000, 1000]}), "shared nested");
    // The one it is part of goes, its knob with it.
    run(&mut s, "pick_new_host", json!({"id": c, "host": face(f, "top"), "at": [2000, 1000]}));
    assert_eq!(crate::rehost::own(&s.model, c), own);
}

#[test]
fn rehost_moves_the_hole_its_voids_make() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Drain", "category": "generic", "types": {"A": {}},
               "options": {"work_plane_based": true, "always_vertical": false},
               "forms": [{"void": true, "circle": {"centre": [0, 0], "radius": 150}, "from": -400, "to": 10},
                         {"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "to": 20}]}),
    );
    let a = wall(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let b = wall(&mut s, [0.0, 3000.0], [6000.0, 3000.0]);
    let whole = (triangles(&s, a), triangles(&s, b));
    let c = id_of(&run(&mut s, "component", json!({"family": "Drain", "at": [3000, 100, 1200], "host": face(a, "exterior")})));
    assert_ne!(triangles(&s, a), whole.0);
    let before = Arc::clone(&s.model);
    let scene = Scene::new(&before);
    run(&mut s, "pick_new_host", json!({"id": c, "host": face(b, "exterior"), "at": [2000, 3100, 1500]}));
    assert_eq!(triangles(&s, a), whole.0, "the old wall closes up");
    assert_ne!(triangles(&s, b), whole.1, "the new one is cut");
    let text = ifc(&mut s);
    assert_eq!(voided(&text, "IFCWALL"), 1);
    // The scene updated from the one before is the one made afresh.
    let fresh = Scene::new(&s.model);
    let camera = fresh.fit(-60.0, 30.0, 400, 300);
    assert_eq!(scene.update(&before, &s.model).render(&camera, &[]).png(), fresh.render(&camera, &[]).png());
}

#[test]
fn rehost_keeps_its_tags_and_what_refers_to_it() {
    let mut s = Session::new();
    light(&mut s, true);
    let f = floor(&mut s);
    let w = wall(&mut s, [0.0, 6000.0], [6000.0, 6000.0]);
    let c = put(&mut s, json!({"at": [2000, 1000], "host": face(f, "top")}));
    run(&mut s, "tag", json!({"ids": [c]}));
    let other = put(&mut s, json!({"at": [5000, 1000], "host": face(f, "top")}));
    let refs = json!([{"id": c, "face": "across"}, {"id": other, "face": "across"}]);
    let dimension = id_of(&run(&mut s, "dimension", json!({"refs": refs, "at": [3000, 3000]})));
    let measured = s.model.elements.get(dimension).cloned();
    let tags = |s: &Session| -> Vec<_> {
        s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Tag(_))).map(|(id, e)| (*id, e.clone())).collect()
    };
    let before = tags(&s);
    assert_eq!(before.len(), 1);
    run(&mut s, "pick_new_host", json!({"id": c, "host": face(w, "exterior"), "at": [2500, 6100, 1200]}));
    assert_eq!(tags(&s), before);
    assert_eq!(s.model.elements.get(dimension).cloned(), measured, "the dimension names it still");
    assert_eq!(s.model.anchor(c).map(|p| (p.0.round(), p.1.round())), Some((2500.0, 6100.0)), "the tag reads it where it is now");
}

#[test]
fn rehost_in_plan_takes_the_nearer_side_an_upright_plane_or_the_slab_there() {
    let mut s = Session::new();
    light(&mut s, true);
    let f = floor(&mut s);
    let w = wall(&mut s, [0.0, 6000.0], [6000.0, 6000.0]);
    let ceiling = id_of(&run(&mut s, "ceiling", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]]})));
    let plane = id_of(&run(&mut s, "reference_plane", json!({"name": "Side", "start": [0, 8000, 0], "end": [9000, 8000, 0]})));
    let c = put(&mut s, json!({"at": [2000, 1000], "host": face(f, "top")}));
    let level = s.model.levels()[0].0;
    let ask = |s: &Session, q: P2, up: bool, over: Option<Id>| crate::rehost::in_plan(&s.model, c, level, q, up, over);
    // The side of the wall nearer the pointer, at the height it has.
    for (y, side, at) in [(6030.0, FaceRole::Exterior, 6100.0), (5960.0, FaceRole::Interior, 5900.0)] {
        let p = ask(&s, P2(3000.0, y), false, Some(w)).unwrap();
        let (id, next) = crate::rehost::placed(&s.model, &p).unwrap();
        assert_eq!((id, next.at, next.offset), (c, P2(3000.0, at), 500.0));
        assert_eq!(next.host.map(|h| h.host), Some(HostRef::Face { element: s.model.guid(w), face: side }));
        // What is shown is what the command leaves.
        run(&mut s, "pick_new_host", p);
        assert_eq!(component(&s, c), &next);
        run(&mut s, "undo", json!({}));
    }
    let p = ask(&s, P2(3000.0, 8010.0), false, Some(plane)).unwrap();
    let (_, next) = crate::rehost::placed(&s.model, &p).unwrap();
    assert_eq!((next.at, next.offset, next.host.map(|h| h.host)), (P2(3000.0, 8000.0), 500.0, Some(HostRef::Plane(s.model.guid(plane)))));
    let p = ask(&s, P2(1000.0, 2000.0), false, None).unwrap();
    assert_eq!(p["host"]["face"], json!({"element": s.model.guid(f), "face": "top"}));
    let p = ask(&s, P2(1000.0, 2000.0), true, None).unwrap();
    assert_eq!(p["host"]["face"], json!({"element": s.model.guid(ceiling), "face": "bottom"}));
    assert_eq!(ask(&s, P2(1000.0, -2000.0), false, None), None);
    // Its height off a low wall: refused, as anywhere off the face.
    run(&mut s, "modify", json!({"id": w, "height": 400}));
    let p = ask(&s, P2(3000.0, 6030.0), false, Some(w)).unwrap();
    assert!(crate::rehost::placed(&s.model, &p).unwrap_err().contains("off the face"));
}

#[test]
fn rehost_in_space_looks_past_the_component_to_the_face_behind_it() {
    let mut s = Session::new();
    light(&mut s, true);
    let w = wall(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let c = put(&mut s, json!({"at": [3000, -100, 1500], "host": face(w, "interior")}));
    let scene = Scene::new(&s.model);
    let look = Look::default();
    for lens in [None, Some(35.0)] {
        let mut cam = Camera::at([3000.0, -8000.0, 1550.0], [3000.0, 0.0, 1550.0], 50.0, 800, 600);
        cam.lens = lens;
        let (x, y, _) = cam.project([3050.0, -250.0, 1550.0]);
        assert_eq!(scene.owners_at(&cam, (x, y), &look), [c, w], "the component in front of the wall");
        let own = crate::rehost::own(&s.model, c);
        let under = scene.surface_past(&cam, (x, y), &look, &own).unwrap();
        assert!(under.id == w && (under.at[1] + 100.0).abs() < 1e-6 && near(under.normal, [0.0, -1.0, 0.0]), "{under:?}");
        let p = crate::rehost::in_space(&s.model, c, under).unwrap();
        assert_eq!(p["host"], json!({"face": {"element": s.model.guid(w), "face": "interior"}}));
        assert!(crate::rehost::placed(&s.model, &p).is_ok());
        // Past the wall too: nothing.
        assert_eq!(scene.surface_past(&cam, (x, y), &look, &[c, w]), None);
        // A section box that cuts the wall away behind it.
        let boxed = Look::default().with_section_box(Some(([0.0, -900.0, 0.0], [6000.0, -150.0, 3000.0])));
        assert_eq!(scene.surface_past(&cam, (x, y), &boxed, &own), None);
        // A level's plane is the level, at the plan point; a wall's top is no face to stand on.
        let level = s.model.levels()[0].0;
        let on = |id, at: P3, normal: P3| crate::view3d::Surface { id, at, normal };
        let p = crate::rehost::in_space(&s.model, c, on(level, [500.0, -700.0, 0.0], [0.0, 0.0, 1.0])).unwrap();
        assert_eq!((&p["host"], &p["at"]), (&json!({"level": s.model.guid(level)}), &json!([500.0, -700.0])));
        assert_eq!(crate::rehost::in_space(&s.model, c, on(w, [500.0, 0.0, 3000.0], [0.0, 0.0, 1.0])), None);
    }
    // The box it fills: 400 along the wall, 300 across it, 100 up.
    let corners = crate::rehost::corners(&s.model, component(&s, c)).unwrap();
    let size = |k: usize| {
        corners.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) - corners.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)
    };
    assert!(near([size(0), size(1), size(2)], [400.0, 300.0, 100.0]), "{corners:?}");
}

pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    run(
        base,
        "family",
        json!({"name": "Rehosted", "types": {"A": {}}, "options": {"work_plane_based": true},
               "forms": [{"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "to": 100}]}),
    );
    let w = run(base, "wall", json!({"points": [[20000, -28000], [26000, -28000]]}))["ids"][0].as_u64().unwrap();
    let f = id_of(&run(base, "floor", json!({"boundary": [[20000, -34000], [26000, -34000], [26000, -30000], [20000, -30000]]})));
    let c = id_of(&run(base, "component", json!({"family": "Rehosted", "at": [21000, -31000], "host": face(f, "top")})));
    let mut out = Vec::new();
    for at in [
        json!([21000, -31000]),
        json!([21000, -27900, 1000]),
        json!([1e300, 0]),
        json!([0, 0, -1e300]),
        json!(["NaN", 0]),
        json!([]),
        json!({}),
        json!("x"),
        json!(5),
        json!(null),
    ] {
        for host in [
            face(w, "exterior"),
            face(f, "bottom"),
            face(f, "exterior"),
            face(c, "top"),
            json!({"level": "Level 1"}),
            json!({"plane": w}),
            json!({"face": []}),
            json!(null),
        ] {
            out.push(("pick_new_host", json!({"id": c, "host": host, "at": at})));
        }
    }
    out.extend([
        ("pick_new_host", json!({"id": c, "wall": w, "offset": 1000})),
        ("pick_new_host", json!({"id": w, "host": face(f, "top"), "at": [0, 0]})),
        ("pick_new_host", json!({"id": [], "host": 5, "wall": {}, "at": "x", "offset": f64::MAX})),
    ]);
    out
}

#[test]
fn rehost_in_space_sees_a_floor_that_runs_past_the_eye() {
    let mut s = Session::new();
    light(&mut s, true);
    let f = floor(&mut s);
    let c = put(&mut s, json!({"at": [3000, 3000], "host": face(f, "top")}));
    let scene = Scene::new(&s.model);
    let look = Look::default();
    // The eye stands over the floor, which goes on behind it.
    let mut cam = Camera::at([3000.0, 500.0, 1600.0], [3000.0, 3000.0, 0.0], 50.0, 800, 600);
    cam.lens = Some(35.0);
    let (x, y, _) = cam.project([3050.0, 3050.0, 50.0]);
    let own = crate::rehost::own(&s.model, c);
    let under = scene.surface_past(&cam, (x, y), &look, &own).expect("the floor under it");
    assert!(under.id == f && near(under.normal, [0.0, 0.0, 1.0]), "{under:?}");
}

#[test]
fn rehost_on_the_same_slope_with_no_point_leaves_it_where_it_is() {
    let mut s = Session::new();
    light(&mut s, true);
    let roof = id_of(&run(&mut s, "roof", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30})));
    let c = put(&mut s, json!({"at": [4000, 5000], "host": face(roof, "top"), "offset": 100}));
    let (was, steps) = (component(&s, c).clone(), s.history().len());
    run(&mut s, "pick_new_host", json!({"id": c, "host": face(roof, "top")}));
    assert_eq!(component(&s, c), &was);
    assert_eq!(s.history().len(), steps);
}
