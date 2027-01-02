//! Exact solids read from a family's recipe: the same pieces as the mesh build, bit for bit; arcs kept as arcs; holes
//! through an extrusion in its profile, other cuts as cuts; and each solid's volume within the chords' reach of its mesh's.

use super::exact::{Exact, Motion, Solid};
use super::*;
use crate::language::Language;
use serde_json::{Value as Json, json};

/// A family of `forms`, its one parameter `H`, its types A (H 20) and B (H 32).
fn family(forms: Json) -> Family {
    serde_json::from_value(json!({"parameters":[{"name":"H","value":200}],"types":{"A":{},"B":{"H":320}},"forms":forms})).unwrap()
}

fn solids(f: &Family) -> Vec<Solid> {
    f.solids_at(&f.values("A", &BTreeMap::new()).unwrap(), None).unwrap()
}

/// A closed mesh's volume.
fn volume(tris: &[[P3; 3]]) -> f64 {
    crate::ifc_geometry_tests::volume(tris)
}

/// A rectangle `w` by `d` with its corner at the origin, as sketch lines.
fn rectangle(w: f64, d: f64) -> Json {
    json!([{"start":[0,0],"end":[w,0]}, {"start":[w,0],"end":[w,d]}, {"start":[w,d],"end":[0,d]}, {"start":[0,d],"end":[0,0]}])
}

/// A slot: two half circles of radius 100 joined by lines 400 long, its first centre at the origin.
fn slot() -> Json {
    json!([{"start":[0,-100],"end":[400,-100]}, {"start":[400,-100],"end":[400,100],"turn":180},
           {"start":[400,100],"end":[0,100]}, {"start":[0,100],"end":[0,-100],"turn":180}])
}

/// How much area `exact`'s arcs hold beyond the default chords of them: what its mesh's area may fall short by.
fn chord_gap(e: &Exact) -> f64 {
    let p = &e.body.profile;
    std::iter::once(&p.outer)
        .chain(&p.holes)
        .flat_map(|l| (0..l.len()).filter_map(move |i| l[i].arc(l[(i + 1) % l.len()].start)))
        .map(|(_, r, _, t)| {
            let n = (t.abs() / std::f64::consts::TAU * SEGMENTS as f64).ceil().max(1.0);
            let c = t.abs() / n;
            n * r * r / 2.0 * (c - c.sin())
        })
        .sum()
}

#[test]
fn the_pieces_are_the_mesh_builds_bit_for_bit() {
    let mut families = library(Language::English);
    families.insert(
        "Cut".into(),
        family(json!([
            {"sketch":slot(),"from":0,"to":"H","material":"Panel"},
            {"sketch":[{"centre":[200,0],"radius":40}],"from":-10,"to":"H + 10","void":true},
            {"sketch":rectangle(50.0, 50.0),"from":50,"to":80,"void":true},
            {"sketch":rectangle(300.0, 100.0),"top":[{"centre":[150,50],"radius":30}],"from":0,"to":80},
            {"profile":[[100,0],[140,0],[140,30],[100,30]],"axis":[[0,0],[0,1]],"from":30,"to":225}
        ])),
    );
    let mut exact = 0;
    for (name, f) in &families {
        for kind in f.types.keys() {
            let values = f.values(kind, &BTreeMap::new()).unwrap();
            let pieces = f.pieces_at(&values, None).unwrap();
            let solids = f.solids_at(&values, None).unwrap();
            assert_eq!(solids.len(), pieces.len(), "{name} {kind}");
            for ((piece, e), expected) in solids.iter().zip(&pieces) {
                assert_eq!(piece, expected, "{name} {kind}");
                exact += usize::from(e.is_some());
            }
        }
    }
    assert!(exact > 50, "{exact} exact pieces in the library");
}

