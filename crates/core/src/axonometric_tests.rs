//! ТЗ-087: parallel cameras, section box framing, axonometric and oblique views, sheets and BCF.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::graphics::Look;
use crate::model::{Element, FORMAT, Model, Oblique, Perspective, View3D};
use crate::view3d::{self, Camera, ObliqueView, P3};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn view_of(s: &Session, id: u64) -> &View3D {
    match s.model.elements.get(id) {
        Some(Element::View3D(v)) => v,
        other => panic!("{id} isn't a 3D view: {other:?}"),
    }
}

fn unit(v: P3) -> P3 {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|x| x / l)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

fn near_point(a: P3, b: P3) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5)
}

fn house(s: &mut Session) {
    run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
}

#[test]
fn parallel_camera_keeps_direction_from_eye_target() {
    let mut s = Session::new();
    house(&mut s);
    let eye = [-6000.0, -9000.0, 6000.0];
    let target = [4000.0, 3000.0, 1500.0];
    let r = run(&mut s, "camera", json!({"view": "{3D}", "eye": eye, "target": target}));
    assert_eq!(r["perspective"], json!(true), "{r}");
    let id = r["id"].as_u64().unwrap();
    let off = run(&mut s, "perspective", json!({"view": id, "on": false}));
    assert_eq!(off["on"], json!(false), "{off}");
    let v = view_of(&s, id);
    assert_eq!(v.lens(), None);
    assert_eq!(v.camera, Some(crate::model::ViewCamera { eye, target }));
    let expected = unit([eye[0] - target[0], eye[1] - target[1], eye[2] - target[2]]);
    let cam = view3d::placed_camera(v, 800, 600).expect("a stored parallel camera");
    assert!(cam.lens.is_none());
    let (back, _, _) = cam.axes();
    assert!((0..3).all(|i| (back[i] - expected[i]).abs() < 1e-9), "{back:?} against {expected:?}");
    let look = Look::of(&s.model, id);
    let framed = view3d::camera_of(&s.model, v, 0.05, 20.0, &look);
    let (fback, _, _) = framed.axes();
    assert!(framed.lens.is_none());
    assert!((0..3).all(|i| (fback[i] - expected[i]).abs() < 1e-9), "{fback:?} against {expected:?}");

    // `camera {parallel: true}` makes a parallel camera at once and says so.
    let made = run(&mut s, "camera", json!({"view": "{3D}", "eye": eye, "target": target, "parallel": true}));
    assert_eq!((made["perspective"].clone(), made["parallel"].clone()), (json!(false), json!(true)), "{made}");
    let v = view_of(&s, id);
    assert_eq!(v.lens(), None);
    assert_eq!(v.camera, Some(crate::model::ViewCamera { eye, target }));
}

#[test]
fn parallel_camera_obeys_section_box_in_sheet_framing() {
    let mut s = Session::new();
    house(&mut s);
    let id = run(&mut s, "axonometric", json!({"view": "Axo", "kind": "isometric"}))["view"].as_u64().unwrap();
    let full = crate::sheet::size(&s.model, id, 100.0).unwrap();
    run(&mut s, "section_box", json!({"view": id, "on": true, "min": [0, 0, 0], "max": [4000, 3000, 1500]}));
    let cut = crate::sheet::size(&s.model, id, 100.0).unwrap();
    assert!(cut.0 < full.0 && cut.1 < full.1, "{cut:?} against {full:?}");
    let k = crate::sheet::DENSITY / 100.0;
    let room = 12.0 * crate::sheet::DENSITY;
    let look = Look::of(&s.model, id);
    let cam = view3d::camera_of(&s.model, view_of(&s, id), k, room, &look);
    assert!((cut.0 - f64::from(cam.width) / crate::sheet::DENSITY).abs() <= 0.25, "{cut:?} {}", cam.width);
    assert!((cut.1 - f64::from(cam.height) / crate::sheet::DENSITY).abs() <= 0.25, "{cut:?} {}", cam.height);
    let (lo, hi) = view3d::visible_extent(&s.model, &cam, &look).expect("the box keeps part of the walls");
    assert!(lo[0] >= -1e-6 && hi[0] <= 4000.0 + 1e-6, "{lo:?} {hi:?}");
    assert!(lo[1] >= -1e-6 && hi[1] <= 3000.0 + 1e-6, "{lo:?} {hi:?}");
    assert!(lo[2] >= -1e-6 && hi[2] <= 1500.0 + 1e-6, "{lo:?} {hi:?}");
    crate::title_block_sheet_tests::load_title_block(&mut s);
    let sheet = run(&mut s, "sheet", json!({"title_block": "Test Title Block: A3"}))["id"].as_u64().unwrap();
    let vp = run(&mut s, "place", json!({"sheet": "A101", "view": id, "scale": 100}))["id"].as_u64().unwrap();
    let corners = crate::sheet::corners(&s.model, vp).unwrap();
    let paper = s.model.sheet_paper(sheet).unwrap();
    assert!(corners.iter().all(|c| (0.0..=paper.0).contains(&c.0) && (0.0..=paper.1).contains(&c.1)), "{corners:?} in {paper:?}");
}

