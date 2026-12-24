//! Where a 3D view's light comes from (`view3d/light.rs`): the viewer's, a fixed direction, the sun.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::graphics::Look;
use crate::model::Model;
use crate::view3d::light::{FILL, Light, Lit, Shade, toward, viewer};
use crate::view3d::{Camera, DisplayOptions, P3, Scene};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    match s.execute(cmd, &p) {
        Ok(v) => v,
        Err(e) => panic!("{cmd} {p}: {e}"),
    }
}

/// A room of four walls 3 m high, 8 m by 6 m, their lines on the axes.
fn room() -> Session {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "height": 3000}));
    s
}

/// The room placed in Paris on UTM 31N, true north `angle` degrees east of project north.
fn in_paris(angle: f64) -> Session {
    let mut s = room();
    let name = s.model.coordinates.active.clone();
    run(&mut s, "location", json!({"name": name, "crs": "EPSG:32631", "latitude": 48.8584, "longitude": 2.2945, "angle": angle}));
    s
}

/// The room seen from the south-east, turned `turn` degrees more.
fn camera(m: &Model, turn: f64) -> Camera {
    Scene::new(m).fit(-45.0 + turn, 30.0, 400, 300)
}

/// How bright the picture of `m`'s default 3D view is where model point `p` shows: the sum of its red, green and blue.
fn brightness(m: &Model, cam: &Camera, p: P3) -> u32 {
    let image = Scene::new(m).render_in(cam, &[], &Look::of_3d(m));
    let (x, y, _) = cam.project(p);
    let k = (y as usize * image.width as usize + x as usize) * 4;
    let px = &image.rgba[k..k + 3];
    assert!(px.iter().any(|c| *c < 250), "a wall shows at {p:?}, not paper");
    px.iter().map(|c| u32::from(*c)).sum()
}

/// A point in the middle of the room's south face, and of its east one.
const SOUTH: P3 = [4000.0, -100.0, 1500.0];
const EAST: P3 = [8100.0, 3000.0, 1500.0];

#[test]
fn the_viewers_light_shades_as_it_always_has_and_a_light_in_the_model_keeps_the_lit_side_s_range() {
    let cam = Scene::new(&room().model).fit(-60.0, 25.0, 400, 300);
    let (back, right, up) = cam.axes();
    let old = |n: P3| {
        let l = crate::view3d::unit(crate::view3d::add(
            crate::view3d::add(crate::view3d::mul(right, -0.35), crate::view3d::mul(up, 0.55)),
            crate::view3d::mul(back, 0.75),
        ));
        0.62 + 0.38 * crate::view3d::dot(n, l).max(0.0)
    };
    let shade = Shade::new(Lit::Viewer, &cam);
    for n in [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [-0.6, 0.0, 0.8], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]] {
        assert_eq!(shade.of(n).to_bits(), old(n).to_bits(), "{n:?}");
    }
    assert_eq!(shade.toward, viewer(&cam));
    // A light in the model: square to it 100%, edge on 62%, and turned away a little less, down to 52%.
    let fixed = Shade::new(Lit::From([0.0, -1.0, 0.0]), &cam);
    assert!((fixed.of([0.0, -1.0, 0.0]) - 1.0).abs() < 1e-12);
    assert!((fixed.of([1.0, 0.0, 0.0]) - 0.62).abs() < 1e-12);
    assert!((fixed.of([0.0, 1.0, 0.0]) - (0.62 - FILL)).abs() < 1e-12);
    // North is y, east is x, and the altitude lifts it.
    let l = toward(90.0, 0.0);
    assert!((l[0] - 1.0).abs() < 1e-12 && l[1].abs() < 1e-12 && l[2].abs() < 1e-12, "{l:?}");
    assert!((toward(0.0, 90.0)[2] - 1.0).abs() < 1e-12);
}

#[test]
fn a_fixed_light_stands_still_on_the_building_while_the_camera_turns() {
    let mut s = room();
    // The viewer's light turns with the camera: the south face's shade changes as the view does.
    let (a, b) = (camera(&s.model, 0.0), camera(&s.model, 35.0));
    assert_ne!(brightness(&s.model, &a, SOUTH), brightness(&s.model, &b, SOUTH));
    // Lit from the south, 30 degrees up: the south face is brighter than the east one, and neither changes with the camera.
    let r = run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 180, "altitude": 30}}));
    assert_eq!(r["light"], json!({"azimuth": 180.0, "altitude": 30.0}));
    let (south, east) = (brightness(&s.model, &a, SOUTH), brightness(&s.model, &a, EAST));
    assert!(south > east + 40, "the face turned to the light is the brighter: {south} {east}");
    assert_eq!(brightness(&s.model, &b, SOUTH), south);
    assert_eq!(brightness(&s.model, &b, EAST), east);
}

