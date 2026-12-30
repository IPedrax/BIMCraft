//! Camera-dependent refinement and picking regressions.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Fineness;

use super::{Camera, Id, Look, Scene};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id: {v}"))
}

/// The family's Center (Front/Back) plane: a sketch on it is in x and z, and goes from its `from` to its `to` down y.
const FRONT: &str = "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2";
/// The cylinders' radius: 32 chords a turn stray 3.85 mm from it.
const R: f64 = 800.0;

/// Generic family `name` of `forms`, one type `T` and an instance parameter `K` that changes nothing but its key.
fn family(s: &mut Session, name: &str, forms: Vec<Value>) {
    run(
        s,
        "family",
        json!({"name": name, "category": "generic", "parameters": [{"name": "K", "value": 0, "instance": true}],
               "types": {"T": {}}, "forms": forms}),
    );
}

/// A component of family `name` at `at`, its `K` `k`.
fn place(s: &mut Session, name: &str, at: [f64; 2], k: f64) -> Id {
    id(&run(s, "component", json!({"family": name, "type": "T", "at": at, "params": {"K": k}})))
}

/// A cylinder of radius [`R`] lying along y, its axis at x = 0 and z = 1000: its round ends face south and north.
fn lying() -> Value {
    json!({"sketch": [{"centre": [0, 1000], "radius": R}], "host": {"plane": FRONT}, "from": -2000, "to": 0})
}

/// A cylinder of radius [`R`] standing from 0 to 2000 round x = 0, y = 1000.
fn standing() -> Value {
    json!({"sketch": [{"centre": [0, 1000], "radius": R}], "from": 0, "to": 2000})
}

/// A box 1000 by 600, 900 high: no curve.
fn boxy() -> Value {
    json!({"profile": [[0, 0], [1000, 0], [1000, 600], [0, 600]], "to": 900})
}

impl Scene {
    fn fineness_of(&self, id: Id) -> Fineness {
        self.finer.get(&id).copied().unwrap_or_default()
    }
}

/// A parallel camera looking north, level, `scale` px a mm, at `target`, `w` by `h` px: right is east and up is up.
fn north(scale: f64, target: [f64; 3], (w, h): (u32, u32)) -> Camera {
    Camera { azimuth: -90.0, elevation: 0.0, scale, target, width: w, height: h, lens: None, oblique: None }
}

/// The focal length in px of a 35 mm lens on a picture `w` px wide.
fn focal(w: u32) -> f64 {
    f64::from(w) * 35.0 / crate::view3d::FILM
}

/// A camera through a 35 mm lens, level, looking from `azimuth` at `target` from `d` mm off, 800 by 600 px.
fn eye(azimuth: f64, target: [f64; 3], d: f64) -> Camera {
    Camera { azimuth, elevation: 0.0, scale: focal(800) / d, target, width: 800, height: 600, lens: Some(35.0), oblique: None }
}

/// The box round component `id`'s triangles in `scene`.
fn box_of(scene: &Scene, id: Id) -> ([f64; 3], [f64; 3]) {
    scene.boxes(&[id].into_iter().collect()).remove(&id).unwrap_or_else(|| panic!("{id} drawn"))
}

/// In a picture through `cam` (looking north), how far the lying cylinder `c`'s round end, its centre at x = 0 and z = 1000,
/// falls short of the circle on its right, at most over the rows across it: px. Asserts that no pixel's middle lies past it.
fn shortfall(scene: &Scene, cam: &Camera, c: Id) -> f64 {
    let img = scene.render(cam, &[]);
    let (w, h) = (cam.width, cam.height);
    let column = |x: f64| f64::from(w) / 2.0 + (x - cam.target[0]) * cam.scale;
    let (mut rows, mut worst) = (0, 0f64);
    for y in 0..h {
        let dz = cam.target[2] - (f64::from(y) + 0.5 - f64::from(h) / 2.0) / cam.scale - 1000.0;
        let edge = column((R * R - dz * dz).max(0.0).sqrt());
        if dz.abs() >= R - 1.0 || !(2.0..f64::from(w) - 2.0).contains(&edge) {
            continue;
        }
        let Some(last) = (0..w).rev().find(|x| img.pick(f64::from(*x) + 0.5, f64::from(y) + 0.5) == Some(c)) else {
            panic!("row {y} shows nothing of it")
        };
        assert!(f64::from(last) + 0.5 <= edge + 0.01, "row {y}: a pixel past the circle");
        worst = worst.max(edge - (f64::from(last) + 0.5));
        rows += 1;
    }
    assert!(rows > 100, "{rows} rows across its edge");
    worst
}