#[test]
fn parallel_camera_without_section_box_fits_visible_geometry() {
    let mut s = Session::new();
    let walls: Vec<u64> = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}))["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    let id = run(&mut s, "axonometric", json!({"view": "Axo", "kind": "isometric"}))["view"].as_u64().unwrap();
    let full = crate::sheet::size(&s.model, id, 100.0).unwrap();
    run(&mut s, "graphics", json!({"view": id, "hide_elements": [walls[1], walls[2], walls[3]]}));
    let partial = crate::sheet::size(&s.model, id, 100.0).unwrap();
    assert!(partial.0 < full.0 || partial.1 < full.1, "hidden walls shrink the viewport: {partial:?} against {full:?}");
    // Hiding everything falls back to the whole model (never a zero-sized viewport).
    run(&mut s, "graphics", json!({"view": id, "hide_elements": walls}));
    let empty = crate::sheet::size(&s.model, id, 100.0).unwrap();
    assert!(empty.0 > 0.0 && empty.1 > 0.0, "{empty:?}");
    assert!((empty.0 - full.0).abs() < 0.25 && (empty.1 - full.1).abs() < 0.25, "{empty:?} against {full:?}");
}

#[test]
fn axonometric_isometric_military_cavalier_have_expected_projection() {
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let base = Camera { azimuth: -45.0, elevation: 30.0, scale: 1.0, target: [0.0; 3], width: 200, height: 200, lens: None, oblique: None };

    // Isometric: all three axes show the same length.
    let iso_elevation = 0.5f64.sqrt().atan().to_degrees();
    let iso = Camera { azimuth: -45.0, elevation: iso_elevation, ..base };
    let length = |p: P3| {
        let (x, y, _) = iso.project(p);
        let (x0, y0, _) = iso.project([0.0; 3]);
        (x - x0).hypot(y - y0)
    };
    let (lx, ly, lz) = (length([1.0, 0.0, 0.0]), length([0.0, 1.0, 0.0]), length([0.0, 0.0, 1.0]));
    assert!(near(lx, ly) && near(ly, lz), "{lx} {ly} {lz}");

    // Cavalier: front x-z true size, depth +y 45° up-right at full length.
    let cavalier = Camera { oblique: Some(ObliqueView::new(Oblique::Cavalier, None, None)), ..base };
    let (_, right, up) = cavalier.axes();
    let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    assert!(near(dot([1.0, 0.0, 0.0], right), 1.0) && near(dot([0.0, 0.0, 1.0], up), 1.0));
    assert!(near(dot([0.0, 1.0, 0.0], right), s) && near(dot([0.0, 1.0, 0.0], up), s));
    let (x, y, _) = cavalier.project([0.0, 1.0, 0.0]);
    assert!(near(x, 100.0 + s) && near(y, 100.0 - s), "y goes up-right: {x}, {y}");

    // Military: plan x-y at ±45° true size, z vertical true size.
    let military = Camera { oblique: Some(ObliqueView::new(Oblique::Military, None, None)), ..base };
    let (_, right, up) = military.axes();
    assert!(near(dot([1.0, 0.0, 0.0], right), s) && near(dot([1.0, 0.0, 0.0], up), s));
    assert!(near(dot([0.0, 1.0, 0.0], right), s) && near(dot([0.0, 1.0, 0.0], up), -s));
    assert!(near(dot([0.0, 0.0, 1.0], right), 0.0) && near(dot([0.0, 0.0, 1.0], up), 1.0));
    let (x, y, _) = military.project([0.0, 0.0, 1.0]);
    assert!(near(x, 100.0) && near(y, 99.0), "z goes straight up: {x}, {y}");

    // project / point_at / unproject are mutually inverse in all three projections.
    for cam in [iso, cavalier, military] {
        let p = [1234.5, -678.9, 2345.6];
        let (x, y, z) = cam.project(p);
        assert!(near_point(cam.point_at((x, y), z), p), "{cam:?}: {p:?}");
        let (x, y, z) = cam.project(cam.point_at((150.3, 88.2), 42.0));
        assert!((x - 150.3).abs() < 1e-6 && (y - 88.2).abs() < 1e-6 && (z - 42.0).abs() < 1e-6, "{x} {y} {z}");
        let depth0 = cam.unproject((137.0, 64.0));
        let (x, y, z) = cam.project(depth0);
        assert!((x - 137.0).abs() < 1e-6 && (y - 64.0).abs() < 1e-6 && z.abs() < 1e-6, "{x} {y} {z}");
    }
}

