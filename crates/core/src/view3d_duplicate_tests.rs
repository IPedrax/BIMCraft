//! `duplicate_view` of a 3D view: the copy is a 3D view of its own with the source's camera, section box, graphics and display,
//! standing where the source was seen from when `seen` says so.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;
use crate::model::{Element, View3D};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    match s.execute(cmd, &p) {
        Ok(v) => v,
        Err(e) => panic!("{cmd} {p}: {e}"),
    }
}

fn err(s: &mut Session, cmd: &str, p: Value) -> String {
    s.execute(cmd, &p).err().unwrap_or_else(|| panic!("{cmd} {p} was accepted"))
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_default()
}

fn view(s: &Session, id: Id) -> View3D {
    match s.model.elements.get(id) {
        Some(Element::View3D(v)) => v.clone(),
        other => panic!("{id} is {other:?}, not a 3D view"),
    }
}

fn room() -> Session {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    s
}

#[test]
fn the_default_3d_view_is_duplicated_before_anything_has_made_it() {
    let mut s = room();
    assert_eq!(s.model.default_3d(), None);
    let made = run(&mut s, "duplicate_view", json!({"view": "{3D}"}));
    assert_eq!(made["name"], "{3D} Copy 1");
    assert_eq!(made["annotations"], 0);
    assert_eq!(view(&s, id(&made)), View3D { name: "{3D} Copy 1".into(), ..View3D::default_view() });
    assert_eq!(s.model.default_3d(), None, "duplicating the default view doesn't make it");
    // `3D` names it too, and the next copy takes the next number.
    let again = run(&mut s, "duplicate_view", json!({"view": "3D"}));
    assert_eq!(again["name"], "{3D} Copy 2");
}

#[test]
fn a_copy_has_the_camera_box_graphics_and_display_of_its_source_and_then_its_own() {
    let mut s = room();
    let source = id(&run(&mut s, "camera", json!({"name": "Entry", "eye": [-4000, -4000, 1600], "target": [4000, 3000, 1200]})));
    run(&mut s, "section_box", json!({"view": "Entry", "min": [-500, -500, 0], "max": [8500, 6500, 2000]}));
    run(&mut s, "graphics", json!({"view": "Entry", "hide": ["door"]}));
    run(&mut s, "graphic_display_options", json!({"view": "Entry", "silhouette": 3, "ambient_shadows": true}));
    let before = view(&s, source);
    let made = run(&mut s, "duplicate_view", json!({"view": "Entry", "name": "Entry at dusk"}));
    let copy = id(&made);
    assert_ne!(copy, source);
    assert_ne!(s.model.guid(copy), s.model.guid(source));
    assert_eq!(view(&s, copy), View3D { name: "Entry at dusk".into(), ..before.clone() });
    // The copy is its own: a change to it leaves the source as it was, and the other way round.
    run(&mut s, "section_box", json!({"view": "Entry at dusk", "on": false}));
    run(&mut s, "camera", json!({"view": "Entry", "eye": [-6000, -4000, 1600]}));
    assert_eq!(view(&s, source).section_box, before.section_box);
    assert_eq!(view(&s, copy).camera, before.camera);
    // One step to undo.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert!(s.model.elements.get(copy).is_none());
}

#[test]
fn detailing_copies_the_views_dimensions_and_a_plain_copy_leaves_them() {
    let mut s = room();
    run(&mut s, "camera", json!({"name": "Entry", "eye": [-4000, -4000, 1600], "target": [4000, 3000, 1200]}));
    let dim = json!({"view": "Entry", "refs": [{"at": [0, 0, 3000]}, {"at": [8000, 0, 3000]}], "at": [4000, -1500, 3000]});
    run(&mut s, "dimension_3d", dim);
    let dims_in = |s: &Session, v: Id| {
        let g = s.model.guid(v);
        s.model.elements.values().filter(|e| matches!(e, Element::Dimension3D(d) if d.view == g)).count()
    };
    let plain = run(&mut s, "duplicate_view", json!({"view": "Entry"}));
    assert_eq!(plain["annotations"], 0);
    assert_eq!(dims_in(&s, id(&plain)), 0);
    let detailed = run(&mut s, "duplicate_view", json!({"view": "Entry", "mode": "detailing"}));
    assert_eq!(detailed["annotations"], 1);
    assert_eq!(dims_in(&s, id(&detailed)), 1);
    assert_eq!(dims_in(&s, s.model.view_named("Entry").unwrap()), 1, "the source keeps its own");
    let e = err(&mut s, "duplicate_view", json!({"view": "Entry", "mode": "dependent"}));
    assert!(e.contains("3D views support `duplicate` and `detailing`"), "{e}");
}