/// A parallel view zoomed in on a cylinder's round end at 4 px a mm: refined, the picture shows it out to the circle, on every
/// row the middle of the last pixel it covers within a pixel and a half of it (half a pixel of chord, a pixel of raster), as
/// with the default chord spacing, the gap is about 15 px.
#[test]
fn zoomed_in_a_refined_parallel_view_draws_a_round_face_within_half_a_pixel() {
    let mut s = Session::new();
    family(&mut s, "Lying", vec![lying()]);
    let c = place(&mut s, "Lying", [0.0, 0.0], 0.0);
    for enabled in [false, true] {
        s.model_mut().material_priorities = enabled;
        let scene = Scene::new(&s.model);
        let cam = north(4.0, [R - 30.0, -5000.0, 1000.0], (400, 1600));
        let before = shortfall(&scene, &cam, c);
        assert!(before > 5.0, "the default's chords {before:.1} px in");
        let refined = scene.refined(&s.model, &cam, &Look::of_3d(&s.model)).unwrap_or_else(|| panic!("refined"));
        assert_eq!(refined.fineness_of(c), Fineness::for_view(4.0));
        let after = shortfall(&refined, &cam, c);
        assert!(after <= 1.5 + 1e-6, "its edge {after:.2} px from the circle");
    }
}

/// In perspective two copies near and two far of one family: each pair in its band, a shape a band, each copy placed from its
/// shape, as the card draws them.
#[test]
fn near_and_far_copies_of_a_family_are_two_shapes_each_copied() {
    let mut s = Session::new();
    family(&mut s, "Lying", vec![lying()]);
    let copies: Vec<Id> =
        [[0.0, 0.0], [1800.0, 0.0], [0.0, 2100.0], [1800.0, 2100.0]].iter().map(|at| place(&mut s, "Lying", *at, 0.0)).collect();
    let (m, look) = (std::sync::Arc::clone(&s.model), Look::of_3d(&s.model));
    let scene = Scene::new(&m);
    let mesh = crate::view3d::gpu::Mesh::new(&scene, &look).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((mesh.shapes.len(), mesh.instances.len()), (1, 4), "made as ever, one shape copied four times");
    // Looking north 2 m off the near pair's nearest point: it 0.36 a power of two finer than the 2 mm band's edge, the far pair
    // 2.1 m farther.
    let (lo, _) = box_of(&scene, copies[0]);
    let cam = eye(-90.0, [900.0, lo[1] + 1000.0, 1000.0], 3000.0);
    let refined = scene.refined(&m, &cam, &look).unwrap_or_else(|| panic!("refined"));
    let at = copies.iter().map(|c| refined.fineness_of(*c)).collect::<Vec<_>>();
    assert_eq!(at, [Fineness::for_view(0.5), Fineness::for_view(0.5), Fineness::for_view(0.25), Fineness::for_view(0.25)]);
    let shape = |id: Id| {
        refined.placements.iter().find(|(_, copy)| copy.owner == id).map(|(_, copy)| copy.shape).unwrap_or_else(|| panic!("{id} copied"))
    };
    let [a, b, c, d] = [0, 1, 2, 3].map(|k| shape(copies[k]));
    assert_eq!((a, c), (b, d), "a shape a band");
    assert_ne!(a, c, "two bands, two shapes");
    assert!(refined.shapes[a].len() > refined.shapes[c].len(), "the near band's the finer");
    let mesh = crate::view3d::gpu::Mesh::new(&refined, &look).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((mesh.shapes.len(), mesh.instances.len()), (2, 4), "on the card: two shapes, each copied twice");
}