#[test]
fn oblique_view_renders_clipped_by_section_box() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "height": 3000}));
    let model = &*s.model;
    let scene = crate::view3d::Scene::new(model);
    let cavalier = Camera {
        azimuth: -45.0,
        elevation: 30.0,
        scale: 0.05,
        target: [4000.0, 0.0, 1500.0],
        width: 600,
        height: 400,
        lens: None,
        oblique: Some(ObliqueView::new(Oblique::Cavalier, None, None)),
    };
    let drawn = |img: &crate::view3d::Image| {
        (0..img.height)
            .flat_map(|y| (0..img.width).map(move |x| (x, y)))
            .filter(|&(x, y)| img.color(f64::from(x), f64::from(y)) != crate::render::PAPER)
            .count()
    };
    let full_look = Look::default();
    let full = scene.render_in(&cavalier, &[], &full_look);
    assert!(drawn(&full) > 100, "the wall is drawn");
    let cut = ([0.0, -500.0, 0.0], [4000.0, 500.0, 3000.0]);
    let cut_look = Look::default().with_section_box(Some(cut));
    let clipped = scene.render_in(&cavalier, &[], &cut_look);
    let clipped_pixels = drawn(&clipped);
    let full_pixels = drawn(&full);
    assert!(clipped_pixels > 50 && clipped_pixels < full_pixels, "cut {clipped_pixels} against full {full_pixels}");
    // A pixel on the half outside the section box has nothing in the clipped picture.
    let (px, py, _) = cavalier.project([7010.0, 0.0, 2010.0]);
    if px >= 0.0 && py >= 0.0 && px < f64::from(clipped.width) && py < f64::from(clipped.height) {
        assert!(full.pick(px, py).is_some(), "the full picture shows the wall at {px}, {py}");
        assert_eq!(clipped.pick(px, py), None, "the cut picture hides it");
    }
    // Caps are cut and drawn in the oblique view too.
    let caps = crate::view3d::CapSource::new(model).caps_in(model, None, &cut_look);
    assert!(!caps.is_empty());
    let mut capped = clipped.clone();
    capped.capped(&cavalier, &caps, &[], &cut_look);
    assert!(drawn(&capped) > clipped_pixels, "the caps fill what the box cuts");
    let military = Camera { oblique: Some(ObliqueView::new(Oblique::Military, None, None)), ..cavalier };
    let military_clipped = scene.render_in(&military, &[], &cut_look);
    assert!(drawn(&military_clipped) > 0, "military renders too");

    // The card's view uses the same axes, and cuts the same section box.
    let look_with_cut = Look::of_3d(model).with_section_box(Some(cut));
    let mesh = crate::view3d::gpu::Mesh::new(&scene, &look_with_cut).unwrap();
    let view = mesh.view(&cavalier);
    let (back, right, up) = cavalier.axes();
    assert!((0..3).all(|i| (f64::from(view.back[i]) - back[i]).abs() < 1e-5), "{:?}", view.back);
    assert!((0..3).all(|i| (f64::from(view.right[i]) - right[i]).abs() < 1e-5), "{:?}", view.right);
    assert!((0..3).all(|i| (f64::from(view.up[i]) - up[i]).abs() < 1e-5), "{:?}", view.up);
    assert!(!mesh.visible(&cavalier).vertices.is_empty(), "an oblique view draws the mesh's groups");
}

