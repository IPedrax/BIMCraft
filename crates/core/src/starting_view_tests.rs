//! The starting view, as Revit's: the view a project opens on and where it was framed, set by `starting_view`, kept in the
//! file, and found again by id after a reload.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Model;
use crate::starting_view::{Framing, Open, Opens, Orbit, StartingView};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, p: Value) -> String {
    match s.execute("starting_view", &p) {
        Ok(v) => panic!("starting_view {p} should fail, gave {v}"),
        Err(e) => {
            assert!(!e.contains("internal error"), "starting_view {p} is refused, not crashed: {e}");
            e
        }
    }
}

fn level(s: &Session) -> u64 {
    s.model.levels().first().map(|(id, _)| *id).unwrap_or_else(|| panic!("a new project has a level"))
}

fn opens(s: &Session) -> Option<Open> {
    s.model.starting_view.as_ref().and_then(|v| v.resolve(&s.model))
}

#[test]
fn a_new_project_has_no_starting_view() {
    let mut s = Session::new();
    assert_eq!(s.model.starting_view, None);
    assert_eq!(run(&mut s, "starting_view", json!({})), json!({"starting_view": null}));
}

#[test]
fn a_plan_is_made_the_starting_view_with_its_framing() {
    let mut s = Session::new();
    let l = level(&s);
    run(&mut s, "starting_view", json!({"kind": "plan", "view": l, "at": {"x": 1200.5, "y": -300.0, "scale": 0.25}}));
    let v = s.model.starting_view.clone().unwrap_or_else(|| panic!("set"));
    let guid = s.model.elements.guid(l).unwrap_or_else(|| panic!("the level has a GUID"));
    assert_eq!(v.view, Opens::Plan { view: guid }, "held by GUID");
    assert_eq!(v.at, Some(Framing { x: 1200.5, y: -300.0, scale: 0.25 }));
    assert_eq!(v.camera, None);
    assert_eq!(opens(&s), Some(Open::Plan(l)));
    // Asking says what it is, by id.
    let said = run(&mut s, "starting_view", json!({}));
    assert_eq!(said["starting_view"]["kind"], "plan");
    assert_eq!(said["starting_view"]["view"], json!(l));
    assert_eq!(said["starting_view"]["at"], json!({"x": 1200.5, "y": -300.0, "scale": 0.25}));
}

#[test]
fn the_view_may_be_named_by_its_guid() {
    let mut s = Session::new();
    let l = level(&s);
    let guid = s.model.elements.guid(l).unwrap_or_else(|| panic!("the level has a GUID"));
    run(&mut s, "starting_view", json!({"kind": "ceiling", "view": guid.to_string()}));
    assert_eq!(opens(&s), Some(Open::Ceiling(l)));
    assert_eq!(s.model.starting_view.as_ref().and_then(|v| v.at), None, "never shown: fitted as it opens");
}

#[test]
fn a_section_and_a_sheet_and_a_schedule_can_each_be_the_starting_view() {
    let mut s = Session::new();
    let sec = run(&mut s, "section", json!({"start": [0, 3000], "end": [8000, 3000]}))["id"].as_u64().unwrap_or_default();
    run(&mut s, "starting_view", json!({"kind": "section", "view": sec, "at": {"x": 4000, "y": 1500, "scale": 0.1}}));
    assert_eq!(opens(&s), Some(Open::Section(sec)));
    let sheet = run(&mut s, "sheet", json!({}))["id"].as_u64().unwrap_or_default();
    run(&mut s, "starting_view", json!({"kind": "sheet", "view": sheet, "at": {"x": 420, "y": 297, "scale": 1.5}}));
    assert_eq!(opens(&s), Some(Open::Sheet(sheet)));
    run(&mut s, "starting_view", json!({"kind": "schedule", "category": "door"}));
    assert_eq!(opens(&s), Some(Open::Schedule("door")));
    let said = run(&mut s, "starting_view", json!({}));
    assert_eq!(said["starting_view"]["category"], "door");
}

