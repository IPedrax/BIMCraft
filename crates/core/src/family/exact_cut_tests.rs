//! Where a plane cuts a family's exact solids: an extrusion square to its run is its profile, arcs and all; along its run,
//! rectangles; a revolve square to its axis, rings; through it, its profile turned; any other plane, or one on a face or
//! along an edge, no exact cut.

use super::exact::{Exact, Profile};
use super::exact_cut::{Cut, Plane, area};
use super::*;
use serde_json::{Value as Json, json};
use std::f64::consts::{PI, TAU};

fn family(forms: Json) -> Family {
    serde_json::from_value(json!({"types":{"A":{}},"forms":forms})).unwrap()
}

/// The exact solids of form `forms`' first piece.
fn exact(forms: Json) -> Vec<Exact> {
    let f = family(forms);
    let mut s = f.solids_at(&f.values("A", &BTreeMap::new()).unwrap(), None).unwrap();
    s.remove(0).1.expect("an exact solid")
}

/// Where `plane` cuts all of `solids`.
fn cut(solids: &[Exact], plane: &Plane) -> Option<Cut> {
    let mut out = Cut::default();
    for e in solids {
        out.extend(e.cut(plane)?);
    }
    Some(out)
}

/// The level plane at height `z`, measured as plan is.
fn level(z: f64) -> Plane {
    Plane { origin: [0.0, 0.0, z], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0] }
}

/// The upright plane through `(x, y)` along unit `u` in plan: measured along it, and up, as a section is.
fn upright(x: f64, y: f64, u: P2) -> Plane {
    Plane { origin: [x, y, 0.0], x: [u.0, u.1, 0.0], y: [0.0, 0.0, 1.0] }
}

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Json {
    json!([{"start":[x0,y0],"end":[x1,y0]}, {"start":[x1,y0],"end":[x1,y1]}, {"start":[x1,y1],"end":[x0,y1]}, {"start":[x0,y1],"end":[x0,y0]}])
}

/// A slot: two half circles of radius 100 joined by lines 400 long, its first centre at the origin.
fn slot() -> Json {
    json!([{"start":[0,-100],"end":[400,-100]}, {"start":[400,-100],"end":[400,100],"turn":180},
           {"start":[400,100],"end":[0,100]}, {"start":[0,100],"end":[0,-100],"turn":180}])
}

/// A profile's area: its outline's less its holes'.
fn profile_area(p: &Profile) -> f64 {
    area(&p.outer) + p.holes.iter().map(area).sum::<f64>()
}

/// Each arc of `p`'s loops: its centre, radius and turn.
fn arcs(p: &Profile) -> Vec<(P2, f64, f64)> {
    std::iter::once(&p.outer)
        .chain(&p.holes)
        .flat_map(|l| (0..l.len()).filter_map(move |i| l[i].arc(l[(i + 1) % l.len()].start)))
        .map(|(c, r, _, t)| (c, r, t))
        .collect()
}

#[test]
fn an_extrusion_cut_square_to_its_run_is_its_profile_arcs_and_all() {
    let e = exact(json!([{"sketch":slot(),"from":0,"to":300}]));
    let c = cut(&e, &level(120.0)).unwrap();
    let [p] = c.body.as_slice() else { panic!("{c:?}") };
    let arcs = arcs(p);
    assert_eq!(arcs.len(), 2, "two half circles: {p:?}");
    for (centre, r, t) in arcs {
        assert!((r - 100.0).abs() < 1e-9 && (t.abs() - PI).abs() < 1e-9, "{centre:?} {r} {t}");
    }
    assert!((profile_area(p) - (400.0 * 200.0 + PI * 100.0 * 100.0)).abs() < 1e-6, "counter-clockwise: {}", profile_area(p));
    // Above it and below it, nothing; on a cap, no exact cut.
    assert!(cut(&e, &level(301.0)).unwrap().body.is_empty() && cut(&e, &level(-1.0)).unwrap().body.is_empty());
    assert!(cut(&e, &level(300.0)).is_none() && cut(&e, &level(0.0)).is_none());
}

