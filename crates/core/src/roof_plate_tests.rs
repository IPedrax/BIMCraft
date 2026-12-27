//! Revit's Plate Offset From Base on a roof by footprint (`Roof::plate_offsets`): each edge's eave raised or lowered from
//! the roof's base, its slope still rising from it, the slopes still meeting at their hips and valleys.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Roof};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

fn roof_of(s: &Session, id: u64) -> &Roof {
    let Some(Element::Roof(r)) = s.model.elements.get(id) else { panic!("no roof {id}") };
    r
}

/// An 8 by 6 m hip roof at 30°: edges south (0), east (1), north (2) and west (3).
fn hipped(s: &mut Session, extra: Value) -> u64 {
    let mut p = json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30});
    if let (Some(p), Some(extra)) = (p.as_object_mut(), extra.as_object()) {
        p.extend(extra.clone());
    }
    run(s, "roof", p)["id"].as_u64().unwrap()
}

/// Its underside over (`x`, `y`), and how many of its faces lie over that point.
fn under(s: &Session, id: u64, x: f64, y: f64) -> (f64, usize) {
    let q = P2(x, y);
    let faces = s.model.roof_faces(roof_of(s, id)).unwrap();
    let over: Vec<f64> = faces
        .iter()
        .filter(|(loops, _)| loops.first().is_some_and(|l| geom::contains(l, q)) && !loops.iter().skip(1).any(|h| geom::contains(h, q)))
        .map(|(_, p)| p.at(q))
        .collect();
    (over.first().copied().unwrap_or(f64::NAN), over.len())
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn no_plate_offsets_leave_the_roof_as_it_was() {
    let mut s = Session::default();
    let a = hipped(&mut s, json!({}));
    let b = hipped(&mut s, json!({"plate_offsets": [0, 0, 0, 0]}));
    assert_eq!(s.model.roof_faces(roof_of(&s, a)).unwrap(), s.model.roof_faces(roof_of(&s, b)).unwrap());
    assert!(roof_of(&s, a).plate_offsets.is_empty());
    let v = serde_json::to_value(roof_of(&s, a)).unwrap();
    assert!(v.get("plate_offsets").is_none(), "none written: {v}");
    // All raised alike: the whole roof is that much higher.
    let c = hipped(&mut s, json!({"plate_offsets": [300, 300, 300, 300]}));
    for (x, y) in [(4000.0, 10.0), (4000.0, 2900.0), (100.0, 3000.0)] {
        assert!(near(under(&s, c, x, y).0, under(&s, a, x, y).0 + 300.0), "({x}, {y})");
    }
}

#[test]
fn a_raised_plate_lifts_its_eave_and_the_slopes_still_meet() {
    let mut s = Session::default();
    let plain = hipped(&mut s, json!({}));
    let id = hipped(&mut s, json!({"plate_offsets": [300, 0, 0, 0]}));
    let r = roof_of(&s, id);
    let base = s.model.eave_height(roof_of(&s, plain), 0);
    assert!(near(s.model.eave_height(r, 0), base + 300.0), "the south eave is 300 higher");
    assert!(near(s.model.eave_height(r, 2), base), "the north eave isn't");
    // Along the south eave its underside is 300 higher; along the north and the ends it is as it was.
    let (south, _) = under(&s, id, 4000.0, 1.0);
    assert!(near(south, under(&s, plain, 4000.0, 1.0).0 + 300.0), "south: {south}");
    for (x, y) in [(4000.0, 5999.0), (1.0, 3000.0), (7999.0, 3000.0)] {
        assert!(near(under(&s, id, x, y).0, under(&s, plain, x, y).0), "({x}, {y}) as it was");
    }
    // Every point of the footprint under exactly one face, and the faces meeting without a step: across the line where
    // two meet, the underside is continuous.
    for i in 1..40 {
        for j in 1..30 {
            let (x, y) = (f64::from(i) * 200.0 + 1.3, f64::from(j) * 200.0 + 0.7);
            let (_, n) = under(&s, id, x, y);
            assert_eq!(n, 1, "({x}, {y}) under {n} faces");
        }
    }
    let faces = s.model.roof_faces(roof_of(&s, id)).unwrap();
    let z = |q: P2| {
        faces.iter().filter(|(l, _)| l.first().is_some_and(|l| geom::contains(l, q))).map(|(_, p)| p.at(q)).fold(f64::NAN, f64::max)
    };
    for i in 1..400 {
        let q = P2(f64::from(i) * 20.0, 1500.0);
        let (a, b) = (z(q), z(P2(q.0 + 0.01, q.1)));
        assert!((a - b).abs() < 0.1, "a step at {q:?}: {a} {b}");
    }
}

#[test]
fn a_lowered_plate_drops_its_eave() {
    let mut s = Session::default();
    let plain = hipped(&mut s, json!({}));
    let id = hipped(&mut s, json!({"plate_offsets": [0, -200, 0, 0]}));
    assert!(near(under(&s, id, 7999.0, 3000.0).0, under(&s, plain, 7999.0, 3000.0).0 - 200.0));
    assert!(near(under(&s, id, 4000.0, 1.0).0, under(&s, plain, 4000.0, 1.0).0));
    assert_eq!(under(&s, id, 7999.0, 3000.0).1, 1, "the lowered eave's face reaches its edge");
}

#[test]
fn plate_offsets_stay_with_their_edges_through_edit_boundary() {
    let mut s = Session::default();
    let id = hipped(&mut s, json!({"plate_offsets": [300, 0, 0, 0]}));
    // A point added along the east edge: the south edge keeps its offset, the two halves of the east edge theirs.
    let sketch = json!([
        [[0, 0], [8000, 0]],
        [[8000, 0], [8000, 3000]],
        [[8000, 3000], [8000, 6000]],
        [[8000, 6000], [0, 6000]],
        [[0, 6000], [0, 0]]
    ]);
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": sketch}));
    let r = roof_of(&s, id);
    let edges: Vec<(P2, P2)> = r.edges().collect();
    let south = edges.iter().position(|(a, b)| a.1.abs() < 1e-6 && b.1.abs() < 1e-6).unwrap();
    assert_eq!(r.plate_offsets.len(), edges.len());
    for (i, off) in r.plate_offsets.iter().enumerate() {
        assert_eq!(*off, if i == south { 300.0 } else { 0.0 }, "edge {i} {:?}", edges[i]);
    }
}

#[test]
fn plate_offsets_refuse_what_cannot_be_built() {
    let mut s = Session::default();
    let id = hipped(&mut s, json!({}));
    for (p, says) in [
        (json!({"plate_offsets": [1, 2, 3]}), "plate_offsets"),
        (json!({"plate_offsets": [0, 0, 0, 1e12]}), "plate_offsets"),
        (json!({"plate_offsets": [0, 0, 0, "up"]}), "expected"),
    ] {
        let mut m = p.clone();
        m["id"] = json!(id);
        let e = fails(&mut s, "modify", m);
        assert!(e.contains(says), "{p}: {e}");
    }
    let e = fails(&mut s, "roof", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "plate_offsets": [1, 2]}));
    assert!(e.contains("plate_offsets"), "{e}");
    // A step 100 long between two north eaves: the right one raised a metre moves out past the step, and the footprint
    // would fold over itself there.
    let stepped = json!({"boundary": [[0, 0], [8000, 0], [8000, 3000], [4000, 3000], [4000, 3100], [0, 3100]], "slope": 30,
        "plate_offsets": [0, 0, 1000, 0, 0, 0]});
    let e = fails(&mut s, "roof", stepped);
    assert!(e.contains("plate_offsets") && e.contains("raise edge 2 "), "names the raised edge: {e}");
}

