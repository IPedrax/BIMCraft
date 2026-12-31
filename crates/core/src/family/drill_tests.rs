//! Through-void profiles, compared with the mesh cutter where the fast path cannot be used.

use serde_json::{Value, json};

use super::*;
use crate::engine::Session;
use crate::view3d::P3;

/// A 1000 x 1000 x 100 slab (form 1) and `voids` after it; its pieces for its one type.
fn slab_less(voids: &[Value]) -> Vec<Piece> {
    let mut forms = vec![slab()];
    forms.extend(voids.iter().cloned());
    let mut s = Session::new();
    s.execute("family", &json!({"name": "S", "category": "generic", "types": {"A": {}}, "forms": forms})).unwrap_or_else(|e| panic!("{e}"));
    let f = &s.model.families["S"];
    f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap()
}

fn square(x0: f64, y0: f64, x1: f64, y1: f64, from: f64, to: f64) -> Value {
    json!({"profile": [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], "from": from, "to": to, "void": true})
}

fn volume(tris: &[[P3; 3]]) -> f64 {
    crate::ifc_geometry_tests::volume(tris)
}

#[test]
fn a_void_through_a_slab_is_a_hole_of_its_profile() {
    let p = slab_less(&[square(400.0, 400.0, 600.0, 600.0, -10.0, 110.0)]);
    let tris = &p[0].tris;
    assert!((volume(tris) - (1e8 - 200.0 * 200.0 * 100.0)).abs() < 1e-3, "{}", volume(tris));
    assert!(drill::watertight(tris));
    // A square with a square hole: its two caps of 8 triangles each, its 8 sides of 2.
    assert_eq!(tris.len(), 32, "two caps and eight walls");
    let outlines = views::plan_cut_outlines(tris, 50.0);
    assert_eq!(outlines.len(), 2);
    let mut areas: Vec<_> = outlines.iter().map(|ring| crate::geom::area(ring).abs()).collect();
    areas.sort_by(f64::total_cmp);
    assert_eq!(areas, [40_000.0, 1_000_000.0]);
    // Two holes apart, one reaching just to the slab's faces.
    let p = slab_less(&[square(100.0, 100.0, 300.0, 300.0, -10.0, 110.0), square(700.0, 700.0, 900.0, 900.0, 0.0, 100.0)]);
    assert!((volume(&p[0].tris) - (1e8 - 2.0 * 200.0 * 200.0 * 100.0)).abs() < 1e-3);
    assert!(drill::watertight(&p[0].tris));
}

#[test]
fn a_void_that_doesnt_drill_straight_through_is_cut_as_before() {
    // Half way down: a pocket, cut.
    let pocket = slab_less(&[square(400.0, 400.0, 600.0, 600.0, 50.0, 110.0)]);
    assert!((volume(&pocket[0].tris) - (1e8 - 200.0 * 200.0 * 50.0)).abs() < 1e-3);
    // Over the slab's edge: a notch, cut.
    let notch = slab_less(&[square(900.0, 400.0, 1100.0, 600.0, -10.0, 110.0)]);
    assert!((volume(&notch[0].tris) - (1e8 - 100.0 * 200.0 * 100.0)).abs() < 1e-3);
    // Two voids overlapping each other: both cut, as before.
    let both = slab_less(&[square(400.0, 400.0, 600.0, 600.0, -10.0, 110.0), square(500.0, 400.0, 700.0, 600.0, -10.0, 110.0)]);
    assert!((volume(&both[0].tris) - (1e8 - 300.0 * 200.0 * 100.0)).abs() < 1e-3, "{}", volume(&both[0].tris));
    // Cut, its triangles meet at corners a cap's edges run through: more of them than the drilled slab's 32.
    assert!(both[0].tris.len() > 32);
}