#[test]
fn the_default_3d_view_or_a_camera_view_keeps_its_camera() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]}));
    let cam = json!({"azimuth": 225.0, "elevation": 30.0, "scale": 0.05, "target": [4000.0, 0.0, 1500.0]});
    run(&mut s, "starting_view", json!({"kind": "3d", "camera": cam}));
    assert_eq!(opens(&s), Some(Open::View3D(None)));
    let want = Orbit { azimuth: 225.0, elevation: 30.0, scale: 0.05, target: [4000.0, 0.0, 1500.0] };
    assert_eq!(s.model.starting_view.as_ref().and_then(|v| v.camera), Some(want));
    let walk = run(&mut s, "camera", json!({"name": "Walk", "eye": [-5000, -4000, 1600], "target": [4000, 3000, 1200]}))["id"]
        .as_u64()
        .unwrap_or_default();
    run(&mut s, "starting_view", json!({"kind": "3d", "view": walk, "camera": cam}));
    assert_eq!(opens(&s), Some(Open::View3D(Some(walk))));
}

#[test]
fn the_starting_view_is_one_undo_step() {
    let mut s = Session::new();
    let l = level(&s);
    run(&mut s, "starting_view", json!({"kind": "plan", "view": l}));
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.starting_view, None);
    run(&mut s, "redo", json!({}));
    assert_eq!(opens(&s), Some(Open::Plan(l)));
}

#[test]
fn clear_forgets_it() {
    let mut s = Session::new();
    let l = level(&s);
    run(&mut s, "starting_view", json!({"kind": "plan", "view": l}));
    assert_eq!(run(&mut s, "starting_view", json!({"clear": true})), json!({"starting_view": null}));
    assert_eq!(s.model.starting_view, None);
    let e = fails(&mut s, json!({"clear": true, "kind": "plan", "view": l}));
    assert!(e.contains("clear"), "clear takes nothing else: {e}");
}

#[test]
fn a_file_keeps_the_starting_view() {
    let mut s = Session::new();
    let sec = run(&mut s, "section", json!({"start": [0, 3000], "end": [8000, 3000]}))["id"].as_u64().unwrap_or_default();
    run(&mut s, "starting_view", json!({"kind": "section", "view": sec, "at": {"x": 10.0, "y": 20.0, "scale": 0.5}}));
    let text = serde_json::to_string(&*s.model).unwrap_or_default();
    let (back, left_out) = Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.starting_view, s.model.starting_view);
    assert_eq!(back.starting_view.as_ref().and_then(|v| v.resolve(&back)), Some(Open::Section(sec)));
}

#[test]
fn a_deleted_view_leaves_the_project_opening_as_with_none() {
    let mut s = Session::new();
    let sec = run(&mut s, "section", json!({"start": [0, 3000], "end": [8000, 3000]}))["id"].as_u64().unwrap_or_default();
    run(&mut s, "starting_view", json!({"kind": "section", "view": sec}));
    run(&mut s, "delete", json!({"ids": [sec]}));
    assert!(s.model.starting_view.is_some(), "kept, pointing at nothing");
    assert_eq!(opens(&s), None);
    assert_eq!(run(&mut s, "starting_view", json!({})), json!({"starting_view": null}));
}

#[test]
fn a_view_of_another_kind_is_refused() {
    let mut s = Session::new();
    let l = level(&s);
    let sec = run(&mut s, "section", json!({"start": [0, 3000], "end": [8000, 3000]}))["id"].as_u64().unwrap_or_default();
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]}))["id"].as_u64().unwrap_or_default();
    for p in [
        json!({"kind": "plan", "view": sec}),
        json!({"kind": "plan", "view": wall}),
        json!({"kind": "sheet", "view": l}),
        json!({"kind": "3d", "view": sec}),
        json!({"kind": "plan", "view": 999_999_999u64}),
        json!({"kind": "plan"}),
        json!({"kind": "schedule"}),
        json!({"kind": "schedule", "category": "spaceships"}),
        json!({"kind": "garden", "view": l}),
        json!({"view": l}),
    ] {
        fails(&mut s, p);
    }
    assert_eq!(s.model.starting_view, None, "a refusal changes nothing");
}