#[test]
fn axonometric_and_camera_commands() {
    let mut s = Session::new();
    house(&mut s);
    // Reading before the default 3D view exists makes nothing and says what the default is.
    let read = run(&mut s, "axonometric", json!({}));
    assert!(read["view"].is_null(), "{read}");
    assert_eq!((read["kind"].as_str(), read["oblique"].is_null()), (Some("free"), true), "{read}");
    assert_eq!((read["perspective"].clone(), read["parallel"].clone()), (json!(false), json!(true)), "{read}");
    assert!(s.model.default_3d().is_none(), "reading changes nothing");

    let iso = run(&mut s, "axonometric", json!({"kind": "isometric"}));
    let id = iso["view"].as_u64().unwrap();
    let iso_elevation = 0.5f64.sqrt().atan().to_degrees();
    assert_eq!(iso["kind"].as_str(), Some("isometric"), "{iso}");
    assert!(near(iso["azimuth"].as_f64().unwrap(), -45.0) && near(iso["elevation"].as_f64().unwrap(), iso_elevation), "{iso}");
    assert_eq!((iso["oblique"].is_null(), iso["perspective"].clone(), iso["parallel"].clone()), (true, json!(false), json!(true)));
    let v = view_of(&s, id);
    assert_eq!(v.oblique, None);
    assert_eq!(v.camera, None);
    assert_eq!(v.parallel_frame, None);
    assert_eq!(v.perspective, Some(Perspective { lens: view3d::LENS, on: false }));

    let military = run(&mut s, "axonometric", json!({"view": id, "kind": "military"}));
    assert_eq!(military["oblique"].as_str(), Some("military"), "{military}");
    assert_eq!(view_of(&s, id).oblique, Some(Oblique::Military));
    let back = run(&mut s, "axonometric", json!({"view": id}));
    assert_eq!((back["kind"].as_str(), back["oblique"].as_str()), (Some("military"), Some("military")), "{back}");

    let cavalier = run(&mut s, "axonometric", json!({"view": id, "kind": "cavalier"}));
    assert_eq!(cavalier["oblique"].as_str(), Some("cavalier"), "{cavalier}");
    assert_eq!(view_of(&s, id).oblique, Some(Oblique::Cavalier));

    let free = run(&mut s, "axonometric", json!({"view": id, "kind": "free", "azimuth": 30.0, "elevation": 20.0}));
    assert!(free["oblique"].is_null(), "{free}");
    assert!(near(free["azimuth"].as_f64().unwrap(), 30.0) && near(free["elevation"].as_f64().unwrap(), 20.0), "{free}");
    let v = view_of(&s, id);
    assert_eq!((v.oblique, v.camera, v.parallel_frame), (None, None, None));
    assert!(near(v.azimuth, 30.0) && near(v.elevation, 20.0));
    let kept = run(&mut s, "axonometric", json!({"view": id, "kind": "free"}));
    assert!(near(kept["azimuth"].as_f64().unwrap(), 30.0) && near(kept["elevation"].as_f64().unwrap(), 20.0), "{kept}");
    // Angles out of range are refused.
    let e = s.execute("axonometric", &json!({"view": id, "kind": "free", "elevation": 91.0})).unwrap_err();
    assert!(e.contains("elevation"), "{e}");
    let e = s.execute("axonometric", &json!({"view": id, "kind": "no such preset"})).unwrap_err();
    assert!(e.contains("kind"), "{e}");

    // camera {parallel:true} keeps the direction, resets oblique and leaves the lens for perspective again.
    let made = run(&mut s, "camera", json!({"view": id, "eye": [12000, -10000, 8000], "target": [0, 0, 1500], "parallel": true}));
    assert_eq!(
        (made["perspective"].clone(), made["parallel"].clone(), made["lens"].as_f64()),
        (json!(false), json!(true), Some(view3d::LENS)),
        "{made}"
    );
    let v = view_of(&s, id);
    assert_eq!((v.lens(), v.oblique), (None, None));
    assert_eq!(v.camera, Some(crate::model::ViewCamera { eye: [12000.0, -10000.0, 8000.0], target: [0.0, 0.0, 1500.0] }));
    assert_eq!(v.perspective, Some(Perspective { lens: view3d::LENS, on: false }));
    let read = run(&mut s, "camera", json!({"view": id}));
    assert_eq!((read["perspective"].clone(), read["parallel"].clone()), (json!(false), json!(true)), "{read}");

    // Turning perspective on clears oblique; turning it off returns to the parallel orthographic view.
    let _ = run(&mut s, "axonometric", json!({"view": id, "kind": "military"}));
    let on = run(&mut s, "perspective", json!({"view": id, "on": true}));
    assert_eq!(on["on"], json!(true));
    let v = view_of(&s, id);
    assert_eq!((v.oblique, v.lens()), (None, Some(view3d::LENS)));
    let off = run(&mut s, "perspective", json!({"view": id, "on": false}));
    assert_eq!(off["on"], json!(false));
    assert_eq!(view_of(&s, id).oblique, None);

    // Saving and opening keeps the oblique preset and the camera.
    let _ = run(&mut s, "axonometric", json!({"view": id, "kind": "cavalier"}));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("axo.bimcraft");
    run(&mut s, "save", json!({"path": path}));
    let before = s.model.clone();
    run(&mut s, "open", json!({"path": path}));
    assert_eq!(*s.model, *before);
    assert_eq!(view_of(&s, id).oblique, Some(Oblique::Cavalier));

    // A file of 21 or 22 opens in the current format. The message for a newer file gives the supported version.
    assert_eq!(FORMAT, 23);
    let mut old = serde_json::to_value(&*s.model).unwrap();
    old["format"] = json!(22);
    let (opened, _) = Model::read(&old.to_string()).unwrap();
    assert_eq!(opened.format, FORMAT);
    let mut newer = serde_json::to_value(&*s.model).unwrap();
    newer["format"] = json!(FORMAT + 1);
    let e = Model::read(&newer.to_string()).unwrap_err();
    assert!(e.contains("saved by a newer BIMCraft") && e.contains(&format!("reads up to {FORMAT}")), "{e}");
}