#[test]
fn a_raised_plate_on_a_roof_of_two_pitches_still_mitres_its_tops_and_takes_a_two_cut() {
    let mut s = Session::default();
    let id = hipped(
        &mut s,
        json!({"slopes": [45, 30, 45, 30], "plate_offsets": [250, 0, 0, 0], "rafter_cut": "two_cut_plumb", "fascia_depth": 100}),
    );
    let r = roof_of(&s, id);
    assert!(s.model.roof_tops(r).is_some(), "its tops mitre");
    let pieces = s.model.roof_prisms(r);
    let at = |q: P2| pieces.iter().find(|(ring, ..)| geom::contains(ring, q)).map(|(_, b, t)| (b.at(q), t.at(q))).unwrap();
    let eave = at(P2(4000.0, 0.0)).1;
    assert!(near(at(P2(4000.0, 20.0)).0, eave - 100.0), "the raised eave is cut under its own top");
    // No piece under its own top.
    assert!(pieces.iter().all(|(ring, b, t)| ring.iter().all(|q| t.at(*q) >= b.at(*q) - 1e-6)));
}

#[test]
fn each_eave_height_is_where_its_underside_is_built() {
    let mut s = Session::default();
    // An overhang, the south eave raised 300, the east edge a gable given a plate offset its faces ignore.
    let id = hipped(&mut s, json!({"overhang": 600, "gables": [1], "plate_offsets": [300, 500, 0, 0]}));
    let r = roof_of(&s, id).clone();
    let tan = 30f64.to_radians().tan();
    // 1 mm in from each eave's midpoint (the footprint as built, out by the overhang), the underside is that eave's height
    // and 1 mm of rise.
    let ring = r.boundary.clone();
    assert!(geom::area(&ring) > 0.0, "counter-clockwise");
    for edge in [0, 2, 3] {
        let (a, b) = (ring[edge], ring[(edge + 1) % ring.len()]);
        let P2(x, y) = (a + b) * 0.5 + (b - a).unit().perp();
        let (z, n) = under(&s, id, x, y);
        assert_eq!(n, 1, "edge {edge}: one face over ({x}, {y})");
        assert!(near(z, s.model.eave_height(&r, edge) + tan), "edge {edge}: {z} vs {}", s.model.eave_height(&r, edge));
    }
    assert!(near(s.model.eave_height(&r, 0), s.model.roof_eave_height(&r) + 300.0));
    assert!(near(s.model.eave_height(&r, 1), s.model.roof_eave_height(&r)), "a gable takes no plate offset");
}