#[test]
fn a_framing_must_be_of_the_view_and_in_range() {
    let mut s = Session::new();
    let l = level(&s);
    let cam = json!({"azimuth": 0.0, "elevation": 30.0, "scale": 0.05, "target": [0.0, 0.0, 0.0]});
    for p in [
        json!({"kind": "plan", "view": l, "camera": cam}),
        json!({"kind": "3d", "at": {"x": 0, "y": 0, "scale": 1}}),
        json!({"kind": "schedule", "category": "door", "at": {"x": 0, "y": 0, "scale": 1}}),
        json!({"kind": "plan", "view": l, "at": {"x": 0, "y": 0, "scale": 0}}),
        json!({"kind": "plan", "view": l, "at": {"x": 0, "y": 0, "scale": -1}}),
        json!({"kind": "plan", "view": l, "at": {"x": 0, "y": 0, "scale": 51}}),
        json!({"kind": "plan", "view": l, "at": {"x": 2e9, "y": 0, "scale": 1}}),
        json!({"kind": "plan", "view": l, "at": {"x": 0, "y": 0}}),
        json!({"kind": "plan", "view": l, "at": {"x": 0, "y": 0, "scale": 1, "z": 3}}),
        json!({"kind": "3d", "camera": {"azimuth": 0.0, "elevation": 95.0, "scale": 0.05, "target": [0.0, 0.0, 0.0]}}),
        json!({"kind": "3d", "camera": {"azimuth": 0.0, "elevation": 0.0, "scale": 0.05, "target": [0.0, 0.0]}}),
        json!({"kind": "3d", "camera": {"azimuth": 0.0, "elevation": 0.0, "scale": 0.05, "target": [0.0, -2e9, 0.0]}}),
        json!({"kind": "plan", "view": l, "spin": 3}),
    ] {
        fails(&mut s, p);
    }
    assert_eq!(s.model.starting_view, None, "a refusal changes nothing");
}

#[test]
fn check_refuses_what_no_command_could_make() {
    let ok = StartingView { view: Opens::View3D { view: None }, at: None, camera: None };
    assert!(ok.check().is_ok());
    let nan = StartingView {
        view: Opens::View3D { view: None },
        at: None,
        camera: Some(Orbit { azimuth: f64::NAN, elevation: 0.0, scale: 0.1, target: [0.0; 3] }),
    };
    assert!(nan.check().is_err(), "a camera's numbers are finite");
    let framed_3d = StartingView { view: Opens::View3D { view: None }, at: Some(Framing { x: 0.0, y: 0.0, scale: 1.0 }), camera: None };
    assert!(framed_3d.check().is_err(), "a 3D view has a camera, not a framing");
    let odd = StartingView { view: Opens::Schedule { category: "spaceships".into() }, at: None, camera: None };
    assert!(odd.check().is_err(), "a schedule every project has is one of schedule::VIEWS");
    let inf = StartingView { view: Opens::Schedule { category: "room".into() }, at: None, camera: None };
    assert!(inf.check().is_ok());
    let far = StartingView {
        view: Opens::View3D { view: None },
        at: None,
        camera: Some(Orbit { azimuth: 0.0, elevation: 0.0, scale: 0.1, target: [0.0, 0.0, f64::INFINITY] }),
    };
    assert!(far.check().is_err());
}

#[test]
fn a_file_with_a_broken_starting_view_is_refused_by_check() {
    let mut s = Session::new();
    let l = level(&s);
    run(&mut s, "starting_view", json!({"kind": "plan", "view": l, "at": {"x": 1, "y": 2, "scale": 0.5}}));
    let mut v: Value = serde_json::to_value(&*s.model).unwrap_or_default();
    v["starting_view"]["at"]["scale"] = json!(-3.0);
    let (bad, _) = Model::read(&v.to_string()).unwrap_or_else(|e| panic!("{e}"));
    let e = bad.check().err().unwrap_or_default();
    assert!(e.contains("starting view"), "{e}");
}
