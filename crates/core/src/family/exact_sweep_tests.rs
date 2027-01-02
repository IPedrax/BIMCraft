//! A Sweep's exact solids: one for each line and arc of its path, mitred where its triangles are, side by side with no gap and
//! no overlap, its arcs true. Each case is held against its triangles drawn finely, point by point, and its volume against
//! the closed form; and a Sweep that can't be written so has none.

use super::exact::{Exact, Motion, Solid};
use super::fineness::Fineness;
use super::*;
use crate::view3d::{add, cross, dot, mul, sub};
use serde_json::{Value as Json, json};
use std::f64::consts::PI;

fn family(forms: Json) -> Family {
    serde_json::from_value(json!({"parameters":[{"name":"W","value":1000}],"types":{"A":{},"B":{"W":1400}},"forms":forms})).unwrap()
}

fn line(a: [f64; 2], b: [f64; 2]) -> Json {
    json!({"start": a, "end": b})
}

fn arc(a: [f64; 2], b: [f64; 2], turn: f64) -> Json {
    json!({"start": a, "end": b, "turn": turn})
}

/// Lines through `pts` in turn, back to the first where `closed`.
fn chain(pts: &[[f64; 2]], closed: bool) -> Json {
    let n = pts.len();
    (0..if closed { n } else { n - 1 }).map(|i| line(pts[i], pts[(i + 1) % n])).collect()
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Json {
    chain(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]], true)
}

/// A profile like no mirror image of itself: mostly to the right of the path and above it, its top stepped to one side.
fn ogee() -> Json {
    json!([
        line([-20.0, 0.0], [60.0, 0.0]),
        line([60.0, 0.0], [60.0, 30.0]),
        arc([60.0, 30.0], [20.0, 70.0], 90.0),
        line([20.0, 70.0], [-20.0, 70.0]),
        line([-20.0, 70.0], [-20.0, 0.0])
    ])
}

fn sweep(path: Json, profile: Json) -> Json {
    json!({"sketch": path, "sweep": {"profile": profile}})
}

fn volume(tris: &[[P3; 3]]) -> f64 {
    crate::ifc_geometry_tests::volume(tris)
}

/// Its solids for type `t`, its triangles within a sixteenth of a millimetre of its arcs.
fn fine(f: &Family, t: &str) -> Vec<Solid> {
    let values = f.values(t, &BTreeMap::new()).unwrap();
    Fineness::for_view(8.0).scoped(|| f.solids_at(&values, None).unwrap())
}

/// Whether `p` is in the closed solid `tris`, by how often a slanting ray from it leaves and enters.
fn inside(tris: &[[P3; 3]], p: P3) -> bool {
    let ray = [0.532_187, 0.271_828, 0.801_653];
    let hits = tris.iter().filter(|[a, b, c]| {
        let (e, g) = (sub(*b, *a), sub(*c, *a));
        let h = cross(ray, g);
        let det = dot(e, h);
        if det.abs() < 1e-14 {
            return false;
        }
        let s = sub(p, *a);
        let u = dot(s, h) / det;
        let q = cross(s, e);
        let v = dot(ray, q) / det;
        u >= 0.0 && v >= 0.0 && u + v <= 1.0 && dot(g, q) / det > 0.0
    });
    hits.count() % 2 == 1
}