#[test]
fn an_extrusions_arcs_stay_arcs_and_its_volume_is_the_meshs_within_the_chords() {
    let f = family(json!([{"sketch":slot(),"from":0,"to":"H"}]));
    let s = solids(&f);
    let [(piece, Some(e))] = s.as_slice() else { panic!("{s:?}") };
    let [e] = e.as_slice() else { panic!("one loop, one solid") };
    let outer = &e.body.profile.outer;
    assert_eq!(outer.len(), 4, "two lines and two arcs: {outer:?}");
    let arcs: Vec<_> = (0..4).filter_map(|i| outer[i].arc(outer[(i + 1) % 4].start)).collect();
    assert_eq!(arcs.len(), 2);
    for (c, r, _, t) in &arcs {
        assert!((r - 100.0).abs() < 1e-9 && (t.abs() - std::f64::consts::PI).abs() < 1e-9, "{c:?} {r} {t}");
    }
    let exact = e.volume().unwrap();
    let truth = (400.0 * 200.0 + std::f64::consts::PI * 100.0 * 100.0) * 200.0;
    assert!((exact - truth).abs() < 1e-6 * truth, "{exact} vs {truth}");
    let mesh = volume(&piece.tris);
    let gap = chord_gap(e) * 200.0;
    assert!(mesh < exact && exact - mesh <= gap * (1.0 + 1e-9), "mesh {mesh}, exact {exact}, gap {gap}");
}

#[test]
fn a_circle_comes_back_as_two_half_circles_on_it() {
    let f = family(json!([{"sketch":[{"centre":[30,-20],"radius":75}],"from":0,"to":100}]));
    let s = solids(&f);
    let e = &s[0].1.as_ref().unwrap()[0];
    let outer = &e.body.profile.outer;
    assert_eq!(outer.len(), 2);
    for i in 0..2 {
        let (c, r, _, t) = outer[i].arc(outer[(i + 1) % 2].start).unwrap();
        assert!(c.dist(P2(30.0, -20.0)) < 1e-9 && (r - 75.0).abs() < 1e-9 && (t - std::f64::consts::PI).abs() < 1e-9, "{c:?} {r} {t}");
    }
    let truth = std::f64::consts::PI * 75.0 * 75.0 * 100.0;
    assert!((e.volume().unwrap() - truth).abs() < 1e-6 * truth);
}

#[test]
fn a_void_through_an_extrusion_is_a_hole_in_its_profile_and_one_part_way_stays_a_cut() {
    let f = family(json!([
        {"sketch":rectangle(600.0, 400.0),"from":0,"to":"H"},
        {"sketch":[{"centre":[150,200],"radius":50}],"from":-10,"to":"H + 10","void":true},
        {"sketch":[{"centre":[450,200],"radius":50}],"from":100,"to":"H + 10","void":true}
    ]));
    let s = solids(&f);
    let [(piece, Some(e))] = s.as_slice() else { panic!("{s:?}") };
    let e = &e[0];
    assert_eq!(e.body.profile.holes.len(), 1, "the through void is a hole");
    assert_eq!(e.minus.len(), 1, "the blind one a cut");
    let hole = &e.body.profile.holes[0];
    let (c, r, ..) = hole[0].arc(hole[1].start).unwrap();
    assert!(c.dist(P2(150.0, 200.0)) < 1e-9 && (r - 50.0).abs() < 1e-9);
    let (area, _) = e.body.profile.moments();
    let truth = 600.0 * 400.0 - std::f64::consts::PI * 50.0 * 50.0;
    assert!((area - truth).abs() < 1e-6 * truth, "the hole turns the other way: {area} vs {truth}");
    // The mesh holds both voids' chords: the body less a cylinder through and one half way, to the chords.
    let exact = area * 200.0 - std::f64::consts::PI * 50.0 * 50.0 * 100.0;
    let mesh = volume(&piece.tris);
    assert!((mesh - exact).abs() < 0.01 * exact, "{mesh} vs {exact}");
}

#[test]
fn a_hole_that_would_touch_the_outline_or_another_stays_a_cut() {
    let f = family(json!([
        {"sketch":rectangle(600.0, 400.0),"from":0,"to":100},
        {"sketch":[{"centre":[550,200],"radius":50}],"from":-10,"to":110,"void":true},
        {"sketch":[{"centre":[200,200],"radius":60}],"from":-10,"to":110,"void":true},
        {"sketch":[{"centre":[300,200],"radius":60}],"from":-10,"to":110,"void":true}
    ]));
    let s = solids(&f);
    let e = &s[0].1.as_ref().unwrap()[0];
    // Tangent to the outline at x 600: a cut. The two that overlap: the first a hole, the second a cut.
    assert_eq!((e.body.profile.holes.len(), e.minus.len()), (1, 2), "{e:?}");
}

