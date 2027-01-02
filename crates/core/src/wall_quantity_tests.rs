//! A wall's areas and volume are those of the solid the 3D view draws, however the wall leans and whatever cuts it.

use serde_json::json;

use crate::engine::Session;
use crate::face_void_tests::run;
use crate::ifc_geometry_tests::volume;
use crate::model::Id;

/// A wall along x, 6000 long, 3000 high and 200 thick, leaning `slant` degrees.
fn wall(s: &mut Session, slant: f64) -> Id {
    run(s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000, "slant": slant}))["ids"][0].as_u64().unwrap()
}

/// What the 3D view draws of element `id`, mm³.
fn drawn(s: &Session, id: Id) -> f64 {
    crate::view3d::solids(&s.model).iter().filter(|x| x.owner() == id).map(|x| volume(&x.triangles())).sum()
}

/// Wall `id`'s net area, its openings' area and its net volume, m² and m³, the volume checked against the view's.
fn measured(s: &Session, id: Id) -> (f64, f64, f64) {
    let q = s.model.quantities(id).unwrap();
    assert!((q.volume - drawn(s, id)).abs() < 1e3, "{} mm³ measured, {} drawn", q.volume, drawn(s, id));
    (q.areas.net / 1e6, q.areas.openings / 1e6, q.volume / 1e9)
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a}, not {b}");
}

#[test]
fn a_slanted_wall_is_measured_along_its_slope() {
    for slant in [10.0, -30.0] {
        let mut s = Session::new();
        let w = wall(&mut s, slant);
        let slope = 1.0 / f64::to_radians(slant).cos();
        let (net, openings, volume) = measured(&s, w);
        near(net, 18.0 * slope);
        near(openings, 0.0);
        near(volume, 3.6 * slope);
        run(&mut s, "window", json!({"wall": w, "offset": 3000}));
        let (less, openings, _) = measured(&s, w);
        assert!(openings > 0.1, "{openings}");
        near(less + openings, 18.0 * slope);
    }
}

#[test]
fn an_upright_wall_that_meets_a_slanted_one_is_measured_to_its_face() {
    let mut s = Session::new();
    wall(&mut s, 20.0);
    let w = run(&mut s, "wall", json!({"points": [[6000, 0], [6000, -4000]], "height": 3000}))["ids"][0].as_u64().unwrap();
    measured(&s, w);
}

/// A generic family with a void 400 wide and 600 high that passes through a wall it stands in, and a marker clear of it.
fn cutter(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Cutter", "category": "generic", "types": {"A": {}},
        "options": {"cut_with_voids_when_loaded": true},
        "forms": [
            {"void": true, "profile": [[-200, -400], [200, -400], [200, 400], [-200, 400]], "from": 900, "to": 1500},
            {"profile": [[-50, -650], [50, -650], [50, -550], [-50, -550]], "from": 0, "to": 50}
        ]}),
    );
}

#[test]
fn a_window_whose_family_cuts_with_voids_is_out_of_its_walls_area_and_volume() {
    let family = include_str!("../../../ci/family-window.txt").lines().find(|l| l.starts_with("family ")).unwrap();
    for slant in [0.0, 10.0] {
        let mut s = Session::new();
        s.script(family).unwrap();
        let w = wall(&mut s, slant);
        run(&mut s, "window", json!({"wall": w, "offset": 3000, "family": "Exit Window", "type": "1200 x 1500"}));
        let (net, openings, volume) = measured(&s, w);
        near(net + openings, 18.0 / f64::to_radians(slant).cos());
        if slant == 0.0 {
            near(net, 16.2);
            near(openings, 1.8);
            near(volume, 3.24);
        } else {
            assert!(openings > 1.0, "{openings}");
        }
    }
}

#[test]
fn cut_geometry_takes_from_a_walls_volume_and_uncut_gives_it_back() {
    let mut s = Session::new();
    cutter(&mut s);
    let w = wall(&mut s, 0.0);
    let c = run(&mut s, "component", json!({"family": "Cutter", "at": [3000, 0]}))["id"].as_u64().unwrap();
    near(measured(&s, w).2, 3.6);
    run(&mut s, "cut_geometry", json!({"target": w, "cutter": c}));
    let (net, openings, volume) = measured(&s, w);
    near(net, 17.76);
    near(openings, 0.24);
    near(volume, 3.552);
    // A window whose rectangle overlaps the void: what both take is taken once.
    run(&mut s, "window", json!({"wall": w, "offset": 3000}));
    measured(&s, w);
    run(&mut s, "uncut_geometry", json!({"target": w, "cutter": c}));
    measured(&s, w);
}