/// Points about the surface of `tris` and in its box, the same each run.
fn points(tris: &[[P3; 3]]) -> Vec<P3> {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let all = || tris.iter().flatten();
    let lo: P3 = std::array::from_fn(|k| all().map(|p| p[k]).fold(f64::INFINITY, f64::min));
    let hi: P3 = std::array::from_fn(|k| all().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
    (0..3000)
        .map(|i| {
            if i % 4 == 0 {
                return std::array::from_fn(|k| lo[k] - 5.0 + (hi[k] - lo[k] + 10.0) * next());
            }
            let [a, b, c] = tris[((next() * tris.len() as f64) as usize).min(tris.len() - 1)];
            let (u, v) = (next(), next());
            let p = add(a, add(mul(sub(b, a), u * (1.0 - v)), mul(sub(c, a), v)));
            std::array::from_fn(|k| p[k] + 40.0 * (next() - 0.5))
        })
        .collect()
}

/// `solids` fill what the closed `tris` do, once: every point clear of a surface that is in the triangles is in one solid
/// alone, and any other in none.
fn fill(solids: &[Exact], tris: &[[P3; 3]], what: &str) {
    let mut held = 0;
    for p in points(tris) {
        let Some(sides) = solids.iter().map(|e| e.has(p)).collect::<Option<Vec<bool>>>() else { continue };
        let n = sides.iter().filter(|s| **s).count();
        assert_eq!(n, usize::from(inside(tris, p)), "{what}: {p:?} in {n} of its solids");
        held += n;
    }
    assert!(held > 100, "{what}: {held} points in it");
}

/// The one Sweep of `f`'s type `t`, exact: its solids, checked to fill its triangles, and near enough their volume.
fn exact(f: &Family, t: &str, what: &str) -> Vec<Exact> {
    let values = f.values(t, &BTreeMap::new()).unwrap();
    let plain = f.solids_at(&values, None).unwrap();
    assert_eq!(plain.iter().map(|(p, _)| p).collect::<Vec<_>>(), f.pieces_at(&values, None).unwrap().iter().collect::<Vec<_>>());
    let solids = fine(f, t);
    let (piece, e) = &solids[0];
    let e = e.clone().unwrap_or_else(|| panic!("{what}: no exact solids"));
    fill(&e, &piece.tris, what);
    // As many at the default chords, of the same volume: the arcs are the recipe's either way.
    let coarse = plain[0].1.as_ref().unwrap_or_else(|| panic!("{what}: none at the default chords"));
    assert_eq!(coarse.len(), e.len(), "{what}");
    if let Some(v) = e.iter().map(Exact::volume).sum::<Option<f64>>() {
        let mesh = volume(&piece.tris);
        assert!((v - mesh).abs() < 2e-3 * v, "{what}: {v} for {mesh}");
        let c: f64 = coarse.iter().filter_map(Exact::volume).sum();
        assert!((v - c).abs() < 1e-9 * v, "{what}: {v}, {c} from the default chords");
    }
    e
}

fn total(e: &[Exact]) -> f64 {
    e.iter().map(|x| x.volume().unwrap()).sum()
}

#[test]
fn a_mitred_corner_is_two_extrusions_cut_by_its_plane_either_way_it_turns() {
    for (turn, y) in [("left", 600.0), ("right", -600.0)] {
        let path = chain(&[[0.0, 0.0], [1000.0, 0.0], [1000.0, y]], false);
        let f = family(json!([sweep(path.clone(), rect(-30.0, 0.0, 30.0, 50.0))]));
        let e = exact(&f, "A", turn);
        assert_eq!(e.iter().map(|x| x.body.clips.len()).collect::<Vec<_>>(), [1, 1], "each cut at the corner alone");
        // The same plane, from either side.
        let (a, b) = (e[0].body.clips[0], e[1].body.clips[0]);
        assert!(dot(sub(a.at, b.at), a.out).abs() < 1e-9 && dot(a.out, b.out) < -1.0 + 1e-12);
        // Its middle on the path: its area along the path's length.
        let want = 60.0 * 50.0 * 1600.0;
        assert!((total(&e) - want).abs() < 1e-9 * want, "{turn}: {} for {want}", total(&e));
        // Off to one side, it is longer round the outside of the corner than the inside.
        let e = exact(&family(json!([sweep(path.clone(), rect(10.0, 0.0, 50.0, 50.0))])), "A", turn);
        let want = 40.0 * 50.0 * (1600.0 + 2.0 * 30.0 * if y > 0.0 { 1.0 } else { -1.0 });
        assert!((total(&e) - want).abs() < 1e-9 * want, "{turn}, aside: {} for {want}", total(&e));
        exact(&family(json!([sweep(path, ogee())])), "A", turn);
    }
}

#[test]
fn a_closed_frame_is_a_solid_a_side_cut_at_both_ends_and_flexes() {
    let path = json!([{"start":[0,0],"end":["W",0]}, {"start":["W",0],"end":["W",700]}, {"start":["W",700],"end":[0,700]}, {"start":[0,700],"end":[0,0]}]);
    let f = family(json!([sweep(path, rect(-40.0, 0.0, 40.0, 25.0))]));
    for (t, w) in [("A", 1000.0), ("B", 1400.0)] {
        let e = exact(&f, t, t);
        assert_eq!(e.iter().map(|x| x.body.clips.len()).collect::<Vec<_>>(), [2; 4]);
        let want = 80.0 * 25.0 * 2.0 * (w + 700.0);
        assert!((total(&e) - want).abs() < 1e-9 * want, "{t}: {} for {want}", total(&e));
    }
    // Clockwise round, and corners of other angles, turning each way.
    exact(&family(json!([sweep(chain(&[[0.0, 0.0], [0.0, 700.0], [1000.0, 700.0], [1000.0, 0.0]], true), ogee())])), "A", "clockwise");
    let bent = [[0.0, 0.0], [900.0, 100.0], [1300.0, 700.0], [500.0, 500.0], [100.0, 900.0]];
    exact(&family(json!([sweep(chain(&bent, true), ogee())])), "A", "five corners");
    exact(&family(json!([sweep(chain(&bent, false), ogee())])), "A", "open");
}

#[test]
fn an_arcs_solid_is_a_revolve_about_its_centre_and_square_to_the_lines_it_runs_on_into() {
    let area = 80.0 * 70.0 - (1.0 - PI / 4.0) * 40.0 * 40.0;
    for (turn, s) in [("left", 1.0), ("right", -1.0)] {
        // Along a line, round a quarter of radius 300, on along a line.
        let path = json!([
            line([0.0, 0.0], [500.0, 0.0]),
            arc([500.0, 0.0], [800.0, 300.0 * s], 90.0 * s),
            line([800.0, 300.0 * s], [800.0, 700.0 * s])
        ]);
        let e = exact(&family(json!([sweep(path.clone(), ogee())])), "A", turn);
        assert_eq!(e.len(), 3);
        assert!(e.iter().all(|x| x.body.clips.is_empty()), "square at each joint");
        let Motion::Revolve { angle, .. } = e[1].body.motion else { panic!("{:?}", e[1]) };
        assert!((angle - PI / 2.0).abs() < 1e-12);
        // By Pappus: its area as far as its centre goes, further out turning left, as it lies to the right.
        let (a, m) = e[1].body.profile.moments();
        assert!((a - area).abs() < 1e-9 * area && m.0 > 0.0);
        let want = a * (900.0 + (300.0 + s * m.0 / a) * PI / 2.0);
        assert!((total(&e) - want).abs() < 1e-9 * want, "{turn}: {} for {want}", total(&e));
        // Drawn the other way round after its first line, the path runs the same way.
        let mixed = json!([
            line([0.0, 0.0], [500.0, 0.0]),
            line([800.0, 700.0 * s], [800.0, 300.0 * s]),
            arc([800.0, 300.0 * s], [500.0, 0.0], -90.0 * s)
        ]);
        assert!((total(&exact(&family(json!([sweep(mixed, ogee())])), "A", "mixed")) - want).abs() < 1e-9 * want);
    }
    // Alone; past half a turn; a whole circle; and a slot, corners nowhere.
    // An open end is square to the arc, as the triangles' is.
    for (name, turn, part) in [("arc", 90.0, 0.25), ("long arc", -270.0, 0.75)] {
        let f = family(json!([sweep(json!([arc([300.0, 0.0], [0.0, 300.0], turn)]), ogee())]));
        let solids = fine(&f, "A");
        let (piece, e) = &solids[0];
        let e = e.as_ref().unwrap();
        fill(e, &piece.tris, name);
        let (a, m) = e[0].body.profile.moments();
        let want = a * (300.0 + f64::signum(turn) * m.0 / a) * 2.0 * PI * part;
        assert!(e.len() == 1 && (total(e) - want).abs() < 1e-9 * want, "{name}: {} for {want}", total(e));
    }
    let e = exact(&family(json!([sweep(json!([{"centre": [50, 60], "radius": 400}]), rect(-30.0, 0.0, 30.0, 20.0))])), "A", "ring");
    let want = 60.0 * 20.0 * 2.0 * PI * 400.0;
    assert!(e.len() == 1 && (total(&e) - want).abs() < 1e-9 * want);
    let slot = json!([
        line([0.0, 0.0], [600.0, 0.0]),
        arc([600.0, 0.0], [600.0, 400.0], 180.0),
        line([600.0, 400.0], [0.0, 400.0]),
        arc([0.0, 400.0], [0.0, 0.0], 180.0)
    ]);
    assert_eq!(exact(&family(json!([sweep(slot, ogee())])), "A", "slot").len(), 4);
    // Mitred corners and arcs in one path.
    let door = json!([
        line([0.0, 0.0], [0.0, 900.0]),
        arc([0.0, 900.0], [800.0, 900.0], -180.0),
        line([800.0, 900.0], [800.0, 0.0]),
        line([800.0, 0.0], [0.0, 0.0])
    ]);
    let e = exact(&family(json!([sweep(door, ogee())])), "A", "arched frame");
    assert_eq!(e.iter().map(|x| x.body.clips.len()).collect::<Vec<_>>(), [1, 0, 1, 2]);
}

#[test]
fn a_profile_with_a_hole_with_arcs_and_of_several_loops() {
    let path = chain(&[[0.0, 0.0], [800.0, 0.0], [1100.0, 500.0]], false);
    let mut tube = rect(-40.0, -40.0, 40.0, 40.0);
    tube.as_array_mut().unwrap().push(json!({"centre": [5, 3], "radius": 25}));
    let e = exact(&family(json!([sweep(path.clone(), tube)])), "A", "tube");
    assert!(e.len() == 2 && e.iter().all(|x| x.body.profile.holes.len() == 1 && x.body.profile.holes[0].len() == 2));
    let mut two = rect(-60.0, 0.0, -10.0, 40.0);
    two.as_array_mut().unwrap().extend(rect(20.0, 10.0, 50.0, 30.0).as_array().unwrap().iter().cloned());
    assert_eq!(exact(&family(json!([sweep(path, two)])), "A", "two loops").len(), 4);
}

/// The planes a sweep may be drawn on besides Ref. Level: upright ones, and one that slopes.
fn hosts() -> Vec<(&'static str, Json, Json)> {
    let slope = "4c0a5e00-0000-4000-8000-0000000000e1";
    let plane = json!([{"guid": slope, "name": "Slope", "start": [0, 0, 50], "end": [300, 400, 50], "up": [0, 0.6, 0.8]}]);
    vec![
        ("front", json!({"plane": CENTER_FRONT_BACK.to_string()}), json!([])),
        ("side", json!({"plane": CENTER_LEFT_RIGHT.to_string()}), json!([])),
        ("slope", json!({"plane": slope}), plane),
    ]
}

#[test]
fn a_sweep_on_an_upright_or_a_sloping_plane_stands_on_it() {
    let path = json!([
        line([0.0, 0.0], [500.0, 0.0]),
        arc([500.0, 0.0], [800.0, 300.0], 90.0),
        line([800.0, 300.0], [800.0, 700.0]),
        line([800.0, 700.0], [300.0, 900.0])
    ]);
    for (name, host, planes) in hosts() {
        let mut form = sweep(path.clone(), ogee());
        form["host"] = host;
        let f: Family = serde_json::from_value(json!({"types": {"A": {}}, "planes": planes, "forms": [form]})).unwrap();
        assert_eq!(exact(&f, "A", name).len(), 4);
    }
}

#[test]
fn a_mirrored_or_turned_copy_is_its_triangles_so_placed() {
    let path = json!([
        line([0.0, 0.0], [500.0, 0.0]),
        arc([500.0, 0.0], [800.0, 300.0], 90.0),
        line([800.0, 300.0], [800.0, 700.0]),
        line([800.0, 700.0], [300.0, 900.0])
    ]);
    let f = family(json!([sweep(path, ogee())]));
    let solids = fine(&f, "A");
    let (piece, e) = &solids[0];
    let (s, c) = 0.5f64.sin_cos();
    for axes in [
        [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]],
        [[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]],
        [[c, s, 0.0], [0.0, 0.0, 1.0], [s, -c, 0.0]],
        [[c, s, 0.0], [s, -c, 0.0], [0.0, 0.0, 1.0]],
    ] {
        let o = [120.0, -30.0, 7.0];
        let put = |p: P3| add(o, add(mul(axes[0], p[0]), add(mul(axes[1], p[1]), mul(axes[2], p[2]))));
        let tris: Vec<[P3; 3]> = piece.tris.iter().map(|t| t.map(put)).collect();
        let placed: Vec<Exact> = e.as_ref().unwrap().iter().map(|x| x.placed(o, axes)).collect();
        fill(&placed, &tris, &format!("{axes:?}"));
        assert!((total(&placed) - total(e.as_ref().unwrap())).abs() < 1.0);
    }
}