#[test]
fn two_edges_in_line_at_different_heights_are_refused_by_name() {
    let mut s = Session::default();
    let e = fails(
        &mut s,
        "roof",
        json!({"boundary": [[0, 0], [4000, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30,
            "plate_offsets": [0, 300, 0, 0, 0]}),
    );
    assert!(e.contains("edges 0 and 1") && e.contains("one line"), "{e}");
    assert!(!e.contains("folds"), "not the fold advice: {e}");
    // Alike, they are one eave.
    run(
        &mut s,
        "roof",
        json!({"boundary": [[0, 0], [4000, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30,
            "plate_offsets": [300, 300, 0, 0, 0]}),
    );
}

#[test]
fn an_l_with_plate_offsets_has_a_face_for_each_edge_and_no_line_across_one() {
    // Two wings at two heights: the footprint isn't convex, and each slope is still one face, drawn and framed whole.
    let mut s = Session::default();
    let l = |extra: Value| {
        let mut p = json!({"boundary": [[0, 0], [12000, 0], [12000, 5000], [5000, 5000], [5000, 11000], [0, 11000]],
                           "slope": 33.69, "gables": [1, 4]});
        if let (Some(p), Some(extra)) = (p.as_object_mut(), extra.as_object()) {
            p.extend(extra.clone());
        }
        p
    };
    let id = run(&mut s, "roof", l(json!({"plate_offsets": [450, 0, 450, 0, 0, 0]})))["id"].as_u64().unwrap();
    let faces = s.model.roof_faces_by_edge(roof_of(&s, id)).unwrap();
    let mut edges: Vec<usize> = faces.iter().filter(|(_, (l, _))| geom::area(&l[0]).abs() > 1.0).map(|(k, _)| *k).collect();
    edges.sort_unstable();
    assert_eq!(edges, [0, 2, 3, 5], "one face for each eave: {faces:?}");
    let covered: f64 = faces.iter().map(|(_, (l, _))| geom::area(&l[0]).abs()).sum();
    assert!((covered - 90.0e6).abs() < 10.0, "the footprint, once over: {covered}");
    // Framed, it warns of no slope ending in the open, as the same roof on one height doesn't.
    run(&mut s, "type", json!({"category": "framing", "name": "Rafters", "spacing": 600}));
    let layers = json!([{"function": "substrate", "thickness": 18}, {"function": "structure", "material": "Timber", "thickness": 235}]);
    run(&mut s, "type", json!({"category": "roof", "name": "2x10", "layers": layers}));
    run(&mut s, "modify", json!({"id": id, "type": "2x10"}));
    run(&mut s, "frame", json!({"id": id, "type": "Rafters"}));
    let said = run(&mut s, "framing", json!({"id": id}));
    let plain = run(&mut s, "roof", l(json!({"type": "2x10"})))["id"].as_u64().unwrap();
    run(&mut s, "frame", json!({"id": plain, "type": "Rafters"}));
    let plainly = run(&mut s, "framing", json!({"id": plain}));
    let warned = |v: &Value| v["warnings"].as_array().map_or(0, Vec::len);
    assert!(warned(&said) <= warned(&plainly), "{said}\n{plainly}");
}

#[test]
fn a_fascia_hangs_from_its_own_raised_eave_under_every_rafter_cut() {
    let mut s = Session::default();
    run(
        &mut s,
        "family",
        json!({"name": "Board", "category": "profile", "types": {"Std": {}},
               "profile": [{"start": [0, 0], "end": [0, -200]}, {"start": [0, -200], "end": [40, -200]},
                           {"start": [40, -200], "end": [40, 0]}, {"start": [40, 0], "end": [0, 0]}]}),
    );
    run(&mut s, "type", json!({"category": "fascia", "name": "Board", "profile": "Board", "profile_type": "Std"}));
    let id = hipped(&mut s, json!({"plate_offsets": [450, 0, 0, 0]}));
    run(&mut s, "fascia", json!({"roof": id, "type": "Board"}));
    let line = |s: &Session, k: usize| crate::fascia::eave_line(&s.model, id, k, crate::fascia::FasciaAt::Bottom).unwrap()[0][2];
    let datum = s.model.roof_eave_height(roof_of(&s, id));
    assert!(near(line(&s, 0), datum + 450.0) && near(line(&s, 1), datum), "{} {}", line(&s, 0), line(&s, 1));
    // Built there: the south board's top at the raised eave's underside.
    let highest = crate::fascia::built(&s.model, id).iter().map(|b| b.top).fold(f64::MIN, f64::max);
    assert!(near(highest, datum + 450.0), "{highest}");
    // Under a two cut, still 450 over the others.
    run(&mut s, "modify", json!({"id": id, "rafter_cut": "two_cut_plumb", "fascia_depth": 60}));
    assert!(near(line(&s, 0) - line(&s, 1), 450.0));
}

/// An L, its wings 5 m wide, its inside corner at (5000, 5000) between edges 2 and 3.
fn an_l(s: &mut Session, extra: Value) -> u64 {
    let mut p = json!({"boundary": [[0, 0], [12000, 0], [12000, 5000], [5000, 5000], [5000, 11000], [0, 11000]], "slope": 33.69});
    if let (Some(p), Some(extra)) = (p.as_object_mut(), extra.as_object()) {
        p.extend(extra.clone());
    }
    run(s, "roof", p)["id"].as_u64().unwrap()
}

#[test]
fn a_two_cut_beside_an_inside_corner_cuts_only_its_own_eave() {
    // Raised, edge 2's slope runs on past its eave's line beside the inside corner: down to the wing's own side there, uncut.
    for offsets in [[0, 0, 450, 0, 0, 0], [0, 0, 0, 450, 0, 0], [450, 0, 450, 0, 0, 0], [0; 6]] {
        let mut s = Session::default();
        let id = an_l(&mut s, json!({"plate_offsets": offsets}));
        let plumb = s.model.roof_prisms(roof_of(&s, id));
        let highest = |prisms: &[(Vec<P2>, crate::walls::Plane, crate::walls::Plane)]| {
            prisms.iter().flat_map(|(ring, _, top)| ring.iter().map(|q| top.at(*q))).fold(f64::MIN, f64::max)
        };
        for cut in ["two_cut_plumb", "two_cut_square"] {
            run(&mut s, "modify", json!({"id": id, "rafter_cut": cut, "fascia_depth": 60}));
            let prisms = s.model.roof_prisms(roof_of(&s, id));
            for (ring, bottom, top) in &prisms {
                for q in ring {
                    assert!(
                        bottom.at(*q) <= top.at(*q) + 0.01,
                        "{offsets:?} {cut}: inside out at {q:?}, {} over {}",
                        bottom.at(*q),
                        top.at(*q)
                    );
                }
            }
            assert!(near(highest(&prisms), highest(&plumb)), "{offsets:?} {cut}");
            // It covers the footprint once over.
            let covered: f64 = prisms.iter().map(|(ring, ..)| geom::area(ring).abs()).sum();
            assert!((covered - 90.0e6).abs() < 1000.0, "{offsets:?} {cut}: {covered}");
            // How thick it is over a point, mm plumb.
            let thick = |x: f64, y: f64| {
                let over = |ring: &[P2]| geom::contains(ring, P2(x, y));
                prisms.iter().find(|(ring, ..)| over(ring)).map(|(_, b, t)| t.at(P2(x, y)) - b.at(P2(x, y))).unwrap()
            };
            let whole = plumb[0].2.at(plumb[0].0[0]) - plumb[0].1.at(plumb[0].0[0]);
            assert!(thick(8000.0, 4990.0) < whole - 1.0, "{offsets:?} {cut}: the eave is cut");
            if offsets == [0, 0, 450, 0, 0, 0] {
                // Past the end of its eave the slope goes on whole, inside its line and past it.
                for (x, y) in [(4900.0, 4990.0), (4300.0, 4900.0), (4900.0, 5300.0)] {
                    assert!(near(thick(x, y), whole), "{cut}: ({x}, {y}) is {} thick, not {whole}", thick(x, y));
                }
            }
        }
    }
}

#[test]
fn a_raised_eaves_fascia_stops_where_the_slope_beside_it_reaches_the_edge() {
    let mut s = Session::default();
    run(
        &mut s,
        "family",
        json!({"name": "Board", "category": "profile", "types": {"Std": {}},
               "profile": [{"start": [0, 0], "end": [0, -200]}, {"start": [0, -200], "end": [40, -200]},
                           {"start": [40, -200], "end": [40, 0]}, {"start": [40, 0], "end": [0, 0]}]}),
    );
    run(&mut s, "type", json!({"category": "fascia", "name": "Board", "profile": "Board", "profile_type": "Std"}));
    let id = an_l(&mut s, json!({"plate_offsets": [450, 0, 450, 0, 0, 0]}));
    run(&mut s, "fascia", json!({"roof": id, "type": "Board"}));
    let in_by = 450.0 / 33.69f64.to_radians().tan();
    let ends = |k: usize| {
        let [a, b] = crate::fascia::eave_line(&s.model, id, k, crate::fascia::FasciaAt::Bottom).unwrap();
        (P2(a[0], a[1]), P2(b[0], b[1]))
    };
    let is = |k: usize, a: P2, b: P2| {
        let (p, q) = ends(k);
        assert!(p.dist(a) < 0.5 && q.dist(b) < 0.5, "edge {k}: {p:?} to {q:?}, not {a:?} to {b:?}");
    };
    // South, raised between two lower slopes: in from both corners.
    is(0, P2(in_by, 0.0), P2(12000.0 - in_by, 0.0));
    // Raised from its outside corner to the inside one, where it runs on over the lower eave, which starts past it.
    is(2, P2(12000.0 - in_by, 5000.0), P2(5000.0, 5000.0));
    is(3, P2(5000.0, 5000.0 + in_by), P2(5000.0, 11000.0));
    is(1, P2(12000.0, 0.0), P2(12000.0, 5000.0));
    // The boards are built between those ends, and the length is theirs.
    let built = crate::fascia::built(&s.model, id);
    let south = built.iter().find(|b| b.footprint.iter().all(|p| p.1 < 1.0)).unwrap();
    let (lo, hi) = south.footprint.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.0), h.max(p.0)));
    assert!((lo - in_by).abs() < 0.5 && (hi - 12000.0 + in_by).abs() < 0.5, "{lo} to {hi}");
    let long = crate::fascia::length(&s.model, id, 0);
    let runs: f64 = (0..6).map(|k| ends(k).0.dist(ends(k).1)).sum();
    assert!((long - runs).abs() < 1.0, "{long} vs {runs}");
    // Level again, its eaves run corner to corner.
    run(&mut s, "modify", json!({"id": id, "plate_offsets": []}));
    let [a, b] = crate::fascia::eave_line(&s.model, id, 0, crate::fascia::FasciaAt::Bottom).unwrap();
    assert!(a[0].abs() < 1e-6 && (b[0] - 12000.0).abs() < 1e-6);
}

#[test]
fn a_roof_joined_to_one_with_plate_offsets_keeps_a_face_for_each_of_its_edges() {
    // The host's slopes aren't convex, so it is cut in pieces to be joined to: none of their sides is a line on the other.
    let mut s = Session::default();
    let host = an_l(&mut s, json!({"plate_offsets": [450, 0, 450, 0, 0, 0]}));
    let small = json!({"boundary": [[3000, 1000], [8000, 1000], [8000, 7000], [3000, 7000]], "slope": 10, "gables": [0, 2],
                       "offset": 1500, "join": host});
    let id = run(&mut s, "roof", small)["id"].as_u64().unwrap();
    let r = roof_of(&s, id);
    let faces = s.model.roof_faces_by_edge(r).unwrap();
    // Two pieces of one face never share a side.
    for (i, (e, (a, _))) in faces.iter().enumerate() {
        for (f, (b, _)) in faces.iter().skip(i + 1).filter(|(f, _)| f == e) {
            for (p, q) in geom::ring_edges(&a[0]) {
                let mid = (p + q) * 0.5;
                let shared = geom::ring_edges(&b[0]).any(|(u, v)| geom::dist_to_segment(mid, u, v) < 0.01);
                assert!(!shared, "edge {e}'s face and edge {f}'s share the side {p:?} to {q:?}: {faces:?}");
            }
        }
    }
    assert!(!faces.is_empty());
}