#[test]
fn an_extrusion_cut_along_its_run_is_rectangles_between_its_caps() {
    // A tube: a circle of radius 75 less one of 50, 400 tall. Cut 30 off its middle, upright: two strips, each from the
    // outer circle to the inner, the whole height.
    let e = exact(json!([{"sketch":[{"centre":[0,0],"radius":75}, {"centre":[0,0],"radius":50}],"from":0,"to":400}]));
    let c = cut(&e, &upright(-1000.0, 30.0, P2(1.0, 0.0))).unwrap();
    assert_eq!(c.body.len(), 2, "{c:?}");
    let half = |r: f64| (r * r - 30.0f64 * 30.0).sqrt();
    let width = half(75.0) - half(50.0);
    for p in &c.body {
        assert!(arcs(p).is_empty());
        assert!((profile_area(p) - width * 400.0).abs() < 1e-6, "{} vs {}", profile_area(p), width * 400.0);
    }
    // Past the outer circle: nothing. Along a tangent of the inner one, or an edge of a box: no exact cut.
    assert!(cut(&e, &upright(-1000.0, 80.0, P2(1.0, 0.0))).unwrap().body.is_empty());
    assert!(cut(&e, &upright(-1000.0, 50.0, P2(1.0, 0.0))).is_none(), "grazes the inner circle");
    let b = exact(json!([{"sketch":rectangle(0.0, 0.0, 600.0, 400.0),"from":0,"to":100}]));
    assert!(cut(&b, &upright(-10.0, 400.0, P2(1.0, 0.0))).is_none(), "along its side");
    let across = cut(&b, &upright(200.0, -10.0, P2(0.0, 1.0))).unwrap();
    assert!((profile_area(&across.body[0]) - 400.0 * 100.0).abs() < 1e-9);
}

#[test]
fn an_extrusion_cut_at_an_angle_has_no_exact_cut_unless_the_plane_misses_it() {
    let e = exact(json!([{"sketch":[{"centre":[0,0],"radius":75}],"from":0,"to":400}]));
    let slanted = Plane { origin: [0.0, 0.0, 200.0], x: [1.0, 0.0, 0.0], y: [0.0, 0.6, 0.8] };
    assert!(cut(&e, &slanted).is_none());
    let past = Plane { origin: [0.0, 0.0, 2000.0], ..slanted };
    assert!(cut(&e, &past).unwrap().body.is_empty());
}

/// A ring 40 by 30 and a bulge, 100 out from its axis (the family's y), its outer side round, turned `from` to `to` degrees.
fn ring(from: f64, to: f64) -> Vec<Exact> {
    exact(json!([{"sketch":[{"start":[100,0],"end":[140,0]}, {"start":[140,0],"end":[140,30],"turn":90},
                             {"start":[140,30],"end":[100,30]}, {"start":[100,30],"end":[100,0]},
                             {"start":[0,0],"end":[0,1],"axis":true}],"from":from,"to":to}]))
}

/// How far out [`ring`]'s round side is `y` up its axis: on the arc from (140, 0) to (140, 30) turning a quarter, which
/// bulges out.
fn round_side(y: f64) -> f64 {
    let (c, r, ..) = crate::walls::Axis::new(P2(140.0, 0.0), P2(140.0, 30.0), 90.0).arc().unwrap();
    assert!(c.0 < 140.0, "{c:?}");
    c.0 + (r * r - (y - c.1).powi(2)).sqrt()
}

/// The plane square to a revolve's axis (the family's y) `y` up it, measured along x and z.
fn across_axis(y: f64) -> Plane {
    Plane { origin: [0.0, y, 0.0], x: [1.0, 0.0, 0.0], y: [0.0, 0.0, 1.0] }
}