#[test]
fn a_nested_sweep_stands_where_its_instance_does() {
    let path = chain(&[[0.0, 0.0], [300.0, 0.0], [300.0, 200.0]], false);
    let f: Family = serde_json::from_value(json!({
        "types": {"A": {}},
        "forms": [],
        "nested": [{"name": "Trim", "family": {"category": "generic", "types": {"T": {}}, "forms": [sweep(path, ogee())]}}],
        "nested_instances": [{"family": "Trim", "type": "T", "host": {"plane": CENTER_FRONT_BACK.to_string()}, "at": [100, 50], "offset": 20, "angle": 35}]
    }))
    .unwrap();
    assert_eq!(exact(&f, "A", "nested").len(), 2);
}

#[test]
fn a_profile_familys_sweep_has_its_arcs_moved_turned_and_flipped_as_its_use_says() {
    let path = chain(&[[0.0, 0.0], [700.0, 0.0], [700.0, 500.0]], false);
    let nested = json!([{"name": "Ogee", "family": {"category": "profile", "types": {"P": {}}, "profile": ogee()}}]);
    for used in [json!({}), json!({"offset": [12, -8], "angle": 25}), json!({"offset": [12, -8], "angle": 25, "flip": true})] {
        let mut used = used;
        used["family"] = json!("Ogee");
        used["type"] = json!("P");
        let f: Family = serde_json::from_value(json!({
            "types": {"A": {}}, "nested": nested, "forms": [{"sketch": path, "sweep": {"family": used}}]
        }))
        .unwrap();
        let e = exact(&f, "A", &used.to_string());
        assert_eq!(e[0].body.profile.outer.iter().filter(|s| s.mid.is_some()).count(), 1, "its arc");
    }
}