#[test]
fn a_cut_by_a_form_with_no_exact_solid_leaves_the_piece_as_triangles() {
    let f = family(json!([
        {"sketch":rectangle(600.0, 400.0),"from":0,"to":100},
        {"sketch":rectangle(100.0, 100.0),"top":[{"centre":[50,50],"radius":30}],"from":-10,"to":50,"void":true},
        {"sketch":rectangle(100.0, 100.0),"from":0,"to":100}
    ]));
    let s = solids(&f);
    assert_eq!(s.len(), 2);
    assert!(s[0].1.is_none(), "a Blend cut it");
    // Listed after the void, the second isn't cut by it.
    assert!(s[1].1.is_some());
}

#[test]
fn a_void_that_misses_a_piece_leaves_it_whole() {
    let f = family(json!([
        {"sketch":rectangle(100.0, 100.0),"from":0,"to":100},
        {"sketch":[{"centre":[2000,0],"radius":50}],"from":0,"to":100,"void":true}
    ]));
    let s = solids(&f);
    assert_eq!(s[0].1.as_ref().unwrap()[0].minus.len(), 0);
}

#[test]
fn a_revolves_volume_is_the_meshs_within_the_chords_through_a_whole_turn_and_part_of_one() {
    // A ring 40 by 30, 100 out from its axis, with a round side; whole, and from 30 to 120 degrees.
    let profile = json!([{"start":[100,0],"end":[140,0]}, {"start":[140,0],"end":[140,30],"turn":90},
                         {"start":[140,30],"end":[100,30]}, {"start":[100,30],"end":[100,0]},
                         {"start":[0,0],"end":[0,1],"axis":true}]);
    for (from, to) in [(0.0, 360.0), (30.0, 120.0)] {
        let f = family(json!([{"sketch":profile,"from":from,"to":to}]));
        let s = solids(&f);
        let [(piece, Some(e))] = s.as_slice() else { panic!("{s:?}") };
        let e = &e[0];
        let Motion::Revolve { angle, .. } = e.body.motion else { panic!() };
        assert!((angle - f64::to_radians(to - from)).abs() < 1e-12);
        let (exact, mesh) = (e.volume().unwrap(), volume(&piece.tris));
        // The turn is chorded too: a polygon of 32 a turn holds cos(π/32)·sin(π/32)/(π/32) of the circle's sweep, near
        // 0.6 % short.
        assert!(mesh < exact && (exact - mesh) / exact < 0.01, "{from}..{to}: mesh {mesh}, exact {exact}");
    }
}

#[test]
fn a_revolve_starts_where_its_from_turns_its_plane_to() {
    let profile = json!([{"start":[100,0],"end":[140,0]}, {"start":[140,0],"end":[140,30]},
                         {"start":[140,30],"end":[100,30]}, {"start":[100,30],"end":[100,0]},
                         {"start":[0,0],"end":[0,1],"axis":true}]);
    let f = family(json!([{"sketch":profile,"from":90,"to":180}]));
    let s = solids(&f);
    let (piece, e) = &s[0];
    let e = &e.as_ref().unwrap()[0];
    // Its first corner, as the mesh puts it at the start of its turn: on the mesh.
    let p = e.body.place;
    let corner = crate::view3d::add(p.origin, crate::view3d::mul(p.x, 100.0));
    let dist = |q: P3| {
        let d = crate::view3d::sub(q, corner);
        crate::view3d::dot(d, d).sqrt()
    };
    let near = piece.tris.iter().flatten().map(|q| dist(*q)).fold(f64::INFINITY, f64::min);
    assert!(near < 1e-6, "{corner:?} is {near} from the mesh");
}

/// The four ways a door's flips take its family's axes (its hand, its facing, both, neither), a turn and a move, and a mirror
/// image turned and moved: each as the origin and the images of x, y and z.
fn placements() -> Vec<(P3, [P3; 3])> {
    let mut out: Vec<(P3, [P3; 3])> = [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)]
        .map(|(x, y)| ([0.0; 3], [[x, 0.0, 0.0], [0.0, y, 0.0], [0.0, 0.0, 1.0]]))
        .into();
    let (s, c) = 0.5f64.sin_cos();
    out.push(([1200.0, -300.0, 50.0], [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]]));
    out.push(([1200.0, -300.0, 50.0], [[c, s, 0.0], [s, -c, 0.0], [0.0, 0.0, 1.0]]));
    out
}