#[test]
fn faces_a_light_in_the_model_does_not_reach_are_still_told_apart() {
    let mut s = room();
    // Lit from the north, seen from the south-east: neither face seen is lit. The one with its back to the light is darker
    // than the one edge on to it.
    run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 0, "altitude": 20}}));
    let cam = camera(&s.model, 0.0);
    let (south, east) = (brightness(&s.model, &cam, SOUTH), brightness(&s.model, &cam, EAST));
    assert!(east > south + 10, "two unlit faces at a corner differ: {south} {east}");
    // A floor's underside, seen from below with the light overhead, is not lit as if the light shone from under it.
    let mut s = Session::new();
    run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}));
    run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 0, "altitude": 90}}));
    let scene = Scene::new(&s.model);
    let (lo, hi) = scene.bounds().unwrap();
    let (above, below) = (scene.fit(-45.0, 40.0, 400, 300), scene.fit(-45.0, -40.0, 400, 300));
    let top = brightness(&s.model, &above, [4000.0, 3000.0, hi[2]]);
    let under = brightness(&s.model, &below, [4000.0, 3000.0, lo[2]]);
    assert!(top > under + 60, "the top is lit and the underside is not: {top} {under}");
}

#[test]
fn the_sun_lights_a_view_from_where_it_stands_at_the_projects_place() {
    // Paris, the longest day, a little before two by the summer clock: the sun is high in the true south.
    let mut s = in_paris(0.0);
    let r = run(&mut s, "graphic_display_options", json!({"light": {"date": "2026-06-21", "time": "13:50", "utc_offset_minutes": 120}}));
    assert_eq!(r["light"], json!({"date": "2026-06-21", "time": "13:50", "utc_offset_minutes": 120}));
    assert_eq!(r["sun"]["down"], json!(false));
    assert_eq!(r["sun"]["offset_from"], json!("given"));
    let altitude = r["sun"]["altitude"].as_f64().unwrap();
    assert!((altitude - 64.6).abs() < 1.0, "{altitude}");
    let Lit::From(june) = Look::of_3d(&s.model).lit() else { panic!("lit by the sun") };
    assert!(june[1] < -0.3 && june[0].abs() < 0.1 && june[2] > 0.85, "from the south, high: {june:?}");
    // The shortest day at the winter clock's noon hour: lower, still in the south.
    let r = run(&mut s, "graphic_display_options", json!({"light": {"date": "2026-12-21", "time": "12:50", "utc_offset_minutes": 60}}));
    assert!((r["sun"]["altitude"].as_f64().unwrap() - 17.7).abs() < 1.0, "{r}");
    let Lit::From(december) = Look::of_3d(&s.model).lit() else { panic!("lit by the sun") };
    assert!(december[1] < -0.9 && december[2] < 0.35, "{december:?}");
    // The south face is the lit one.
    let cam = camera(&s.model, 0.0);
    assert!(brightness(&s.model, &cam, SOUTH) > brightness(&s.model, &cam, EAST) + 40);
    // With true north 90 degrees east of project north, true south is the model's west: the light comes from there.
    let mut turned = in_paris(90.0);
    run(&mut turned, "graphic_display_options", json!({"light": {"date": "2026-12-21", "time": "12:50", "utc_offset_minutes": 60}}));
    let Lit::From(l) = Look::of_3d(&turned.model).lit() else { panic!("lit by the sun") };
    assert!(l[0] < -0.9 && l[1].abs() < 0.1, "{l:?}");
    // At the 180th meridian a step north crosses the date line: the light comes from where it does a degree away.
    let at = |longitude: f64, angle: f64| {
        let mut s = room();
        let name = s.model.coordinates.active.clone();
        let code = if longitude > 0.0 { "EPSG:32760" } else { "EPSG:32701" };
        run(&mut s, "location", json!({"name": name, "crs": code, "latitude": -17.0, "longitude": longitude, "angle": angle}));
        run(&mut s, "graphic_display_options", json!({"light": {"date": "2026-06-21", "time": "10:00", "utc_offset_minutes": 720}}));
        let Lit::From(l) = Look::of_3d(&s.model).lit() else { panic!("lit by the sun") };
        l
    };
    for (near, off, angle) in [(179.9995, 179.0, -90.0), (-179.9995, -179.0, 90.0)] {
        let (a, b) = (at(near, angle), at(off, angle));
        assert!(crate::view3d::dot(a, b) > 0.99, "{near} {angle}: {a:?} against {b:?}");
    }
    // South of the equator the noon sun stands in the north.
    let mut south = room();
    let name = south.model.coordinates.active.clone();
    run(&mut south, "location", json!({"name": name, "crs": "EPSG:32723", "latitude": -23.5505, "longitude": -46.6333}));
    let r = run(&mut south, "graphic_display_options", json!({"light": {"date": "2026-06-21", "time": "12:00"}}));
    // No offset given: the longitude's, three hours behind, and the reply says so.
    assert_eq!((r["sun"]["utc_offset_minutes"].clone(), r["sun"]["offset_from"].clone()), (json!(-180), json!("longitude")));
    assert_eq!(r["light"], json!({"date": "2026-06-21", "time": "12:00"}));
    let Lit::From(l) = Look::of_3d(&south.model).lit() else { panic!("lit by the sun") };
    assert!(l[1] > 0.5, "{l:?}");
}