#[test]
fn a_void_cuts_each_side_of_a_sweep_it_reaches() {
    let frame = sweep(chain(&[[0.0, 0.0], [1000.0, 0.0], [1000.0, 700.0], [0.0, 700.0]], true), rect(-40.0, 0.0, 40.0, 50.0));
    // Across one corner, part way down; through one side.
    let f = family(json!([frame,
        {"sketch": [{"centre": [1000, 0], "radius": 70}], "from": 20, "to": 100, "void": true},
        {"sketch": rect(-100.0, 300.0, 100.0, 400.0), "from": -10, "to": 100, "void": true}]));
    let e = exact(&f, "A", "cut");
    // The corner's two sides, and the one the notch goes through; the side across from the corner has neither.
    assert_eq!(e.iter().map(|x| x.minus.len()).collect::<Vec<_>>(), [1, 1, 0, 1]);
    // One that lies along nothing of it leaves it whole.
    let f = family(json!([sweep(chain(&[[0.0, 0.0], [1000.0, 0.0], [1000.0, 700.0]], false), ogee()),
        {"sketch": rect(200.0, 300.0, 300.0, 400.0), "from": -10, "to": 100, "void": true}]));
    assert!(exact(&f, "A", "missed").iter().all(|x| x.minus.is_empty()));
}