/// `p` where `origin` and `axes` put it.
fn put(p: P3, (origin, axes): (P3, [P3; 3])) -> P3 {
    std::array::from_fn(|i| origin[i] + p[0] * axes[0][i] + p[1] * axes[1][i] + p[2] * axes[2][i])
}

/// The box round `pts`.
fn bounds(pts: impl IntoIterator<Item = P3>) -> (P3, P3) {
    pts.into_iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), p| {
        (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
    })
}

/// An extrusion of a slot, a part turn of a profile with a round side, and a slab less a void part way: each with its mesh.
fn placeable() -> Vec<(&'static str, Solid)> {
    let ring = json!([{"start":[100,0],"end":[140,0]}, {"start":[140,0],"end":[140,30],"turn":90},
                      {"start":[140,30],"end":[100,30]}, {"start":[100,30],"end":[100,0]},
                      {"start":[0,0],"end":[0,1],"axis":true}]);
    let made = |forms: Json| solids(&family(forms)).remove(0);
    vec![
        ("extrusion", made(json!([{"sketch":slot(),"from":0,"to":"H"}]))),
        ("revolve", made(json!([{"sketch":ring,"from":30,"to":120}]))),
        (
            "boolean",
            made(json!([
                {"sketch":rectangle(600.0, 400.0),"from":0,"to":"H"},
                {"sketch":[{"centre":[450,200],"radius":50}],"from":100,"to":"H + 10","void":true}
            ])),
        ),
    ]
}

#[test]
fn a_solid_placed_by_a_flip_or_a_turn_is_its_every_point_so_placed() {
    for (name, (_, e)) in placeable() {
        let e = &e.unwrap()[0];
        for at in placements() {
            let p = e.placed(at.0, at.1);
            for (was, is) in std::iter::once((&e.body, &p.body)).chain(e.minus.iter().zip(&p.minus)) {
                // Its plane's axes stay a unit long and square: the writer's z is x × y.
                let (x, y) = (is.place.x, is.place.y);
                let dot = crate::view3d::dot;
                assert!((dot(x, x) - 1.0).abs() < 1e-12 && (dot(y, y) - 1.0).abs() < 1e-12 && dot(x, y).abs() < 1e-12, "{name}");
                let (a, b) = (was.sampled(), is.sampled());
                assert_eq!(a.len(), b.len());
                for (p, q) in a.iter().zip(&b) {
                    let want = put(*p, at);
                    assert!((0..3).all(|k| (want[k] - q[k]).abs() < 1e-9), "{name} at {at:?}: {q:?} for {want:?}");
                }
                assert!((was.volume() - is.volume()).abs() < 1e-9 * was.volume(), "{name}");
            }
        }
    }
}

#[test]
fn a_flipped_solids_box_is_its_flipped_meshs_within_the_chords() {
    for (name, (piece, e)) in placeable() {
        let e = &e.unwrap()[0];
        for at in placements() {
            let exact = bounds(e.placed(at.0, at.1).body.sampled());
            let mesh = bounds(piece.tris.iter().flatten().map(|p| put(*p, at)));
            // The mesh's chords fall inside the arcs by at most r (1 - cos(π / 32)): under a millimetre for these radii.
            for k in 0..3 {
                assert!(
                    (exact.0[k] - mesh.0[k]).abs() < 1.0 && (exact.1[k] - mesh.1[k]).abs() < 1.0,
                    "{name} {at:?}: {exact:?} vs {mesh:?}"
                );
            }
        }
    }
}

/// Families whose parts nest ([`crate::ifc_recipe_tests::cabinet`], [`crate::ifc_recipe_tests::lever_door`]): a cabinet
/// three levels deep, its pull its type's choice and a knob its `visible` leaves out, its shared twin, and lever doors, one
/// with a nested blend.
fn nesting() -> BTreeMap<String, Family> {
    let mut s = crate::engine::Session::new();
    crate::ifc_recipe_tests::cabinet(&mut s, "Cabinet", false);
    crate::ifc_recipe_tests::cabinet(&mut s, "Shared Cabinet", true);
    crate::ifc_recipe_tests::lever_door(&mut s, "Lever Door", false, &[]);
    let pull = [("Pull", crate::ifc_recipe_tests::tapered_pull(false))];
    crate::ifc_recipe_tests::lever_door(&mut s, "Pull Door", false, &pull);
    ["Cabinet", "Shared Cabinet", "Lever Door", "Pull Door"].map(|n| (n.to_string(), s.model.families[n].clone())).into()
}