/// Copies in a row going away from a parallel view, every one asking the same band: a budget for two and a half of them refines
/// the two nearest and no other; none, nothing.
#[test]
fn a_small_budget_refines_the_nearest_and_never_one_farther() {
    let mut s = Session::new();
    family(&mut s, "Lying", vec![lying()]);
    let row: Vec<Id> = (0..6).map(|k| place(&mut s, "Lying", [0.0, 2500.0 * f64::from(k)], 0.0)).collect();
    let (m, look) = (std::sync::Arc::clone(&s.model), Look::of_3d(&s.model));
    let scene = Scene::new(&m);
    let cam = north(0.3, [0.0, -5000.0, 1000.0], (1200, 800));
    let all = scene.refined(&m, &cam, &look).unwrap_or_else(|| panic!("refined"));
    assert!(row.iter().all(|c| all.fineness_of(*c) == Fineness::for_view(0.3)), "every one, with room for all");
    let each = all.span(row[0]).unwrap().at.len();
    let some = scene.refined_with(&m, &cam, &look, None, each * 5 / 2, &|| false).unwrap_or_else(|| panic!("refined"));
    let at: Vec<bool> = row.iter().map(|c| some.fineness_of(*c) != Fineness::DEFAULT).collect();
    assert_eq!(at, [true, true, false, false, false, false], "the two nearest");
    assert!(scene.refined_with(&m, &cam, &look, None, 0, &|| false).is_none(), "no budget, nothing refined");
}

/// An edit after a refinement: the scene brought up to date keeps each component's fineness, the edited one's too, and is the
/// whole scene made at them; an edit of the library, which makes the whole scene again, keeps them too.
#[test]
fn an_edit_after_refining_keeps_every_components_fineness() {
    let mut s = Session::new();
    family(&mut s, "Lying", vec![lying()]);
    family(&mut s, "Box", vec![boxy()]);
    let a = place(&mut s, "Lying", [0.0, 0.0], 0.0);
    let b = place(&mut s, "Lying", [-2000.0, 0.0], 1.0);
    let boxed = place(&mut s, "Box", [900.0, -3000.0], 0.0);
    let look = Look::of_3d(&s.model);
    let cam = north(0.8, [0.0, -5000.0, 1000.0], (2400, 800));
    let mut scene = Scene::new(&s.model).refined(&s.model, &cam, &look).unwrap_or_else(|| panic!("refined"));
    let fine = Fineness::for_view(0.8);
    for (cmd, p) in [
        ("move", json!({"ids": [boxed], "by": [100, 0]})),
        ("move", json!({"ids": [a], "by": [0, 300]})),
        ("modify", json!({"id": b, "params": {"K": 2}})),
        ("material", json!({"name": "Timber", "color": [200, 40, 40]})),
    ] {
        let before = std::sync::Arc::clone(&s.model);
        run(&mut s, cmd, p.clone());
        scene = scene.update(&before, &s.model);
        assert_eq!([a, b, boxed].map(|id| scene.fineness_of(id)), [fine, fine, Fineness::DEFAULT], "after {cmd} {p}");
        let whole = Scene::new_for_view_at(&s.model, scene.geometry_view, scene.finer.clone(), &|| false).unwrap();
        assert_eq!(scene.tris_list(), whole.tris_list(), "after {cmd} {p}");
        assert_eq!(scene.faces, whole.faces, "after {cmd} {p}");
    }
}

/// A camera of no numbers, or of none that make a picture, refines nothing and doesn't panic.
#[test]
fn a_hostile_camera_refines_nothing() {
    let mut s = Session::new();
    family(&mut s, "Lying", vec![lying()]);
    place(&mut s, "Lying", [0.0, 0.0], 0.0);
    let (m, look) = (std::sync::Arc::clone(&s.model), Look::of_3d(&s.model));
    let scene = Scene::new(&m);
    let good = north(0.8, [0.0, -5000.0, 1000.0], (1200, 800));
    assert!(scene.refined(&m, &good, &look).is_some(), "a good camera refines it");
    let (nan, inf) = (f64::NAN, f64::INFINITY);
    let hostile = [
        Camera { scale: 0.0, ..good },
        Camera { scale: -1.0, ..good },
        Camera { scale: nan, ..good },
        Camera { scale: inf, ..good },
        Camera { lens: Some(0.0), ..good },
        Camera { lens: Some(nan), ..good },
        Camera { lens: Some(-35.0), ..good },
        Camera { lens: Some(inf), ..good },
        Camera { width: 0, ..good },
        Camera { height: 0, ..good },
        Camera { target: [nan, 0.0, 0.0], ..good },
        Camera { target: [inf, 0.0, 0.0], ..good },
        Camera { azimuth: nan, ..good },
        Camera { elevation: inf, ..good },
        Camera { scale: 1e-300, lens: Some(35.0), ..good },
    ];
    for cam in hostile {
        assert!(scene.refined(&m, &cam, &look).is_none(), "{cam:?}");
    }
}