#[test]
fn oblique_view_angle_and_scale_shape_the_projection() {
    let base = Camera { azimuth: -45.0, elevation: 30.0, scale: 1.0, target: [0.0; 3], width: 200, height: 200, lens: None, oblique: None };
    let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());

    // Cavalier: front x-z true size, depth +y at 30° with half length.
    let cavalier = Camera { oblique: Some(ObliqueView::new(Oblique::Cavalier, Some(30.0), Some(0.5))), ..base };
    let (_, right, up) = cavalier.axes();
    assert!(near(dot([1.0, 0.0, 0.0], right), 1.0) && near(dot([0.0, 0.0, 1.0], up), 1.0));
    assert!(near(dot([0.0, 1.0, 0.0], right), 0.5 * c) && near(dot([0.0, 1.0, 0.0], up), 0.5 * s));
    let (x, y, _) = cavalier.project([0.0, 1.0, 0.0]);
    assert!(near(x, 100.0 + 0.5 * c) && near(y, 100.0 - 0.5 * s), "{x}, {y}");

    // Military: plan rotated by 30°, height z vertical at half length.
    let military = Camera { oblique: Some(ObliqueView::new(Oblique::Military, Some(30.0), Some(0.5))), ..base };
    let (_, right, up) = military.axes();
    assert!(near(dot([1.0, 0.0, 0.0], right), c) && near(dot([1.0, 0.0, 0.0], up), s));
    assert!(near(dot([0.0, 1.0, 0.0], right), s) && near(dot([0.0, 1.0, 0.0], up), -c));
    assert!(near(dot([0.0, 0.0, 1.0], right), 0.0) && near(dot([0.0, 0.0, 1.0], up), 0.5));
    for cam in [cavalier, military] {
        let p = [1234.5, -678.9, 2345.6];
        let (x, y, z) = cam.project(p);
        assert!(near_point(cam.point_at((x, y), z), p), "{cam:?}");
    }

    // The command sets and reads them, keeps them when switching kinds, modify edits them, invalid values are refused.
    let mut s = Session::new();
    house(&mut s);
    let id = run(&mut s, "axonometric", json!({"view": "Axo", "kind": "cavalier", "angle": 30.0, "scale": 0.5}))["view"].as_u64().unwrap();
    let v = view_of(&s, id);
    assert_eq!((v.oblique, v.oblique_angle, v.oblique_scale), (Some(Oblique::Cavalier), Some(30.0), Some(0.5)));
    let read = run(&mut s, "axonometric", json!({"view": id}));
    assert_eq!((read["angle"].as_f64(), read["scale"].as_f64()), (Some(30.0), Some(0.5)), "{read}");
    let switched = run(&mut s, "axonometric", json!({"view": id, "kind": "military"}));
    assert_eq!((switched["angle"].as_f64(), switched["scale"].as_f64()), (Some(30.0), Some(0.5)), "{switched}");
    assert_eq!(view_of(&s, id).oblique, Some(Oblique::Military));
    run(&mut s, "modify", json!({"id": id, "oblique_angle": 60.0, "oblique_scale": 2.0}));
    let v = view_of(&s, id);
    assert_eq!((v.oblique_angle(), v.oblique_scale()), (60.0, 2.0));
    let e = s.execute("axonometric", &json!({"view": id, "kind": "cavalier", "scale": -1.0})).unwrap_err();
    assert!(e.contains("scale"), "{e}");
    let e = s.execute("modify", &json!({"id": id, "oblique_angle": 500.0})).unwrap_err();
    assert!(e.contains("oblique angle"), "{e}");
    let e = s.execute("axonometric", &json!({"view": id, "kind": "free", "scale": 0.5})).unwrap_err();
    assert!(e.contains("angle") || e.contains("scale"), "{e}");
    run(&mut s, "axonometric", json!({"view": id, "kind": "free", "azimuth": 0.0, "elevation": 0.0}));
    let v = view_of(&s, id);
    assert_eq!((v.oblique, v.oblique_angle, v.oblique_scale), (None, None, None));
}