/// The values of type `kind` of `f`, as a component or a door in a wall 200 thick has them.
fn values_of(f: &Family, kind: &str) -> BTreeMap<String, Val> {
    f.values_in(kind, &BTreeMap::new(), 200.0).unwrap()
}

#[test]
fn nested_parts_are_the_mesh_builds_bit_for_bit_and_carry_their_solids_where_they_stand() {
    for (name, f) in nesting() {
        for kind in f.types.keys() {
            let values = values_of(&f, kind);
            let pieces = f.pieces_at(&values, None).unwrap();
            let solids = f.solids_at(&values, None).unwrap();
            assert_eq!(solids.iter().map(|(p, _)| p).collect::<Vec<_>>(), pieces.iter().collect::<Vec<_>>(), "{name} {kind}");
            let nested: Vec<&Solid> = solids.iter().filter(|(p, _)| !p.path.is_empty()).collect();
            // A cabinet: its handle, the handle's two knobs and its pull, the knob left out not there; a door: its levers
            // and its pull.
            let want = if name.contains("Cabinet") {
                4
            } else if name == "Pull Door" {
                3
            } else {
                2
            };
            assert_eq!(nested.len(), want, "{name} {kind}");
            for (piece, e) in nested {
                // Only the blend has none.
                let Some(e) = e else {
                    assert_eq!((name.as_str(), piece.path.len()), ("Pull Door", 1));
                    continue;
                };
                let exact = bounds(e.iter().flat_map(|x| x.body.sampled()));
                let mesh = bounds(piece.tris.iter().flatten().copied());
                assert!((0..3).all(|k| (exact.0[k] - mesh.0[k]).abs() < 0.1 && (exact.1[k] - mesh.1[k]).abs() < 0.1), "{name} {kind}");
                let (v, m) = (e.iter().map(|x| x.volume().unwrap()).sum::<f64>(), volume(&piece.tris));
                // The knobs' round sides turn 90 degrees on a radius of 14: their chords fall inside by up to 2 %.
                assert!(m <= v * (1.0 + 1e-9) && (v - m) / v < 0.02, "{name} {kind}: mesh {m}, exact {v}");
                // Put anywhere, a mirror image too, they stay with their mesh.
                for at in placements() {
                    let exact = bounds(e.iter().flat_map(|x| x.placed(at.0, at.1).body.sampled()));
                    let mesh = bounds(piece.tris.iter().flatten().map(|p| put(*p, at)));
                    assert!((0..3).all(|k| (exact.0[k] - mesh.0[k]).abs() < 0.1 && (exact.1[k] - mesh.1[k]).abs() < 0.1), "{name} {at:?}");
                }
            }
        }
    }
}

#[test]
fn a_knob_two_levels_down_is_its_own_solid_turned_and_moved_by_both_levels() {
    let families = nesting();
    let f = &families["Cabinet"];
    let values = values_of(f, "A");
    let solids = f.solids_at(&values, None).unwrap();
    let knobs: Vec<&Solid> = solids.iter().filter(|(p, _)| p.path.len() == 2).collect();
    assert_eq!(knobs.len(), 2);
    // The knob's own solid, alone.
    let knob: Family = serde_json::from_value(crate::ifc_recipe_tests::knob(false)).unwrap();
    let own = knob.solids_at(&knob.values("K", &BTreeMap::new()).unwrap(), None).unwrap();
    let own = &own[0].1.as_ref().unwrap()[0];
    // The handle stands at (100, 300, 800) turned 30 degrees, a knob at (20, 15, 20) on it.
    let (s, c) = 30f64.to_radians().sin_cos();
    let at = ([100.0 + 20.0 * c - 15.0 * s, 300.0 + 20.0 * s + 15.0 * c, 820.0], [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]]);
    let first = &knobs[0].1.as_ref().unwrap()[0];
    let Motion::Revolve { angle, .. } = first.body.motion else { panic!("{first:?}") };
    assert!((angle - std::f64::consts::TAU).abs() < 1e-12);
    for (p, q) in own.body.sampled().iter().zip(first.body.sampled()) {
        let want = put(*p, at);
        assert!((0..3).all(|k| (want[k] - q[k]).abs() < 1e-9), "{q:?} for {want:?}");
    }
}

