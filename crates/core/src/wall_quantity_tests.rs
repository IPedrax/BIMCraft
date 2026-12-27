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