#[test]
fn a_void_sweep_cuts_as_its_own_solids_corners_and_all() {
    // A groove round a panel, its corners mitred, and one with a round corner.
    let panel = json!({"sketch": rect(0.0, 0.0, 900.0, 700.0), "from": 0, "to": 40});
    let mitred = chain(&[[100.0, 100.0], [800.0, 100.0], [800.0, 600.0], [100.0, 600.0]], true);
    let round =
        json!([line([100.0, 100.0], [700.0, 100.0]), arc([700.0, 100.0], [800.0, 200.0], 90.0), line([800.0, 200.0], [800.0, 900.0])]);
    for (name, path, runs) in [("mitred", mitred, 4), ("round", round, 3)] {
        let mut groove = sweep(path, rect(-15.0, 30.0, 25.0, 60.0));
        groove["void"] = json!(true);
        let e = exact(&family(json!([panel, groove])), "A", name);
        assert_eq!((e.len(), e[0].minus.len(), e[0].body.profile.holes.len()), (1, runs, 0), "{name}");
    }
}

#[test]
fn a_sweep_one_side_of_which_a_void_takes_whole_is_triangles() {
    let path = chain(&[[0.0, 0.0], [1000.0, 0.0], [1000.0, 700.0]], false);
    let f = family(json!([sweep(path, rect(-40.0, 0.0, 40.0, 50.0)),
        {"sketch": rect(900.0, -100.0, 1100.0, 800.0), "from": -10, "to": 100, "void": true}]));
    let s = fine(&f, "A");
    assert!(!s[0].0.tris.is_empty() && s[0].1.is_none(), "a difference with nothing left");
}