/// A slab and its hole repeated by an array are drilled once and moved; a void that isn't repeated cuts the item it stands in.
#[test]
fn a_drilled_solid_is_repeated_with_its_hole_and_cut_by_what_isnt_repeated() {
    let ids = ["a1", "a2", "a3"].map(|k| format!("00000000-0000-4000-8000-0000000000{k}"));
    let mut forms = vec![slab(), square(400.0, 400.0, 600.0, 600.0, -10.0, 110.0)];
    for (f, id) in forms.iter_mut().zip(&ids) {
        f["guid"] = json!(id);
    }
    let family = |forms: &[Value]| {
        let mut s = Session::new();
        let p = json!({"name": "S", "category": "generic", "types": {"A": {}}, "forms": forms,
            "groups": [{"guid": ids[2], "name": "Slab", "forms": [ids[0], ids[1]]}],
            "arrays": [{"group": ids[2], "count": 3, "to": [2000, 0]}]});
        s.execute("family", &p).unwrap_or_else(|e| panic!("{e}"));
        let f = &s.model.families["S"];
        f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap()
    };
    let one = 1e8 - 200.0 * 200.0 * 100.0;
    let drilled = family(&forms);
    assert_eq!(drilled.iter().map(|p| p.tris.len()).collect::<Vec<_>>(), [32; 3], "each swept with its hole");
    assert!(drilled.iter().all(|p| (volume(&p.tris) - one).abs() < 1e-3 && drill::watertight(&p.tris)));
    // Through the second slab alone, which stands 2 m along.
    forms.push(square(2100.0, 100.0, 2200.0, 200.0, -10.0, 110.0));
    let volumes: Vec<f64> = family(&forms).iter().map(|p| volume(&p.tris)).collect();
    for (v, want) in volumes.iter().zip([one, one - 100.0 * 100.0 * 100.0, one]) {
        assert!((v - want).abs() < 1e-3, "{volumes:?}");
    }
}

/// Its points, each at most once, rounded to a thousandth of a millimetre.
fn corners(tris: &[[P3; 3]]) -> std::collections::BTreeSet<[i64; 3]> {
    tris.iter().flatten().map(|p| p.map(|x| (x * 1e3).round() as i64)).collect()
}

#[test]
fn a_drilled_hole_is_where_its_void_is() {
    // An L, off the slab's centre and like no turn or mirror of itself: a hole shifted, turned or mirrored has other points.
    let l = [[150.0, 620.0], [380.0, 620.0], [380.0, 700.0], [230.0, 700.0], [230.0, 860.0], [150.0, 860.0]];
    let void = json!({"profile": l, "from": -10, "to": 110, "void": true});
    let p = slab_less(&[void]);
    let tris = &p[0].tris;
    let mut want = std::collections::BTreeSet::new();
    for z in [0.0, 100.0] {
        for [x, y] in [[0.0, 0.0], [1000.0, 0.0], [1000.0, 1000.0], [0.0, 1000.0]].into_iter().chain(l) {
            want.insert([x, y, z].map(|v: f64| (v * 1e3).round() as i64));
        }
    }
    assert_eq!(corners(tris), want, "the slab's corners and the L's, top and bottom");
    // Swept with its hole: two caps of ten triangles (ten corners, one hole) and ten sides of two, no cut's extra corners.
    assert_eq!(tris.len(), 2 * 10 + 10 * 2, "{}", tris.len());
    assert!(drill::watertight(tris));
    let area = 230.0 * 80.0 + 80.0 * 160.0;
    assert!((volume(tris) - (1e8 - area * 100.0)).abs() < 1e-3, "{}", volume(tris));
}

#[test]
fn a_void_that_misses_the_body_leaves_the_others_drilled() {
    // The second void is off the slab: it cuts nothing, so the first still drills it.
    let p = slab_less(&[square(400.0, 400.0, 600.0, 600.0, -10.0, 110.0), square(1200.0, 400.0, 1400.0, 600.0, -10.0, 110.0)]);
    assert_eq!(p[0].tris.len(), 32, "swept with its hole, not cut");
    assert!((volume(&p[0].tris) - (1e8 - 200.0 * 200.0 * 100.0)).abs() < 1e-3);
}

#[test]
fn checking_where_voids_drill_has_a_budget() {
    // Many holes in a grid, their edges in line: drilled, every one. The checks of each against each are counted, on a
    // budget of their own, and one too small for them sends it to the cut.
    let holes: Vec<Value> = (0..36)
        .map(|k| {
            let (x, y) = (100.0 + 140.0 * (k % 6) as f64, 100.0 + 140.0 * (k / 6) as f64);
            square(x, y, x + 60.0, y + 60.0, -10.0, 110.0)
        })
        .collect();
    let mut forms = vec![slab()];
    forms.extend(holes);
    let (f, values, _) = solids(forms);
    let drilled = f.pieces(&values).unwrap();
    // Two caps of 218 triangles each and 148 walls of two triangles each.
    assert_eq!(drilled[0].tris.len(), 732);
    assert!(drill::watertight(&drilled[0].tris));
    assert!((volume(&drilled[0].tris) - (1e8 - 36.0 * 60.0 * 60.0 * 100.0)).abs() < 1e-3);
    let legacy = drill::with_budget(0, || f.pieces(&values));
    let limited = drill::with_budget(2000, || f.pieces(&values));
    assert_eq!(limited, legacy);
}