#[test]
fn sheet_and_pdf_place_axonometric_at_scale() {
    let mut s = Session::new();
    house(&mut s);
    let id = run(&mut s, "axonometric", json!({"view": "Axo", "kind": "isometric"}))["view"].as_u64().unwrap();
    crate::title_block_sheet_tests::load_title_block(&mut s);
    let sheet = run(&mut s, "sheet", json!({"title_block": "Test Title Block: A3"}))["id"].as_u64().unwrap();
    let vp = run(&mut s, "place", json!({"sheet": "A101", "view": id, "scale": 100}))["id"].as_u64().unwrap();
    let size = crate::sheet::size(&s.model, id, 100.0).unwrap();
    let k = crate::sheet::DENSITY / 100.0;
    let room = 12.0 * crate::sheet::DENSITY;
    let look = Look::of(&s.model, id);
    let cam = view3d::camera_of(&s.model, view_of(&s, id), k, room, &look);
    assert!((size.0 - f64::from(cam.width) / crate::sheet::DENSITY).abs() <= 0.25, "{size:?} {}", cam.width);
    assert!((size.1 - f64::from(cam.height) / crate::sheet::DENSITY).abs() <= 0.25, "{size:?} {}", cam.height);
    // The picture on the sheet is the projection of what is visible, at 1 : 100, plus ROOM on each side.
    let (lo, hi) = view3d::visible_extent(&s.model, &cam, &look).expect("visible walls");
    let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for i in 0..8 {
        let p = [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
        let (x, y, _) = cam.project(p);
        (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
    }
    let expected_w = (x1 - x0) / crate::sheet::DENSITY + 24.0;
    let expected_h = (y1 - y0) / crate::sheet::DENSITY + 24.0;
    assert!((size.0 - expected_w).abs() < 0.35, "{size:?} against {expected_w} x {expected_h}");
    assert!((size.1 - expected_h).abs() < 0.35, "{size:?} against {expected_w} x {expected_h}");
    assert!(!crate::sheet::corners(&s.model, vp).unwrap().is_empty());
    let drawing = crate::sheet::draw(&s.model, sheet).expect("the sheet draws");
    assert!(!drawing.prims.is_empty(), "the sheet has its picture");
    // PDF: one A3 page with the sheet, its viewport not empty.
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("axo.pdf");
    let out = run(&mut s, "export", json!({"format": "pdf", "path": pdf, "view": sheet}));
    assert!(out["failed"].as_array().unwrap().is_empty(), "{out}");
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(text.matches("/Type/Page/").count(), 1);
    assert!(text.contains("/MediaBox[0 0 1190.5511 841.8898]"), "A3 page");
}

#[test]
fn parallel_bcf_camera_roundtrip() {
    let mut s = Session::new();
    house(&mut s);
    let eye = [-6000.0, -9000.0, 6000.0];
    let target = [4000.0, 3000.0, 1500.0];
    let id = run(&mut s, "camera", json!({"view": "{3D}", "eye": eye, "target": target, "parallel": true}))["id"].as_u64().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("parallel.bcfzip");
    let out = run(&mut s, "export", json!({"format": "bcf3", "path": path, "view": id}));
    assert!(out["failed"].as_array().unwrap().is_empty(), "{out}");
    let parts = crate::xlsx::unzip(&std::fs::read(&path).unwrap());
    let vp = parts.iter().find(|(n, _)| n.ends_with("viewpoint.bcfv")).map(|(_, v)| v.clone()).expect("a viewpoint");
    assert!(vp.contains("<OrthogonalCamera>") && vp.contains("<CameraDirection>"), "{vp}");
    let archive = run(&mut s, "bcf_read", json!({"path": path}));
    let topic = archive["topics"][0]["guid"].clone();
    let opened = run(&mut s, "bcf_view", json!({"path": path, "topic": topic}));
    let new_id = opened["view"].as_u64().unwrap();
    let v = view_of(&s, new_id);
    assert!(v.parallel_frame.is_some(), "an orthographic BCF brings a parallel frame");
    let cam = view3d::placed_camera(v, 640, 480).expect("the imported parallel camera");
    assert!(cam.lens.is_none());
    let expected = unit([eye[0] - target[0], eye[1] - target[1], eye[2] - target[2]]);
    let (back, _, _) = cam.axes();
    assert!((0..3).all(|i| (back[i] - expected[i]).abs() < 1e-3), "{back:?} against {expected:?}");
    // Exporting the opened parallel view keeps it an orthogonal camera.
    let again = dir.path().join("again.bcfzip");
    let out = run(&mut s, "export", json!({"format": "bcf3", "path": again, "view": new_id}));
    assert!(out["failed"].as_array().unwrap().is_empty(), "{out}");
    let parts = crate::xlsx::unzip(&std::fs::read(&again).unwrap());
    let vp = parts.iter().find(|(n, _)| n.ends_with("viewpoint.bcfv")).map(|(_, v)| v.clone()).unwrap();
    assert!(vp.contains("<OrthogonalCamera>") && !vp.contains("<PerspectiveCamera>"), "{vp}");

    // An oblique view exports as the nearest orthographic parallel camera rather than failing.
    let _ = run(&mut s, "axonometric", json!({"view": id, "kind": "military"}));
    let oblique_path = dir.path().join("oblique.bcfzip");
    let out = run(&mut s, "export", json!({"format": "bcf3", "path": oblique_path, "view": id}));
    assert!(out["failed"].as_array().unwrap().is_empty(), "{out}");
    let parts = crate::xlsx::unzip(&std::fs::read(&oblique_path).unwrap());
    let vp = parts.iter().find(|(n, _)| n.ends_with("viewpoint.bcfv")).map(|(_, v)| v.clone()).unwrap();
    assert!(vp.contains("<OrthogonalCamera>"), "{vp}");
}

#[test]
fn a_camera_is_kept_through_axonometric_and_returns_to_perspective_in_place() {
    let mut s = Session::new();
    house(&mut s);
    let eye = [-1000.0, 3000.0, 1600.0];
    let target = [4000.0, 3000.0, 1200.0];
    let id = run(&mut s, "camera", json!({"eye": eye, "target": target}))["id"].as_u64().unwrap();
    let stored = crate::model::ViewCamera { eye, target };
    let level = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Level(_)).then_some(*id)).expect("a level");
    let mark = |s: &Session| {
        let d = crate::render::plan(&s.model, level, 900, 700);
        d.owners.iter().flatten().any(|o| *o == id)
    };
    assert_eq!(view_of(&s, id).camera, Some(stored));
    assert!(mark(&s), "the camera view has its mark on the plan");
    let before = view3d::placed_camera(view_of(&s, id), 800, 600).expect("its perspective camera");
    for kind in ["isometric", "free", "military", "cavalier"] {
        run(&mut s, "axonometric", json!({"view": id, "kind": kind}));
        let v = view_of(&s, id);
        assert_eq!(v.camera, Some(stored), "{kind}: the stored camera is kept");
        assert!(v.active_camera().is_none(), "{kind}: the preset frames the view, not the camera");
        assert!(view3d::placed_camera(v, 800, 600).is_none(), "{kind}: the stored camera is not used while the preset turns the view");
        assert!(mark(&s), "{kind}: the camera keeps its mark on the plan");
        let fitted = view3d::camera_of(&s.model, v, 0.05, 20.0, &Look::of(&s.model, id));
        assert!(fitted.lens.is_none(), "{kind}: still a parallel view");
    }
    let back = run(&mut s, "perspective", json!({"view": id, "on": true}));
    assert_eq!(back["on"], json!(true), "{back}");
    let v = view_of(&s, id);
    assert_eq!(v.camera, Some(stored), "perspective comes back to the same camera");
    assert_eq!(v.active_camera(), Some(stored));
    assert!(mark(&s), "the mark is still on the plan");
    let after = view3d::placed_camera(v, 800, 600).expect("its perspective camera again");
    assert_eq!(after.lens, before.lens);
    assert_eq!(after.target, before.target);
    assert!(near_point(after.eye().unwrap(), before.eye().unwrap()), "{:?} against {:?}", after.eye(), before.eye());
    let rendered = run(&mut s, "render", json!({"view": id, "width": 200, "height": 150}));
    assert_eq!(rendered["eye"], json!(eye), "{rendered}");
    assert_eq!(rendered["target"], json!(target), "{rendered}");
}
