//! The starting view, driven as a user drives it: the Project Browser's right-click Make Starting View on a view, framed as it
//! was shown, and a project that opens on it, framed as it was then.

use super::*;
use crate::browser::Pick;
use bimcraft_core::starting_view::{Framing, Opens, Orbit};

fn level(h: &Harness<BimApp>, name: &str) -> Id {
    h.state().session.model.levels().into_iter().find(|(_, l)| l.name == name).map(|(id, _)| id).expect("the level")
}

/// A box of walls with the starting view `p` (the `starting_view` command's params), saved to a file of its own: the path.
fn saved_with(name: &str, p: Value) -> std::path::PathBuf {
    let mut s = Session::new();
    s.script(BOX).unwrap();
    s.execute("starting_view", &p).unwrap();
    let path = std::env::temp_dir().join(format!("bimcraft-ui-start-{name}-{}.bimcraft", std::process::id()));
    s.execute("save", &json!({"path": path})).unwrap();
    path
}

fn second_level(s: &Session) -> Id {
    s.model.levels().into_iter().find(|(_, l)| l.name == "Level 2").map(|(id, _)| id).expect("Level 2")
}

#[test]
fn the_browser_menu_makes_a_plan_the_starting_view_framed_as_shown() {
    let mut h = app(BOX);
    let second = level(&h, "Level 2");
    browse(&mut h, "Level 2");
    assert_eq!(h.state().sheet, Sheet::Plan(second));
    h.state_mut().canvas.set_view(second, 1234.0, 567.0, 0.3);
    h.run();
    browser_row_node(&h, "Level 2").click_secondary();
    h.run();
    press(&mut h, "Make Starting View");
    let m = &h.state().session.model;
    let start = m.starting_view.clone().expect("the plan is the starting view");
    assert_eq!(start.view, Opens::Plan { view: m.elements.guid(second).expect("a GUID") });
    assert_eq!(start.at, Some(Framing { x: 1234.0, y: 567.0, scale: 0.3 }));
    assert_eq!(start.camera, None);
    assert!(!h.state().status.error, "{}", h.state().status.text);
    // It is an edit of the project's, saved with it.
    assert!(h.state().session.dirty());
}

#[test]
fn a_view_never_shown_is_made_the_starting_view_without_a_framing() {
    let mut h = app(BOX);
    let second = level(&h, "Level 2");
    h.state_mut().make_starting_view(Pick::View(Sheet::Plan(second)));
    h.run();
    let start = h.state().session.model.starting_view.clone().expect("set");
    assert_eq!(start.at, None, "fitted as it opens");
    assert_eq!(h.state().sheet, Sheet::Plan(level(&h, "Level 1")), "making it the starting view does not open it");
}

#[test]
fn the_3d_view_is_made_the_starting_view_with_its_camera() {
    let mut h = app(BOX);
    h.state_mut().open_3d(None);
    h.run();
    h.run();
    let cam = h.state().orbit.camera.expect("the 3D view is fitted as it shows");
    h.state_mut().make_starting_view(Pick::View3D(None));
    let start = h.state().session.model.starting_view.clone().expect("set");
    assert_eq!(start.view, Opens::View3D { view: None });
    assert_eq!(start.at, None);
    assert_eq!(
        start.camera,
        Some(Orbit { azimuth: cam.azimuth, elevation: cam.elevation, scale: cam.scale, target: cam.target }),
        "the camera as the view shows it"
    );
}

#[test]
fn a_project_opens_on_its_starting_plan_framed_as_it_was() {
    let probe = {
        let mut s = Session::new();
        s.script(BOX).unwrap();
        second_level(&s)
    };
    let path = saved_with("plan", json!({"kind": "plan", "view": probe, "at": {"x": 2500.0, "y": -400.0, "scale": 0.12}}));
    let mut h = app("");
    assert!(h.state_mut().open_path(&path), "{}", h.state().status.text);
    h.run();
    let _ = std::fs::remove_file(&path);
    let second = level(&h, "Level 2");
    let app = h.state();
    assert_eq!(app.sheet, Sheet::Plan(second), "it opens on the starting view");
    assert_eq!(app.views, vec![Sheet::Plan(second)], "as the one tab");
    assert_eq!(app.front, Sheet::Plan(second));
    let v = app.canvas.current_view(second).expect("framed");
    assert_eq!((v.cx, v.cy, v.scale), (2500.0, -400.0, 0.12), "where it was");
}