fn slab() -> Value {
    json!({"profile": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]], "from": 0, "to": 100})
}

/// The family `forms` make, its values for its one type, and each form's solid.
fn solids(forms: Vec<Value>) -> (crate::family::Family, BTreeMap<String, crate::family::Val>, Vec<Vec<[P3; 3]>>) {
    let mut s = Session::new();
    s.execute("family", &json!({"name": "S", "category": "generic", "types": {"A": {}}, "forms": forms})).unwrap_or_else(|e| panic!("{e}"));
    let f = s.model.families["S"].clone();
    let values = f.values("A", &BTreeMap::new()).unwrap();
    let mut read = std::collections::HashMap::new();
    let tris = (0..f.forms.len()).map(|i| f.solid(i, &values, &mut read).unwrap().map_or_else(Vec::new, |p| p.tris)).collect();
    (f, values, tris)
}

#[test]
fn a_drill_that_falls_back_leaves_the_cut_its_whole_budget() {
    // A round hole through the slab, then a pocket that doesn't go through: neither drills, and checking whether they do
    // mustn't take from what cutting them may spend. A family that cut with just enough before still builds.
    let round = json!({"sketch": [{"centre": [300, 300], "radius": 100}], "from": -10, "to": 110, "void": true});
    let (f, values, tris) = solids(vec![slab(), round, square(600.0, 600.0, 800.0, 800.0, 50.0, 110.0)]);
    let mut csg = crate::csg::Meter::default();
    let once = crate::csg::subtract(&tris[0], &tris[1], &mut csg).unwrap();
    let cut = crate::csg::subtract(&once, &tris[2], &mut csg).unwrap();
    let work = crate::csg::Meter::default().left() - csg.left();
    let built = f
        .build(&MeshKernel, &values, &mut std::collections::HashMap::new(), &mut crate::csg::Meter::poor(work))
        .expect("as much as before");
    assert_eq!(built[0].tris, cut, "cut as before");
    assert!(
        f.build(&MeshKernel, &values, &mut std::collections::HashMap::new(), &mut crate::csg::Meter::poor(work - 1)).is_err(),
        "no more"
    );
}

#[test]
fn edges_in_line_but_for_rounding_still_meet() {
    // A slab turned on its plane, and a void inside it, one side along the slab's own: computed apart, the two lie on one
    // line only to within rounding. The void's side is the slab's, so it leaves a wall of no width: it isn't drilled.
    for degrees in [17.0_f64, 30.0, 41.0, 63.0] {
        let (s, c) = degrees.to_radians().sin_cos();
        let at = |x: f64, y: f64| json!([x * c - y * s, x * s + y * c]);
        let slab = json!({"profile": [at(0.0, 0.0), at(1000.0, 0.0), at(1000.0, 1000.0), at(0.0, 1000.0)], "from": 0, "to": 100});
        let flush = json!({"profile": [at(1000.0 / 3.0, 0.0), at(2000.0 / 3.0, 0.0), at(2000.0 / 3.0, 200.0), at(1000.0 / 3.0, 200.0)],
                           "from": -10, "to": 110, "void": true});
        let (f, values, _) = solids(vec![slab, flush]);
        assert_eq!(f.pieces(&values), drill::with_budget(0, || f.pieces(&values)), "turned {degrees}°");
    }
}

#[test]
fn a_through_void_on_an_opposite_plane_keeps_its_shape_and_position() {
    let mut s = Session::new();
    let plane = "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8";
    let forms = [
        slab(),
        json!({
            "guid": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f9",
            "host": {"plane": plane}, "profile": [[200, -200], [350, -200], [350, -400], [200, -400]],
            "from": -10, "to": 110, "void": true
        }),
    ];
    s.execute(
        "family",
        &json!({
            "name": "S", "category": "generic", "types": {"A": {}}, "forms": forms,
            "ref_planes": [{"guid": plane, "name": "Reverse", "start": [0, 0, 100], "end": [1, 0, 100], "up": [0, -1, 0]}]
        }),
    )
    .unwrap();
    let f = &s.model.families["S"];
    let pieces = f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap();
    let piece = &pieces[0];
    let tris = &piece.tris;
    assert_eq!(tris.len(), 32);
    assert!(drill::watertight(tris));
    assert!((volume(tris) - (1e8 - 150.0 * 200.0 * 100.0)).abs() < 1e-3);
    let points = corners(tris);
    assert!(points.contains(&[200_000, 400_000, 0]));
    assert!(points.contains(&[350_000, 200_000, 100_000]));
    let cutter = &f.forms[1];
    for (i, (axis, at)) in [(1, 200.0), (0, 350.0), (1, 400.0), (0, 200.0)].into_iter().enumerate() {
        let face = FormFace::Cut { by: cutter.guid, face: Box::new(faces::line_key(i, cutter.sketch[i].guid)) };
        let tag = piece.keys.iter().position(|key| *key == face).expect("void face key") as u32;
        let sides: Vec<_> = tris.iter().zip(&piece.faces).filter_map(|(t, key)| (*key == tag).then_some(t)).collect();
        assert_eq!(sides.len(), 2);
        assert!(sides.into_iter().flatten().all(|p| p[axis] == at), "{face:?}");
    }
}