#[test]
fn the_sun_down_or_a_project_with_no_place_leaves_the_viewers_light() {
    let mut s = in_paris(0.0);
    let r = run(&mut s, "graphic_display_options", json!({"light": {"date": "2026-06-21", "time": "01:00", "utc_offset_minutes": 120}}));
    assert_eq!(r["sun"]["down"], json!(true));
    assert!(r["sun"]["altitude"].as_f64().unwrap() < 0.0);
    assert_eq!(Look::of_3d(&s.model).lit(), Lit::Viewer, "a view lit by nothing would show nothing");
    // No place: the sun is refused, with what to do, and nothing changes; a fixed light needs none.
    let mut s = room();
    let e = s.execute("graphic_display_options", &json!({"light": {"date": "2026-06-21", "time": "12:00"}})).unwrap_err();
    assert!(e.contains("place") && e.contains("location"), "{e}");
    assert!(s.model.default_3d().is_none());
    run(&mut s, "graphic_display_options", json!({"light": {"azimuth": 135, "altitude": 45}}));
    assert_eq!(Look::of_3d(&s.model).lit(), Lit::From(toward(135.0, 45.0)));
}

#[test]
fn a_light_is_set_read_kept_in_the_file_undone_and_refused_when_wrong() {
    let mut s = in_paris(0.0);
    // The viewer's light is not told, and a file doesn't say it.
    let r = run(&mut s, "graphic_display_options", json!({"silhouette": 2}));
    assert!(r.get("light").is_none() && r.get("sun").is_none(), "{r}");
    assert!(!s.model.to_json().unwrap().contains("\"light\""));
    run(&mut s, "graphic_display_options", json!({"light": {"azimuth": -90, "altitude": 10}}));
    let v = s.model.default_3d().unwrap();
    let set = Light::Fixed { azimuth: 270.0, altitude: 10.0 };
    assert_eq!(Look::of_3d(&s.model).display(), DisplayOptions { silhouette: 2, light: set, ..Default::default() });
    // What is left out stays, the light too; it is read back.
    let r = run(&mut s, "graphic_display_options", json!({"view": v, "edges": false}));
    assert_eq!(r["light"], json!({"azimuth": 270.0, "altitude": 10.0}));
    // Kept in the file.
    let (m, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(Look::of_3d(&m).display().light, set);
    // The sun's too, with its date and time as typed.
    run(&mut s, "graphic_display_options", json!({"light": {"date": "2028-02-29", "time": "09:05:30"}}));
    let (m, _) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(json!(Look::of_3d(&m).display().light), json!({"date": "2028-02-29", "time": "09:05:30"}));
    // Refused, and nothing changes.
    let shown = Look::of_3d(&s.model).display();
    for p in [
        json!({"light": "moon"}),
        json!({"light": 3}),
        json!({"light": []}),
        json!({"light": {}}),
        json!({"light": {"azimuth": 10}}),
        json!({"light": {"azimuth": 10, "altitude": 91}}),
        json!({"light": {"azimuth": 10, "altitude": -1}}),
        json!({"light": {"azimuth": 1e300, "altitude": 10}}),
        json!({"light": {"azimuth": "south", "altitude": 10}}),
        json!({"light": {"azimuth": 10, "altitude": 10, "date": "2026-06-21"}}),
        json!({"light": {"date": "2026-02-30", "time": "12:00"}}),
        json!({"light": {"date": "2026-06-21", "time": "25:00"}}),
        json!({"light": {"date": "2026-06-21"}}),
        json!({"light": {"date": "2026-06-21", "time": "12:00", "utc_offset_minutes": 900}}),
        json!({"light": {"date": "2026-06-21", "time": "12:00", "utc_offset_minutes": 0.5}}),
        json!({"light": {"date": "2026-06-21", "time": "12:00", "zone": "CET"}}),
    ] {
        assert!(s.execute("graphic_display_options", &p).is_err(), "{p}");
        assert_eq!(Look::of_3d(&s.model).display(), shown, "{p}");
    }
    // Back to the viewer's, and undone a step at a time.
    let r = run(&mut s, "graphic_display_options", json!({"light": "viewer"}));
    assert!(r.get("light").is_none());
    assert_eq!(Look::of_3d(&s.model).lit(), Lit::Viewer);
    run(&mut s, "undo", json!({}));
    assert_eq!(Look::of_3d(&s.model).display(), shown);
}

#[test]
fn a_fixed_light_begun_from_the_viewers_stands_where_that_stood() {
    let s = room();
    for (azimuth, elevation) in [(-45.0, 30.0), (120.0, 10.0), (200.0, 60.0)] {
        let cam = Scene::new(&s.model).fit(azimuth, elevation, 400, 300);
        let Light::Fixed { azimuth: a, altitude: e } = Light::fixed_from(&cam) else { panic!("a fixed light") };
        let (was, now) = (viewer(&cam), toward(a, e));
        assert!(crate::view3d::dot(was, now) > 0.9999, "{was:?} {now:?}");
    }
}