#[test]
fn a_revolve_cut_square_to_its_axis_is_rings_and_parts_of_rings() {
    // Up the axis 10, the profile runs from 100 out to its round side.
    let r1 = round_side(10.0);
    let c = cut(&ring(0.0, 360.0), &across_axis(10.0)).unwrap();
    let [p] = c.body.as_slice() else { panic!("{c:?}") };
    assert_eq!(p.holes.len(), 1, "a ring: {p:?}");
    let mut radii: Vec<f64> = arcs(p).iter().map(|a| a.1).collect();
    radii.sort_by(f64::total_cmp);
    assert_eq!(radii.len(), 4, "two circles of two halves");
    assert!(radii[..2].iter().all(|r| (r - 100.0).abs() < 1e-9) && radii[2..].iter().all(|r| (r - r1).abs() < 1e-9), "{radii:?}");
    assert!((profile_area(p) - PI * (r1 * r1 - 100.0 * 100.0)).abs() < 1e-6, "{}", profile_area(p));
    // Part of a turn, 30 to 120 degrees: a quarter of the ring, its ends straight.
    let part = cut(&ring(30.0, 120.0), &across_axis(10.0)).unwrap();
    let [p] = part.body.as_slice() else { panic!("{part:?}") };
    assert!(p.holes.is_empty() && p.outer.len() == 4, "{p:?}");
    assert!((profile_area(p) - PI / 4.0 * (r1 * r1 - 100.0 * 100.0)).abs() < 1e-6, "{}", profile_area(p));
    // Past its top, nothing; along it, no exact cut.
    assert!(cut(&ring(0.0, 360.0), &across_axis(31.0)).unwrap().body.is_empty());
    assert!(cut(&ring(0.0, 360.0), &across_axis(30.0)).is_none());
}

#[test]
fn a_revolve_cut_through_its_axis_is_its_profile_turned_to_each_half_it_reaches() {
    // The rectangle and the segment its round side bulges out by, a quarter turn.
    let (_, r, ..) = crate::walls::Axis::new(P2(140.0, 0.0), P2(140.0, 30.0), 90.0).arc().unwrap();
    let truth = 40.0 * 30.0 + r * r / 2.0 * (PI / 2.0 - 1.0);
    // The family's level plane holds the axis: the profile, out either way.
    let whole = cut(&ring(0.0, 360.0), &level(0.0)).unwrap();
    assert_eq!(whole.body.len(), 2);
    for p in &whole.body {
        assert_eq!(arcs(p).len(), 1, "its round side an arc");
        assert!((profile_area(p) - truth).abs() < 1e-6, "{} vs {truth}", profile_area(p));
    }
    // Half a turn from it lies on that plane's end face: no exact cut.
    assert!(cut(&ring(0.0, 180.0), &level(0.0)).is_none());
    // A plane through the axis at 127 degrees round it meets half a turn once, on one side.
    let turned = Plane { origin: [0.0, 0.0, 0.0], x: [0.0, 1.0, 0.0], y: [0.6, 0.0, 0.8] };
    let half = cut(&ring(0.0, 180.0), &turned).unwrap();
    assert_eq!(half.body.len(), 1, "{half:?}");
    assert!((profile_area(&half.body[0]) - truth).abs() < 1e-6);
    assert!(cut(&ring(0.0, 90.0), &turned).unwrap().body.is_empty(), "a quarter turn doesn't reach it");
    assert!(cut(&ring(0.0, 360.0), &level(5.0)).is_none(), "beside the axis");
}