#[test]
fn a_nested_instance_that_fails_fails_both_builds_alike() {
    let families = nesting();
    let mut f = families["Cabinet"].clone();
    f.nested_instances[0].family = "Nothing".into();
    let values = values_of(&f, "A");
    let (mesh, exact) = (f.pieces_at(&values, None).unwrap_err(), f.solids_at(&values, None).unwrap_err());
    assert_eq!(mesh, exact);
    assert!(mesh.contains("nested instance 1"), "{mesh}");
}

#[test]
fn an_instance_on_a_face_that_leans_off_its_lines_plane_has_no_exact_solid_but_the_same_triangles() {
    // A reference line rising out of the level it is drawn on: its horizontal face's axes aren't square.
    let lever = crate::ifc_recipe_tests::lever(false);
    let f: Family = serde_json::from_value(json!({
        "types": {"A": {}},
        "lines": [{"guid": "4c0a5e00-0000-4000-8000-0000000000d2", "start": [0, 0, 0], "end": [300, 0, 300]}],
        "forms": [{"profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "to": 50}],
        "nested": [{"name": "Lever", "family": lever}],
        "nested_instances": [
            {"family": "Lever", "type": "L", "host": {"line": "4c0a5e00-0000-4000-8000-0000000000d2", "face": "horizontal"}, "at": [50, 0]},
            {"family": "Lever", "type": "L", "at": [200, 200], "angle": 45}
        ]
    }))
    .unwrap();
    let values = f.values("A", &BTreeMap::new()).unwrap();
    let solids = f.solids_at(&values, None).unwrap();
    assert_eq!(solids.iter().map(|(p, _)| p).collect::<Vec<_>>(), f.pieces_at(&values, None).unwrap().iter().collect::<Vec<_>>());
    assert_eq!(solids.iter().map(|(_, e)| e.is_some()).collect::<Vec<_>>(), [true, false, true]);
}

/// [`Family::solids_at`]'s pieces are the mesh build's, bit for bit.
fn same_as_the_mesh(f: &Family, s: &[Solid]) {
    let pieces = f.pieces_at(&f.values("A", &BTreeMap::new()).unwrap(), None).unwrap();
    assert_eq!(s.iter().map(|(p, _)| p).collect::<Vec<_>>(), pieces.iter().collect::<Vec<_>>());
}

#[test]
fn each_outline_of_a_sketch_is_a_solid_with_its_own_hole() {
    let at = |x: f64| {
        let c = [[x, 0.0], [x + 400.0, 0.0], [x + 400.0, 400.0], [x, 400.0]];
        (0..4).map(|i| json!({"start": c[i], "end": c[(i + 1) % 4]})).collect::<Vec<_>>()
    };
    let two = [at(0.0), at(1000.0)].concat();
    // A void of two circles, one through each outline.
    let f = family(json!([
        {"sketch":two,"from":0,"to":100},
        {"sketch":[{"centre":[200,200],"radius":50},{"centre":[1200,200],"radius":80}],"from":-10,"to":110,"void":true}
    ]));
    let s = solids(&f);
    same_as_the_mesh(&f, &s);
    assert_eq!(s.len(), 2);
    for ((piece, e), (x, r)) in s.iter().zip([(200.0, 50.0), (1200.0, 80.0)]) {
        let [e] = e.as_deref().unwrap() else { panic!("one outline, one solid") };
        assert_eq!((e.body.profile.holes.len(), e.minus.len()), (1, 0), "its own hole, and no cut left of the other's: {e:?}");
        let hole = &e.body.profile.holes[0];
        let (c, radius, ..) = hole[0].arc(hole[1].start).unwrap();
        assert!(c.dist(P2(x, 200.0)) < 1e-9 && (radius - r).abs() < 1e-9, "{c:?} {radius}");
        let (exact, mesh) = (e.volume().unwrap(), volume(&piece.tris));
        assert!(mesh > exact && mesh - exact <= chord_gap(e) * 100.0 * (1.0 + 1e-9), "mesh {mesh}, exact {exact}");
    }
}

#[test]
fn an_arrays_items_and_what_a_nested_family_cuts_are_triangles() {
    let id = |k: u32| format!("00000000-0000-4000-8000-0000000000{k:02}");
    let slab = |k: u32| json!({"guid":id(k),"sketch":rectangle(400.0, 400.0),"from":0,"to":100});
    // The slab repeated has none; the one beside it, in no array, keeps its own.
    let f: Family = serde_json::from_value(json!({"types":{"A":{}}, "forms":[slab(1), slab(2)],
        "groups":[{"guid":id(3),"name":"Slab","forms":[id(1)]}], "arrays":[{"group":id(3),"count":3,"to":[2000,0]}]}))
    .unwrap();
    let s = solids(&f);
    same_as_the_mesh(&f, &s);
    assert_eq!(s.iter().map(|(_, e)| e.is_some()).collect::<Vec<_>>(), [false, false, false, true]);

    let nested = |cuts: bool| -> Family {
        let void = json!({"sketch":[{"centre":[200,200],"radius":50}],"from":-10,"to":110,"void":true,"cuts":"host"});
        serde_json::from_value(json!({"types":{"A":{}}, "forms":[slab(1)],
            "nested":[{"name":"Cutter","cut_host":cuts,"family":{"types":{"A":{}},"forms":[void]}}],
            "nested_instances":[{"family":"Cutter","type":"A"}]}))
        .unwrap()
    };
    let (whole, cut) = (nested(false), nested(true));
    let (w, c) = (solids(&whole), solids(&cut));
    same_as_the_mesh(&whole, &w);
    same_as_the_mesh(&cut, &c);
    assert!(w[0].1.is_some(), "nothing cuts it");
    assert!(volume(&c[0].0.tris) < volume(&w[0].0.tris) - 1.0, "the nested void cuts it");
    assert!(c[0].1.is_none());
}

#[test]
fn a_hosted_familys_void_solids_are_its_voids_and_an_arrays_are_triangles() {
    let id = |k: u32| format!("00000000-0000-4000-8000-0000000000{k:02}");
    let void = |k: u32, x: f64| json!({"guid":id(k),"sketch":[{"centre":[x,0],"radius":50}],"from":0,"to":100,"void":true,"cuts":"host"});
    let f: Family = serde_json::from_value(json!({"category":"window","types":{"A":{}}, "forms":[void(1, 0.0), void(2, 500.0)],
        "groups":[{"guid":id(3),"name":"Hole","forms":[id(1)]}], "arrays":[{"group":id(3),"count":3,"to":[2000,0]}]}))
    .unwrap();
    let values = f.values_in("A", &BTreeMap::new(), 200.0).unwrap();
    let (voids, solids) = (f.host_voids(&values).unwrap(), f.host_void_solids(&values).unwrap());
    assert_eq!(voids.len(), 4);
    assert!(solids.iter().map(|(tris, _)| tris).eq(&voids), "the same voids, bit for bit, in the same order");
    assert_eq!(solids.iter().map(|(_, e)| e.is_some()).collect::<Vec<_>>(), [false, false, false, true]);
}

#[test]
fn each_item_of_an_array_of_a_nested_family_carries_its_solids_where_it_stands() {
    let id = |k: u32| format!("00000000-0000-4000-8000-0000000000{k:02}");
    for shared in [false, true] {
        let mut lever = crate::ifc_recipe_tests::lever(false);
        lever["shared"] = json!(shared);
        let f: Family = serde_json::from_value(json!({"types":{"A":{}},
            "forms":[{"profile":[[0,0],[100,0],[100,100],[0,100]],"to":50}],
            "nested":[{"name":"Lever","family":lever}],
            "nested_instances":[{"guid":id(1),"family":"Lever","type":"L","at":[200,200],"angle":45}],
            "groups":[{"guid":id(2),"name":"Levers","instances":[id(1)]}], "arrays":[{"group":id(2),"count":3,"to":[2000,0]}]}))
        .unwrap();
        let s = solids(&f);
        same_as_the_mesh(&f, &s);
        assert_eq!(s.len(), 4, "shared {shared}");
        for (piece, e) in &s {
            let exact = bounds(e.as_ref().unwrap().iter().flat_map(|x| x.body.sampled()));
            let mesh = bounds(piece.tris.iter().flatten().copied());
            assert!((0..3).all(|k| (exact.0[k] - mesh.0[k]).abs() < 0.1 && (exact.1[k] - mesh.1[k]).abs() < 0.1), "{exact:?} {mesh:?}");
        }
    }
}