#[test]
fn a_drill_only_uses_visible_form_cutters_that_follow_the_solid() {
    let valid = square(400.0, 400.0, 600.0, 600.0, -10.0, 110.0);
    let inactive = square(400.0, 400.0, 600.0, 600.0, 50.0, 110.0);
    let mut hidden = inactive.clone();
    hidden["visible"] = json!(0);
    let mut host = inactive.clone();
    host["cuts"] = json!("host");
    let mut solid = slab();
    solid["material"] = json!("Concrete");
    solid["visibility"] = json!({"coarse": false});
    let (f, values, _) = solids(vec![inactive, solid, hidden, host, valid]);
    let pieces = f.pieces(&values).unwrap();
    assert_eq!(pieces.len(), 1);
    let legacy = drill::with_budget(0, || f.pieces(&values)).unwrap();
    assert_eq!(pieces[0].tris.len(), 32);
    assert_eq!(pieces[0].material, legacy[0].material);
    assert_eq!(pieces[0].vis, legacy[0].vis);
    assert_eq!(pieces[0].outline, legacy[0].outline);
    assert_eq!(pieces[0].holes, legacy[0].holes);
}

#[test]
fn a_void_close_enough_to_merge_with_the_outline_falls_back() {
    let near = square(0.5, 400.0, 200.0, 600.0, -10.0, 110.0);
    let (f, values, _) = solids(vec![slab(), near]);
    let legacy = drill::with_budget(0, || f.pieces(&values)).unwrap();
    assert_eq!(f.pieces(&values).unwrap(), legacy);
}

/// A rectangle's four sketch lines.
fn sides(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Value> {
    let c = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    (0..4).map(|i| json!({"start": c[i], "end": c[(i + 1) % 4]})).collect()
}

#[test]
fn each_solid_of_a_sketch_of_several_outlines_is_drilled_alone() {
    // An extrusion of two outlines is two solids: a void through one leaves the other as it was, and one of two circles
    // drills both, each solid with its own hole and none of the other's.
    let sketch = [sides(0.0, 0.0, 400.0, 400.0), sides(1000.0, 0.0, 1400.0, 400.0)].concat();
    let two = json!({"sketch": sketch, "from": 0, "to": 100});
    let slab = 400.0 * 400.0 * 100.0;
    let hole = 200.0 * 200.0 * 100.0;
    let (f, values, _) = solids(vec![two.clone(), square(1100.0, 100.0, 1300.0, 300.0, -10.0, 110.0)]);
    let pieces = f.pieces(&values).unwrap();
    let volumes: Vec<f64> = pieces.iter().map(|p| volume(&p.tris)).collect();
    assert_eq!(pieces.len(), 2);
    assert!((volumes[0] - slab).abs() < 1e-3 && (volumes[1] - (slab - hole)).abs() < 1e-3, "{volumes:?}");
    assert_eq!(pieces[1].tris.len(), 32, "swept with its hole, not cut");

    let sketch = [sides(100.0, 100.0, 300.0, 300.0), sides(1100.0, 100.0, 1300.0, 300.0)].concat();
    let both = json!({"sketch": sketch, "from": -10, "to": 110, "void": true});
    let (f, values, _) = solids(vec![two, both]);
    let pieces = f.pieces(&values).unwrap();
    assert_eq!(pieces.len(), 2);
    for p in &pieces {
        assert!((volume(&p.tris) - (slab - hole)).abs() < 1e-3, "{}", volume(&p.tris));
        assert_eq!(p.tris.len(), 32, "swept with its hole, not cut");
        assert!(drill::watertight(&p.tris));
    }
    let legacy = drill::with_budget(0, || f.pieces(&values)).unwrap();
    for (p, cut) in pieces.iter().zip(&legacy) {
        assert!((volume(&p.tris) - volume(&cut.tris)).abs() < 1e-3);
        assert_eq!((&p.outline, &p.holes), (&cut.outline, &cut.holes));
    }
}