/// The radius of [`ring`]'s outer arc: 30° through 1000 mm.
fn ring_radius() -> f64 {
    500.0 / 15f64.to_radians().sin()
}

/// How far east [`ring`] reaches, at 600 up: its outer arc at its widest, turned to the east.
fn apex() -> f64 {
    2800.0 + ring_radius() * (1.0 - 15f64.to_radians().cos())
}

/// A ring with a profile 200 mm wide from 100 to 1100 up, its outer side an arc of
/// 30° bulging east to [`apex`], turned about the family's z from -16.875° to 16.875°. Its default build stops 21 mm short of
/// its apex.
fn ring() -> Value {
    json!({"sketch": [
        {"start": [2800, 100], "end": [2800, 1100], "turn": 30},
        {"start": [2800, 1100], "end": [2600, 1100]},
        {"start": [2600, 1100], "end": [2600, 100]},
        {"start": [2600, 100], "end": [2800, 100]},
        {"start": [0, 0], "end": [0, 100], "axis": true}],
        "host": {"plane": FRONT}, "from": -16.875, "to": 16.875})
}

/// A component's visibility test uses the default build's box widened by
/// as far as a finer build may reach past it (`fineness::finer_reach`). [`ring`]'s default box stops short of a picture
/// zoomed in to 2 px a mm whose left edge its curve crosses: refined, its curve shows there out to its apex, within half a pixel
/// of chord and one of raster.
#[test]
fn a_finer_curve_reaching_into_the_picture_past_its_default_box_is_refined_and_shows() {
    let mut s = Session::new();
    family(&mut s, "Ring", vec![ring()]);
    let c = place(&mut s, "Ring", [0.0, 0.0], 0.0);
    let (m, look) = (std::sync::Arc::clone(&s.model), Look::of_3d(&s.model));
    let scene = Scene::new(&m);
    let (_, hi) = box_of(&scene, c);
    // Looking north, 2 px a mm, the picture's left edge at 2850 east: past its default box, short of its apex.
    let (scale, w, h) = (2.0, 400u32, 400u32);
    let left = 2850.0;
    assert!(hi[0] < left && apex() > left + 10.0, "its default box to {:.1}, its apex at {:.1}", hi[0], apex());
    let cam = north(scale, [left + f64::from(w) / 2.0 / scale, -5000.0, 600.0], (w, h));
    let shows = |scene: &Scene| {
        let img = scene.render(&cam, &[]);
        (0..w).rev().find(|x| img.pick(f64::from(*x) + 0.5, f64::from(h / 2) + 0.5) == Some(c)).map(|x| left + (f64::from(x) + 0.5) / scale)
    };
    assert_eq!(shows(&scene), None, "made as ever, nothing of it on the picture");
    let refined = scene.refined(&m, &cam, &look).unwrap_or_else(|| panic!("refined: its finer curve reaches into the picture"));
    assert_eq!(refined.fineness_of(c), Fineness::for_view(scale));
    let last = shows(&refined).unwrap_or_else(|| panic!("its curve on the picture"));
    assert!(last <= apex() + 0.01 && apex() - last <= 2.0 / scale, "its last pixel at {last:.2}, its apex at {:.2}", apex());
}

#[test]
fn bands_reuse_cached_geometry_and_leave_default_scenes_and_exports_unchanged() {
    let mut s = Session::new();
    family(&mut s, "Drum", vec![lying()]);
    family(&mut s, "Box", vec![boxy()]);
    let near = place(&mut s, "Drum", [0.0, 0.0], 0.0);
    let far = place(&mut s, "Drum", [200_000.0, 0.0], 1.0);
    let flat = place(&mut s, "Box", [900.0, -3000.0], 0.0);
    let m = &s.model;
    let look = Look::of_3d(m);
    let at = |scale| north(scale, [800.0, -5000.0, 1000.0], (1200, 800));
    let before = Scene::new(m);
    let bytes = crate::gltf::export(m).unwrap().bytes;
    let refined = before.refined(m, &at(0.3), &look).unwrap();
    let band = Fineness::for_view(0.3);
    assert_eq!([near, far, flat].map(|id| refined.fineness_of(id)), [band, Fineness::DEFAULT, Fineness::DEFAULT]);
    assert!(refined.refined(m, &at(0.36), &look).is_none());
    let builds = crate::component_geometry::fine_builds();
    let zoomed = refined.refined(m, &at(0.8), &look).unwrap();
    let back = zoomed.refined(m, &at(0.3), &look).unwrap();
    assert_eq!(crate::component_geometry::fine_builds(), builds + 1, "only the closer band needs a build");
    assert_eq!(back.tris_list(), refined.tris_list());
    let out = back.refined(m, &at(0.02), &look).unwrap();
    let fresh = Scene::new(m);
    assert_eq!(before.tris_list(), fresh.tris_list());
    assert_eq!(out.tris_list(), fresh.tris_list());
    assert_eq!(out.shapes, fresh.shapes, "superseded refined shapes are removed");
    assert_eq!(bytes, crate::gltf::export(m).unwrap().bytes);
}