#[test]
fn a_sweep_its_solids_cannot_follow_is_triangles() {
    let square = || rect(-40.0, 0.0, 40.0, 50.0);
    let zigzag: Vec<[f64; 2]> = (0..70).map(|i| [200.0 * f64::from(i), if i % 2 == 0 { 0.0 } else { 100.0 }]).collect();
    let upright = json!({"plane": super::CENTER_FRONT_BACK.to_string()});
    let cases = [
        // An arc that meets a line, or another arc, at an angle.
        ("arc and line at an angle", sweep(json!([line([0.0, 0.0], [500.0, 0.0]), arc([500.0, 0.0], [900.0, 0.0], 90.0)]), square())),
        ("two arcs at an angle", sweep(json!([arc([0.0, 0.0], [500.0, 0.0], 90.0), arc([500.0, 0.0], [1000.0, 0.0], 90.0)]), square())),
        ("nearly tangent", sweep(json!([line([0.0, 0.0], [500.0, 0.0]), arc([500.0, 0.0], [800.0, 300.0], 90.1)]), square())),
        // Two sides nearer than the profile is wide, or an end just touching one; round nearly all of a circle, into the line in.
        ("into itself", sweep(chain(&[[0.0, 0.0], [600.0, 0.0], [600.0, 300.0], [0.0, 60.0]], false), square())),
        ("touching", sweep(chain(&[[0.0, 0.0], [600.0, 0.0], [600.0, 300.0], [300.0, 300.0], [300.0, 40.0]], false), square())),
        (
            "round into itself",
            sweep(
                json!([line([0.0, 0.0], [500.0, 0.0]), arc([500.0, 0.0], [300.0, 200.0], 270.0), line([300.0, 200.0], [300.0, 50.0])]),
                rect(-90.0, 0.0, 30.0, 50.0),
            ),
        ),
        // More sides than are worth it.
        ("a path of many lines", sweep(chain(&zigzag, false), square())),
        // A leg on a plane of its own, and curves that are neither a line nor an arc.
        ("a path of legs", json!({"sweep": {"path": [{"on": upright, "start": [0.0, 0.0], "end": [500.0, 300.0]}], "profile": square()}})),
        ("an ellipse", sweep(json!([{"centre": [0.0, 0.0], "radii": [600.0, 400.0]}]), square())),
        ("a spline", sweep(json!([{"fit": [[0.0, 0.0], [400.0, 100.0], [900.0, 0.0]]}]), square())),
    ];
    for (name, form) in cases {
        let f = family(json!([form]));
        let values = f.values("A", &BTreeMap::new()).unwrap();
        let s = match f.solids_at(&values, None) {
            Ok(s) => s,
            Err(e) => panic!("{name}: {e}"),
        };
        assert!(!s[0].0.tris.is_empty() && s[0].1.is_none(), "{name}");
    }
    // What its triangles refuse, both do alike: too tight a bend, a path that crosses itself.
    for form in [
        sweep(json!([arc([100.0, 0.0], [0.0, 100.0], 90.0)]), rect(-150.0, 0.0, 10.0, 50.0)),
        sweep(chain(&[[0.0, 0.0], [600.0, 0.0], [600.0, 300.0], [300.0, -300.0]], false), square()),
    ] {
        let f = family(json!([form]));
        let values = f.values("A", &BTreeMap::new()).unwrap();
        assert_eq!(f.solids_at(&values, None).unwrap_err(), f.pieces_at(&values, None).unwrap_err());
    }
}

#[test]
fn what_is_left_of_a_sweeps_cuts_is_looked_for_within_a_limit() {
    let void = json!({"sketch":[{"centre":[300,0],"radius":40}],"from":-100,"to":300,"void":true});
    let f = family(json!([sweep(chain(&[[0.0, 0.0], [600.0, 0.0], [600.0, 500.0]], false), rect(-20.0, 0.0, 20.0, 40.0)), void]));
    let solids = f.solids_at(&f.values("A", &BTreeMap::new()).unwrap(), None).unwrap();
    let cut = solids[0].1.as_ref().unwrap().iter().find(|e| !e.minus.is_empty()).unwrap();
    let mut checks = 10_000;
    assert!(cut.left(&mut checks) && checks < 10_000, "{checks}");
    assert!(!cut.left(&mut 3), "not sure, so its Sweep is triangles");
}