#[test]
fn a_cut_part_way_takes_its_bite_of_the_region_and_a_hole_through_is_a_hole() {
    let e = exact(json!([
        {"sketch":rectangle(0.0, 0.0, 600.0, 400.0),"from":0,"to":200},
        {"sketch":[{"centre":[150,200],"radius":50}],"from":-10,"to":210,"void":true},
        {"sketch":[{"centre":[450,200],"radius":50}],"from":100,"to":210,"void":true}
    ]));
    let truth = 600.0 * 400.0 - PI * 50.0 * 50.0;
    let low = cut(&e, &level(50.0)).unwrap();
    assert_eq!((low.body[0].holes.len(), low.minus.len()), (1, 0), "under the blind void, only the hole through");
    assert!((profile_area(&low.body[0]) - truth).abs() < 1e-6);
    let high = cut(&e, &level(150.0)).unwrap();
    assert_eq!(high.minus.len(), 1);
    assert!(high.outlines(0.01).is_none(), "a bite taken: its outline is what is left's");
    let sag = 0.01;
    let filled: f64 = high.regions(sag).iter().map(|r| crate::geom::area(r)).sum();
    let truth = truth - PI * 50.0 * 50.0;
    // Each circle drawn within `sag` holds less than the circle by at most its perimeter times `sag`.
    assert!((filled - truth).abs() < 2.0 * TAU * 50.0 * sag, "{filled} vs {truth}");
}

#[test]
fn a_line_through_a_circles_middle_crosses_it_once_whichever_way_it_runs() {
    // The line's stretch in the circle has its middle on the circle's middle, where the chords of its two halves lie.
    let e = exact(json!([{"sketch":[{"centre":[0,0],"radius":75}],"from":0,"to":400}]));
    for turn in [0.0f64, 30.0, 90.0, 135.0, 180.0] {
        let u = P2(turn.to_radians().cos(), turn.to_radians().sin());
        let o = u * -1000.0;
        let c = cut(&e, &upright(o.0, o.1, u)).unwrap();
        let [p] = c.body.as_slice() else { panic!("{turn}: {c:?}") };
        assert!((profile_area(p) - 150.0 * 400.0).abs() < 1e-6, "{turn}: {}", profile_area(p));
    }
}

#[test]
fn a_revolve_touching_its_axis_cut_through_it_is_two_halves_outlined_as_their_union() {
    // A rod: a rectangle against its axis, turned whole. Through its axis, two halves meeting along it.
    let rod = exact(json!([{"sketch":[{"start":[0,0],"end":[50,0]}, {"start":[50,0],"end":[50,800]},
                                      {"start":[50,800],"end":[0,800]}, {"start":[0,800],"end":[0,0]},
                                      {"start":[0,0],"end":[0,1],"axis":true}],"from":0,"to":360}]));
    let c = cut(&rod, &level(0.0)).unwrap();
    assert_eq!(c.body.len(), 2);
    assert!(c.outlines(0.01).is_none(), "two regions that meet: outlined as their union, not each round");
    let area: f64 = c.regions(0.01).iter().map(|r| crate::geom::area(r)).sum();
    assert!((area - 100.0 * 800.0).abs() < 1e-6, "{area}");
}

#[test]
fn a_bite_with_a_round_side_leaves_every_sliver_beside_its_arc() {
    // A groove of radius 10 down from the top edge, part way: drawn within a micron, the region it leaves is the box less a
    // half disc, to the arc's drawing; none of the thin wedges beside the arc is lost.
    let e = exact(json!([
        {"sketch":rectangle(0.0, 0.0, 600.0, 400.0),"from":0,"to":200},
        {"sketch":[{"centre":[300,400],"radius":10}],"from":100,"to":210,"void":true}
    ]));
    let c = cut(&e, &level(150.0)).unwrap();
    assert_eq!(c.minus.len(), 1);
    for sag in [0.1, 0.01, 0.001] {
        let area: f64 = c.regions(sag).iter().map(|r| crate::geom::area(r)).sum();
        let truth = 600.0 * 400.0 - PI * 10.0 * 10.0 / 2.0;
        assert!((area - truth).abs() < PI * 10.0 * sag + 1e-6, "within {sag}: {area} vs {truth}");
    }
}