#[test]
fn a_project_opens_on_its_starting_3d_view_with_its_camera() {
    let mut s = Session::new();
    s.script(BOX).unwrap();
    let cam = json!({"azimuth": 200.0, "elevation": 40.0, "scale": 0.04, "target": [4000.0, 3000.0, 1000.0]});
    s.execute("starting_view", &json!({"kind": "3d", "camera": cam})).unwrap();
    let mut h = Harness::builder()
        .with_size([1280.0, 800.0])
        .with_max_steps(32)
        .with_step_dt(0.25)
        .build_ui_state(|ui, app: &mut BimApp| app.show(ui), BimApp::new(s));
    h.run();
    h.run();
    let app = h.state();
    assert_eq!(app.sheet, Sheet::View3D);
    assert_eq!(app.views, vec![Sheet::View3D]);
    assert_eq!(app.active_3d, None, "the default {{3D}}");
    let c = app.orbit.camera.expect("the camera it was made with");
    assert_eq!((c.azimuth, c.elevation, c.target), (200.0, 40.0, [4000.0, 3000.0, 1000.0]));
    assert!((c.scale - 0.04).abs() < 1e-9, "its zoom: {}", c.scale);
}

#[test]
fn a_starting_camera_view_opens_in_the_3d_tab_as_that_view() {
    let mut s = Session::new();
    s.script(BOX).unwrap();
    let walk = s.execute("camera", &json!({"name": "Walk", "eye": [-5000, -4000, 1600], "target": [4000, 3000, 1200]})).unwrap()["id"]
        .as_u64()
        .unwrap();
    s.execute("starting_view", &json!({"kind": "3d", "view": walk})).unwrap();
    let app = BimApp::new(s);
    assert_eq!(app.sheet, Sheet::View3D);
    assert_eq!(app.active_3d, Some(walk));
    assert_eq!(app.orbit.camera, None, "never framed: the view's own camera stands it");
}

#[test]
fn a_project_opens_on_its_starting_sheet_or_schedule() {
    let mut s = Session::new();
    s.script(BOX).unwrap();
    let sheet = s.execute("sheet", &json!({})).unwrap()["id"].as_u64().unwrap();
    s.execute("starting_view", &json!({"kind": "sheet", "view": sheet, "at": {"x": 300.0, "y": 200.0, "scale": 1.25}})).unwrap();
    let app = BimApp::new(s);
    assert_eq!(app.sheet, Sheet::Paper(sheet));
    let v = app.canvas.current_view(sheet).expect("framed");
    assert_eq!((v.cx, v.cy, v.scale), (300.0, 200.0, 1.25));
    let mut s = app.session;
    s.execute("starting_view", &json!({"kind": "schedule", "category": "door"})).unwrap();
    let app = BimApp::new(s);
    assert_eq!(app.sheet, Sheet::Schedule("door"));
    assert_eq!(app.views, vec![Sheet::Schedule("door")]);
}

#[test]
fn a_starting_view_deleted_leaves_the_project_opening_on_its_first_plan() {
    let mut s = Session::new();
    s.script(BOX).unwrap();
    let sec = s.execute("section", &json!({"start": [0, 3000], "end": [8000, 3000]})).unwrap()["id"].as_u64().unwrap();
    s.execute("starting_view", &json!({"kind": "section", "view": sec})).unwrap();
    s.execute("delete", &json!({"ids": [sec]})).unwrap();
    let first = s.model.levels().first().map(|(id, _)| *id).unwrap();
    let app = BimApp::new(s);
    assert_eq!(app.sheet, Sheet::Plan(first));
    assert_eq!(app.views, vec![Sheet::Plan(first)]);
}

#[test]
fn a_family_documents_view_is_not_made_the_starting_view() {
    let mut h = app(BOX);
    h.state_mut().make_starting_view(Pick::View(Sheet::Family(crate::editor::tabs::DocId(0), None)));
    assert_eq!(h.state().session.model.starting_view, None);
}

/// The Project Browser's right-click menu on a plan, with Make Starting View, in the three looks, to look at: run with
/// `BIMCRAFT_STARTING_VIEW_UI_DUMP` a folder.
#[test]
fn the_browser_menu_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_STARTING_VIEW_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(BOX);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.run();
        browser_row_node(&h, "Level 2").click_secondary();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("starting-view-{name}.png"))).unwrap();
    }
}