#[test]
fn a_walls_measure_is_kept_until_its_type_or_a_family_that_cuts_it_changes() {
    let mut s = Session::new();
    cutter(&mut s);
    let w = wall(&mut s, 0.0);
    let c = run(&mut s, "component", json!({"family": "Cutter", "at": [3000, 0]}))["id"].as_u64().unwrap();
    run(&mut s, "cut_geometry", json!({"target": w, "cutter": c}));
    near(measured(&s, w).2, 3.552);
    // Asked again with nothing changed, it is not measured again.
    let kept = s.model.derived.wall_volume(&s.model, w, true, || panic!("kept"));
    near(kept / 1e9, 3.552);
    // The elements stay as they are; only the family, then only the type, is another.
    let mut m = (*s.model).clone();
    crate::view3d::wall_volume(&m, w, true);
    let state = m.elements.state();
    m.families.get_mut("Cutter").unwrap().forms[0].to = crate::family::Expr::Number(2100.0);
    near(crate::view3d::wall_volume(&m, w, true) / 1e9, 3.504);
    let of = m.wall(w).unwrap().type_name.clone();
    let thicker = m.types.wall.get_mut(&of).unwrap();
    thicker.thickness *= 2.0;
    thicker.layers.iter_mut().for_each(|l| l.thickness *= 2.0);
    near(crate::view3d::wall_volume(&m, w, true) / 1e9, 7.008);
    assert_eq!(m.elements.state(), state);
}

#[test]
fn the_voids_of_a_component_on_a_walls_face_are_out_of_its_volume() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Niche", "category": "generic", "types": {"A": {}},
        "options": {"work_plane_based": true, "always_vertical": false},
        "forms": [
            {"void": true, "profile": [[-250, -250], [250, -250], [250, 250], [-250, 250]], "from": -100, "to": 10},
            {"profile": [[-300, 300], [300, 300], [300, 320], [-300, 320]], "to": 20}
        ]}),
    );
    let w = wall(&mut s, 0.0);
    run(&mut s, "component", json!({"family": "Niche", "at": [3000, 100, 1500], "host": {"face": {"element": w, "face": "exterior"}}}));
    // 500 by 500, 100 into the wall.
    let (_, _, volume) = measured(&s, w);
    near(volume, 3.575);
}

#[test]
fn the_ifc_base_quantities_of_a_wall_cut_by_voids_are_net_of_them() {
    let mut s = Session::new();
    cutter(&mut s);
    let w = wall(&mut s, 0.0);
    let c = run(&mut s, "component", json!({"family": "Cutter", "at": [3000, 0]}))["id"].as_u64().unwrap();
    run(&mut s, "cut_geometry", json!({"target": w, "cutter": c}));
    let text = crate::face_void_tests::ifc(&mut s);
    let of = |name: &str| -> f64 {
        let line = text.lines().find(|l| l.contains(&format!("'{name}'"))).unwrap_or_else(|| panic!("no {name}"));
        line.split('(').nth(1).unwrap().split(',').nth(3).unwrap().parse().unwrap()
    };
    near(of("GrossVolume"), 3.6);
    near(of("NetVolume"), 3.552);
    near(of("GrossSideArea"), 18.0);
    near(of("NetSideArea"), 17.76);
}

#[test]
fn a_slanted_walls_measure_is_kept_until_the_wall_or_its_type_changes() {
    let mut s = Session::new();
    let w = wall(&mut s, 10.0);
    let whole = 3.6 / f64::to_radians(10.0).cos();
    near(measured(&s, w).2, whole);
    // Asked again with nothing changed, it is not measured again.
    near(s.model.derived.wall_volume(&s.model, w, true, || panic!("kept")) / 1e9, whole);
    run(&mut s, "window", json!({"wall": w, "offset": 3000}));
    assert!(measured(&s, w).2 < whole);
    // The elements stay as they are; only the type is another.
    let mut m = (*s.model).clone();
    let net = crate::view3d::wall_volume(&m, w, true);
    let state = m.elements.state();
    let of = m.wall(w).unwrap().type_name.clone();
    let thicker = m.types.wall.get_mut(&of).unwrap();
    thicker.thickness *= 2.0;
    thicker.layers.iter_mut().for_each(|l| l.thickness *= 2.0);
    assert!(crate::view3d::wall_volume(&m, w, true) > 1.5 * net);
    assert_eq!(m.elements.state(), state);
}