#[test]
fn a_copy_stands_where_the_source_was_seen_from() {
    let mut s = room();
    // A parallel view with no camera: its direction, what it looks at and how much it shows.
    let seen = json!({"azimuth": 30.0, "elevation": 20.0, "target": [4000, 3000, 1500], "height": 12000.0});
    let made = run(&mut s, "duplicate_view", json!({"view": "{3D}", "seen": seen}));
    let v = view(&s, id(&made));
    assert_eq!((v.azimuth, v.elevation), (30.0, 20.0));
    let frame = v.parallel_frame.unwrap();
    assert_eq!((frame.target, frame.height), ([4000.0, 3000.0, 1500.0], 12000.0));
    assert_eq!(v.camera, None);
    // An azimuth the hand has wound up is kept within half a turn.
    let seen = json!({"azimuth": 750.0, "elevation": 20.0, "target": [0, 0, 0], "height": 12000.0});
    let made = run(&mut s, "duplicate_view", json!({"view": "{3D}", "seen": seen}));
    assert!((view(&s, id(&made)).azimuth - 30.0).abs() < 1e-9);
    // A camera view in perspective: the eye and the target on screen.
    run(&mut s, "camera", json!({"name": "Entry", "eye": [-4000, -4000, 1600], "target": [4000, 3000, 1200]}));
    let seen = json!({"eye": [-2000, -3000, 1700], "target": [4000, 3000, 1300]});
    let made = run(&mut s, "duplicate_view", json!({"view": "Entry", "seen": seen}));
    let v = view(&s, id(&made));
    let cam = v.camera.unwrap();
    assert_eq!((cam.eye, cam.target), ([-2000.0, -3000.0, 1700.0], [4000.0, 3000.0, 1300.0]));
    assert!(v.lens().is_some(), "it stays in perspective");
    let source = view(&s, s.model.view_named("Entry").unwrap());
    assert_eq!(source.camera.unwrap().eye, [-4000.0, -4000.0, 1600.0], "the source stays where it was");
    // A parallel camera view turned on screen: its camera turns about what it looks at, as far from it as before.
    run(&mut s, "camera", json!({"name": "Axo", "eye": [10000, 0, 0], "target": [0, 0, 0], "parallel": true}));
    let seen = json!({"azimuth": 90.0, "elevation": 0.0, "target": [0, 0, 0], "height": 9000.0});
    let made = run(&mut s, "duplicate_view", json!({"view": "Axo", "seen": seen}));
    let v = view(&s, id(&made));
    let cam = v.camera.unwrap();
    assert!(cam.eye[0].abs() < 1e-6 && (cam.eye[1] - 10000.0).abs() < 1e-6 && cam.eye[2].abs() < 1e-6, "{:?}", cam.eye);
    assert_eq!(v.parallel_frame.unwrap().height, 9000.0);
    assert!(v.lens().is_none());
}

#[test]
fn what_was_seen_is_checked_and_only_a_3d_view_takes_it() {
    let mut s = room();
    for seen in [
        json!({"azimuth": 30.0}),
        json!({"target": [0, 0, 0]}),
        json!({"azimuth": 30.0, "elevation": 95.0, "target": [0, 0, 0], "height": 1000.0}),
        json!({"azimuth": 30.0, "elevation": 20.0, "target": [0, 0, 0], "height": 0.0}),
        json!({"azimuth": 30.0, "elevation": 20.0, "target": [0, 0, 1e300], "height": 1000.0}),
        json!({"eye": [1, 2, 3], "target": [1, 2, 3]}),
        json!({"eye": [1, 2, "x"], "target": [0, 0, 0]}),
        json!({"eye": [1, 2, 3], "target": [0, 0, 0], "roll": 4}),
        json!({"eye": [1, 2, 3], "target": [0, 0, 0], "azimuth": 30.0, "elevation": 20.0, "height": 1000.0}),
        json!("here"),
    ] {
        let e = err(&mut s, "duplicate_view", json!({"view": "{3D}", "seen": seen}));
        assert!(e.contains("seen"), "{seen}: {e}");
    }
    let seen = json!({"azimuth": 30.0, "elevation": 20.0, "target": [0, 0, 0], "height": 1000.0});
    let e = err(&mut s, "duplicate_view", json!({"view": "Level 1", "seen": seen}));
    assert!(e.contains("`seen` is for a 3D view"), "{e}");
    assert!(s.model.elements.values().all(|e| !matches!(e, Element::View3D(_))), "a refused copy makes nothing");
}