#[test]
fn refined_software_and_mesh_pickers_agree_on_the_surface_drawn() {
    let mut s = Session::new();
    family(&mut s, "Drum", vec![standing()]);
    let drum = place(&mut s, "Drum", [0.0, 0.0], 0.0);
    let m = &s.model;
    let look = Look::of_3d(m);
    let cam = north(2.0, [0.0, 0.0, 1000.0], (2000, 40));
    let default = Scene::new(m);
    let refined = default.refined(m, &cam, &look).unwrap();
    let mesh = super::gpu::Mesh::new(&refined, &look).unwrap();
    let image = refined.render(&cam, &[]);
    let mut differs = false;
    for x in (100..1900).step_by(25) {
        let pixel = (f64::from(x) + 0.5, 20.5);
        let hit = refined.surface_in(&image, &cam, pixel).unwrap();
        let card = mesh.surface(&cam, &[], pixel.0, pixel.1).unwrap();
        let coarse = default.face_at(&cam, pixel, &look).unwrap();
        let face = refined.face_at(&cam, pixel, &look).unwrap();
        assert_eq!((hit.id, card.id, face.owner), (drum, drum, drum));
        assert!((hit.at[1] - card.at[1]).abs() < 0.01, "{hit:?} vs {card:?}");
        assert!((hit.at[1] - face.at[1]).abs() < 0.01, "{hit:?} vs {face:?}");
        differs |= (hit.at[1] - coarse.at[1]).abs() > 1.0;
    }
    assert!(differs, "the test samples the curve between the original chords");
}

#[test]
fn memory_limits_and_cancellation_leave_the_scene_available() {
    let mut s = Session::new();
    family(&mut s, "Drum", vec![lying()]);
    place(&mut s, "Drum", [0.0, 0.0], 0.0);
    let m = &s.model;
    let look = Look::of_3d(m);
    let scene = Scene::new(m);
    let cam = north(0.8, [0.0, -5000.0, 1000.0], (1200, 800));
    assert!(scene.refined_with(m, &cam, &look, Some(256 << 20), usize::MAX, &|| false).is_none());
    assert!(scene.refined_with(m, &cam, &look, Some(16 << 30), usize::MAX, &|| true).is_none());
    assert!(scene.refined_with(m, &cam, &look, Some(16 << 30), usize::MAX, &|| false).is_some());
    assert_eq!(scene.refined_count(), 0);
}

#[test]
fn a_curve_that_exceeds_the_cutting_budget_keeps_its_default_surface_pickable() {
    let mut s = Session::new();
    let mut forms = vec![json!({"sketch": [{"centre": [0, 0], "radius": 20000}], "to": 3000})];
    for x in [-10000, 10000] {
        forms.push(json!({"sketch": [{"centre": [x, 0], "radius": 6000}], "from": 1000, "to": 4000, "void": true}));
    }
    family(&mut s, "Disc", forms);
    let id = place(&mut s, "Disc", [0.0, 0.0], 0.0);
    let m = &s.model;
    let look = Look::of_3d(m);
    let cam = north(8.0, [0.0, 0.0, 500.0], (400, 40));
    let default = Scene::new(m);
    let refined = default.refined(m, &cam, &look).unwrap();
    let Some(crate::model::Element::Component(c)) = m.elements.get(id) else { panic!("disc") };
    let mut components = crate::component_geometry::Components::new(m);
    let at = components.local_at(c, Fineness::for_view(8.0)).as_ptr();
    assert_eq!(at, components.local_at(c, Fineness::DEFAULT).as_ptr());
    let pixel = (200.5, 20.5);
    let face = refined.face_at(&cam, pixel, &look).unwrap();
    assert_eq!(face.owner, id);
    assert_eq!(Some(face), default.face_at(&cam, pixel, &look));
}
