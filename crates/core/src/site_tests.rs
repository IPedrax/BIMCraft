//! The site's toposolid tools driven through commands: contours by type and their labels, Simplify, Create from Import,
//! Sub-Divide and a toposolid's Edit Boundary ([the site](../../../docs/areas/site.md)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{ContourRange, ContourSub, Element, MAX_CONTOURS, Toposolid};
use crate::site::contours::levels;
use crate::site::import::{Order, parse_points};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A new project whose ground type is one plain solid, as these tests were written for: a new project's own is 10 mm of
/// grass on variable gravel with a Contour Display (`a_new_projects_toposolid_type_is_grass_over_variable_gravel`), which
/// has a level underside, a picture on its top and contours of its own.
fn plain() -> Session {
    let mut s = Session::new();
    if let Some(t) = s.model_mut().types.toposolid.get_mut("Generic - 300mm") {
        t.layers.clear();
        t.contours.clear();
    }
    s
}

/// The error `id` gives with `p`, the project left as it was.
fn refused(s: &mut Session, id: &str, p: Value) -> String {
    let before = run(s, "elements", json!({}));
    let e = match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} was taken: {v}"),
        Err(e) => e,
    };
    assert_eq!(run(s, "elements", json!({})), before, "{id} {p} refused, but the project changed");
    e
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().unwrap_or_default()
}

/// A 10 m square at the origin.
fn plot() -> Value {
    json!([[0, 0], [10000, 0], [10000, 10000], [0, 10000]])
}

/// A square from `lo` to `hi` both ways.
fn square(lo: f64, hi: f64) -> Value {
    json!([[lo, lo], [hi, lo], [hi, hi], [lo, hi]])
}

/// A toposolid over the plot rising to the east, 0.2 mm a mm: its top is `0.2 x`, contours every 500 mm.
fn slope_east(s: &mut Session) -> u64 {
    let points = json!([[0, 0, 0], [0, 10000, 0], [10000, 0, 2000], [10000, 10000, 2000]]);
    id(&run(s, "toposolid", json!({"boundary": plot(), "points": points, "interval": 500})))
}

// ---- Toposolid by Points (`site::points`) ----

#[test]
fn a_toposolid_by_points_takes_their_hull_and_keeps_every_point() {
    let mut s = plain();
    let given = [[0.0, 0.0, 0.0], [10000.0, 0.0, 500.0], [10000.0, 10000.0, 1500.0], [0.0, 10000.0, 1000.0], [5000.0, 5000.0, 2000.0]];
    let points: Vec<Value> = given.iter().map(|p| json!(p)).collect();
    let r = run(&mut s, "toposolid", json!({"points": points, "interval": 500}));
    let t = id(&r);
    let Some(Element::Toposolid(solid)) = s.model.elements.get(t).cloned() else { panic!("no toposolid") };
    // The outline is the points' convex hull: the 10 m square, counter-clockwise.
    assert_eq!(solid.boundary.len(), 4, "{:?}", solid.boundary);
    assert!(geom::area(&solid.boundary) > 0.0);
    assert!((geom::area(&solid.boundary).abs() - 100_000_000.0).abs() < 1.0);
    // Every point is kept, at its own height, and the top passes through it.
    assert_eq!(solid.shape.points.len(), given.len(), "{:?}", solid.shape.points);
    let f = s.model.toposolid_as_floor(&solid);
    for [x, y, z] in given {
        let q = P2(x, y);
        assert!((height_at(&s, t, q).unwrap_or(f64::NAN) - z).abs() < 1.0, "the point at ({x}, {y}) is not at {z}");
        assert!((s.model.shape_height(&f, q) - z).abs() < 1e-6, "the top misses the point at ({x}, {y})");
    }
    // Every corner of the outline carries a point, so no edge falls to the flat top.
    for c in &solid.boundary {
        assert!(height_at(&s, t, *c).is_some(), "the hull corner at {c:?} has no point");
    }
    assert_eq!(r["top"], json!([0.0, 2000.0]), "{r}");
    assert_eq!(r["area_m2"], 100.0, "{r}");
}

/// The points of an L over the plot: two 4 m bars, 12 m long, every 2 m, their heights rising to the north-east.
fn l_points() -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for ix in 0..=6 {
        for iy in 0..=2 {
            let (x, y) = (f64::from(ix) * 2000.0, f64::from(iy) * 2000.0);
            out.push([x, y, 100.0 + 0.1 * x + 0.05 * y]);
        }
    }
    for iy in 3..=6 {
        for ix in 0..=2 {
            let (x, y) = (f64::from(ix) * 2000.0, f64::from(iy) * 2000.0);
            out.push([x, y, 100.0 + 0.1 * x + 0.05 * y]);
        }
    }
    out
}

/// The longest edge of ring `r`.
fn longest_edge(r: &[P2]) -> f64 {
    geom::ring_edges(r).map(|(a, b)| a.dist(b)).fold(0.0, f64::max)
}

#[test]
fn a_concave_outline_follows_an_l_of_points_and_never_spans_its_notch() {
    let given = l_points();
    let points: Vec<Value> = given.iter().map(|p| json!(p)).collect();
    // A concave outline edge at most 3 m long keeps the 2 m grid's triangles and leaves the empty 8 m notch out.
    let mut s = plain();
    let r = run(&mut s, "toposolid", json!({"points": points, "outline": "concave", "concavity": 3000.0}));
    let t = id(&r);
    let Some(Element::Toposolid(solid)) = s.model.elements.get(t).cloned() else { panic!("no toposolid") };
    let area_m2 = geom::area(&solid.boundary).abs() / 1e6;
    // The L is 80 m²; the hull's notch would add 32 m². At most the one 2 m² triangle at the inner corner is kept.
    assert!((79.9..=82.1).contains(&area_m2), "the concave outline covers {area_m2} m², not the L");
    assert!(longest_edge(&solid.boundary) <= 3000.0 + 1e-6, "an outline edge is {} mm", longest_edge(&solid.boundary));
    let notch = P2(7000.0, 7000.0);
    assert!(!geom::contains(&solid.boundary, notch), "the outline spans the notch");
    assert!(geom::contains(&solid.boundary, P2(1000.0, 10000.0)), "the upright arm is in the outline");
    assert!(geom::contains(&solid.boundary, P2(11000.0, 1000.0)), "the level arm is in the outline");
    for &[x, y, _] in &given {
        let q = P2(x, y);
        assert!(
            geom::contains(&solid.boundary, q) || geom::ring_edges(&solid.boundary).any(|(a, b)| geom::dist_to_segment(q, a, b) <= 1.0),
            "the point at {q:?} is outside the concave outline"
        );
    }
    assert_eq!(solid.shape.points.len(), given.len(), "every point is kept");
    // The default concavity (3× the median nearest-neighbour spacing, 6 m here) still leaves the deep notch out.
    let mut d = plain();
    let r = run(&mut d, "toposolid", json!({"points": points, "outline": "concave"}));
    let Some(Element::Toposolid(wide)) = d.model.elements.get(id(&r)).cloned() else { panic!("no toposolid") };
    let wide_area = geom::area(&wide.boundary).abs() / 1e6;
    assert!(wide_area < 112.0 - 1.0, "the default concave outline is the hull: {wide_area} m²");
    assert!(!geom::contains(&wide.boundary, notch), "the default concave outline spans the notch");
    assert!(geom::contains(&wide.boundary, P2(1000.0, 10000.0)) && geom::contains(&wide.boundary, P2(11000.0, 1000.0)));
}

#[test]
fn duplicate_plan_points_are_one_at_their_mean_height() {
    let mut s = plain();
    let points = json!([
        [0.0, 0.0, 0.0],
        [10000.0, 0.0, 200.0],
        [10000.0, 10000.0, 400.0],
        [0.0, 10000.0, 600.0],
        [5000.0, 5000.0, 1000.0],
        [5000.0, 5000.0, 2000.0],
    ]);
    let r = run(&mut s, "toposolid", json!({"points": points}));
    let t = id(&r);
    let Some(Element::Toposolid(solid)) = s.model.elements.get(t).cloned() else { panic!("no toposolid") };
    assert_eq!(solid.shape.points.len(), 5, "{:?}", solid.shape.points);
    let middle = solid.shape.points.iter().find(|p| p.at.dist(P2(5000.0, 5000.0)) < 1.0);
    assert_eq!(middle.map(|p| p.z), Some(1500.0));
    assert_eq!(r["top"], json!([0.0, 1500.0]), "{r}");
}

#[test]
fn a_concavity_alone_asks_for_a_concave_outline_and_bad_outlines_are_refused() {
    let given = l_points();
    let points: Vec<Value> = given.iter().map(|p| json!(p)).collect();
    let mut s = plain();
    // No `outline` key, only `concavity`: it asks for the concave hull.
    let r = run(&mut s, "toposolid", json!({"points": points, "concavity": 3000.0}));
    let t = id(&r);
    let Some(Element::Toposolid(solid)) = s.model.elements.get(t).cloned() else { panic!("no toposolid") };
    let area_m2 = geom::area(&solid.boundary).abs() / 1e6;
    assert!((79.9..=82.1).contains(&area_m2), "concavity alone did not make the L: {area_m2} m²");
    assert!(!geom::contains(&solid.boundary, P2(7000.0, 7000.0)));
    for (params, expected) in [
        (json!({"points": points, "outline": "star"}), "`outline` is \"hull\" or \"concave\""),
        (json!({"points": points, "outline": "concave", "concavity": 0}), "`concavity` must be a length above 0"),
        (json!({"points": points, "outline": "hull", "concavity": 3000}), "`concavity` is for a concave outline"),
        (json!({"boundary": [[0, 0], [1000, 0], [0, 1000]], "points": points, "outline": "concave"}), "outline a toposolid by points"),
    ] {
        let e = refused(&mut s, "toposolid", params);
        assert!(e.contains(expected), "{e}");
    }
}

#[test]
fn a_concavity_too_small_for_the_points_is_refused() {
    let mut s = plain();
    let points = json!([[0, 0, 0], [1000, 0, 100], [1000, 1000, 200], [0, 1000, 300]]);
    let e = refused(&mut s, "toposolid", json!({"points": points, "outline": "concave", "concavity": 10}));
    assert!(e.contains("`concavity` 10 mm is too small to outline these points"), "{e}");
    assert!(s.model.elements.values().all(|e| !matches!(e, Element::Toposolid(_))));
}

#[test]
fn points_in_a_line_are_refused_and_change_nothing() {
    let mut s = plain();
    for points in [json!([[0, 0, 0], [2000, 0, 100], [4000, 0, 200]]), json!([[0, 0, 0], [1000, 1000, 100]]), json!([])] {
        let e = refused(&mut s, "toposolid", json!({"points": points}));
        assert!(e.contains("A toposolid by points needs at least three points that are not in one line"), "{e}");
    }
    // On a line at an angle, too.
    let e = refused(&mut s, "toposolid", json!({"points": [[0, 0, 0], [1000, 1000, 50], [2000, 2000, 100]], "outline": "concave"}));
    assert!(e.contains("A toposolid by points needs at least three points that are not in one line"), "{e}");
}

/// One element's reply from `elements`.
fn element(s: &mut Session, id: u64) -> Value {
    let all = run(s, "elements", json!({"category": "toposolid"}));
    all["elements"].as_array().and_then(|a| a.iter().find(|e| e["id"] == id).cloned()).unwrap_or(Value::Null)
}

/// A height's contour lines as `contours` gives them: its height, its subcategory and its lines.
type Level = (f64, String, Vec<(P2, P2)>);

/// `contours`' levels of `id`.
fn contour_levels(s: &mut Session, id: u64) -> Vec<Level> {
    let c = run(s, "contours", json!({"id": id}));
    let pt = |v: &Value| P2(num(&v[0]), num(&v[1]));
    c["levels"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|l| {
                    let lines = l["lines"].as_array().map(|ls| ls.iter().map(|x| (pt(&x[0]), pt(&x[1]))).collect()).unwrap_or_default();
                    (num(&l["z"]), l["sub"].as_str().unwrap_or("").to_string(), lines)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn row(start: f64, stop: f64, interval: f64, sub: ContourSub) -> ContourRange {
    ContourRange { start, stop, interval, single: false, sub, on: true }
}

// ---- Contour Display and contour lines (`site::contours`) ----

#[test]
fn contours_levels_follow_the_types_rows_or_the_toposolids_interval() {
    use ContourSub::{Primary as P, Secondary as S};
    // No rows: each multiple of the interval strictly between the top's lowest and highest, in Primary Contours.
    assert_eq!(levels(&[], 500.0, 0.0, 2000.0), [(500.0, P), (1000.0, P), (1500.0, P)]);
    assert_eq!(levels(&[], 0.0, 0.0, 2000.0), []);
    // Rows: each draws from its start every interval to its stop; where two draw a height, the first row's wins.
    let rows = [row(0.0, 10000.0, 1000.0, P), row(0.0, 10000.0, 250.0, S)];
    assert_eq!(
        levels(&rows, 500.0, -100.0, 2100.0),
        [(0.0, P), (250.0, S), (500.0, S), (750.0, S), (1000.0, P), (1250.0, S), (1500.0, S), (1750.0, S), (2000.0, P)]
    );
    // A row starts where it says, not at a multiple of its interval, and stops at its stop.
    assert_eq!(levels(&[row(100.0, 1000.0, 300.0, P)], 0.0, 0.0, 5000.0), [(100.0, P), (400.0, P), (700.0, P), (1000.0, P)]);
    // A single line, and a row turned off.
    let single = ContourRange { start: 1234.0, stop: 1234.0, interval: 0.0, single: true, sub: S, on: true };
    let off = ContourRange { on: false, ..row(0.0, 2000.0, 100.0, P) };
    assert_eq!(levels(&[single, off], 500.0, 0.0, 2000.0), [(1234.0, S)]);
    // However many the rows would draw, at most MAX_CONTOURS heights.
    assert_eq!(levels(&[row(0.0, 1e7, 10.0, P)], 0.0, 0.0, 1e7).len(), MAX_CONTOURS);
}

#[test]
fn contours_cut_the_top_at_each_level_in_its_subcategory() {
    let mut s = plain();
    let t = slope_east(&mut s);
    // 0.2 x: the 500 line at x = 2500, the 1000 at 5000, the 1500 at 7500, each from the south edge to the north.
    let got = contour_levels(&mut s, t);
    assert_eq!(
        got.iter().map(|(z, sub, _)| (*z, sub.as_str())).collect::<Vec<_>>(),
        [(500.0, "primary"), (1000.0, "primary"), (1500.0, "primary")]
    );
    for (z, _, lines) in &got {
        let length: f64 = lines.iter().map(|(a, b)| a.dist(*b)).sum();
        assert!((length - 10000.0).abs() < 1.0, "the {z} line runs across the plot: {length}");
        for (a, b) in lines {
            assert!((a.0 - z / 0.2).abs() < 1.0 && (b.0 - z / 0.2).abs() < 1.0, "the {z} line is where the top is {z}: {a:?} {b:?}");
        }
    }
    // A type's Contour Display: primary every metre, secondary every 250 mm between.
    run(
        &mut s,
        "type",
        json!({"category": "toposolid", "name": "Graded", "thickness": 300, "contours": [
            {"start": 0, "stop": 10000, "interval": 1000, "sub": "primary"},
            {"start": 0, "stop": 10000, "interval": 250, "sub": "secondary"},
        ]}),
    );
    let points = json!([[0, 0, 0], [0, 10000, 0], [10000, 0, 2000], [10000, 10000, 2000]]);
    let graded = id(&run(&mut s, "toposolid", json!({"type": "Graded", "boundary": plot(), "points": points})));
    let got: Vec<(f64, String)> = contour_levels(&mut s, graded).into_iter().map(|(z, sub, _)| (z, sub)).collect();
    let want: Vec<(f64, String)> = [250.0, 500.0, 750.0, 1000.0, 1250.0, 1500.0, 1750.0]
        .iter()
        .map(|z| (*z, if *z == 1000.0 { "primary" } else { "secondary" }.to_string()))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn contours_of_a_toposolid_leave_its_subdivisions_out_and_theirs_are_raised() {
    let mut s = plain();
    let t = slope_east(&mut s);
    let Some(Element::Toposolid(host)) = s.model.elements.get(t).cloned() else { panic!("no toposolid") };
    // A sub-division over the middle, 100 mm over the ground: its top is 0.2 x + 100.
    let sub = Toposolid {
        boundary: vec![P2(2000.0, 2000.0), P2(8000.0, 2000.0), P2(8000.0, 8000.0), P2(2000.0, 8000.0)],
        offset: 100.0,
        shape: Default::default(),
        name: "Lawn".into(),
        host: Some(s.model.guid(t)),
        labels: Vec::new(),
        smooth: false,
        ..host
    };
    let sub = s.model_mut().insert(Element::Toposolid(sub));
    let inside = |q: P2| q.0 > 2000.5 && q.0 < 7999.5 && q.1 > 2000.5 && q.1 < 7999.5;
    for (z, _, lines) in contour_levels(&mut s, t) {
        for (a, b) in lines {
            assert!(!inside((a + b) * 0.5), "the toposolid's {z} line runs over its sub-division: {a:?} {b:?}");
        }
    }
    // The sub-division's own: 1000 at x = 4500 and 1500 at x = 7000, across it, south to north.
    let got = contour_levels(&mut s, sub);
    assert_eq!(got.iter().map(|(z, _, _)| *z).collect::<Vec<_>>(), [1000.0, 1500.0]);
    for (z, _, lines) in &got {
        let length: f64 = lines.iter().map(|(a, b)| a.dist(*b)).sum();
        assert!((length - 6000.0).abs() < 1.0, "the sub-division's {z} line runs across it: {length}");
        assert!(lines.iter().all(|(a, b)| (a.0 - (z - 100.0) / 0.2).abs() < 1.0 && (b.0 - (z - 100.0) / 0.2).abs() < 1.0));
    }
}

/// `contours`' labels of `id`: where each is, its angle in degrees and its elevation.
fn written(s: &mut Session, id: u64) -> Vec<(P2, f64, f64)> {
    let c = run(s, "contours", json!({"id": id}));
    c["labels"]
        .as_array()
        .map(|a| a.iter().map(|l| (P2(num(&l["at"][0]), num(&l["at"][1])), num(&l["angle"]), num(&l["z"]))).collect())
        .unwrap_or_default()
}

#[test]
fn contour_labels_read_uphill_or_right_reading() {
    let mut s = plain();
    let t = slope_east(&mut s);
    // A line across the three contours, east-west through the middle: an elevation where it crosses each.
    let r = run(&mut s, "label_contours", json!({"id": t, "from": [1000, 5000], "to": [9000, 5000]}));
    assert_eq!((r["labels"].clone(), r["written"].clone()), (json!(1), json!(3)));
    let mut got = written(&mut s, t);
    got.sort_by(|a, b| a.2.total_cmp(&b.2));
    assert_eq!(got.len(), 3);
    for ((at, angle, z), x) in got.iter().zip([2500.0, 5000.0, 7500.0]) {
        assert!(at.dist(P2(x, 5000.0)) < 1.0, "the {z} label is where the line crosses it: {at:?}");
        // The ground rises east: a label's top faces east, so its baseline runs south.
        assert!((angle - -90.0).abs() < 0.01, "the {z} label reads uphill: {angle}°");
    }
    assert_eq!(got.iter().map(|g| g.2).collect::<Vec<_>>(), [500.0, 1000.0, 1500.0]);
    // Right-reading, it reads from the view's right: its baseline runs north.
    run(&mut s, "label_contours", json!({"id": t, "from": [1000, 2000], "to": [9000, 2000], "right_reading": true}));
    let right: Vec<f64> = written(&mut s, t).into_iter().filter(|(at, _, _)| (at.1 - 2000.0).abs() < 1.0).map(|w| w.1).collect();
    assert_eq!(right.len(), 3);
    assert!(right.iter().all(|a| (a - 90.0).abs() < 0.01), "{right:?}");
    // Ground rising to the south: uphill, a label is upside down to the view (180°); right-reading, it is level (0°).
    let boundary = json!([[20000, 0], [30000, 0], [30000, 10000], [20000, 10000]]);
    let points = json!([[20000, 0, 2000], [30000, 0, 2000], [20000, 10000, 0], [30000, 10000, 0]]);
    let south = id(&run(&mut s, "toposolid", json!({"boundary": boundary, "points": points, "interval": 500})));
    run(&mut s, "label_contours", json!({"id": south, "from": [25000, 1000], "to": [25000, 9000]}));
    run(&mut s, "label_contours", json!({"id": south, "from": [22000, 1000], "to": [22000, 9000], "right_reading": true}));
    let got = written(&mut s, south);
    let at = |x: f64| got.iter().filter(|(at, _, _)| (at.0 - x).abs() < 1.0).map(|w| w.1).collect::<Vec<f64>>();
    assert_eq!(at(25000.0).len(), 3);
    assert!(at(25000.0).iter().all(|a| (a - 180.0).abs() < 0.01), "uphill to the south: {:?}", at(25000.0));
    assert!(at(22000.0).iter().all(|a| a.abs() < 0.01), "right-reading: {:?}", at(22000.0));
}

#[test]
fn a_label_line_through_the_joints_of_a_contour_writes_each_elevation_once() {
    let mut s = plain();
    let t = bumpy(&mut s);
    run(&mut s, "modify", json!({"id": t, "interval": 100}));
    // Up the grid line through the bump: each contour crosses it where two of the top's pieces meet, which gave an elevation
    // for each piece's segment.
    run(&mut s, "label_contours", json!({"id": t, "from": [5000, 500], "to": [5000, 9500]}));
    let got = written(&mut s, t);
    assert!(!got.is_empty());
    for (k, a) in got.iter().enumerate() {
        let twin = got.iter().skip(k + 1).find(|b| b.2 == a.2 && b.0.dist(a.0) < 1.0);
        assert!(twin.is_none(), "{} is written twice at {:?}", a.2, a.0);
    }
}

#[test]
fn label_contours_adds_removes_and_refuses() {
    let mut s = plain();
    let t = slope_east(&mut s);
    run(&mut s, "label_contours", json!({"id": t, "from": [1000, 5000], "to": [9000, 5000]}));
    // A label line is a part of its toposolid: an id and a GUID of its own.
    let Some(Element::Toposolid(x)) = s.model.elements.get(t) else { panic!("no toposolid") };
    assert!(x.labels.len() == 1 && x.labels[0].id != 0 && !x.labels[0].guid.is_nil(), "{:?}", x.labels);
    assert_eq!(run(&mut s, "label_contours", json!({"id": t, "remove": 0}))["labels"], 0);
    run(&mut s, "label_contours", json!({"id": t, "from": [1000, 5000], "to": [9000, 5000]}));
    run(&mut s, "label_contours", json!({"id": t, "from": [1000, 3000], "to": [9000, 3000]}));
    assert_eq!(run(&mut s, "label_contours", json!({"id": t, "remove": 1}))["labels"], 1);
    assert_eq!(run(&mut s, "label_contours", json!({"id": t, "clear": true}))["labels"], 0);
    // Refused, the project as it was: what isn't a toposolid, a line with no length, a label it hasn't, both at once.
    let level = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).map(|(id, _)| *id).unwrap_or_default();
    assert!(refused(&mut s, "label_contours", json!({"id": level, "from": [0, 0], "to": [1, 1]})).contains("toposolid"));
    assert!(refused(&mut s, "label_contours", json!({"id": t, "from": [1000, 1000], "to": [1000, 1000]})).contains("from"));
    assert!(refused(&mut s, "label_contours", json!({"id": t, "remove": 5})).contains("remove"));
    assert!(refused(&mut s, "label_contours", json!({"id": t, "from": [0, 0], "to": [1000, 0], "clear": true})).contains("clear"));
    assert!(refused(&mut s, "label_contours", json!({"id": t})).contains("from"));
}

// ---- Simplify Toposolid (`site::simplify`) ----

/// A toposolid over the plot with 81 points on a tilted plane, a metre apart, the middle one raised 800 mm.
fn bumpy(s: &mut Session) -> u64 {
    let mut points = Vec::new();
    for i in 1..=9 {
        for j in 1..=9 {
            let (x, y) = (i as f64 * 1000.0, j as f64 * 1000.0);
            let bump = if i == 5 && j == 5 { 800.0 } else { 0.0 };
            points.push(json!([x, y, 0.1 * x + 0.05 * y + bump]));
        }
    }
    id(&run(s, "toposolid", json!({"boundary": plot(), "points": points})))
}

fn shape_points(s: &Session, id: u64) -> Vec<(P2, f64)> {
    match s.model.elements.get(id) {
        Some(Element::Toposolid(t)) => t.shape.points.iter().map(|p| (p.at, p.z)).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn simplify_keeps_the_points_that_shape_the_top() {
    let mut s = plain();
    let t = bumpy(&mut s);
    let before = shape_points(&s, t);
    let r = run(&mut s, "simplify_toposolid", json!({"id": t, "keep": 50}));
    assert_eq!((r["points"].clone(), r["kept"].clone()), (json!(81), json!(41)), "{r}");
    let after = shape_points(&s, t);
    assert_eq!(after.len(), 41);
    // Only points it had, at their heights, and the bump among them: the points on the plane shape it least.
    assert!(after.iter().all(|p| before.contains(p)), "a point it didn't have");
    assert!(after.iter().any(|(at, _)| at.dist(P2(5000.0, 5000.0)) < 1e-6), "the bump was let go");
    // All of them kept: nothing changes.
    let r = run(&mut s, "simplify_toposolid", json!({"id": t, "keep": 100}));
    assert_eq!((r["points"].clone(), r["kept"].clone()), (json!(41), json!(41)));
    assert_eq!(shape_points(&s, t), after);
}

#[test]
fn simplify_keeps_split_lines_and_refuses_what_it_cannot_do() {
    let mut s = plain();
    let t = bumpy(&mut s);
    // A fold from one point to another: both its ends stay, however few are kept, and the line with them.
    run(&mut s, "add_split_line", json!({"id": t, "a": [1000, 1000], "b": [9000, 9000]}));
    run(&mut s, "simplify_toposolid", json!({"id": t, "keep": 1}));
    let kept = shape_points(&s, t);
    for end in [P2(1000.0, 1000.0), P2(9000.0, 9000.0)] {
        assert!(kept.iter().any(|(at, _)| at.dist(end) < 1e-6), "the split line's end {end:?} was let go");
    }
    let Some(Element::Toposolid(x)) = s.model.elements.get(t) else { panic!("no toposolid") };
    assert_eq!(x.shape.lines.len(), 1);
    // A share out of range, one that is no number, and what isn't a toposolid are refused.
    for keep in [json!(0), json!(101), json!("half")] {
        assert!(refused(&mut s, "simplify_toposolid", json!({"id": t, "keep": keep})).contains("keep"));
    }
    let level = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).map(|(id, _)| *id).unwrap_or_default();
    assert!(refused(&mut s, "simplify_toposolid", json!({"id": level, "keep": 50})).contains("toposolid"));
    // A flat one has nothing to let go.
    let flat = id(&run(&mut s, "toposolid", json!({"boundary": square(20000.0, 30000.0)})));
    let r = run(&mut s, "simplify_toposolid", json!({"id": flat, "keep": 50}));
    assert_eq!((r["points"].clone(), r["kept"].clone()), (json!(0), json!(0)));
}

// ---- Create from Import (`site::import`) ----

#[test]
fn points_files_are_read_in_any_order_and_unit() {
    let text = "X,Y,Z\n0,0,1.5\n10;0;2\n# a note\n10\t10\t3\n0 10 4\n";
    assert_eq!(
        parse_points(text, Order::Xyz, 1000.0),
        Ok(vec![[0.0, 0.0, 1500.0], [10000.0, 0.0, 2000.0], [10000.0, 10000.0, 3000.0], [0.0, 10000.0, 4000.0]])
    );
    assert_eq!(parse_points("1,2,3\n", Order::Yxz, 1.0), Ok(vec![[2.0, 1.0, 3.0]]));
    // A surveyor's file: point number, northing, easting, elevation, description.
    assert_eq!(parse_points("7,100,200,5.5,TREE\n", Order::Pnezd, 1000.0), Ok(vec![[200000.0, 100000.0, 5500.0]]));
    assert_eq!(parse_points("7,200,100,5.5,TREE\n", Order::Penzd, 1000.0), Ok(vec![[200000.0, 100000.0, 5500.0]]));
    // No point at all, and a point no model can hold, are refused, saying where.
    assert!(parse_points("", Order::Xyz, 1.0).is_err_and(|e| e.contains("no points")));
    assert!(parse_points("X,Y,Z\n", Order::Xyz, 1.0).is_err_and(|e| e.contains("no points")));
    assert!(parse_points("0,0,0\n1,2,inf\n", Order::Xyz, 1.0).is_err_and(|e| e.contains("line 2")));
    assert!(parse_points("1,2,1e20\n", Order::Xyz, 1000.0).is_err_and(|e| e.contains("line 1")));
}

/// A points file of a 10 m grid, a point every 2.5 m, on the plane 100 m + 0.1 x, in metres.
fn grid_text() -> String {
    let mut text = String::from("x,y,z\n");
    for i in 0..=4 {
        for j in 0..=4 {
            let (x, y) = (i as f64 * 2.5, j as f64 * 2.5);
            text += &format!("{x},{y},{}\n", 100.0 + 0.1 * x);
        }
    }
    text
}

#[test]
fn a_toposolid_comes_from_a_points_file() {
    let mut s = plain();
    // Origin to Origin: the file's coordinates are the project's.
    let r = run(&mut s, "toposolid_import", json!({"text": grid_text(), "position": "origin"}));
    assert_eq!(r["area_m2"], 100.0, "{r}");
    assert_eq!(r["top"], json!([100000.0, 101000.0]));
    assert!(r["points"].as_u64().is_some_and(|n| n >= 25), "{r}");
    assert!(r["notes"].is_array(), "{r}");
    let t = id(&r);
    assert_eq!(element(&mut s, t)["top"], json!([100000.0, 101000.0]));
    // On another level the ground is where the survey says, not raised with it.
    let r = run(&mut s, "toposolid_import", json!({"text": grid_text(), "level": "Level 2", "units": "m", "position": "origin"}));
    assert_eq!(r["top"], json!([100000.0, 101000.0]));
    // Clipped to a boundary: 6 m by 6 m, from 100.2 m to 100.8 m.
    let r = run(&mut s, "toposolid_import", json!({"text": grid_text(), "boundary": square(2000.0, 8000.0), "position": "origin"}));
    assert_eq!((r["area_m2"].clone(), r["top"].clone()), (json!(36.0), json!([100200.0, 100800.0])));
    // The same from the file on disk.
    let path = crate::cad_tests::file("site-import", "grid.csv", &grid_text());
    let r = run(&mut s, "toposolid_import", json!({"file": path, "position": "origin"}));
    assert_eq!((r["area_m2"].clone(), r["top"].clone()), (json!(100.0), json!([100000.0, 101000.0])));
}

/// A file that says it is empty and never ends (a device, a pipe, a file of /proc) is read only as far as a points file
/// may be, never until the memory runs out.
#[cfg(unix)]
#[test]
fn a_points_file_is_read_no_further_than_its_cap() {
    let mut s = plain();
    let e = refused(&mut s, "toposolid_import", json!({"file": "/dev/zero"}));
    assert!(e.contains("more than the"), "{e}");
}

/// A survey far off, as a site's points come: a 20 m square, a point every 5 m, at 1 km east and 2 km north, from
/// 112.34 m to 112.59 m (a rise of 0.01 m each 5 m east, a fall of 0.0025 m each 5 m north), in metres.
fn far_text() -> String {
    let mut text = String::new();
    for j in 0..=4 {
        for i in 0..=4 {
            let (x, y) = (1000.0 + 5.0 * i as f64, 2000.0 + 5.0 * j as f64);
            text += &format!("{x:.3} {y:.3} {:.3}\n", 112.36 + 0.05 * i as f64 - 0.005 * j as f64);
        }
    }
    text
}

/// The plan box of toposolid `id`'s boundary: its least and greatest corner.
fn plan_box(s: &mut Session, id: u64) -> [[f64; 2]; 2] {
    let b = element(s, id)["boundary"].clone();
    let xy: Vec<[f64; 2]> = b.as_array().into_iter().flatten().map(|p| [num(&p[0]), num(&p[1])]).collect();
    let lo = xy.iter().fold([f64::INFINITY; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
    let hi = xy.iter().fold([f64::NEG_INFINITY; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
    [lo, hi]
}

#[test]
fn a_survey_far_off_comes_in_centred_on_the_origin_its_foot_on_the_level() {
    let mut s = plain();
    // Center to Center, the default: its middle on the origin, its lowest point on Level 1, its shape kept.
    let r = run(&mut s, "toposolid_import", json!({"text": far_text()}));
    assert_eq!(r["top"], json!([0.0, 220.0]), "{r}");
    assert_eq!(r["moved"], json!([-1010000.0, -2010000.0, -112340.0]), "{r}");
    assert_eq!(plan_box(&mut s, id(&r)), [[-10000.0, -10000.0], [10000.0, 10000.0]]);
    // On Level 2 (3 m), on that level; with `at`, its middle there.
    let r = run(&mut s, "toposolid_import", json!({"text": far_text(), "level": "Level 2", "at": [5000, -2000]}));
    assert_eq!(r["top"], json!([3000.0, 3220.0]), "{r}");
    assert_eq!(plan_box(&mut s, id(&r)), [[-5000.0, -12000.0], [15000.0, 8000.0]]);
    // Origin to Origin keeps the file's coordinates, far off and high up.
    let r = run(&mut s, "toposolid_import", json!({"text": far_text(), "position": "origin"}));
    assert_eq!(r["top"], json!([112340.0, 112560.0]), "{r}");
    assert!(r.get("moved").is_none_or(Value::is_null), "{r}");
}

#[test]
fn a_survey_by_shared_coordinates_lands_where_the_site_puts_it_whatever_its_level() {
    let mut s = plain();
    // The site: the project's origin at 1 km east, 2 km north and 100 m up.
    run(&mut s, "georeference", json!({"eastings": 1_000_000.0, "northings": 2_000_000.0, "height": 100_000.0}));
    let r = run(&mut s, "toposolid_import", json!({"text": far_text(), "position": "shared"}));
    assert_eq!(r["top"], json!([12340.0, 12560.0]), "{r}");
    assert_eq!(plan_box(&mut s, id(&r)), [[0.0, 0.0], [20000.0, 20000.0]]);
    // Hosted on Level 2 the ground is where the site says, the level's height taken off its points.
    let r = run(&mut s, "toposolid_import", json!({"text": far_text(), "position": "shared", "level": "Level 2"}));
    assert_eq!(r["top"], json!([12340.0, 12560.0]), "{r}");
    assert_eq!(plan_box(&mut s, id(&r)), [[0.0, 0.0], [20000.0, 20000.0]]);
}

#[test]
fn a_survey_acquires_the_sites_coordinates_so_it_lands_on_the_origin() {
    let mut s = plain();
    // No site yet: Acquire sets one from the survey, its middle and foot rounded to the metre, so it lands on the origin.
    let r = run(&mut s, "toposolid_import", json!({"text": far_text(), "position": "shared", "acquire": true}));
    assert_eq!(r["top"], json!([340.0, 560.0]), "{r}");
    assert_eq!(plan_box(&mut s, id(&r)), [[-10000.0, -10000.0], [10000.0, 10000.0]]);
    assert_eq!((r["acquired"]["east"].clone(), r["acquired"]["north"].clone()), (json!(1010000.0), json!(2010000.0)), "{r}");
    // A second survey of the same site comes in by the coordinates the first set.
    let r = run(&mut s, "toposolid_import", json!({"text": far_text(), "position": "shared", "level": "Level 2"}));
    assert_eq!(r["top"], json!([340.0, 560.0]), "{r}");
    // Undone, the site is as it was.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.site().eastings, 0.0);
}

#[test]
fn a_survey_is_placed_only_one_way() {
    let mut s = plain();
    assert!(refused(&mut s, "toposolid_import", json!({"text": far_text(), "position": "middle"})).contains("position"));
    assert!(refused(&mut s, "toposolid_import", json!({"text": far_text(), "acquire": true})).contains("shared"));
    let cad = id(&run(
        &mut s,
        "import_cad",
        json!({"path": crate::cad_tests::file("site-place", "survey.dxf", &crate::cad_tests::survey(true))}),
    ));
    // A drawing's points are where the drawing is placed.
    assert!(refused(&mut s, "toposolid_import", json!({"import": cad, "position": "center"})).contains("placed"));
}

#[test]
fn a_toposolid_comes_from_a_drawings_contours() {
    let mut s = plain();
    let cad =
        id(&run(&mut s, "import_cad", json!({"path": crate::cad_tests::file("site-cad", "survey.dxf", &crate::cad_tests::survey(true))})));
    // Its three contours (2881, 2882 and 2885 m) and its 3D polyline (2883 to 2883.5 m): 10 m by 6 m of ground.
    let r = run(&mut s, "toposolid_import", json!({"import": cad}));
    assert_eq!(r["area_m2"], 60.0, "{r}");
    assert_eq!(r["top"], json!([2881000.0, 2885000.0]));
    // Of the contours' layer only: 10 m by 4 m.
    let r = run(&mut s, "toposolid_import", json!({"import": cad, "layers": ["TOPO"]}));
    assert_eq!((r["area_m2"].clone(), r["top"].clone()), (json!(40.0), json!([2881000.0, 2885000.0])));
}

#[test]
fn toposolid_import_refuses_what_it_cannot_read() {
    let mut s = plain();
    assert!(refused(&mut s, "toposolid_import", json!({})).contains("file"));
    let cad = id(&run(
        &mut s,
        "import_cad",
        json!({"path": crate::cad_tests::file("site-refuse", "survey.dxf", &crate::cad_tests::survey(true))}),
    ));
    assert!(refused(&mut s, "toposolid_import", json!({"text": grid_text(), "import": cad})).contains("import"));
    assert!(refused(&mut s, "toposolid_import", json!({"text": grid_text(), "order": "zyx"})).contains("order"));
    assert!(refused(&mut s, "toposolid_import", json!({"text": grid_text(), "units": "furlong"})).contains("units"));
    assert!(refused(&mut s, "toposolid_import", json!({"text": "x,y,z\n"})).contains("no points"));
    let level = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).map(|(id, _)| *id).unwrap_or_default();
    assert!(refused(&mut s, "toposolid_import", json!({"import": level})).contains("cadimport"));
    // A flat drawing has no elevations to make ground of.
    let flat =
        id(&run(&mut s, "import_cad", json!({"path": crate::cad_tests::file("site-flat", "flat.dxf", &crate::cad_tests::survey(false))})));
    assert!(refused(&mut s, "toposolid_import", json!({"import": flat})).contains("elevation"));
}

// ---- Sub-Divide and Edit Boundary (`site::subdivide`) ----

/// A flat toposolid a metre thick over the plot: 100 m³.
fn deep(s: &mut Session) -> u64 {
    run(s, "type", json!({"category": "toposolid", "name": "Deep", "thickness": 1000}));
    id(&run(s, "toposolid", json!({"type": "Deep", "boundary": plot()})))
}

fn volume(s: &mut Session, id: u64) -> f64 {
    num(&element(s, id)["volume_m3"])
}

#[test]
fn a_subdivision_lies_on_its_toposolid_and_cuts_it() {
    let mut s = plain();
    let host = deep(&mut s);
    assert_eq!(volume(&mut s, host), 100.0);
    // 6 m by 6 m, level with the ground: 300 mm of its type's in the toposolid's place.
    let r = run(&mut s, "subdivide", json!({"id": host, "boundary": square(2000.0, 8000.0), "type": "Generic - 300mm"}));
    assert_eq!(
        (r["area_m2"].clone(), r["volume_m3"].clone(), r["excavation_m3"].clone(), r["top"].clone()),
        (json!(36.0), json!(10.8), json!(0.0), json!([0.0, 0.0])),
        "{r}"
    );
    let sub = id(&r);
    assert_eq!(volume(&mut s, host), 89.2);
    assert_eq!(element(&mut s, sub)["host"], json!(host));
    // Dug 200 mm in: its top 200 under the ground, the toposolid cut 500 deep under it, 7.2 m³ dug out.
    run(&mut s, "modify", json!({"id": sub, "offset": -200}));
    let e = element(&mut s, sub);
    assert_eq!((e["volume_m3"].clone(), e["excavation_m3"].clone(), e["top"].clone()), (json!(10.8), json!(7.2), json!([-200.0, -200.0])));
    assert_eq!(volume(&mut s, host), 82.0);
    // Raised 150 mm: it stands on the ground with its 300 mm under it.
    run(&mut s, "modify", json!({"id": sub, "offset": 150}));
    let e = element(&mut s, sub);
    assert_eq!((e["volume_m3"].clone(), e["excavation_m3"].clone(), e["top"].clone()), (json!(16.2), json!(0.0), json!([150.0, 150.0])));
    assert_eq!(volume(&mut s, host), 89.2);
    // Of a type of its own, sketched; named in order.
    run(&mut s, "type", json!({"category": "toposolid", "name": "Paved", "thickness": 100}));
    let sketch = json!([{"points": [[500, 500], [1500, 500], [1500, 1500], [500, 1500]], "closed": true}]);
    let r = run(&mut s, "subdivide", json!({"id": host, "sketch": sketch, "type": "Paved"}));
    assert_eq!((r["area_m2"].clone(), r["volume_m3"].clone()), (json!(1.0), json!(0.1)), "{r}");
    assert_ne!(r["name"], element(&mut s, sub)["name"]);
    // With no type given, its toposolid's, as Revit's Sub-Divide starts with.
    let sketch = json!([{"points": [[500, 8500], [1500, 8500], [1500, 9500], [500, 9500]], "closed": true}]);
    let r = run(&mut s, "subdivide", json!({"id": host, "sketch": sketch}));
    assert_eq!(element(&mut s, id(&r))["type"], json!("Deep"));
}

#[test]
fn a_subdivision_refuses_to_lie_outside_its_toposolid_or_over_another() {
    let mut s = plain();
    let host = deep(&mut s);
    let sub = id(&run(&mut s, "subdivide", json!({"id": host, "boundary": square(2000.0, 8000.0)})));
    assert!(refused(&mut s, "subdivide", json!({"id": host, "boundary": square(8000.0, 12000.0)})).contains("past"));
    assert!(refused(&mut s, "subdivide", json!({"id": host, "boundary": square(7000.0, 9000.0)})).contains("overlaps"));
    assert!(refused(&mut s, "subdivide", json!({"id": sub, "boundary": square(3000.0, 4000.0)})).contains("sub-division"));
    assert!(refused(&mut s, "subdivide", json!({"id": host, "boundary": square(500.0, 1500.0), "type": "Nothing"})).contains("Nothing"));
    let level = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).map(|(id, _)| *id).unwrap_or_default();
    assert!(refused(&mut s, "subdivide", json!({"id": level, "boundary": square(500.0, 1500.0)})).contains("toposolid"));
    // Its top is its toposolid's: it takes no point of its own.
    assert!(refused(&mut s, "add_point", json!({"id": sub, "at": [5000, 5000], "z": 100})).contains("sub-division"));
}

#[test]
fn a_subdivision_goes_with_its_toposolid() {
    let mut s = plain();
    let host = deep(&mut s);
    let sub = id(&run(&mut s, "subdivide", json!({"id": host, "boundary": square(2000.0, 8000.0)})));
    run(&mut s, "move", json!({"ids": [host], "by": [1000, 0]}));
    let Some(Element::Toposolid(x)) = s.model.elements.get(sub) else { panic!("no sub-division") };
    assert_eq!(x.boundary.first().copied(), Some(P2(3000.0, 2000.0)));
    run(&mut s, "delete", json!({"ids": [host]}));
    assert!(s.model.elements.get(sub).is_none(), "the sub-division went with its toposolid");
}

/// The shape point of toposolid `id` at `q`, its height.
fn height_at(s: &Session, id: u64, q: P2) -> Option<f64> {
    shape_points(s, id).into_iter().find(|(at, _)| at.dist(q) < 1e-6).map(|(_, z)| z)
}

#[test]
fn edit_boundary_keeps_the_top_inside_the_new_outline() {
    let mut s = plain();
    let t = slope_east(&mut s);
    run(&mut s, "add_point", json!({"id": t, "at": [5000, 5000], "z": 1000}));
    run(&mut s, "add_point", json!({"id": t, "at": [1000, 1000], "z": 200}));
    let sketch = json!([{"points": [[2000, 2000], [8000, 2000], [8000, 8000], [2000, 8000]], "closed": true}]);
    run(&mut s, "edit_boundary", json!({"id": t, "sketch": sketch}));
    let e = element(&mut s, t);
    assert_eq!((e["area_m2"].clone(), e["top"].clone()), (json!(36.0), json!([400.0, 1600.0])), "{e}");
    // The point inside stays; the one outside goes; each new corner is at the height the top had there.
    assert_eq!(height_at(&s, t, P2(5000.0, 5000.0)), Some(1000.0));
    assert_eq!(height_at(&s, t, P2(1000.0, 1000.0)), None);
    for (q, z) in [((2000.0, 2000.0), 400.0), ((8000.0, 2000.0), 1600.0), ((8000.0, 8000.0), 1600.0), ((2000.0, 8000.0), 400.0)] {
        let got = height_at(&s, t, P2(q.0, q.1)).unwrap_or(f64::NAN);
        assert!((got - z).abs() < 0.01, "the corner at {q:?} is at {got}, not {z}");
    }
    // Grown past the old outline: a new corner takes the height of the old outline's nearest point.
    let wide = json!([{"points": [[-2000, 2000], [8000, 2000], [8000, 8000], [-2000, 8000]], "closed": true}]);
    run(&mut s, "edit_boundary", json!({"id": t, "sketch": wide}));
    let got = height_at(&s, t, P2(-2000.0, 2000.0)).unwrap_or(f64::NAN);
    assert!((got - 400.0).abs() < 0.01, "the corner past the old outline is at {got}, not 400");
}

#[test]
fn edit_boundary_keeps_subdivisions_inside() {
    let mut s = plain();
    let host = deep(&mut s);
    let sub = id(&run(&mut s, "subdivide", json!({"id": host, "boundary": square(3000.0, 7000.0)})));
    // The toposolid can't shrink off its sub-division.
    let small = json!([{"points": [[4000, 4000], [10000, 4000], [10000, 10000], [4000, 10000]], "closed": true}]);
    assert!(refused(&mut s, "edit_boundary", json!({"id": host, "sketch": small})).contains("past"));
    // The sub-division's own outline is drawn again within it.
    let moved = json!([{"points": [[1000, 1000], [4000, 1000], [4000, 4000], [1000, 4000]], "closed": true}]);
    run(&mut s, "edit_boundary", json!({"id": sub, "sketch": moved}));
    assert_eq!(element(&mut s, sub)["area_m2"], 9.0);
    // A hole is refused: a toposolid is one ring.
    let holed = json!([
        {"points": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]], "closed": true},
        {"points": [[8000, 8000], [9000, 8000], [9000, 9000]], "closed": true},
    ]);
    assert!(refused(&mut s, "edit_boundary", json!({"id": host, "sketch": holed})).contains("one ring"));
}

// ---- Toposolid Smooth Shading ----

/// A toposolid over the plot with a hump in its middle, so its top folds: on `level`, its corners at 0 and its middle at
/// 2.5 m, contours every 500 mm.
fn hump(s: &mut Session, level: &str) -> u64 {
    let points = json!([[0, 0, 0], [0, 10000, 0], [10000, 0, 0], [10000, 10000, 0], [5000, 5000, 2500]]);
    id(&run(s, "toposolid", json!({"boundary": plot(), "points": points, "interval": 500, "level": level})))
}

/// The ground mesh of toposolid `id` among `m`'s solids: whether its top shades round (smooth) and whether it is one face of
/// flat facets.
fn ground(m: &crate::model::Model, id: u64) -> Vec<(bool, bool)> {
    crate::view3d::solids(m)
        .into_iter()
        .filter_map(|solid| match solid {
            crate::view3d::Solid::Mesh { owner, round, flat_top, .. } if owner == id => Some((round, flat_top)),
            _ => None,
        })
        .collect()
}

/// The subcategories of toposolid `id`'s lines in a 3D view, by how many of each.
fn strokes(m: &crate::model::Model, id: u64) -> std::collections::BTreeMap<&'static str, usize> {
    let mut out = std::collections::BTreeMap::new();
    for st in crate::view3d::strokes_of(m).into_iter().filter(|st| st.owner == id) {
        *out.entry(st.sub.unwrap_or("")).or_insert(0) += 1;
    }
    out
}

#[test]
fn smooth_shading_is_each_toposolids_own() {
    let mut s = plain();
    let (ramp, smooth) = (hump(&mut s, "Level 1"), hump(&mut s, "Level 2"));
    run(&mut s, "modify", json!({"id": smooth, "smooth": true}));
    assert_eq!(element(&mut s, smooth)["smooth"], true);
    assert!(element(&mut s, ramp).get("smooth").is_none_or(|v| v == false));
    // In 3D: one mesh each, the smooth one's top round, the other's flat facets as one face, so no edge runs between them.
    assert_eq!(ground(&s.model, smooth), vec![(true, false)]);
    assert_eq!(ground(&s.model, ramp), vec![(false, true)]);
    // Its folds are Folding Lines, the ramp's only: the smooth one has none, in a plan or in 3D.
    let (r, m) = (strokes(&s.model, ramp), strokes(&s.model, smooth));
    assert!(r.get("toposolidfolding").is_some_and(|n| *n >= 4), "{r:?}");
    assert!(!m.contains_key("toposolidfolding"), "{m:?}");
    assert!(m.get("toposolidprimary").is_some_and(|n| *n > 0), "its contours still: {m:?}");
    let Some(Element::Toposolid(t)) = s.model.elements.get(smooth) else { panic!("no toposolid") };
    assert!(crate::site::topo::folds(&s.model, t).is_empty());
    run(&mut s, "modify", json!({"id": smooth, "smooth": false}));
    assert_eq!(ground(&s.model, smooth), vec![(false, true)]);
}

#[test]
fn a_linked_toposolid_keeps_its_smooth_shading() {
    let dir = std::env::temp_dir().join(format!("bimcraft-site-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Site.bimc").to_string_lossy().into_owned();
    let mut site = plain();
    let (ramp, smooth) = (hump(&mut site, "Level 1"), hump(&mut site, "Level 2"));
    run(&mut site, "modify", json!({"id": smooth, "smooth": true}));
    let _ = ramp;
    run(&mut site, "save", json!({"path": path}));
    let mut s = plain();
    run(&mut s, "link", json!({"path": path}));
    let seen = s.seen();
    let grounds: Vec<(u64, bool)> = seen
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Toposolid(t) => Some((*id, t.smooth)),
            _ => None,
        })
        .collect();
    assert_eq!(grounds.iter().filter(|(_, on)| *on).count(), 1, "{grounds:?}");
    for (id, on) in grounds {
        assert_eq!(ground(&seen, id), vec![(on, !on)], "the link's toposolid {id} shades as its file says");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_toposolids_lines_in_3d_are_its_subcategories_as_visibility_graphics_says() {
    use crate::graphics::Look;
    let mut s = plain();
    let t = hump(&mut s, "Level 2");
    let ink = crate::render::Rgb(0, 0, 0);
    let shows = |s: &Session, sub: &'static str| Look::of_3d(&s.model).line_edge(t, Some(sub), ink).is_some();
    // Contours show, Folding Lines are off unless a view shows them, as in a plan.
    assert!(shows(&s, "toposolidprimary") && shows(&s, "toposolidsecondary"));
    assert!(!shows(&s, "toposolidfolding"));
    run(&mut s, "graphics", json!({"view": "{3D}", "show": ["toposolidfolding"], "hide": ["toposolidprimary"]}));
    assert!(shows(&s, "toposolidfolding") && !shows(&s, "toposolidprimary") && shows(&s, "toposolidsecondary"));
    // Each contour lies on the top at its height, a little over it to be seen.
    let Some(Element::Toposolid(top)) = s.model.elements.get(t) else { panic!("no toposolid") };
    let (lo, hi) = s.model.toposolid_range(top);
    let zs: Vec<f64> = crate::view3d::strokes_of(&s.model)
        .into_iter()
        .filter(|st| st.owner == t && st.sub == Some("toposolidprimary"))
        .flat_map(|st| st.ends.map(|p| p[2]))
        .collect();
    assert!(!zs.is_empty() && zs.iter().all(|z| *z > lo && *z <= hi + 5.0 && (z - 5.0) % 500.0 == 0.0), "{zs:?} on {lo}..{hi}");
    // A fold's ends are on the top: the hump's peak, at 2.5 m (a toposolid's points are at the project's heights), is one.
    let peak = crate::view3d::strokes_of(&s.model)
        .into_iter()
        .filter(|st| st.owner == t && st.sub == Some("toposolidfolding"))
        .flat_map(|st| st.ends)
        .map(|p| p[2])
        .fold(f64::NEG_INFINITY, f64::max);
    assert_eq!(peak, 2500.0 + 5.0);
}

// ---- A toposolid type's layers, and its variable layer (`Model::toposolid_under`) ----

/// A toposolid type of three layers, 600 mm in all, its middle one variable when asked.
fn layered(s: &mut Session, variable: bool) {
    let mut layers = json!([
        {"function": "finish", "material": "", "thickness": 100},
        {"function": "structure", "material": "", "thickness": 400},
        {"function": "substrate", "material": "", "thickness": 100},
    ]);
    layers[1]["variable"] = json!(variable);
    run(s, "type", json!({"category": "toposolid", "name": "Layered", "layers": layers}));
}

/// The lowest and the highest the element `id` reaches in 3D.
fn heights(s: &Session, id: u64) -> (f64, f64) {
    let among = std::collections::BTreeSet::from([id as crate::model::Id]);
    let b = crate::view3d::bounds_among(&s.model, &among);
    b.get(&(id as crate::model::Id)).map_or((f64::NAN, f64::NAN), |[lo, hi]| (lo[2], hi[2]))
}

/// A solid's plumb sides by colour: from how far under its top each colour reaches, and to how far.
type Sides = std::collections::BTreeMap<[u8; 3], (f64, f64)>;

/// What a toposolid of 10 mm of grass over 290 mm of gravel shows: its plumb sides by colour, each as how far under the
/// top (`0.2 x`) it reaches from and to, and the colours of the faces that look up from the top itself.
fn bands(s: &Session, id: u64) -> (Sides, std::collections::BTreeSet<[u8; 3]>) {
    let (mut sides, mut tops) = (std::collections::BTreeMap::new(), std::collections::BTreeSet::new());
    for (p, colour) in crate::view3d::coloured(&s.model, id as crate::model::Id) {
        let (u, v) = ([p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]], [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let size = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let under = |q: [f64; 3]| 0.2 * q[0] - q[2];
        if size > 1e-6 && n[2].abs() / size < 1e-6 {
            let band: &mut (f64, f64) = sides.entry([colour.0, colour.1, colour.2]).or_insert((f64::INFINITY, f64::NEG_INFINITY));
            for q in p {
                *band = (band.0.min(under(q)), band.1.max(under(q)));
            }
        } else if n[2] > 0.0 && p.iter().all(|q| under(*q).abs() < 1e-6) {
            tops.insert([colour.0, colour.1, colour.2]);
        }
    }
    (sides, tops)
}

#[test]
fn a_toposolids_sides_show_its_layers_and_only_its_top_is_its_finish() {
    let mut s = Session::new();
    let lawn = slope_east(&mut s);
    let mut layers = json!([
        {"function": "finish", "material": "Grass", "thickness": 10},
        {"function": "structure", "material": "Gravel", "thickness": 290},
    ]);
    run(&mut s, "type", json!({"category": "toposolid", "name": "Lawn", "layers": layers}));
    run(&mut s, "modify", json!({"id": lawn, "type": "Lawn"}));
    let (grass, gravel) = ([71, 85, 45], [106, 98, 70]);
    // The grass is the top and the 10 mm of the sides under it; the rest of the sides is gravel, down to the bottom.
    let (sides, tops) = bands(&s, lawn);
    let near = |band: Option<&(f64, f64)>, from: f64, to: f64| band.is_some_and(|b| (b.0 - from).abs() < 1e-6 && (b.1 - to).abs() < 1e-6);
    assert!(near(sides.get(&grass), 0.0, 10.0), "{sides:?}");
    assert!(near(sides.get(&gravel), 10.0, 300.0), "{sides:?}");
    assert_eq!((sides.len(), tops), (2, std::collections::BTreeSet::from([grass])));
    assert_eq!((volume(&mut s, lawn), heights(&s, lawn)), (30.0, (-300.0, 2000.0)), "the ground is what it was");
    // The gravel variable: the grass lies on the top still, and the gravel fills down to the level bottom, 300 under the
    // lowest point of the top, so 2300 under its highest.
    layers[1]["variable"] = json!(true);
    run(&mut s, "type", json!({"category": "toposolid", "name": "Lawn", "layers": layers}));
    let (sides, tops) = bands(&s, lawn);
    assert!(near(sides.get(&grass), 0.0, 10.0), "{sides:?}");
    assert!(near(sides.get(&gravel), 10.0, 2300.0), "{sides:?}");
    assert_eq!((sides.len(), tops), (2, std::collections::BTreeSet::from([grass])));
    assert_eq!(heights(&s, lawn), (-300.0, 2000.0));
    // A type of no layers is one solid in its own colour, as before.
    run(&mut s, "type", json!({"category": "toposolid", "name": "Plain", "thickness": 300}));
    run(&mut s, "modify", json!({"id": lawn, "type": "Plain"}));
    assert_eq!(ground(&s.model, lawn).len(), 1);
    run(&mut s, "modify", json!({"id": lawn, "type": "Lawn"}));
    assert_eq!(ground(&s.model, lawn).len(), 2, "a mesh for each layer");
}

#[test]
fn a_ground_draws_the_contours_its_type_sets_and_none_where_the_type_sets_none() {
    let mut s = Session::new();
    // A new project's ground type draws a line every metre, every fifth in Primary Contours; a new ground has no
    // interval of its own.
    let points = json!([[0, 0, 0], [0, 10000, 0], [10000, 0, 6500], [10000, 10000, 6500]]);
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot(), "points": points})));
    assert_eq!(num(&element(&mut s, ground)["interval"]), 0.0);
    let levels = |s: &mut Session| -> Vec<(f64, String)> {
        let c = run(s, "contours", json!({"id": ground}));
        c["levels"]
            .as_array()
            .map(|a| a.iter().map(|l| (num(&l["z"]), l["sub"].as_str().unwrap_or_default().to_string())).collect())
            .unwrap_or_default()
    };
    let drawn = levels(&mut s);
    assert_eq!(drawn.iter().map(|(z, _)| *z).collect::<Vec<_>>(), [1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0]);
    assert_eq!(drawn.iter().filter(|(_, sub)| sub == "primary").map(|(z, _)| *z).collect::<Vec<_>>(), [5000.0]);
    // The type's Contour Display emptied: no line is drawn.
    run(&mut s, "type", json!({"category": "toposolid", "name": "Generic - 300mm", "contours": []}));
    assert!(levels(&mut s).is_empty());
    // A ground told an interval of its own draws by it while its type sets none.
    run(&mut s, "modify", json!({"id": ground, "interval": 2000}));
    assert_eq!(levels(&mut s).iter().map(|(z, _)| *z).collect::<Vec<_>>(), [2000.0, 4000.0, 6000.0]);
}

#[test]
fn a_new_projects_toposolid_type_is_grass_over_variable_gravel() {
    let mut s = Session::new();
    // A ground of it has a level underside, 300 under its lowest point, and says so as it is made.
    let points = json!([[0, 0, 0], [0, 10000, 0], [10000, 0, 2000], [10000, 10000, 2000]]);
    let made = run(&mut s, "toposolid", json!({"boundary": plot(), "points": points}));
    assert_eq!((made["top"].clone(), made["bottom"].clone()), (json!([0.0, 2000.0]), json!([-300.0, -300.0])));
    let layers = s.model.type_layers("toposolid", "Generic - 300mm");
    let told: Vec<(&str, f64, bool)> = layers.iter().map(|l| (l.material.as_str(), l.thickness, l.variable)).collect();
    assert_eq!(told, [("Grass", 10.0, false), ("Gravel", 290.0, true)]);
    assert_eq!(layers[0].function, crate::model::Function::Finish);
}

#[test]
fn a_variable_layer_keeps_a_toposolids_bottom_level_under_its_lowest_point() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    layered(&mut s, false);
    // Its layers follow its top: 600 mm of it everywhere, from 600 under its low edge.
    run(&mut s, "modify", json!({"id": ground, "type": "Layered"}));
    assert_eq!((volume(&mut s, ground), heights(&s, ground)), (60.0, (-600.0, 2000.0)));
    assert_eq!(num(&element(&mut s, ground)["thickness"]), 600.0);
    // With a variable layer its bottom is level, 600 under the lowest point of its top: the wedge of the slope more.
    layered(&mut s, true);
    assert_eq!((volume(&mut s, ground), heights(&s, ground)), (160.0, (-600.0, 2000.0)));
    assert_eq!(num(&element(&mut s, ground)["thickness"]), 600.0, "its Thickness is its type's still");
    let t = match s.model.elements.get(ground as crate::model::Id) {
        Some(Element::Toposolid(t)) => t.clone(),
        other => panic!("{other:?}"),
    };
    let (under, v) = s.model.toposolid_under(&t).expect("a level underside");
    assert_eq!((under.z, under.g, v.index, v.above, v.below), (-600.0, P2(0.0, 0.0), 1, 100.0, 100.0));
    for slab in s.model.toposolid_slabs(&t) {
        assert!(slab.ring.iter().all(|q| slab.bottom.at(*q) == -600.0 && (slab.top.at(*q) - 0.2 * q.0).abs() < 1e-6), "{slab:?}");
    }
    // Raised on its level, its bottom goes with it; the whole of it one closed solid for IFC, down to that bottom.
    run(&mut s, "modify", json!({"id": ground, "offset": 1000}));
    assert_eq!(heights(&s, ground), (400.0, 3000.0));
    let t = match s.model.elements.get(ground as crate::model::Id) {
        Some(Element::Toposolid(t)) => t.clone(),
        other => panic!("{other:?}"),
    };
    let (corners, _) = s.model.toposolid_solid(&t).expect("a solid");
    let low = corners.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    assert_eq!((low, corners.iter().filter(|p| p[2] == 400.0).count()), (400.0, 4));
}

#[test]
fn a_subdivision_cuts_a_toposolid_with_a_variable_layer_down_to_its_level_bottom() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    layered(&mut s, true);
    run(&mut s, "modify", json!({"id": ground, "type": "Layered"}));
    assert_eq!(volume(&mut s, ground), 160.0);
    // 4 m by 4 m of the default 300 mm type, level with the ground: 300 mm of the ground gone under it.
    let r = run(&mut s, "subdivide", json!({"id": ground, "boundary": square(2000.0, 6000.0), "type": "Generic - 300mm"}));
    assert_eq!(r["volume_m3"], json!(4.8), "{r}");
    assert_eq!(volume(&mut s, ground), 155.2);
    // Dug 2 m in, its bottom comes under the level underside on its low side: the ground under it is cut away there, and
    // never turned inside out. Its bottom is 0.2 x - 2300, over -600 where x is over 8.5 m: nowhere in this one.
    run(&mut s, "modify", json!({"id": id(&r), "offset": -2000}));
    let host = volume(&mut s, ground);
    // The ground outside the sub-division: 160 less the 16 m² column over it (its top from 400 to 1200, bottom -600).
    let outside = 160.0 - 16.0 * (0.8 + 0.6);
    assert!((host - outside).abs() < 0.011, "{host} against {outside}");
    assert_eq!(heights(&s, ground).0, -600.0);
    // A sub-division's own type may have a variable layer: it lies on its toposolid as ever.
    run(&mut s, "modify", json!({"id": id(&r), "offset": 0, "type": "Layered"}));
    assert_eq!(volume(&mut s, id(&r)), 9.6);
    // A wall type takes none.
    let layers = json!([{"function": "structure", "material": "", "thickness": 200, "variable": true}]);
    assert!(
        refused(&mut s, "type", json!({"category": "wall", "name": "Odd", "layers": layers})).contains("toposolid's layer can be variable")
    );
}

// ---- Split Element (`site::split`) ----

/// A survey of 25 points over the plot, every 2.5 m, its heights a wave: a ground with folds every way.
fn survey(s: &mut Session) -> u64 {
    let mut points = Vec::new();
    for i in 0..5 {
        for j in 0..5 {
            let (x, y) = (f64::from(i) * 2500.0, f64::from(j) * 2500.0);
            points.push(json!([x, y, (600.0 * (x / 2100.0).sin() + 450.0 * (y / 1700.0).cos() + 0.07 * x).round()]));
        }
    }
    id(&run(s, "toposolid", json!({"boundary": plot(), "points": points, "interval": 500})))
}

/// The ground's height at each of `at`, of toposolid `of` alone when given.
fn heights_at(s: &mut Session, at: &[[f64; 2]], of: Option<u64>) -> Vec<f64> {
    let mut p = json!({"points": at});
    if let Some(id) = of {
        p["id"] = json!(id);
    }
    run(s, "ground_at", p)["points"].as_array().map(|a| a.iter().map(|q| num(&q["z"])).collect()).unwrap_or_default()
}

fn toposolid_of(s: &Session, id: u64) -> Toposolid {
    match s.model.elements.get(id as crate::model::Id) {
        Some(Element::Toposolid(t)) => t.clone(),
        other => panic!("{id} is no toposolid: {other:?}"),
    }
}

/// Every toposolid's exact volume, mm³, summed.
fn all_volume(s: &Session) -> f64 {
    s.model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Toposolid(t) => Some(s.model.toposolid_volume(t)),
            _ => None,
        })
        .sum()
}

#[test]
fn a_line_across_splits_a_toposolid_in_two_and_the_tops_meet_without_a_step() {
    let mut s = plain();
    let ground = survey(&mut s);
    // The ground read all over, before: every 700 mm, off the survey's own lines.
    let mut grid = Vec::new();
    for i in 0..14 {
        for j in 0..14 {
            grid.push([350.0 + f64::from(i) * 700.0, 350.0 + f64::from(j) * 700.0]);
        }
    }
    let before = heights_at(&mut s, &grid, None);
    let volume = all_volume(&s);
    // Split along a line off the diagonal, through no point of the survey.
    let r = run(&mut s, "split_toposolid", json!({"id": ground, "sketch": [[-500, 1200], [10500, 8300]]}));
    assert_eq!((r["pieces"].clone(), r["ids"][0].clone()), (json!(2), json!(ground)), "{r}");
    let other = r["ids"][1].as_u64().unwrap();
    assert_eq!(run(&mut s, "elements", json!({"category": "toposolid"}))["elements"].as_array().map(Vec::len), Some(2));
    // Along the line both pieces stand at one height: read at ten places on it, each piece alone.
    let on_line: Vec<[f64; 2]> = (1..=10).map(|k| f64::from(k) * 900.0).map(|x| [x, 1200.0 + (x + 500.0) * 7100.0 / 11000.0]).collect();
    let (a, b) = (heights_at(&mut s, &on_line, Some(ground)), heights_at(&mut s, &on_line, Some(other)));
    for (k, (za, zb)) in a.iter().zip(&b).enumerate() {
        assert!(za.is_finite() && (za - zb).abs() < 1e-6, "{za} against {zb} at {:?}", on_line[k]);
    }
    // And the ground is the one it was, everywhere: its heights, and so what it holds, to a cubic millimetre a square metre.
    let after = heights_at(&mut s, &grid, None);
    for (k, (z0, z1)) in before.iter().zip(&after).enumerate() {
        assert!((z0 - z1).abs() < 0.011, "{z0} became {z1} at {:?}", grid[k]);
    }
    assert!((all_volume(&s) - volume).abs() <= 100.0, "{} against {volume}", all_volume(&s));
    // Each piece keeps the type, the level and the interval, and has a name of its own.
    let (kept, new) = (toposolid_of(&s, ground), toposolid_of(&s, other));
    assert_eq!((&new.type_name, new.level, new.interval), (&kept.type_name, kept.level, kept.interval));
    assert_ne!(new.name, kept.name);
    assert!(kept.boundary.contains(&P2(0.0, 0.0)), "the piece with the first corner keeps the id");
    assert!((s.model.toposolid_area(&kept) + s.model.toposolid_area(&new) - 1e8).abs() < 1.0);
}

#[test]
fn a_point_on_the_split_line_goes_to_both_pieces() {
    let mut s = plain();
    let ground = survey(&mut s);
    // Along x = 5 m, through five of the survey's points.
    let r = run(&mut s, "split_toposolid", json!({"id": ground, "sketch": [[5000, -100], [5000, 10100]]}));
    let (west, east) = (toposolid_of(&s, ground), toposolid_of(&s, r["ids"][1].as_u64().unwrap()));
    for y in [0.0, 2500.0, 5000.0, 7500.0, 10000.0] {
        let at = |t: &Toposolid| t.shape.points.iter().find(|x| x.at == P2(5000.0, y)).map(|x| x.z);
        assert!(at(&west).is_some() && at(&west) == at(&east), "{y}: {:?} and {:?}", at(&west), at(&east));
    }
    assert_eq!((west.shape.points.len(), east.shape.points.len()), (15, 15));
}

#[test]
fn a_closed_loop_cuts_an_island() {
    let mut s = plain();
    let ground = survey(&mut s);
    let volume = all_volume(&s);
    let r = run(
        &mut s,
        "split_toposolid",
        json!({"id": ground, "sketch": [[3000, 3000], [7000, 3000], [7000, 6500], [3000, 6500]], "closed": true}),
    );
    assert_eq!(r["pieces"], 2, "{r}");
    let (round, island) = (toposolid_of(&s, ground), toposolid_of(&s, r["ids"][1].as_u64().unwrap()));
    // The toposolid keeps its outline and has a hole where the island is; the island is a toposolid of its own.
    assert_eq!((round.boundary.len(), round.openings.len(), island.openings.len()), (4, 1, 0));
    assert_eq!((s.model.toposolid_area(&round), s.model.toposolid_area(&island)), (86.0e6, 14.0e6));
    assert_eq!(num(&element(&mut s, ground)["area_m2"]), 86.0);
    assert!((all_volume(&s) - volume).abs() <= 100.0, "{} against {volume}", all_volume(&s));
    // Nothing of the ring stands in its hole: the ground there is the island's.
    let read = run(&mut s, "ground_at", json!({"at": [5000, 5000]}));
    assert_eq!(read["points"][0]["id"], r["ids"][1], "{read}");
    assert!(heights_at(&mut s, &[[5000.0, 5000.0]], Some(ground))[0].is_nan());
    // A plan draws the hole's edge, and one Undo makes the ground whole again.
    run(&mut s, "undo", json!({}));
    assert!(toposolid_of(&s, ground).openings.is_empty());
    assert_eq!(run(&mut s, "elements", json!({"category": "toposolid"}))["elements"].as_array().map(Vec::len), Some(1));
}

#[test]
fn a_sub_division_follows_its_piece_and_one_crossed_is_split() {
    let mut s = plain();
    let ground = survey(&mut s);
    let west = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": square(1000.0, 3000.0), "offset": 50})));
    let east = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": [[7000, 1000], [9000, 1000], [9000, 3000], [7000, 3000]]})));
    let across = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": [[4000, 6000], [6000, 6000], [6000, 8000], [4000, 8000]]})));
    let volume = all_volume(&s);
    let r = run(&mut s, "split_toposolid", json!({"id": ground, "sketch": [[5000, -100], [5000, 10100]]}));
    let other = r["ids"][1].as_u64().unwrap();
    let host = |s: &Session, sub: u64| s.model.elements.id(toposolid_of(s, sub).host.unwrap());
    // Each goes with the piece it lies on; the one the line crosses is two, one on each.
    assert_eq!((host(&s, west), host(&s, east)), (Some(ground), Some(other)));
    assert_eq!(r["subdivisions"].as_array().map(Vec::len), Some(4), "{r}");
    let halves: Vec<u64> =
        r["subdivisions"].as_array().unwrap().iter().filter_map(Value::as_u64).filter(|i| ![west, east].contains(i)).collect();
    assert!(halves.contains(&across), "the crossed one keeps its id for one half: {halves:?}");
    let mut sides: Vec<Option<u64>> = halves.iter().map(|h| host(&s, *h)).collect();
    sides.sort();
    let mut both = vec![Some(ground), Some(other)];
    both.sort();
    assert_eq!(sides, both);
    assert!(halves.iter().all(|h| (s.model.toposolid_area(&toposolid_of(&s, *h)) - 2.0e6).abs() < 1.0));
    assert!((all_volume(&s) - volume).abs() <= 100.0, "{} against {volume}", all_volume(&s));
}

#[test]
fn split_is_one_undo_step() {
    let mut s = plain();
    let ground = survey(&mut s);
    run(&mut s, "subdivide", json!({"id": ground, "boundary": [[4000, 1000], [6000, 1000], [6000, 3000], [4000, 3000]]}));
    let before = run(&mut s, "elements", json!({}));
    run(&mut s, "split_toposolid", json!({"id": ground, "sketch": [[5000, -100], [5000, 5000], [10100, 5000]]}));
    assert_eq!(run(&mut s, "elements", json!({"category": "toposolid"}))["elements"].as_array().map(Vec::len), Some(4));
    run(&mut s, "undo", json!({}));
    assert_eq!(run(&mut s, "elements", json!({})), before);
}

#[test]
fn a_split_that_cuts_nothing_is_refused() {
    let mut s = plain();
    let ground = survey(&mut s);
    let no = |s: &mut Session, p: Value| refused(s, "split_toposolid", p);
    // Beside it, ending inside it, and a loop outside it.
    assert!(no(&mut s, json!({"id": ground, "sketch": [[-500, -500], [-500, 10500]]})).contains("does not cut"));
    assert!(no(&mut s, json!({"id": ground, "sketch": [[5000, -100], [5000, 5000]]})).contains("does not cut"));
    let far = json!([[20000, 0], [22000, 0], [22000, 2000]]);
    assert!(no(&mut s, json!({"id": ground, "sketch": far, "closed": true})).contains("does not cut"));
    assert!(no(&mut s, json!({"id": ground, "sketch": [[5000, 5000]]})).contains("two points"));
    assert!(no(&mut s, json!({"id": ground})).contains("`sketch`"));
    // A sliver, a line that crosses itself, and a sub-division.
    assert!(no(&mut s, json!({"id": ground, "sketch": [[50, -100], [50, 10100]]})).contains("0.50 m², too small"));
    let bow = json!([[-100, 2000], [8000, 8000], [8000, 2000], [-100, 8000]]);
    assert!(no(&mut s, json!({"id": ground, "sketch": bow})).contains("crosses itself"));
    let sub = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": square(1000.0, 4000.0)})));
    assert!(no(&mut s, json!({"id": sub, "sketch": [[2000, 0], [2000, 5000]]})).contains("Split its toposolid instead"));
    // A loop inside a sub-division would leave it a hole.
    let inside = json!([[2000, 2000], [3000, 2000], [3000, 3000], [2000, 3000]]);
    assert!(no(&mut s, json!({"id": ground, "sketch": inside, "closed": true})).contains("left with a hole"));
    let wall = run(&mut s, "wall", json!({"points": [[0, 20000], [4000, 20000]]}))["ids"][0].clone();
    assert!(no(&mut s, json!({"id": wall, "sketch": [[0, 0], [1, 1]]})).contains("not a toposolid"));
}

#[test]
fn a_toposolid_takes_holes_and_keeps_them_clear() {
    let mut s = plain();
    let hole = json!([[4000, 4000], [6000, 4000], [6000, 6000], [4000, 6000]]);
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot(), "openings": [hole]})));
    let e = element(&mut s, ground);
    assert_eq!((num(&e["area_m2"]), num(&e["volume_m3"])), (96.0, 28.8), "{e}");
    assert!(heights_at(&mut s, &[[5000.0, 5000.0]], None)[0].is_nan(), "no ground in the hole");
    // A sub-division lies on the ground, never over a hole; a hole lies inside the outline.
    assert!(refused(&mut s, "subdivide", json!({"id": ground, "boundary": square(3000.0, 7000.0)})).contains("lies past"));
    let out = json!([[9000, 9000], [11000, 9000], [11000, 11000], [9000, 11000]]);
    assert!(refused(&mut s, "toposolid", json!({"boundary": plot(), "openings": [out]})).contains("isn't inside its outline"));
    // Moved, its hole goes with it.
    run(&mut s, "move", json!({"ids": [ground], "by": [1000, 0]}));
    assert_eq!(toposolid_of(&s, ground).openings[0][0], P2(5000.0, 4000.0));
}

// ---- Excavate (`site::excavate`) ----

/// A flat toposolid three metres thick over the plot: 300 m³, its top at 0 and its bottom at -3000.
fn thick(s: &mut Session) -> u64 {
    run(s, "type", json!({"category": "toposolid", "name": "Thick", "thickness": 3000}));
    id(&run(s, "toposolid", json!({"type": "Thick", "boundary": plot()})))
}

/// A 200 mm floor over `ring`, its top `offset` mm from the level.
fn floor(s: &mut Session, ring: Value, offset: f64) -> u64 {
    id(&run(s, "floor", json!({"boundary": ring, "type": "Generic - 200mm", "offset": offset})))
}

#[test]
fn a_floor_below_the_ground_excavates_its_footprint_and_volume() {
    let mut s = plain();
    let ground = thick(&mut s);
    // 4 m by 4 m, its top 2 m down: 200 mm of the ground is in its place, 16 m² of it.
    let slab = floor(&mut s, square(3000.0, 7000.0), -2000.0);
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab]}));
    assert_eq!(
        (r["excavation_m3"].clone(), r["volume_m3"].clone(), r["excavated_by"].clone()),
        (json!(3.2), json!(296.8), json!([slab])),
        "{r}"
    );
    let e = element(&mut s, ground);
    assert_eq!(
        (e["excavation_m3"].clone(), e["volume_m3"].clone(), e["excavated_by"].clone()),
        (json!(3.2), json!(296.8), json!([slab])),
        "{e}"
    );
    // To a cubic millimetre: the box cut out, and the ground over it and under it both still there.
    let t = toposolid_of(&s, ground);
    assert!((s.model.toposolid_volume(&t) - (3.0e11 - 16.0e6 * 200.0)).abs() < 1.0);
    let column: Vec<(f64, f64)> = s
        .model
        .toposolid_slabs(&t)
        .iter()
        .filter(|slab| crate::geom::contains(&slab.ring, P2(5000.0, 5000.0)))
        .map(|slab| (slab.bottom.at(P2(5000.0, 5000.0)), slab.top.at(P2(5000.0, 5000.0))))
        .collect();
    assert_eq!(column.len(), 2, "{column:?}");
    assert!(column.contains(&(-3000.0, -2200.0)) && column.contains(&(-2000.0, 0.0)), "{column:?}");
    // Its top, and so its contours and the ground read on it, are the ground's still.
    assert_eq!(heights_at(&mut s, &[[5000.0, 5000.0]], None), vec![0.0]);
    // The whole plot's floor, 2 m down under a flat ground: 100 m² of its 200 mm.
    let all = floor(&mut s, plot(), -2000.0);
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [all]}));
    assert_eq!(r["excavation_m3"], json!(20.0), "{r}");
    // A floor that only reaches part of the way in takes what it shares: the top 50 mm of one standing 150 proud.
    let proud = floor(&mut s, square(8000.0, 9000.0), 150.0);
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [proud]}));
    assert_eq!(r["excavation_m3"], json!(20.05), "{r}");
}

/// The slabs of toposolid `id` over `q`, each from its bottom to its top there, lowest first.
fn column(s: &Session, id: u64, q: P2) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = s
        .model
        .toposolid_slabs(&toposolid_of(s, id))
        .iter()
        .filter(|slab| crate::geom::contains(&slab.ring, q))
        .map(|slab| (slab.bottom.at(q), slab.top.at(q)))
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

#[test]
fn an_open_excavation_takes_the_ground_over_the_cutter_and_fill_brings_ground_under_one() {
    let mut s = plain();
    let ground = thick(&mut s);
    // A floor 4 m square, its top 2 m down. Dug open, all the ground from its underside up goes: 2.2 m of 16 m².
    let slab = floor(&mut s, square(3000.0, 7000.0), -2000.0);
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab], "open": true}));
    assert_eq!((r["excavation_m3"].clone(), r["dug_open"].clone()), (json!(35.2), json!([slab])), "{r}");
    assert_eq!(column(&s, ground, P2(5000.0, 5000.0)), vec![(-3000.0, -2200.0)]);
    assert_eq!(element(&mut s, ground)["dug_open"], json!([slab]));
    // Asked again without `open`, it cuts its own solid alone, the ground over it left.
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab]}));
    assert_eq!((r["excavation_m3"].clone(), r["dug_open"].clone()), (json!(3.2), json!([])), "{r}");
    assert_eq!(column(&s, ground, P2(5000.0, 5000.0)).len(), 2);
    // A floor standing over the ground, its underside 500 up: with `fill`, ground is brought in under it, 0.5 m of 4 m².
    let high = floor(&mut s, square(0.0, 2000.0), 700.0);
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [high], "fill": true}));
    assert_eq!(
        (r["fill_m3"].clone(), r["filled_under"].clone(), r["excavation_m3"].clone()),
        (json!(2.0), json!([high]), json!(3.2)),
        "{r}"
    );
    // The ground as it lay, and the fill over it up to the floor's underside.
    assert_eq!(column(&s, ground, P2(1000.0, 1000.0)), vec![(-3000.0, 0.0), (0.0, 500.0)]);
    assert_eq!(r["volume_m3"], json!(298.8), "{r}");
    let e = element(&mut s, ground);
    assert_eq!((e["fill_m3"].clone(), e["filled_under"].clone()), (json!(2.0), json!([high])), "{e}");
    // Without `fill` a floor over the ground changes nothing; taken off, its fill goes with it.
    run(&mut s, "excavate", json!({"id": ground, "remove": [high]}));
    let t = toposolid_of(&s, ground);
    assert!(t.filled_under.is_empty() && t.dug_open.is_empty() && t.excavated_by.len() == 1);
    assert_eq!(column(&s, ground, P2(1000.0, 1000.0)), vec![(-3000.0, 0.0)]);
    // Deleting a cutter takes its ways of cutting with it.
    run(&mut s, "excavate", json!({"id": ground, "by": [high], "fill": true, "open": true}));
    run(&mut s, "delete", json!({"ids": [high]}));
    let t = toposolid_of(&s, ground);
    assert!(t.filled_under.is_empty() && t.dug_open.is_empty(), "{t:?}");
}

/// The layers of toposolid `id` at `q`, each as (its material, bottom, top), from the bottom up.
fn layers_at(s: &Session, id: u64, q: P2) -> Vec<(String, f64, f64)> {
    let t = toposolid_of(s, id);
    let layers = s.model.type_layers("toposolid", &t.type_name);
    let variable = s.model.toposolid_under(&t).map(|(_, v)| v);
    let mut out: Vec<(String, f64, f64)> = crate::site::topo::layer_slabs(&s.model.toposolid_slabs(&t), layers, variable)
        .into_iter()
        .zip(layers)
        .flat_map(|(slabs, l)| {
            slabs
                .into_iter()
                .filter(|slab| crate::geom::contains(&slab.ring, q))
                .map(|slab| (l.material.clone(), (slab.bottom.at(q) * 10.0).round() / 10.0, (slab.top.at(q) * 10.0).round() / 10.0))
                .collect::<Vec<_>>()
        })
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out
}

#[test]
fn fill_under_a_floor_is_made_of_the_structural_layers_and_the_ground_under_it_keeps_its_own() {
    // A new project's ground: 10 mm of grass, a finish, over gravel, its structure, 290 mm and variable.
    let mut s = Session::new();
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot()})));
    let high = floor(&mut s, square(0.0, 2000.0), 700.0);
    run(&mut s, "excavate", json!({"id": ground, "by": [high], "fill": true}));
    // Under the floor: the ground as it lay, grass on gravel, and over it 500 mm of gravel up to the floor: no grass.
    assert_eq!(
        layers_at(&s, ground, P2(1000.0, 1000.0)),
        vec![("Gravel".into(), -300.0, -10.0), ("Grass".into(), -10.0, 0.0), ("Gravel".into(), 0.0, 500.0)]
    );
    // Off the floor, as it was.
    assert_eq!(layers_at(&s, ground, P2(5000.0, 5000.0)), vec![("Gravel".into(), -300.0, -10.0), ("Grass".into(), -10.0, 0.0)]);
    // Two structural layers with a membrane between them, under a finish: the fill is the three, from its top down, the
    // lower structural one taking up what is left; neither finish.
    let layer =
        |function: &str, material: &str, thickness: f64| json!({"function": function, "material": material, "thickness": thickness});
    let layers = json!([
        layer("finish", "Grass", 10.0),
        layer("structure", "Gravel", 100.0),
        layer("membrane", "Concrete", 20.0),
        layer("structure", "Paving", 150.0),
        layer("finish", "Water", 20.0)
    ]);
    run(&mut s, "type", json!({"category": "toposolid", "name": "Generic - 300mm", "layers": layers}));
    let column = layers_at(&s, ground, P2(1000.0, 1000.0));
    let fill: Vec<_> = column.iter().filter(|(_, bottom, _)| *bottom >= 0.0).cloned().collect();
    assert_eq!(fill, vec![("Paving".into(), 0.0, 380.0), ("Concrete".into(), 380.0, 400.0), ("Gravel".into(), 400.0, 500.0)], "{column:?}");
    let range = crate::site::topo::fill_layers(s.model.type_layers("toposolid", "Generic - 300mm"));
    assert_eq!(range, 1..4);
}

#[test]
fn a_sloped_excavation_reshapes_the_ground_to_the_cutter_and_out_to_where_the_slope_meets_it() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    // A floor 2 m square in the middle of ground that rises 0.2 a mm to the east, its underside 400 up: under the ground
    // all the way (800 at its west edge, 1200 at its east).
    let slab = floor(&mut s, square(4000.0, 6000.0), 600.0);
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab], "slope": 50}));
    assert_eq!((r["sloped"].clone(), r["slope"].clone()), (json!(true), json!(50.0)), "{r}");
    // Its four corners, and where the hip from each comes up through the ground.
    assert_eq!(r["points"], json!(8), "{r}");
    // It is an edit of the ground, not a cut kept: nothing excavates it, and its top is what changed.
    assert!(toposolid_of(&s, ground).excavated_by.is_empty());
    let at = |s: &mut Session, q: [f64; 2]| heights_at(s, &[q], Some(ground))[0];
    for q in [[5000.0, 5000.0], [4000.0, 4000.0], [6000.0, 6000.0], [4500.0, 5800.0]] {
        assert!((at(&mut s, q) - 400.0).abs() < 0.01, "{q:?}: {}", at(&mut s, q));
    }
    // East of it the side climbs 1 in 2 from the floor's edge: 500 up a metre out, and it meets the ground 2666.67 out,
    // where 400 + 0.5 d is 0.2 (6000 + d). Past that the ground is its own.
    assert!((at(&mut s, [7000.0, 5000.0]) - 900.0).abs() < 0.01, "{}", at(&mut s, [7000.0, 5000.0]));
    assert!((at(&mut s, [8666.667, 5000.0]) - 1733.333).abs() < 0.5, "{}", at(&mut s, [8666.667, 5000.0]));
    assert!((at(&mut s, [9500.0, 5000.0]) - 1900.0).abs() < 0.01);
    // West, downhill, it meets the ground sooner: 571.43 out, where 400 + 0.5 d is 0.2 (4000 - d).
    assert!((at(&mut s, [3428.571, 5000.0]) - 685.714).abs() < 0.5, "{}", at(&mut s, [3428.571, 5000.0]));
    assert!((at(&mut s, [3000.0, 5000.0]) - 600.0).abs() < 0.01);
    // One step back and the ground is as it was.
    run(&mut s, "undo", json!({}));
    assert!((at(&mut s, [5000.0, 5000.0]) - 1000.0).abs() < 0.01);
}

/// How toposolid `ground`'s top stands at the places of a grid `step` mm apart over a 10 m plot.
fn grid_of(s: &Session, ground: u64, step: usize) -> Vec<(P2, f64)> {
    let read = crate::site::ground::Ground::read(&s.model, Some(ground as crate::model::Id));
    let at = |i: usize| i as f64 * step as f64 + 7.0;
    let n = 10_000 / step;
    (0..n).flat_map(|i| (0..n).map(move |j| P2(at(i), at(j)))).filter_map(|q| Some((q, read.height(q)?))).collect()
}

/// Every plane of `ground`'s top is `flat` (level: the digging's or the ground's own), or a side: `k` steep, and square to
/// an edge of `outline`.
fn sides_are_planes(s: &Session, ground: u64, outline: &[P2], k: f64) {
    for (ring, plane) in crate::site::topo::whole_top(&s.model, &toposolid_of(s, ground)).iter() {
        let steep = plane.g.length();
        if steep < 1e-6 || crate::geom::area(&ring).abs() < 200.0 {
            continue;
        }
        assert!((steep - k).abs() < 0.002, "{steep} steep, not {k}: {ring:?}");
        let square = crate::geom::ring_edges(outline).any(|(a, b)| (b - a).unit().dot(plane.g.unit()).abs() < 0.002);
        assert!(square, "a side square to no edge: {:?}", plane.g);
    }
}

#[test]
fn a_sloped_excavation_in_level_ground_has_straight_sides_that_meet_in_hips() {
    // Level ground raised 500, and a floor under it in the middle, its underside at -700: 1200 deep, at 45 degrees.
    let mut s = plain();
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot(), "offset": 500})));
    let slab = floor(&mut s, square(4000.0, 6000.0), -500.0);
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab], "slope": 100}));
    // The pit's square and the square the sides come up in, 1200 out all round, a hip from corner to corner.
    let t = toposolid_of(&s, ground);
    let mut points: Vec<(i64, i64, i64)> =
        t.shape.points.iter().map(|p| (p.at.0.round() as i64, p.at.1.round() as i64, p.z.round() as i64)).collect();
    points.sort_unstable();
    let corners = |lo: i64, hi: i64, z: i64| [(lo, lo, z), (lo, hi, z), (hi, lo, z), (hi, hi, z)];
    let mut want: Vec<_> = corners(4000, 6000, -1200).into_iter().chain(corners(2800, 7200, 0)).collect();
    want.sort_unstable();
    assert_eq!(points, want, "{r}");
    assert_eq!((t.shape.lines.len(), r["faces"].clone()), (12, json!(6)), "{r}");
    for (q, z) in grid_of(&s, ground, 250) {
        let out = (q.0 - 5000.0).abs().max((q.1 - 5000.0).abs()) - 1000.0;
        let want = (-700.0 + out.max(0.0)).min(500.0);
        assert!((z - want).abs() < 0.01, "{q:?}: {z}, not {want}");
    }
}

#[test]
fn a_sloped_excavation_round_an_l_and_a_turned_one_meets_in_a_valley_at_the_inner_corner() {
    for turn in [0.0f64, 0.4] {
        let (sin, cos) = turn.sin_cos();
        let l: Vec<P2> = [(3500.0, 3500.0), (6500.0, 3500.0), (6500.0, 5000.0), (5000.0, 5000.0), (5000.0, 6500.0), (3500.0, 6500.0)]
            .into_iter()
            .map(|(x, y): (f64, f64)| {
                P2(5000.0 + (x - 5000.0) * cos - (y - 5000.0) * sin, 5000.0 + (x - 5000.0) * sin + (y - 5000.0) * cos)
            })
            .collect();
        let mut s = plain();
        let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot()})));
        let slab = floor(&mut s, json!(l), -600.0);
        let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab], "slope": 100}));
        assert_eq!((r["points"].clone(), r["faces"].clone()), (json!(12), json!(8)), "{r}");
        sides_are_planes(&s, ground, &l, 1.0);
        // In front of the inner corner, as far from both edges: as high as from either.
        let q = P2(5000.0 + 400.0 * (cos - sin), 5000.0 + 400.0 * (sin + cos));
        let z = heights_at(&mut s, &[[q.0, q.1]], Some(ground))[0];
        assert!((z + 400.0).abs() < 0.01, "{z}");
    }
}

/// Outlines of any shape, on level ground and on ground of many slopes: every side one plane at the slope asked for, the
/// ground past where they come up as it lay.
#[test]
fn a_sloped_excavation_of_any_shape_has_flat_sides_and_leaves_the_ground_round_it() {
    let mut seed = 77u64;
    let mut rand = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    for round in 0..60 {
        let n = 3 + (rand() * 9.0) as usize;
        let ring: Vec<P2> = (0..n)
            .map(|i| {
                let a = (i as f64 + rand() * 0.7) / n as f64 * std::f64::consts::TAU;
                let r = 700.0 + rand() * 1500.0;
                P2((5000.0 + r * a.cos()).round(), (5000.0 + r * a.sin()).round())
            })
            .collect();
        let mut s = plain();
        let hilly = round % 2 == 1;
        let points: Vec<Value> = (0..if hilly { 36 } else { 0 })
            .map(|i| json!([(i % 6) as f64 * 2000.0, (i / 6) as f64 * 2000.0, (rand() * 600.0).round()]))
            .collect();
        let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot(), "points": points})));
        let before = grid_of(&s, ground, 250);
        let slab = floor(&mut s, json!(ring), -500.0);
        let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab], "slope": 100}));
        if !hilly {
            sides_are_planes(&s, ground, &ring, 1.0);
        }
        // Reading the ground takes a place within a millimetre of two planes as on the higher, whatever their slopes.
        let near = if hilly { 2.0 } else { 1.0 };
        for ((q, z), (_, lay)) in grid_of(&s, ground, 250).into_iter().zip(before) {
            let out = if crate::geom::contains(&ring, q) { 0.0 } else { crate::site::sloped::off(&ring, q) };
            // Never over the ground, nor over a side straight out from the nearest place of the outline; level under it.
            assert!(z <= lay + near && z <= -700.0 + out + near, "round {round} {q:?}: {z}, {lay} before, {out} out: {ring:?} {r}");
            // Down to the digging's level and no lower.
            assert!(z >= -700.0 - near, "round {round} {q:?}: {z}");
            // It is some side that shapes the ground, one `q` is in front of: where none of those is under it, nothing does.
            let front = crate::geom::ring_edges(&ring).map(|(a, b)| -(b - a).unit().cross(q - a)).filter(|d| *d > 0.0);
            if !crate::geom::contains(&ring, q) && -700.0 + front.fold(f64::INFINITY, f64::min) > lay + near {
                assert!((z - lay).abs() < near, "round {round} {q:?}: {z}, not {lay} as before: {ring:?} {r}");
            }
        }
    }
}

#[test]
fn a_sloped_excavation_under_a_floor_that_falls_keeps_its_sides_at_the_slope() {
    // A floor falling 100 mm a metre to the east: across each of its edges the side is as steep as asked.
    let mut s = plain();
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot()})));
    let slab = floor(&mut s, square(4000.0, 6000.0), -800.0);
    run(&mut s, "modify", json!({"id": slab, "slope": 10, "arrow": [[6000, 5000], [4000, 5000]]}));
    let under = s.model.floor_prisms(match s.model.elements.get(slab as crate::model::Id) {
        Some(Element::Floor(f)) => f,
        other => panic!("{other:?}"),
    })[0]
        .1;
    assert!(under.g.length() > 0.01, "{under:?}");
    run(&mut s, "excavate", json!({"id": ground, "by": [slab], "slope": 50}));
    let mut at = |x: f64, y: f64| heights_at(&mut s, &[[x, y]], Some(ground))[0];
    for (edge, out) in [(P2(5000.0, 4000.0), P2(0.0, -1.0)), (P2(6000.0, 5000.0), P2(1.0, 0.0)), (P2(4000.0, 5000.0), P2(-1.0, 0.0))] {
        let z = at(edge.0 + out.0 * 400.0, edge.1 + out.1 * 400.0);
        assert!((z - under.at(edge) - 200.0).abs() < 0.05, "{edge:?}: {z} over {}", under.at(edge));
    }
}

#[test]
fn two_sloped_excavations_side_by_side_meet_in_a_ridge() {
    let mut s = plain();
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot()})));
    let one = floor(&mut s, json!([[2000, 4000], [4000, 4000], [4000, 6000], [2000, 6000]]), -800.0);
    let two = floor(&mut s, json!([[5000, 4000], [7000, 4000], [7000, 6000], [5000, 6000]]), -600.0);
    run(&mut s, "excavate", json!({"id": ground, "by": [one, two], "slope": 100}));
    // Undersides at -1000 and -800, 1000 apart: the sides meet 400 up from the second's, 600 up from the first's.
    for (x, z) in [(4000.0, -1000.0), (4600.0, -400.0), (4300.0, -700.0), (4800.0, -600.0), (5000.0, -800.0)] {
        let got = heights_at(&mut s, &[[x, 5000.0]], Some(ground))[0];
        assert!((got - z).abs() < 0.05, "at {x}: {got}, not {z}");
    }
}

#[test]
fn a_sloped_excavation_fills_only_when_asked_and_runs_out_at_the_grounds_edge() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    // A floor over the low west end, its underside 1000 up: the ground under it is 200 to 600.
    let slab = floor(&mut s, square(1000.0, 3000.0), 1200.0);
    let at = |s: &mut Session, q: [f64; 2]| heights_at(s, &[q], Some(ground))[0];
    // Without fill nothing is brought in: the ground stays where it is.
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab], "slope": 50}));
    assert_eq!((r["lowered"].clone(), r["raised"].clone()), (json!(0), json!(0)), "{r}");
    assert!((at(&mut s, [2000.0, 2000.0]) - 400.0).abs() < 0.01);
    run(&mut s, "undo", json!({}));
    // With it the ground comes up to the floor, and falls away 1 in 2 round it. West it would run 2666 out, past the
    // ground's edge a metre away: it stops there, 500 down.
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab], "slope": 50, "fill": true}));
    assert!(r["raised"].as_u64().unwrap_or(0) > 0, "{r}");
    assert!((at(&mut s, [2000.0, 2000.0]) - 1000.0).abs() < 0.01);
    assert!((at(&mut s, [0.0, 2000.0]) - 500.0).abs() < 0.01, "{}", at(&mut s, [0.0, 2000.0]));
    // East, uphill: 1000 - 0.5 d meets 0.2 (3000 + d) 571.43 out.
    assert!((at(&mut s, [3571.429, 2000.0]) - 714.286).abs() < 0.5, "{}", at(&mut s, [3571.429, 2000.0]));
    assert!((at(&mut s, [6000.0, 2000.0]) - 1200.0).abs() < 0.01);
}

#[test]
fn a_sloped_excavation_says_what_it_cannot_do() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    let slab = floor(&mut s, square(4000.0, 6000.0), 600.0);
    let no = |s: &mut Session, p: Value| refused(s, "excavate", p);
    assert!(no(&mut s, json!({"id": ground, "by": [slab], "slope": 0})).contains("`slope` is percent"));
    assert!(no(&mut s, json!({"id": ground, "by": [slab], "slope": 5000})).contains("`slope` is percent"));
    assert!(no(&mut s, json!({"id": ground, "by": [slab], "slope": 50, "open": true})).contains("open"));
    assert!(no(&mut s, json!({"id": ground, "remove": [slab], "slope": 50})).contains("`by`"));
    // One that stands partly off the ground has no ground to slope to all round.
    let off = floor(&mut s, json!([[9000, 4000], [12000, 4000], [12000, 6000], [9000, 6000]]), 600.0);
    assert!(no(&mut s, json!({"id": ground, "by": [off], "slope": 50})).contains("off the toposolid"));
    // A slope so gentle that it would run on past 200 m is refused, with where.
    let mut s = plain();
    let wide = id(&run(&mut s, "toposolid", json!({"boundary": square(0.0, 600_000.0)})));
    let deep = floor(&mut s, square(299_000.0, 301_000.0), -2800.0);
    assert!(no(&mut s, json!({"id": wide, "by": [deep], "slope": 1})).contains("does not meet the ground within 200 m"));
}

#[test]
fn removing_an_excavation_restores_the_volume_exactly() {
    let mut s = plain();
    let ground = survey(&mut s);
    let before = s.model.toposolid_volume(&toposolid_of(&s, ground));
    let slab = floor(&mut s, square(3000.0, 7000.0), 100.0);
    let roof = id(&run(&mut s, "roof", json!({"boundary": square(1000.0, 2500.0), "slope": 0, "offset": -3000})));
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab, roof]}));
    // The roof lies deeper than the ground's bottom: the ground is carried down round it, so what it holds changes either way.
    assert!(num(&r["excavation_m3"]) > 0.0 && s.model.toposolid_volume(&toposolid_of(&s, ground)) != before, "{r}");
    // One at a time, then the rest at once: the ground is whole again, to the last bit.
    run(&mut s, "excavate", json!({"id": ground, "remove": [slab]}));
    let r = run(&mut s, "excavate", json!({"id": ground, "clear": true}));
    assert_eq!((r["excavation_m3"].clone(), r["excavated_by"].clone()), (json!(0.0), json!([])), "{r}");
    assert_eq!(s.model.toposolid_volume(&toposolid_of(&s, ground)), before);
    assert!(element(&mut s, ground)["excavation_m3"].is_null());
}

#[test]
fn excavation_works_after_sub_dividing() {
    let mut s = plain();
    let ground = thick(&mut s);
    // A sub-division of the default 300 mm over the middle, level with the ground; then a floor through both, its top
    // 100 down: 200 mm of it, 100 m² of the plot.
    let sub = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": square(2000.0, 8000.0), "type": "Generic - 300mm"})));
    let (ground_before, sub_before) = (volume(&mut s, ground), volume(&mut s, sub));
    let slab = floor(&mut s, plot(), -100.0);
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab]}));
    // The sub-division is cut too: 36 m² of it, the whole 200 mm; the ground, the 64 m² round it.
    assert!((volume(&mut s, sub) - (sub_before - 7.2)).abs() < 1e-9 && num(&element(&mut s, sub)["excavation_m3"]) == 7.2);
    assert!((volume(&mut s, ground) - (ground_before - 12.8)).abs() < 1e-9 && num(&r["excavation_m3"]) == 12.8, "{r}");
    // A sub-division is not excavated on its own, nor a toposolid by itself or by its sub-division.
    let no = |s: &mut Session, p: Value| refused(s, "excavate", p);
    assert!(no(&mut s, json!({"id": sub, "by": [slab]})).contains("excavate its toposolid"));
    assert!(no(&mut s, json!({"id": ground, "by": [ground]})).contains("cannot excavate itself"));
    assert!(no(&mut s, json!({"id": ground, "by": [sub]})).contains("its own sub-division"));
    let wall = run(&mut s, "wall", json!({"points": [[0, 20000], [4000, 20000]]}))["ids"][0].clone();
    let post = id(&run(&mut s, "column", json!({"at": [500, 20500]})));
    assert!(no(&mut s, json!({"id": ground, "by": [post]})).contains("is a column"));
    assert!(no(&mut s, json!({"id": ground})).contains("one of them"));
    assert!(no(&mut s, json!({"id": ground, "by": [slab], "clear": true})).contains("one of them"));
    assert!(no(&mut s, json!({"id": ground, "remove": [wall]})).contains("does not excavate"));
    assert!(no(&mut s, json!({"id": wall, "by": [slab]})).contains("not a toposolid"));
}

#[test]
fn deleting_the_cutter_drops_it_from_excavated_by() {
    let mut s = plain();
    let ground = thick(&mut s);
    let slab = floor(&mut s, square(3000.0, 7000.0), -2000.0);
    let other = id(&run(&mut s, "toposolid", json!({"boundary": square(8000.0, 12000.0), "offset": -500})));
    let chair = id(&run(&mut s, "component", json!({"family": "Chair", "at": [1500, 1500], "offset": -400})));
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab, other, chair]}));
    assert!(num(&r["excavation_m3"]) > 3.2, "the other ground and the chair's box take some too: {r}");
    run(&mut s, "delete", json!({"ids": [slab]}));
    assert_eq!(element(&mut s, ground)["excavated_by"], json!([other, chair]));
    run(&mut s, "delete", json!({"ids": [other, chair]}));
    let e = element(&mut s, ground);
    assert!(e["excavated_by"].is_null() && e["volume_m3"] == json!(300.0), "{e}");
    assert!(toposolid_of(&s, ground).excavated_by.is_empty());
    // Undo brings the cutters and the cut back.
    run(&mut s, "undo", json!({}));
    assert_eq!(element(&mut s, ground)["excavated_by"], json!([other, chair]));
}

#[test]
fn the_cut_shows_in_plan_and_3d() {
    let mut s = plain();
    let ground = thick(&mut s);
    // A floor whose top is the ground's: it opens the top, a pit 200 deep where the floor is.
    let slab = floor(&mut s, square(3000.0, 7000.0), 0.0);
    // The faces of the ground's mesh, as the 3D view draws it, that lie level at the pit's floor, 200 down.
    let pit = |s: &Session| {
        let (tris, _) = crate::site::topo::ground_mesh(&s.model.toposolid_slabs(&toposolid_of(s, ground)));
        tris.iter().filter(|t| t.iter().all(|p| p[2] == -200.0)).count()
    };
    assert_eq!(pit(&s), 0);
    assert!(crate::site::excavate::outlines(&s.model, &toposolid_of(&s, ground)).is_empty());
    run(&mut s, "excavate", json!({"id": ground, "by": [slab]}));
    // In plan: the pit's four edges, the floor's own outline, drawn with the ground.
    let edges = crate::site::excavate::outlines(&s.model, &toposolid_of(&s, ground));
    let length: f64 = edges.iter().map(|(a, b)| a.dist(*b)).sum();
    assert!((length - 16000.0).abs() < 1.0, "{edges:?}");
    assert!(edges.iter().all(|(a, b)| [a, b].iter().all(|q| [3000.0, 7000.0].contains(&q.0) || [3000.0, 7000.0].contains(&q.1))));
    // In 3D: the ground's mesh has a face at the pit's floor, 200 down, where it had none.
    assert!(pit(&s) >= 2, "the pit's floor is drawn");
    // And the plan draws those edges: a line of the ground's along the pit's west edge, under the floor's own edge there.
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800 };
    let d = crate::render::draw(&s.model, 100000, view);
    let under = d.pick_all(view.px(P2(3000.0, 5000.0)), 2.0);
    assert!(under.contains(&(ground as crate::model::Id)), "{under:?}");
}

/// The area, mm², of the upright faces of toposolid `id`'s mesh, as the 3D view draws it, that lie in the plane `x` = `at`
/// and face towards +x (`east`) or -x, between `y0` and `y1`.
fn wall_area(s: &Session, id: u64, at: f64, east: bool, (y0, y1): (f64, f64)) -> f64 {
    let (tris, _) = crate::site::topo::ground_mesh(&s.model.toposolid_slabs(&toposolid_of(s, id)));
    tris.iter()
        .filter(|t| t.iter().all(|p| (p[0] - at).abs() < 1e-6 && p[1] >= y0 - 1e-6 && p[1] <= y1 + 1e-6))
        .map(|[a, b, c]| {
            // The face's normal along x: the cross product's x, signed by the way it faces.
            let nx = (b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1]);
            if (nx > 0.0) == east { nx.abs() / 2.0 } else { 0.0 }
        })
        .sum()
}

#[test]
fn a_dig_deeper_than_the_ground_keeps_earth_under_it_and_round_it() {
    let mut s = plain();
    // The plain 300 mm ground, its bottom at -300; a floor 4 m square whose underside is 2.2 m down, dug open.
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot()})));
    let slab = floor(&mut s, square(3000.0, 7000.0), -2000.0);
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [slab], "open": true}));
    // What is dug is the pit, 2.2 m of 16 m², with the ground carried down round it for it.
    assert_eq!(r["excavation_m3"], json!(35.2), "{r}");
    // Under the floor the ground's own 300 mm, from its underside down: the pit never opens through the ground.
    assert_eq!(column(&s, ground, P2(5000.0, 5000.0)), vec![(-2500.0, -2200.0)]);
    // Beside it, within the ground's thickness of its edge, earth all the way down to there; further out, the ground as it was.
    assert_eq!(column(&s, ground, P2(2850.0, 5000.0)), vec![(-2500.0, -300.0), (-300.0, 0.0)]);
    assert_eq!(column(&s, ground, P2(1000.0, 5000.0)), vec![(-300.0, 0.0)]);
    // The pit's sides are earth from the top to its floor: its west side 4 m along and 2.2 m deep, facing into it.
    assert!((wall_area(&s, ground, 3000.0, true, (3000.0, 7000.0)) - 4000.0 * 2200.0).abs() < 1.0);
    assert!((wall_area(&s, ground, 7000.0, false, (3000.0, 7000.0)) - 4000.0 * 2200.0).abs() < 1.0);
    // Taken away, the ground is as it was.
    run(&mut s, "excavate", json!({"id": ground, "clear": true}));
    assert_eq!(column(&s, ground, P2(5000.0, 5000.0)), vec![(-300.0, 0.0)]);
    assert_eq!(element(&mut s, ground)["volume_m3"], json!(30.0));
}

#[test]
fn a_wall_and_a_strip_footing_excavate_the_ground_and_a_footing_keeps_the_earth_over_it() {
    let mut s = plain();
    let ground = thick(&mut s);
    // A wall 6 m long standing 1.5 m into the ground, and a 600 x 300 footing under it, its top 1.5 m down.
    let wall = run(&mut s, "wall", json!({"points": [[2000, 5000], [8000, 5000]], "base_offset": -1500, "height": 4500}))["ids"][0]
        .as_u64()
        .unwrap();
    let footing =
        run(&mut s, "strip_footing", json!({"points": [[2000, 5000], [8000, 5000]], "offset": -1500}))["ids"][0].as_u64().unwrap();
    // The wall's thickness, from its solid's footprint along its 6 m.
    let thickness: f64 =
        crate::walls::prisms(&s.model, wall as crate::model::Id, false).iter().map(|p| geom::area(&p.ring).abs()).sum::<f64>() / 6000.0;
    assert!(thickness > 0.0);
    let r = run(&mut s, "excavate", json!({"id": ground, "by": [wall, footing]}));
    // The wall's 1.5 m in the ground and the footing's 600 x 300, each along its 6 m.
    let want = (thickness * 1500.0 + 600.0 * 300.0) * 6000.0 / 1e9;
    assert!((num(&r["excavation_m3"]) - want).abs() < 0.01, "{r} against {want}");
    // Beside the wall over the footing's edge: earth over the footing, the footing's hole, earth under it.
    let beside = P2(5000.0, 5000.0 + thickness / 2.0 + 100.0);
    assert_eq!(column(&s, ground, beside), vec![(-3000.0, -1800.0), (-1500.0, 0.0)]);
    // Where the wall is, nothing of the ground from its base up.
    assert_eq!(column(&s, ground, P2(5000.0, 5000.0)), vec![(-3000.0, -1800.0)]);
    let e = element(&mut s, ground);
    assert_eq!(e["excavated_by"], json!([wall, footing]), "{e}");
}

#[test]
fn cut_geometry_cuts_the_ground_by_an_element_and_an_element_by_the_ground() {
    let mut s = plain();
    let ground = thick(&mut s);
    let slab = floor(&mut s, square(3000.0, 7000.0), -2000.0);
    // The ground cut by the floor: its own solid alone, the earth over it kept, as `excavate` without `open`.
    let r = run(&mut s, "cut_geometry", json!({"target": ground, "cutter": slab}));
    assert_eq!((r["id"].clone(), r["cutter"].clone(), r["excavation_m3"].clone()), (json!(ground), json!(slab), json!(3.2)), "{r}");
    let t = toposolid_of(&s, ground);
    assert!(t.excavated_by.len() == 1 && t.dug_open.is_empty(), "{t:?}");
    assert_eq!(column(&s, ground, P2(5000.0, 5000.0)), vec![(-3000.0, -2200.0), (-2000.0, 0.0)]);
    assert!(refused(&mut s, "cut_geometry", json!({"target": ground, "cutter": slab})).contains("already cuts"));
    run(&mut s, "uncut_geometry", json!({"target": ground, "cutter": slab}));
    assert!(toposolid_of(&s, ground).excavated_by.is_empty());
    assert!(refused(&mut s, "uncut_geometry", json!({"target": ground, "cutter": slab})).contains("nothing to uncut"));
    // A wall cut by the ground: it names the ground in `joined_by`, and loses what lies in it, in 3D and section.
    let wall = run(&mut s, "wall", json!({"points": [[1000, 1000], [1000, 9000]], "base_offset": -1000, "height": 4000}))["ids"][0]
        .as_u64()
        .unwrap();
    run(&mut s, "cut_geometry", json!({"target": wall, "cutter": ground}));
    let guid = s.model.guid(ground as crate::model::Id);
    assert_eq!(s.model.elements.get(wall as crate::model::Id).map(|e| e.joined_by().to_vec()), Some(vec![guid]));
    assert!(!crate::view3d::join_voids(&s.model, wall as crate::model::Id, None).is_empty(), "the ground's solids cut it");
    run(&mut s, "uncut_geometry", json!({"target": wall, "cutter": ground}));
    assert_eq!(s.model.elements.get(wall as crate::model::Id).map(|e| e.joined_by().len()), Some(0));
    // What neither way takes says why; a sub-division neither cuts nor is cut on its own.
    let chair = id(&run(&mut s, "component", json!({"family": "Chair", "at": [1500, 1500]})));
    assert!(refused(&mut s, "cut_geometry", json!({"target": chair, "cutter": ground})).contains("a toposolid cuts a wall"));
    assert!(refused(&mut s, "cut_geometry", json!({"target": ground, "cutter": ground})).contains("cannot cut itself"));
    let sub = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": square(1000.0, 2000.0)})));
    assert!(refused(&mut s, "cut_geometry", json!({"target": sub, "cutter": slab})).contains("sub-division"));
    // Deleting the ground takes it out of the wall's list.
    run(&mut s, "cut_geometry", json!({"target": wall, "cutter": ground}));
    run(&mut s, "delete", json!({"ids": [ground]}));
    assert_eq!(s.model.elements.get(wall as crate::model::Id).map(|e| e.joined_by().len()), Some(0));
}

#[test]
fn a_section_box_caps_the_ground_solid_in_its_layers() {
    let mut s = Session::new();
    // A new project's ground: 10 mm of grass over gravel; a box through the middle of it.
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot()})));
    run(&mut s, "section_box", json!({"min": [-1000, -1000, -2000], "max": [5000, 11000, 2000]}));
    let look = crate::graphics::Look::of_3d(&s.model);
    let caps = crate::view3d::CapSource::new(&s.model).caps(&s.model, &look, (50.0, crate::graphics::Detail::Fine));
    // The box's east face at x = 5000 cuts the ground 10 m along and 300 deep: filled, not hollow.
    let face: f64 = caps
        .tris
        .iter()
        .filter(|t| t.owner == ground as crate::model::Id && t.p.iter().all(|p| (p[0] - 5000.0).abs() < 1e-6))
        .map(|t| {
            let [a, b, c] = t.p;
            ((b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1])).abs() / 2.0
        })
        .sum();
    assert!((face - 10000.0 * 300.0).abs() < 10.0, "{face}");
    // Its two layers each in their material's colour, and no seam drawn between the pieces of one layer.
    let colours: std::collections::BTreeSet<(u8, u8, u8)> =
        caps.tris.iter().filter(|t| t.owner == ground as crate::model::Id).map(|t| (t.color.0, t.color.1, t.color.2)).collect();
    assert!(colours.len() >= 2, "{colours:?}");
    let across: Vec<_> = caps
        .lines
        .iter()
        .filter(|(seg, _, owner)| *owner == ground as crate::model::Id && seg.iter().all(|p| (p[0] - 5000.0).abs() < 1e-6))
        .filter(|(seg, _, _)| (seg[0][2] - seg[1][2]).abs() > 1.0 && (seg[0][1] - seg[1][1]).abs() < 1e-6)
        .filter(|(seg, _, _)| seg[0][1] > 1.0 && seg[0][1] < 9999.0)
        .collect();
    assert!(across.is_empty(), "no upright seams inside the cut: {across:?}");
}

/// How much of what the caps of toposolid `ground` outline on the box's face at y = `at` runs upright, by where it stands
/// (mm along x), with the length drawn there.
fn upright(s: &Session, ground: u64, at: f64) -> std::collections::BTreeMap<i64, f64> {
    let look = crate::graphics::Look::of_3d(&s.model);
    let caps = crate::view3d::CapSource::new(&s.model).caps(&s.model, &look, (50.0, crate::graphics::Detail::Fine));
    let mut out = std::collections::BTreeMap::new();
    for ([a, b], _, owner) in &caps.lines {
        if *owner == ground as crate::model::Id && [a, b].iter().all(|p| (p[1] - at).abs() < 1e-6) && (a[0] - b[0]).abs() < 1e-6 {
            *out.entry(a[0].round() as i64).or_insert(0.0) += (a[2] - b[2]).abs();
        }
    }
    out
}

#[test]
fn a_section_box_draws_no_upright_line_across_the_ground_at_an_excavation() {
    let mut s = plain();
    // A pit under a floor 2 m down in the plain 300 mm ground, which is carried down round it; walls dig beside it.
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot()})));
    let slab = floor(&mut s, square(3000.0, 7000.0), -2000.0);
    let walls = run(&mut s, "wall", json!({"points": [[3000, 3000], [3000, 7000]], "base_offset": -2200, "height": 4000}))["ids"].clone();
    run(&mut s, "excavate", json!({"id": ground, "by": [slab], "open": true}));
    run(&mut s, "excavate", json!({"id": ground, "by": [walls[0]]}));
    run(&mut s, "section_box", json!({"min": [-1000, 5000, -4000], "max": [11000, 11000, 2000]}));
    let got = upright(&s, ground, 5000.0);
    // Its own two ends, 300 high, and the pit's sides and those of the earth carried down round it; under the pit nothing.
    let west = *got.keys().rev().find(|x| **x < 3000).expect("the pit's west side");
    let want: Vec<(i64, f64)> = vec![(0, 300.0), (west - 300, 2200.0), (west, 2200.0), (7000, 2200.0), (7300, 2200.0), (10000, 300.0)];
    let near = got.len() == want.len() && got.iter().zip(&want).all(|((x, l), (wx, wl))| x == wx && (l - wl).abs() < 1.0);
    assert!(near, "{got:?} against {want:?}");
}

/// A sloping ground, 3 m up over 20 m, its type's own layers, and a level floor dug into it.
fn floor_in_a_slope(s: &mut Session, open: bool) -> (u64, u64) {
    let points = json!([[0, 0, 0], [20000, 0, 3000], [20000, 20000, 3000], [0, 20000, 0]]);
    let ground = id(&run(s, "toposolid", json!({"boundary": square(0.0, 20000.0), "points": points})));
    let slab = floor(s, square(5000.0, 11000.0), 0.0);
    run(s, "excavate", json!({"id": ground, "by": [slab], "open": open}));
    (ground, slab)
}

#[test]
fn a_layer_of_the_ground_a_section_box_cuts_is_one_cap_however_many_pieces_it_is_in() {
    let mut s = Session::new();
    let (ground, _) = floor_in_a_slope(&mut s, true);
    run(&mut s, "section_box", json!({"min": [-1000, 8000, -5000], "max": [21000, 21000, 6000]}));
    let look = crate::graphics::Look::of_3d(&s.model);
    let caps = crate::view3d::CapSource::new(&s.model).caps(&s.model, &look, (100.0, crate::graphics::Detail::Fine));
    // The card draws an edge between two caps: the ground's grass is one, and its gravel another.
    let mut by_colour: std::collections::BTreeMap<_, std::collections::BTreeSet<u32>> = std::collections::BTreeMap::new();
    let mut pieces = 0;
    for t in caps.tris.iter().filter(|t| t.owner == ground) {
        by_colour.entry((t.color.0, t.color.1, t.color.2)).or_default().insert(t.cap);
        pieces += 1;
    }
    assert!(pieces > 4, "it is cut in pieces: {pieces}");
    assert!(by_colour.len() == 2 && by_colour.values().all(|c| c.len() == 1), "{by_colour:?}");
    let numbers: std::collections::BTreeSet<u32> = by_colour.values().flatten().copied().collect();
    assert_eq!(numbers.len(), 2, "each layer a cap of its own");
    let slab: std::collections::BTreeSet<u32> = caps.tris.iter().filter(|t| t.owner != ground).map(|t| t.cap).collect();
    assert!(!slab.is_empty() && slab.is_disjoint(&numbers));
}

#[test]
fn contours_stop_at_the_edge_of_an_open_pit() {
    // The 1 m contour, at x = 6667, runs through the floor's pit, y 5000 to 11000.
    let across = |s: &Session, ground: u64| {
        let near = |p: &[f64; 3]| (p[0] - 6666.7).abs() < 1.0;
        let own: Vec<(f64, f64)> = crate::view3d::strokes_of(&s.model)
            .into_iter()
            .filter(|l| l.owner == ground && l.ends.iter().all(near))
            .map(|l| (l.ends[0][1].min(l.ends[1][1]), l.ends[0][1].max(l.ends[1][1])))
            .collect();
        let length: f64 = own.iter().map(|(a, b)| b - a).sum();
        (length.round(), own.iter().any(|(a, b)| *a < 10999.0 && *b > 5001.0))
    };
    let mut s = Session::new();
    let (ground, slab) = floor_in_a_slope(&mut s, true);
    assert_eq!(across(&s, ground), (14000.0, false));
    // The ground's own contours, which the command tells, are whole.
    let whole: f64 = crate::site::contours::lines(&s.model, &toposolid_of(&s, ground))
        .iter()
        .filter(|c| (c.z - 1000.0).abs() < 1.0)
        .flat_map(|c| &c.lines)
        .map(|(a, b)| a.dist(*b))
        .sum();
    assert_eq!(whole.round(), 20000.0);
    // Dug under a floor the ground still covers, the top is whole, and so are its lines; and again without the floor.
    run(&mut s, "excavate", json!({"id": ground, "remove": [slab]}));
    assert_eq!(across(&s, ground), (20000.0, true));
    run(&mut s, "modify", json!({"id": slab, "offset": -200}));
    run(&mut s, "excavate", json!({"id": ground, "by": [slab]}));
    assert_eq!(across(&s, ground), (20000.0, true));
}

#[test]
fn a_schedule_tells_what_is_excavated_from_the_ground() {
    let mut s = plain();
    let ground = thick(&mut s);
    let wall = run(&mut s, "wall", json!({"points": [[2000, 5000], [8000, 5000]], "base_offset": -1500, "height": 4500}))["ids"][0].clone();
    let footing = run(&mut s, "strip_footing", json!({"points": [[2000, 5000], [8000, 5000]], "offset": -1500}))["ids"][0].clone();
    run(&mut s, "cut_geometry", json!({"target": ground, "cutter": wall}));
    run(&mut s, "cut_geometry", json!({"target": ground, "cutter": footing}));
    let told = num(&element(&mut s, ground)["excavation_m3"]);
    assert!(told > 1.08, "the wall's 1.5 m and the footing: {told}");
    let table = run(&mut s, "schedule", json!({"category": "toposolid", "fields": ["Name", "Excavation"]}));
    let cell = table["rows"][0][1].to_string();
    assert!(cell.contains(&format!("{told:.2}")[..3]), "{table}");
}

#[test]
fn the_starter_grass_is_a_dark_green_pattern_of_scattered_tufts_in_plan() {
    let mut s = Session::new();
    let grass = s.model.materials["Grass"].clone();
    assert_eq!((grass.surface_pattern.as_deref(), grass.surface_color), (Some("Grass"), Some(crate::model::GRASS_PEN)));
    assert!(grass.surface_image.is_none() && grass.texture.is_some(), "a pattern in plan, its picture in 3D still");
    let pattern = &s.model.fill_patterns["Grass"];
    assert_eq!(pattern.target, crate::fills::Target::Drafting);
    assert!(pattern.lines.len() >= 4 && pattern.lines.iter().all(|l| l.angle == 60.0 && l.dashes.len() == 2), "{pattern:?}");
    // In plan, the ground's top is strokes of that green, with the paper between them.
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot()})));
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 400, height: 400 };
    let rgba = crate::render::rgba(&crate::render::draw(&s.model, 100000, view), None).unwrap();
    let image = rgba.as_chunks::<4>().0;
    let green = image.iter().filter(|p| i32::from(p[1]) > i32::from(p[0]) + 40 && i32::from(p[1]) > i32::from(p[2]) + 40).count();
    let total = image.len();
    assert!(green > total / 100 && green < total / 2, "{green} of {total} pixels are the grass's strokes");
    let _ = ground;
}

/// A wall standing on the ground and past its edge: in plan the wall's cut hides the ground's outline, its contours and its
/// surface where it crosses them, as it hides what lies under it, in its own type's ground (grass in a pattern) and with
/// an image fill.
#[test]
fn a_wall_on_the_ground_hides_its_outline_and_surface_in_plan() {
    for picture in [false, true] {
        let mut s = Session::new();
        let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot()})));
        if picture {
            run(&mut s, "paint", json!({"id": ground, "face": "top", "material": "Gravel"}));
        }
        // From 3 m west of the ground's edge to 5 m into it, across x = 0, where its outline runs north.
        run(&mut s, "wall", json!({"points": [[-3000, 5000], [5000, 5000]]}));
        let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 0.0, cy: 5000.0, width: 400, height: 400 };
        let rgba = crate::render::rgba(&crate::render::draw(&s.model, 100000, view), None).unwrap();
        let image = rgba.as_chunks::<4>().0;
        let at = |q: P2| {
            let (x, y) = view.px(q);
            image[(y.round() as usize) * 400 + x.round() as usize]
        };
        // Along the wall's middle: where it crosses the outline it is filled as it is off the ground and on it.
        let off = at(P2(-1500.0, 5000.0));
        for x in [-40.0, -20.0, 0.0, 20.0, 40.0, 1500.0] {
            assert_eq!(at(P2(x, 5000.0)), off, "picture {picture}: the wall at x = {x} isn't its own fill");
        }
        // The outline is drawn, north and south of the wall.
        let paper = at(P2(-1500.0, 7000.0));
        assert!((0..9).any(|k| at(P2(f64::from(k - 4) * 10.0, 7000.0)) != paper), "picture {picture}: no outline at x = 0");
    }
}

// ---- Contours from a datum (`FloorType::contour_datum`) ----

/// The heights `contours` tells of toposolid `id`: each line's place in the project's z and its height as its datum counts.
fn contour_heights(s: &mut Session, id: u64) -> Vec<(f64, f64)> {
    let r = run(s, "contours", json!({"id": id}));
    r["levels"].as_array().map(|a| a.iter().map(|l| (num(&l["z"]), num(&l["height"]))).collect()).unwrap_or_default()
}

#[test]
fn contours_from_the_survey_point_fall_on_whole_metres_of_shared_elevation() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    // As it comes: every 500 of the file's own heights, each read as it stands.
    assert_eq!(contour_heights(&mut s, ground), vec![(500.0, 500.0), (1000.0, 1000.0), (1500.0, 1500.0)]);
    // The site stands 100.25 m up: counted from the Survey Point, the lines fall on whole half metres of that.
    run(&mut s, "georeference", json!({"height": 100250}));
    run(&mut s, "type", json!({"category": "toposolid", "name": "Generic - 300mm", "contour_datum": {"origin": "survey"}}));
    assert_eq!(contour_heights(&mut s, ground), vec![(250.0, 100500.0), (750.0, 101000.0), (1250.0, 101500.0), (1750.0, 102000.0)]);
    // From 100 mm over the level, with the toposolid on a level 3 m up: its own heights again, less the 100.
    run(&mut s, "type", json!({"category": "toposolid", "name": "Generic - 300mm", "contour_datum": {"origin": "level", "at": 100}}));
    assert_eq!(contour_heights(&mut s, ground), vec![(100.0, 0.0), (600.0, 500.0), (1100.0, 1000.0), (1600.0, 1500.0)]);
    // A Contour Display's rows name heights of the datum too.
    let rows = json!([{"start": 0, "stop": 1000, "interval": 1000}]);
    run(&mut s, "type", json!({"category": "toposolid", "name": "Generic - 300mm", "contours": rows}));
    assert_eq!(contour_heights(&mut s, ground), vec![(100.0, 0.0), (1100.0, 1000.0)]);
    // The type keeps its datum when something else of it is set, and says it; an origin it does not know is refused.
    let t = run(&mut s, "type", json!({"category": "toposolid", "name": "Generic - 300mm", "thickness": 300}));
    assert_eq!(t["type"]["contour_datum"], json!({"origin": "level", "at": 100.0}), "{t}");
    let odd = json!({"category": "toposolid", "name": "Generic - 300mm", "contour_datum": {"origin": "moon"}});
    assert!(refused(&mut s, "type", odd).contains("`contour_datum`"));
    // From the Project Base Point, moved 2 m up.
    run(&mut s, "type", json!({"category": "toposolid", "name": "Generic - 300mm", "contours": [], "contour_datum": {"origin": "base"}}));
    s.model_mut().coordinates.base[2] = 2200.0;
    assert_eq!(contour_heights(&mut s, ground), vec![(200.0, -2000.0), (700.0, -1500.0), (1200.0, -1000.0), (1700.0, -500.0)]);
}

#[test]
fn labels_print_the_datums_height() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    run(&mut s, "georeference", json!({"height": 100250}));
    run(&mut s, "type", json!({"category": "toposolid", "name": "Generic - 300mm", "contour_datum": {"origin": "survey"}}));
    run(&mut s, "label_contours", json!({"id": ground, "from": [500, 5000], "to": [9500, 5000]}));
    let r = run(&mut s, "contours", json!({"id": ground}));
    let read: Vec<(f64, f64)> = r["labels"].as_array().unwrap().iter().map(|l| (num(&l["z"]), num(&l["height"]))).collect();
    assert_eq!(read, vec![(250.0, 100500.0), (750.0, 101000.0), (1250.0, 101500.0), (1750.0, 102000.0)], "{r}");
    assert_eq!(r["datum"], json!(-100250.0), "{r}");
    // The plan letters the shared elevation, not the file's own height: the drawing's text strokes differ from the ones
    // the same labels make counted from the file's zero.
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800 };
    let lettered = |s: &Session| crate::render::draw(&s.model, 100000, view).prims.len();
    let shared = lettered(&s);
    run(&mut s, "type", json!({"category": "toposolid", "name": "Generic - 300mm", "contour_datum": {"origin": "internal"}}));
    assert_ne!(lettered(&s), shared, "six figures of shared elevation are more strokes than three or four of the file's own");
}

// ---- Create from Import's outlier filter (`site::import::outliers`) ----

/// A survey of a gentle slope every metre over 12 m by 12 m, as a points file's text in metres, with `extra` lines after.
fn sloping_text(extra: &str) -> String {
    let mut text = String::new();
    for i in 0..=12 {
        for j in 0..=12 {
            text.push_str(&format!("{i} {j} {:.3}\n", 0.02 * f64::from(i) + 0.01 * f64::from(j)));
        }
    }
    text.push_str(extra);
    text
}

#[test]
fn a_spike_in_a_flat_survey_is_dropped_and_reported() {
    let mut s = plain();
    // One point 4 m up in the middle of a square, and one 3 m down: a spike and a hole.
    let text = sloping_text("5.5 5.5 4.2\n8.5 2.5 -3.0\n");
    let p = json!({"text": text, "position": "origin", "outliers": {}});
    let r = run(&mut s, "toposolid_import", p);
    assert_eq!(r["outliers"]["count"], 2, "{r}");
    let dropped: Vec<(Value, f64, f64)> =
        r["outliers"]["dropped"].as_array().unwrap().iter().map(|d| (d["at"].clone(), num(&d["z"]), num(&d["median"]))).collect();
    assert!(dropped.contains(&(json!([5500.0, 5500.0]), 4200.0, 155.0)), "{dropped:?}");
    assert!(dropped.iter().any(|(at, z, _)| at == &json!([8500.0, 2500.0]) && *z == -3000.0), "{dropped:?}");
    // The ground is the slope alone: nowhere over its highest corner, nowhere under its lowest.
    assert_eq!(r["top"], json!([0.0, 360.0]), "{r}");
    assert_eq!(r["points"], 169, "{r}");
}

#[test]
fn a_real_ridge_is_kept() {
    // A ridge a metre high along x = 6.5 m, surveyed along its crest as closely as the ground beside it: each crest
    // point has a neighbour at its own height, the two at its ends too, so none of them stands alone.
    let mut ridge = String::new();
    for j in 0..=12 {
        ridge.push_str(&format!("6.5 {j} 1.2\n"));
    }
    let mut s = plain();
    let r = run(&mut s, "toposolid_import", json!({"text": sloping_text(&ridge), "position": "origin", "outliers": true}));
    assert_eq!((r["outliers"]["count"].clone(), r["points"].clone()), (json!(0), json!(182)), "{r}");
    assert_eq!(r["top"][1], 1200.0, "{r}");
    // A tighter sigma still keeps it, and a spike beside it still goes.
    let mut s = plain();
    let text = sloping_text(&format!("{ridge}2.5 2.5 3.0\n"));
    let r = run(&mut s, "toposolid_import", json!({"text": text, "position": "origin", "outliers": {"k": 6, "sigma": 2}}));
    assert_eq!(r["outliers"]["count"], 1, "{r}");
    assert_eq!(r["outliers"]["dropped"][0]["at"], json!([2500.0, 2500.0]), "{r}");
}

#[test]
fn outliers_null_keeps_everything() {
    let text = sloping_text("5.5 5.5 4.2\n");
    for keep in [json!(null), json!(false)] {
        let mut s = plain();
        let r = run(&mut s, "toposolid_import", json!({"text": text, "position": "origin", "outliers": keep}));
        assert!(r["outliers"].is_null() && r["points"] == 170 && r["top"][1] == 4200.0, "{r}");
    }
    // Left out, the same: a script written before the filter imports what it did.
    let mut s = plain();
    let r = run(&mut s, "toposolid_import", json!({"text": text, "position": "origin"}));
    assert!(r["outliers"].is_null() && r["points"] == 170, "{r}");
    let no = |s: &mut Session, o: Value| refused(s, "toposolid_import", json!({"text": text, "position": "origin", "outliers": o}));
    assert!(no(&mut s, json!({"k": 2})).contains("`k`"));
    assert!(no(&mut s, json!({"sigma": 0})).contains("`sigma`"));
    assert!(no(&mut s, json!({"spread": 3})).contains("`outliers` is"));
    assert!(no(&mut s, json!(7)).contains("`outliers` is"));
    // Too few points to hold one against its neighbours: none is dropped.
    assert!(crate::site::import::outliers(&[[0.0, 0.0, 0.0], [1000.0, 0.0, 9000.0], [0.0, 1000.0, 0.0]], 8, 3.0).is_empty());
}

// ---- Earthworks: Graded Region, Cut and Fill, a flat bottom (`site::graded`, `site::cutfill`) ----

/// A flat ground over the plot, and its graded region tilted to `0.2 x - 1000`: a metre down along x = 0, a metre up
/// along x = 10 m. The existing and the proposed.
fn tilted(s: &mut Session) -> (u64, u64) {
    let existing = id(&run(s, "toposolid", json!({"boundary": plot()})));
    let proposed = id(&run(s, "graded_region", json!({"id": existing})));
    for (x, y, z) in [(0, 0, -1000), (0, 10000, -1000), (10000, 0, 1000), (10000, 10000, 1000)] {
        run(s, "add_point", json!({"id": proposed, "at": [x, y], "z": z, "absolute": true}));
    }
    (existing, proposed)
}

fn cut_fill_of(s: &Session, id: u64) -> crate::site::cutfill::CutFill {
    crate::site::cutfill::of(&s.model, &toposolid_of(s, id)).expect("a graded region")
}

#[test]
fn graded_region_demolishes_the_ground_and_makes_a_proposed_copy_in_this_phase() {
    let mut s = plain();
    let ground = survey(&mut s);
    let sub = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": square(1000.0, 3000.0), "offset": 50})));
    run(&mut s, "label_contours", json!({"id": ground, "from": [500, 5000], "to": [9500, 5000]}));
    let r = run(&mut s, "graded_region", json!({"id": ground}));
    // With no phase set, the one after the ground's that is not Demolition: New Construction.
    assert_eq!((r["existing"].clone(), r["phase"].clone()), (json!(ground), json!("New Construction")), "{r}");
    let proposed = id(&r);
    let (old, new) = (toposolid_of(&s, ground), toposolid_of(&s, proposed));
    assert_eq!(old.params.get("Phase Demolished"), Some(&json!("New Construction")));
    assert_eq!((new.params.get("Phase Created"), new.params.get("Phase Demolished")), (Some(&json!("New Construction")), None));
    assert_eq!(new.graded_from, Some(s.model.guid(ground as crate::model::Id)));
    // The copy is the ground over again: its outline, its points, its labels, each part with an id of its own.
    assert_eq!((&new.boundary, new.shape.points.len(), new.labels.len()), (&old.boundary, old.shape.points.len(), 1));
    assert!(new.shape.points.iter().zip(&old.shape.points).all(|(a, b)| (a.at, a.z) == (b.at, b.z) && a.id != b.id && a.guid != b.guid));
    assert_ne!((new.labels[0].id, &new.name), (old.labels[0].id, &old.name));
    // Its sub-division is copied onto it, and the old one comes down with the old ground.
    let copy = r["subdivisions"][0].as_u64().unwrap();
    assert_eq!(toposolid_of(&s, copy).host, Some(s.model.guid(proposed as crate::model::Id)));
    assert_eq!(toposolid_of(&s, sub).params.get("Phase Demolished"), Some(&json!("New Construction")));
    assert_eq!(element(&mut s, proposed)["graded_from"], json!(ground));
    // One Undo takes the copy back and stands the ground up again.
    run(&mut s, "undo", json!({}));
    assert!(!toposolid_of(&s, ground).params.contains_key("Phase Demolished"));
    assert_eq!(run(&mut s, "elements", json!({"category": "toposolid"}))["elements"].as_array().map(Vec::len), Some(2));
    // In the phase the session works in, when it has one; or the one named.
    run(&mut s, "phase", json!({"name": "Landscape"}));
    run(&mut s, "phase", json!({"now": "Landscape"}));
    assert_eq!(run(&mut s, "graded_region", json!({"id": ground}))["phase"], "Landscape");
    run(&mut s, "undo", json!({}));
    assert_eq!(run(&mut s, "graded_region", json!({"id": ground, "phase": "New Construction"}))["phase"], "New Construction");
}

#[test]
fn a_second_graded_region_is_refused() {
    let mut s = plain();
    let ground = survey(&mut s);
    let sub = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": square(1000.0, 3000.0)})));
    let no = |s: &mut Session, p: Value| refused(s, "graded_region", p);
    assert!(no(&mut s, json!({"id": sub})).contains("grade the toposolid it divides"));
    assert!(no(&mut s, json!({"id": ground, "phase": "Existing"})).contains("needs a phase after the ground's"));
    assert!(no(&mut s, json!({"id": ground, "phase": "Later"})).contains("no phase `Later`"));
    let proposed = id(&run(&mut s, "graded_region", json!({"id": ground})));
    assert!(no(&mut s, json!({"id": ground})).contains(&format!("is already graded by {proposed}: edit {proposed}")));
    assert!(no(&mut s, json!({"id": proposed})).contains("is itself the graded region"));
    // With only Demolition after the ground's, there is no phase for the proposed ground.
    let mut s = plain();
    let ground = survey(&mut s);
    run(&mut s, "phase", json!({"name": "New Construction", "delete": true}));
    assert!(refused(&mut s, "graded_region", json!({"id": ground})).contains("needs a phase after the ground's"));
    // A file may not chain them, nor grade into the ground's own phase.
    let mut s = plain();
    let (existing, proposed) = tilted(&mut s);
    let chained = refused(&mut s, "modify", json!({"id": existing, "graded_from": proposed}));
    assert!(chained.contains("itself a graded region") || chained.contains("phase must come after"), "{chained}");
    let same = refused(&mut s, "modify", json!({"id": proposed, "params": {"Phase Created": "Existing"}}));
    assert!(same.contains("phase must come after"), "{same}");
}

#[test]
fn deleting_the_proposed_restores_nothing_but_leaves_the_existing_demolished() {
    let mut s = plain();
    let (existing, proposed) = tilted(&mut s);
    run(&mut s, "delete", json!({"ids": [proposed]}));
    // As Revit does: the existing ground stays demolished; its Phase Demolished is the user's to set back.
    assert_eq!(toposolid_of(&s, existing).params.get("Phase Demolished"), Some(&json!("New Construction")));
    run(&mut s, "undo", json!({}));
    // Deleting the existing one leaves the proposed a ground of its own, graded from nothing.
    run(&mut s, "delete", json!({"ids": [existing]}));
    assert_eq!(toposolid_of(&s, proposed).graded_from, None);
    assert!(refused(&mut s, "cut_fill", json!({"id": proposed})).contains("graded from nothing"));
}

#[test]
fn cut_and_fill_of_a_tilted_plane_against_a_flat_one_is_exact() {
    let mut s = plain();
    let (existing, proposed) = tilted(&mut s);
    // A wedge each way: half the plot, a metre at its deep end. 25 m³ cut, 25 m³ fill.
    let r = cut_fill_of(&s, proposed);
    let wedge = 0.5 * 5000.0 * 1000.0 * 10000.0;
    assert!((r.cut - wedge).abs() <= wedge * 1e-9 && (r.fill - wedge).abs() <= wedge * 1e-9, "{r:?}");
    assert!((r.area - 1.0e8).abs() < 1e-3 && r.outside == 0.0, "{r:?}");
    let told = run(&mut s, "cut_fill", json!({"id": proposed}));
    assert_eq!(
        told,
        json!({"id": proposed, "existing": existing, "cut_m3": 25.0, "fill_m3": 25.0, "net_m3": 0.0, "area_m2": 100.0, "outside_m2": 0.0})
    );
    // Raised 500 all over: the line where they meet moves to x = 2.5 m.
    run(&mut s, "modify", json!({"id": proposed, "offset": 500}));
    let r = cut_fill_of(&s, proposed);
    let (cut, fill) = (0.5 * 2500.0 * 500.0 * 10000.0, 0.5 * 7500.0 * 1500.0 * 10000.0);
    assert!((r.cut - cut).abs() <= cut * 1e-9 && (r.fill - fill).abs() <= fill * 1e-9, "{r:?}");
    assert!(refused(&mut s, "cut_fill", json!({"id": existing})).contains("graded from nothing"));
}

#[test]
fn cut_fill_does_not_change_when_the_type_thickness_changes() {
    let mut s = plain();
    let (_, proposed) = tilted(&mut s);
    let before = cut_fill_of(&s, proposed);
    run(&mut s, "type", json!({"category": "toposolid", "name": "Generic - 300mm", "thickness": 2400}));
    assert_eq!(cut_fill_of(&s, proposed), before);
    // Nor with a variable layer, nor a flat bottom: the tops are what they were.
    layered(&mut s, true);
    run(&mut s, "modify", json!({"id": proposed, "type": "Layered", "flat_bottom": -5000}));
    assert_eq!(cut_fill_of(&s, proposed), before);
}

#[test]
fn cut_fill_follows_a_boundary_edit_exactly() {
    let mut s = plain();
    let (_, proposed) = tilted(&mut s);
    // The proposed ground kept to its low half: the cut alone, all of it.
    let ring = |x0: f64| json!([[[x0, 0], [5000, 0]], [[5000, 0], [5000, 10000]], [[5000, 10000], [x0, 10000]], [[x0, 10000], [x0, 0]]]);
    run(&mut s, "edit_boundary", json!({"id": proposed, "sketch": ring(0.0)}));
    let r = cut_fill_of(&s, proposed);
    let wedge = 0.5 * 5000.0 * 1000.0 * 10000.0;
    assert!((r.cut - wedge).abs() <= wedge * 1e-9 && r.fill.abs() < 1e-3, "{r:?}");
    assert!((r.area - 5.0e7).abs() < 1e-3 && r.outside == 0.0, "{r:?}");
    // Carried 2 m past the existing ground's edge: what lies past it is neither cut nor fill, and is said.
    run(&mut s, "edit_boundary", json!({"id": proposed, "sketch": ring(-2000.0)}));
    let r = cut_fill_of(&s, proposed);
    assert!((r.outside - 2.0e7).abs() < 1e-3 && (r.area - 5.0e7).abs() < 1e-3, "{r:?}");
    assert_eq!(run(&mut s, "cut_fill", json!({"id": proposed}))["outside_m2"], json!(20.0));
}

#[test]
fn cut_and_fill_cancel_for_identical_surfaces() {
    let mut s = plain();
    let ground = survey(&mut s);
    let proposed = id(&run(&mut s, "graded_region", json!({"id": ground})));
    let r = cut_fill_of(&s, proposed);
    assert_eq!((r.cut, r.fill, r.outside), (0.0, 0.0, 0.0), "{r:?}");
    assert!((r.area - 1.0e8).abs() < 1e-3);
    // One point lowered 300: a cut, and no fill.
    run(&mut s, "add_point", json!({"id": proposed, "at": [5000, 5000], "offset": -300}));
    let r = cut_fill_of(&s, proposed);
    assert!(r.cut > 0.0 && r.fill == 0.0, "{r:?}");
}

#[test]
fn schedule_shows_cut_fill_and_net() {
    let mut s = plain();
    let (_, proposed) = tilted(&mut s);
    run(&mut s, "modify", json!({"id": proposed, "offset": 500}));
    let r =
        run(&mut s, "schedule", json!({"name": "Earthworks", "category": "toposolid", "fields": ["Name", "Cut", "Fill", "Net Cut/Fill"]}));
    assert_eq!(r["columns"], json!(["Name", "Cut (m³)", "Fill (m³)", "Net Cut/Fill (m³)"]), "{r}");
    let rows: Vec<Value> = r["rows"].as_array().cloned().unwrap_or_default();
    let name = toposolid_of(&s, proposed).name;
    let row = rows.iter().find(|row| row[0] == json!(name)).unwrap_or_else(|| panic!("no row of {name}: {r}"));
    // 6.25 m³ cut, 56.25 m³ fill, 50 m³ brought in.
    assert_eq!((row[1].clone(), row[2].clone(), row[3].clone()), (json!(6.25), json!(56.25), json!(50.0)), "{r}");
    let e = element(&mut s, proposed);
    assert_eq!((e["cut_m3"].clone(), e["fill_m3"].clone(), e["net_cut_fill_m3"].clone()), (json!(6.25), json!(56.25), json!(50.0)), "{e}");
}

#[test]
fn a_flat_bottom_makes_the_volume_top_minus_plane() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    assert_eq!(volume(&mut s, ground), 30.0);
    // Its bottom level, 2 m under the level: from there up to the slope (0.2 x, a metre high on the mean).
    run(&mut s, "modify", json!({"id": ground, "flat_bottom": -2000}));
    assert_eq!((volume(&mut s, ground), heights(&s, ground)), (300.0, (-2000.0, 2000.0)));
    assert_eq!(num(&element(&mut s, ground)["thickness"]), 300.0, "its Thickness is its type's still");
    let t = toposolid_of(&s, ground);
    assert!(s.model.toposolid_slabs(&t).iter().all(|slab| slab.ring.iter().all(|q| slab.bottom.at(*q) == -2000.0)));
    // Taken away, its bottom follows its top again.
    run(&mut s, "modify", json!({"id": ground, "flat_bottom": null}));
    assert_eq!((volume(&mut s, ground), heights(&s, ground)), (30.0, (-300.0, 2000.0)));
    // A sub-division has none of its own.
    let sub = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": square(2000.0, 4000.0)})));
    assert!(refused(&mut s, "modify", json!({"id": sub, "flat_bottom": -500})).contains("give that the flat bottom"));
}

#[test]
fn the_type_thickness_is_the_minimum_where_the_top_dips() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    // The bottom at 700: the slope is over 1000 (its 300 thick and more) only east of x = 5 m. West of there the
    // bottom drops to keep the type's 300 under the top.
    run(&mut s, "modify", json!({"id": ground, "flat_bottom": 700}));
    let t = toposolid_of(&s, ground);
    let at = |x: f64| {
        let q = P2(x, 5000.0);
        let slab = s.model.toposolid_slabs(&t).into_iter().find(|slab| crate::geom::contains(&slab.ring, q)).unwrap();
        (slab.bottom.at(q), slab.top.at(q))
    };
    assert_eq!((at(2000.0), at(8000.0)), ((100.0, 400.0), (700.0, 1600.0)));
    // 50 m² at 300, and 50 m² from 700 up to a mean of 1500.
    let exact = 5.0e7 * 300.0 + 5.0e7 * 800.0;
    assert!((s.model.toposolid_volume(&t) - exact).abs() < 1.0, "{}", s.model.toposolid_volume(&t));
    assert_eq!(heights(&s, ground), (-300.0, 2000.0));
}

// ---- Every view: sections, elevations and other levels' plans (`render.rs`) ----

/// A ridge over the plot: its top `2000 - 0.4 |x - 5000|`, two metres up along x = 5 m, level along its edges.
fn ridge(s: &mut Session, type_name: &str) -> u64 {
    let points = json!([[0, 0, 0], [0, 10000, 0], [5000, 0, 2000], [5000, 10000, 2000], [10000, 0, 0], [10000, 10000, 0]]);
    id(&run(s, "toposolid", json!({"boundary": plot(), "points": points, "type": type_name})))
}

/// A toposolid type of two layers: 100 of `top` over 500 of `under`.
fn two_layers(s: &mut Session, top: &str, under: &str) {
    let layers = json!([
        {"function": "finish", "material": top, "thickness": 100},
        {"function": "structure", "material": under, "thickness": 500},
    ]);
    run(s, "type", json!({"category": "toposolid", "name": "Two", "layers": layers}));
}

/// The lines a section's drawing has of element `id`, in the part `part`, as pixel pairs.
fn lines_of(d: &crate::render::Drawing, id: u64, part: crate::render::Part) -> Vec<Vec<(f32, f32)>> {
    d.prims
        .iter()
        .enumerate()
        .filter(|(i, _)| d.owners.get(*i) == Some(&Some(id as crate::model::Id)) && d.parts.get(*i) == Some(&part))
        .filter_map(|(_, p)| match p {
            crate::render::Prim::Line { pts, .. } => Some(pts.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_section_through_a_hump_draws_its_profile_and_layers() {
    let mut s = plain();
    run(&mut s, "material", json!({"name": "Topsoil", "color": [120, 90, 60]}));
    two_layers(&mut s, "Topsoil", "Concrete");
    let ground = ridge(&mut s, "Two");
    let sec = id(&run(&mut s, "section", json!({"start": [-1000, 4000], "end": [11000, 4000]})));
    let view = crate::render::section_fit(&s.model, sec, 1600, 800);
    let d = crate::render::section(&s.model, sec, view);
    let top = |x: f64| 2000.0 - 0.4 * (x - 5000.0).abs();
    // Along the line the cut is the ground under its top and over its bottom, 600 under: at twenty places, a pixel
    // inside its top is the ground's, a pixel over it no one's.
    let px = 1.0 / view.scale;
    let at = |x: f64, z: f64| d.pick(view.px(P2(x + 1000.0, z)), 0.5);
    for k in 0..20 {
        let x = 300.0 + 480.0 * f64::from(k);
        assert_eq!(at(x, top(x) - 2.0 * px), Some(ground), "under the top at {x}");
        assert_eq!(at(x, top(x) + 3.0 * px), None, "over the top at {x}");
        assert_eq!(at(x, top(x) - 600.0 + 2.0 * px), Some(ground), "over the bottom at {x}");
        assert_eq!(at(x, top(x) - 600.0 - 3.0 * px), None, "under the bottom at {x}");
    }
    // Between its two layers a thin line, 100 under the top all along, on both slopes.
    let seams = lines_of(&d, ground, crate::render::Part::Pattern);
    let on_seam = |x: f64| {
        let want = view.px(P2(x + 1000.0, top(x) - 100.0));
        seams.iter().any(|l| {
            l.windows(2).any(|w| {
                let (a, b) = (w[0], w[1]);
                let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
                let slope = if (b.0 - a.0).abs() > 1e-3 { (b.1 - a.1) / (b.0 - a.0) } else { 0.0 };
                (lo - 0.5..=hi + 0.5).contains(&want.0) && (a.1 + slope * (want.0 - a.0) - want.1).abs() <= 1.0
            })
        })
    };
    assert!(on_seam(1500.0) && on_seam(4000.0) && on_seam(6500.0) && on_seam(9000.0), "{} lines", seams.len());
    // In a coarse view the cut is filled as one, no layer drawn.
    run(&mut s, "detail", json!({"view": sec, "detail": "coarse"}));
    let d = crate::render::section(&s.model, sec, view);
    assert!(lines_of(&d, ground, crate::render::Part::Pattern).is_empty());
    assert_eq!(d.pick(view.px(P2(4000.0, 1000.0)), 0.5), Some(ground));
}

#[test]
fn a_section_draws_fill_under_a_floor_in_the_structural_layers() {
    let mut s = plain();
    // A finish of 100 over two structural layers of 200: the fill under the floor, 500 deep, is the two, the seam between
    // them 200 under its top; the finish's seam (100 under a top) shows only in the ground as it lay.
    let layers = json!([
        {"function": "finish", "material": "Grass", "thickness": 100},
        {"function": "structure", "material": "Gravel", "thickness": 200},
        {"function": "structure", "material": "Concrete", "thickness": 200},
    ]);
    run(&mut s, "type", json!({"category": "toposolid", "name": "Three", "layers": layers}));
    let ground = id(&run(&mut s, "toposolid", json!({"type": "Three", "boundary": plot()})));
    let slab = floor(&mut s, square(3000.0, 7000.0), 700.0);
    run(&mut s, "excavate", json!({"id": ground, "by": [slab], "fill": true}));
    let sec = id(&run(&mut s, "section", json!({"start": [-1000, 5000], "end": [11000, 5000]})));
    let view = crate::render::section_fit(&s.model, sec, 1600, 800);
    let d = crate::render::section(&s.model, sec, view);
    let seams = lines_of(&d, ground, crate::render::Part::Pattern);
    let on_seam = |x: f64, z: f64| {
        let want = view.px(P2(x + 1000.0, z));
        seams.iter().any(|l| {
            l.windows(2).any(|w| {
                let (a, b) = (w[0], w[1]);
                let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
                (lo - 0.5..=hi + 0.5).contains(&want.0) && (a.1 - want.1).abs() <= 1.0 && (b.1 - want.1).abs() <= 1.0
            })
        })
    };
    // Under the floor: the fill's seam 300 up, no finish's seam 400 up; the ground's own under it, 100 under its top.
    assert!(on_seam(5000.0, 300.0), "no seam in the fill: {seams:?}");
    assert!(!on_seam(5000.0, 400.0), "a finish in the fill");
    assert!(on_seam(5000.0, -100.0) && on_seam(1500.0, -100.0), "the ground's own seam");
}

#[test]
fn the_cut_pattern_is_continuous_across_a_fold() {
    let mut s = plain();
    run(&mut s, "material", json!({"name": "Hatched", "color": [120, 90, 60], "cut": "diagonal"}));
    two_layers(&mut s, "Hatched", "Hatched");
    let ground = ridge(&mut s, "Two");
    let sec = id(&run(&mut s, "section", json!({"start": [-1000, 4000], "end": [11000, 4000]})));
    let view = crate::render::section_fit(&s.model, sec, 1600, 800);
    let d = crate::render::section(&s.model, sec, view);
    // The hatch's lines all run one way, and each lies on one of a family of parallels a constant gap apart, whichever
    // side of the ridge it is on: the pattern is laid in the view's frame, not each piece's.
    let hatch: Vec<((f32, f32), (f32, f32))> = lines_of(&d, ground, crate::render::Part::Pattern)
        .into_iter()
        .filter(|l| l.len() == 2 && (l[1].0 - l[0].0).abs() > 0.5)
        // The hatch's, not the seam between the layers, which runs with the slope (0.4).
        .filter(|l| (0.8..1.25).contains(&f64::from(((l[1].1 - l[0].1) / (l[1].0 - l[0].0)).abs())))
        .map(|l| (l[0], l[1]))
        .collect();
    assert!(hatch.len() > 40, "{} hatch lines", hatch.len());
    let slope = |(a, b): &((f32, f32), (f32, f32))| f64::from((b.1 - a.1) / (b.0 - a.0));
    let way = slope(&hatch[0]);
    assert!(hatch.iter().all(|l| (slope(l) - way).abs() < 0.02), "all one way");
    // Each line's place across the hatch: its intercept. Sorted, the gaps between neighbours are whole numbers of one gap.
    let mut across: Vec<f64> = hatch.iter().map(|(a, _)| f64::from(a.1) - way * f64::from(a.0)).collect();
    across.sort_by(f64::total_cmp);
    across.dedup_by(|a, b| (*a - *b).abs() < 0.2);
    let gaps: Vec<f64> = across.windows(2).map(|w| w[1] - w[0]).collect();
    let gap = gaps.iter().copied().fold(f64::INFINITY, f64::min);
    assert!(gap > 1.0, "{gap}");
    for g in &gaps {
        let n = (g / gap).round();
        assert!((g - n * gap).abs() < 0.35, "a gap of {g} px among gaps of {gap} px: the hatch breaks its step");
    }
    // Lines of both slopes of the ridge are among them: left of the ridge and right of it.
    let ridge_px = f64::from(view.px(P2(6000.0, 0.0)).0);
    assert!(hatch.iter().any(|(a, _)| f64::from(a.0) < ridge_px - 20.0) && hatch.iter().any(|(a, _)| f64::from(a.0) > ridge_px + 20.0));
}

#[test]
fn a_plan_cutting_through_the_ground_draws_the_cut_outline() {
    let mut s = plain();
    let ground = ridge(&mut s, "Generic - 300mm");
    // A level 500 up: its plan cuts 1200 over it, at 1700, through the ridge (2 m): the ground over 1700 is cut, a strip
    // 750 either side of the ridge line.
    let mid = id(&run(&mut s, "level", json!({"name": "Mid", "elevation": 500})));
    let cut = s.model.plan_range(mid as crate::model::Id).cut;
    assert_eq!(cut, 1700.0);
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800 };
    let d = crate::render::draw(&s.model, mid as crate::model::Id, view);
    let own = |i: usize| d.owners.get(i) == Some(&Some(ground as crate::model::Id));
    let cut_fills = d
        .prims
        .iter()
        .enumerate()
        .filter(|(i, p)| own(*i) && d.parts[*i] == crate::render::Part::Cut && matches!(p, crate::render::Prim::Fill { .. }))
        .count();
    assert!(cut_fills >= 1, "the ground over the cut plane is filled as cut");
    // Its edges: the two lines where the top comes through the plane, at x = 4250 and x = 5750, the whole plot long.
    let edges = lines_of(&d, ground, crate::render::Part::Cut);
    let xs: Vec<f64> = edges.iter().map(|l| f64::from(l[0].0)).collect();
    let (west, east) = (f64::from(view.px(P2(4250.0, 0.0)).0), f64::from(view.px(P2(5750.0, 0.0)).0));
    assert!(xs.iter().any(|x| (x - west).abs() < 0.6) && xs.iter().any(|x| (x - east).abs() < 0.6), "{xs:?} for {west} and {east}");
    assert!(edges.iter().all(|l| (l[0].0 - l[1].0).abs() < 0.01), "each runs along the ridge");
    // In the strip a click picks the ground; a plan of a level over the ridge altogether does not see it cut.
    assert_eq!(d.pick(view.px(P2(5000.0, 5000.0)), 1.0), Some(ground));
    let over = id(&run(&mut s, "level", json!({"name": "Over", "elevation": 2500})));
    let d = crate::render::draw(&s.model, over as crate::model::Id, view);
    assert!(lines_of(&d, ground, crate::render::Part::Cut).is_empty());
    // Its own level's plan draws it whole, as before: no cut there.
    let d = crate::render::draw(&s.model, 100000, view);
    assert!(lines_of(&d, ground, crate::render::Part::Cut).is_empty());
}

#[test]
fn elevations_show_the_top_silhouette() {
    let mut s = plain();
    let ground = ridge(&mut s, "Generic - 300mm");
    // A line south of the ground, looking north at it: nothing of it is cut, and its outline is its silhouette.
    let sec = id(&run(&mut s, "section", json!({"start": [-1000, -3000], "end": [11000, -3000]})));
    let view = crate::render::section_fit(&s.model, sec, 1600, 800);
    let d = crate::render::section(&s.model, sec, view);
    assert!(lines_of(&d, ground, crate::render::Part::Cut).is_empty());
    assert!(d.prims.iter().zip(&d.owners).all(|(p, o)| *o != Some(ground) || !matches!(p, crate::render::Prim::Fill { .. })), "no cut");
    // What lies beyond the line is the view's picture: under the ridge's top it is the ground, over it nothing.
    let (cam, clip) = crate::render::section_camera(&s.model, sec, view).unwrap();
    let image = crate::view3d::Scene::new(&s.model).cut(&cam, &clip, &[]);
    let top = |x: f64| 2000.0 - 0.4 * (x - 5000.0).abs();
    let px = 1.0 / view.scale;
    let seen = |x: f64, z: f64| {
        let p = view.px(P2(x + 1000.0, z));
        image.pick(f64::from(p.0), f64::from(p.1))
    };
    for k in 0..20 {
        let x = 300.0 + 480.0 * f64::from(k);
        assert_eq!(seen(x, top(x) - 3.0 * px), Some(ground), "under the silhouette at {x}");
        assert_eq!(seen(x, top(x) + 3.0 * px), None, "over the silhouette at {x}");
        assert_eq!(seen(x, top(x) - 300.0 + 3.0 * px), Some(ground), "its side, down to its bottom, at {x}");
        assert_eq!(seen(x, top(x) - 300.0 - 3.0 * px), None, "under its bottom at {x}");
    }
}

// ---- Hosting on the ground (`hosting.rs`, `walls.rs`, `railings.rs`) ----

/// A chair standing on toposolid `ground` at `at`.
fn chair_on(s: &mut Session, ground: u64, at: [f64; 2]) -> u64 {
    id(&run(s, "component", json!({"family": "Chair", "at": at, "host": {"face": {"element": ground, "face": "top"}}})))
}

/// A component's height over its level, as `elements` tells it, to the hundredth of a millimetre.
fn stands_at(s: &mut Session, id: u64) -> f64 {
    let all = run(s, "elements", json!({"category": "component"}));
    let z = all["elements"].as_array().and_then(|a| a.iter().find(|e| e["id"] == id).map(|e| num(&e["offset"]))).unwrap_or(f64::NAN);
    (z * 100.0).round() / 100.0
}

#[test]
fn a_component_on_a_toposolid_stands_on_its_top_and_moves_with_a_shape_edit() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    let chair = chair_on(&mut s, ground, [5000.0, 5000.0]);
    // On the slope (0.2 x), and upright: a chair is always vertical.
    assert_eq!(stands_at(&mut s, chair), 1000.0);
    // The ground raised under it: a point 400 over the top there. The chair rises with it.
    run(&mut s, "add_point", json!({"id": ground, "at": [5000, 5000], "offset": 400}));
    assert_eq!(stands_at(&mut s, chair), 1400.0);
    // The whole ground lifted, it is lifted; moved in plan, it finds the ground under its new place.
    run(&mut s, "modify", json!({"id": ground, "offset": 250}));
    assert_eq!(stands_at(&mut s, chair), 1650.0);
    // Half way from the raised point (1400) to the corner (2000), and the 250.
    run(&mut s, "move", json!({"ids": [chair], "by": [2500, 2500]}));
    assert_eq!(stands_at(&mut s, chair), 1950.0);
    // Only its top hosts; a toposolid has no underside to hang from.
    let under = json!({"family": "Chair", "at": [1000, 1000], "host": {"face": {"element": ground, "face": "bottom"}}});
    assert!(refused(&mut s, "component", under).contains("bottom"));
    // Its work plane says what it stands on.
    let c = match s.model.elements.get(chair as crate::model::Id) {
        Some(Element::Component(c)) => c.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(s.model.work_plane_name(&c), "Toposolid : Generic - 300mm : Top");
}

#[test]
fn a_component_stays_hosted_when_the_ground_is_sub_divided_and_rises_with_the_sub_division() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    let (on_path, beside) = (chair_on(&mut s, ground, [3000.0, 3000.0]), chair_on(&mut s, ground, [8000.0, 8000.0]));
    assert_eq!((stands_at(&mut s, on_path), stands_at(&mut s, beside)), (600.0, 1600.0));
    // A sub-division made under the first, 150 over the ground: it stands on that, still hosted on the toposolid.
    let sub = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": square(2000.0, 4000.0), "offset": 150})));
    assert_eq!((stands_at(&mut s, on_path), stands_at(&mut s, beside)), (750.0, 1600.0));
    let host = |s: &Session, c: u64| match s.model.elements.get(c as crate::model::Id) {
        Some(Element::Component(c)) => c.host.map(|h| h.host.guid()),
        _ => None,
    };
    assert_eq!(host(&s, on_path), Some(s.model.guid(ground as crate::model::Id)));
    // The sub-division lowered, it goes down with it; taken away, it is back on the ground.
    run(&mut s, "modify", json!({"id": sub, "offset": -200}));
    assert_eq!(stands_at(&mut s, on_path), 400.0);
    run(&mut s, "delete", json!({"ids": [sub]}));
    assert_eq!(stands_at(&mut s, on_path), 600.0);
    // Graded, what stood on the existing ground stands on the proposed one.
    let proposed = id(&run(&mut s, "graded_region", json!({"id": ground})));
    assert_eq!(host(&s, on_path), Some(s.model.guid(proposed as crate::model::Id)));
    run(&mut s, "modify", json!({"id": proposed, "offset": 500}));
    assert_eq!((stands_at(&mut s, on_path), stands_at(&mut s, beside)), (1100.0, 2100.0));
}

#[test]
fn a_split_moves_hosted_components_to_their_piece() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    let (west, east) = (chair_on(&mut s, ground, [2000.0, 5000.0]), chair_on(&mut s, ground, [8000.0, 5000.0]));
    let r = run(&mut s, "split_toposolid", json!({"id": ground, "sketch": [[5000, -100], [5000, 10100]]}));
    let other = r["ids"][1].as_u64().unwrap();
    let host = |s: &Session, c: u64| match s.model.elements.get(c as crate::model::Id) {
        Some(Element::Component(c)) => c.host.and_then(|h| s.model.elements.id(h.host.guid())),
        _ => None,
    };
    assert_eq!((host(&s, west), host(&s, east)), (Some(ground), Some(other)));
    assert_eq!(r["moved"], json!([east]), "{r}");
    // Each stands where it stood, and follows its own piece from now on.
    assert_eq!((stands_at(&mut s, west), stands_at(&mut s, east)), (400.0, 1600.0));
    run(&mut s, "modify", json!({"id": other, "offset": 300}));
    assert_eq!((stands_at(&mut s, west), stands_at(&mut s, east)), (400.0, 1900.0));
}

#[test]
fn a_railing_on_a_toposolid_follows_its_top() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    let rail = run(&mut s, "railing", json!({"path": [[1000, 5000], [9000, 5000]], "hosts": [ground]}))["ids"][0].as_u64().unwrap();
    let Some(Element::Railing(rl)) = s.model.elements.get(rail).cloned() else { panic!("no railing") };
    // Its line's heights are the slope's under it: 200 at its start, 1800 at its end.
    let t = s.model.types.railing.get(&rl.type_name).cloned().unwrap_or_default();
    let plan: Vec<P2> = vec![P2(1000.0, 5000.0), P2(9000.0, 5000.0)];
    let followed = crate::railings::follow(&s.model, &crate::railings::hosts(&rl), &plan, 0.0, 0.0, &t);
    let (first, last) = (followed.first().unwrap(), followed.last().unwrap());
    assert!((first.1 - 200.0).abs() < 1.0 && (last.1 - 1800.0).abs() < 1.0, "{followed:?}");
    // The ground raised, it rises.
    run(&mut s, "modify", json!({"id": ground, "offset": 500}));
    let followed = crate::railings::follow(&s.model, &crate::railings::hosts(&rl), &plan, 0.0, 0.0, &t);
    assert!((followed.first().unwrap().1 - 700.0).abs() < 1.0, "{followed:?}");
}

#[test]
fn a_wall_base_attached_to_the_ground_follows_it() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    // A wall up the slope, 3 m to its top from the level, its base on the ground.
    let wall = run(&mut s, "wall", json!({"points": [[1000, 5000], [9000, 5000]], "height": 3000, "attach_base": ground}))["ids"][0]
        .as_u64()
        .unwrap();
    let Some(Element::Wall(w)) = s.model.elements.get(wall).cloned() else { panic!("no wall") };
    // Its lowest and highest: from the ground under its low end's lower face up to its top.
    let (lo, hi) = crate::walls::heights(&s.model, &w);
    assert!((lo - 200.0).abs() < 25.0 && hi == 3000.0, "{lo} to {hi}");
    let solid_bottom = |s: &Session, x: f64| {
        crate::view3d::bounds_among(&s.model, &std::collections::BTreeSet::from([wall]))
            .get(&wall)
            .map(|[lo, _]| lo[2])
            .filter(|_| x >= 0.0)
            .unwrap_or(f64::NAN)
    };
    assert!((solid_bottom(&s, 0.0) - lo).abs() < 1e-6);
    // A sub-division raised under half of it lifts its base there; the ground lowered, the base goes down.
    run(&mut s, "modify", json!({"id": ground, "offset": -400}));
    let (lo, _) = crate::walls::heights(&s.model, &s.model.wall(wall).cloned().unwrap());
    assert!((lo + 200.0).abs() < 25.0, "{lo}");
    // A top is not attached to the ground, nor a base to a sub-division.
    assert!(refused(&mut s, "modify", json!({"id": wall, "attach_top": ground})).contains("isn't a roof or a floor"));
    let sub = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": square(2000.0, 4000.0)})));
    assert!(refused(&mut s, "modify", json!({"id": wall, "attach_base": sub})).contains("toposolid of its own"));
}

// ---- Picking and annotation on the ground ----

#[test]
fn a_spot_elevation_on_a_hump_reads_the_surface() {
    let mut s = plain();
    let ground = hump(&mut s, "Level 1");
    // Half way up the hump's east face: the peak (2500) at the middle, 0 along the edge.
    let r = run(&mut s, "spot", json!({"at": [7500, 5000]}));
    assert_eq!(r["text"], "+1250", "{r}");
    let Some(Element::Spot(sp)) = s.model.elements.get(id(&r)).cloned() else { panic!("no spot") };
    assert_eq!(sp.host, Some(s.model.guid(ground)));
    // It follows the ground: raised 300, it reads 300 more.
    run(&mut s, "modify", json!({"id": ground, "offset": 300}));
    assert_eq!(s.model.spot_value(&sp).map(f64::round), Some(1550.0));
    // Named, on the toposolid of another level's plan too.
    let r = run(&mut s, "spot", json!({"at": [2500, 5000], "host": ground}));
    assert_eq!(r["text"], "+1550", "{r}");
}

#[test]
fn spot_slope_reads_the_facet() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    // One plane, 20 %, falling to the west.
    let r = run(&mut s, "spot_slope", json!({"at": [5000, 5000]}));
    assert_eq!((num(&r["slope"]), r["toward"].clone()), (20.0, json!([-1.0, 0.0])), "{r}");
    let r = run(&mut s, "spot_slope", json!({"at": [2500, 7500], "host": ground}));
    assert_eq!(num(&r["slope"]), 20.0, "{r}");
    // On a sub-division it reads the same facet, raised.
    run(&mut s, "subdivide", json!({"id": ground, "boundary": square(6000.0, 9000.0), "offset": 100}));
    let r = run(&mut s, "spot_slope", json!({"at": [7500, 7500]}));
    assert_eq!(num(&r["slope"]), 20.0, "{r}");
}

#[test]
fn a_toposolid_is_tagged() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    // A tag with its name, or any field its schedule has, at the middle of its outline.
    let r = run(&mut s, "tag", json!({"ids": [ground], "label": "Name"}));
    assert_eq!(r["ids"].as_array().map(Vec::len), Some(1), "{r}");
    let r = run(&mut s, "tag", json!({"ids": [ground], "label": "Area"}));
    assert_eq!(r["ids"].as_array().map(Vec::len), Some(1), "{r}");
    assert_eq!(s.model.anchor(ground), Some(P2(5000.0, 5000.0)));
}

/// How many pieces of pattern a plan of Level 1 draws of element `id`.
fn pattern_lines(s: &Session, id: u64) -> usize {
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800 };
    let d = crate::render::draw(&s.model, 100000, view);
    (0..d.prims.len()).filter(|i| d.owners.get(*i) == Some(&Some(id)) && d.parts.get(*i) == Some(&crate::render::Part::Pattern)).count()
}

#[test]
fn paint_changes_the_top_pattern() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    // Its type's top has no pattern: a plan draws none. Painted with a material that has one, a fine plan draws that.
    assert_eq!(pattern_lines(&s, ground), 0);
    run(&mut s, "fill_pattern", json!({"name": "Pavers", "target": "model", "lines": [{"angle": 0, "spacing": 1000}]}));
    run(&mut s, "material", json!({"name": "Paving", "color": [200, 180, 150], "surface": "Pavers"}));
    run(&mut s, "paint", json!({"id": ground, "face": "top", "material": "Paving"}));
    assert_eq!(toposolid_of(&s, ground).params.get("Paint"), Some(&json!({"top": "Paving"})));
    assert!(pattern_lines(&s, ground) >= 1, "{}", pattern_lines(&s, ground));
    // The paint taken off, the type's again; a toposolid has only its top to paint.
    run(&mut s, "paint", json!({"id": ground, "face": "top", "material": null}));
    assert_eq!(pattern_lines(&s, ground), 0);
    assert!(refused(&mut s, "paint", json!({"id": ground, "face": "bottom", "material": "Paving"})).contains("top"));
}

#[test]
fn a_grounds_surface_lies_under_what_stands_on_it_in_a_plan() {
    let mut s = Session::new();
    // A wall, and then the ground under it: a new project's, whose top is grass, a picture.
    let wall = run(&mut s, "wall", json!({"points": [[2000, 5000], [8000, 5000]]}))["ids"][0].as_u64().expect("a wall");
    let points = json!([[0, 0, -2000], [0, 10000, -2000], [10000, 0, -200], [10000, 10000, -200]]);
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot(), "points": points})));
    assert!(ground > wall);
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800 };
    let d = crate::render::draw(&s.model, 100000, view);
    let of = |id: u64, pattern: bool| -> Vec<usize> {
        (0..d.prims.len())
            .filter(|i| d.owners.get(*i) == Some(&Some(id)) && (d.parts.get(*i) == Some(&crate::render::Part::Pattern)) == pattern)
            .collect()
    };
    let (surface, cut) = (of(ground, true), of(wall, false));
    assert!(!surface.is_empty() && !cut.is_empty(), "{surface:?} {cut:?}");
    assert!(surface.iter().max() < cut.iter().min(), "the grass is drawn before the wall: {surface:?} {cut:?}");
    // Its outline and contours are lines still, drawn with the rest of what is seen.
    assert!(!of(ground, false).is_empty());
    // Analysis colours are a surface too: under the wall.
    run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "elevation"}}));
    let d = crate::render::draw(&s.model, 100000, view);
    let fills: Vec<usize> = (0..d.prims.len())
        .filter(|i| d.owners.get(*i) == Some(&Some(ground)) && matches!(d.prims.get(*i), Some(crate::render::Prim::Fill { .. })))
        .collect();
    let wall_first = (0..d.prims.len()).find(|i| d.owners.get(*i) == Some(&Some(wall)));
    assert!(!fills.is_empty() && fills.iter().max().copied() < wall_first, "{fills:?} {wall_first:?}");
}

#[test]
fn a_vg_pattern_override_replaces_the_types() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    assert_eq!(pattern_lines(&s, ground), 0);
    // The plan's Visibility/Graphics row for toposolids, its surface pattern: drawn over every toposolid's top there.
    let patterns: Vec<String> = s.model.fill_patterns.keys().cloned().collect();
    let name =
        patterns.iter().find(|n| !n.to_lowercase().contains("solid")).cloned().unwrap_or_else(|| panic!("no pattern among {patterns:?}"));
    let over =
        json!({"view": "Level 1", "categories": {"toposolid": {"projection": {"foreground": {"pattern": name, "color": [0, 0, 0]}}}}});
    run(&mut s, "graphics", over);
    assert!(pattern_lines(&s, ground) >= 1, "{name}: {}", pattern_lines(&s, ground));
    // Another level's plan has none of it.
    run(&mut s, "modify", json!({"id": ground, "level": "Level 2"}));
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800 };
    let d = crate::render::draw(&s.model, 100001, view);
    assert!((0..d.prims.len()).all(|i| d.owners[i] != Some(ground) || d.parts[i] != crate::render::Part::Pattern));
}

#[test]
fn a_shape_point_is_an_endpoint_snap() {
    use crate::snap::{Kind, Reach, Snaps, snap};
    let mut s = plain();
    let ground = bumpy(&mut s);
    let reach = Reach { point: 150.0, line: 150.0 };
    let at = |s: &Session, q: P2| snap(&s.model, 100000, q, reach, &[], false, &Snaps::default());
    // Near a point of the survey, the pick lands on it: an endpoint, the toposolid's.
    let found = at(&s, P2(3060.0, 4040.0));
    assert_eq!((found.at, found.kind, found.source), (P2(3000.0, 4000.0), Kind::Endpoint, Some(ground)), "{found:?}");
    // A corner of its outline too.
    let found = at(&s, P2(9950.0, 60.0));
    assert_eq!((found.at, found.kind), (P2(10000.0, 0.0), Kind::Endpoint), "{found:?}");
    // A point added to its top is one from then on.
    run(&mut s, "add_point", json!({"id": ground, "at": [2500, 5430], "offset": 100}));
    let found = at(&s, P2(2560.0, 5400.0));
    assert_eq!((found.at, found.kind, found.source), (P2(2500.0, 5430.0), Kind::Endpoint, Some(ground)), "{found:?}");
}

// ---- Fast edits: what one point's edit costs on a big survey ----

/// A survey of about `n` points over a square, a jittered grid on rolling ground, the same each time.
fn big_survey(s: &mut Session, n: usize) -> (u64, Vec<[f64; 3]>) {
    let side = (n as f64).sqrt().ceil() as usize;
    let step = 2000.0;
    let mut rng = crate::site::scatter::Rng::new(7);
    let mut points = Vec::with_capacity(side * side);
    for i in 0..side {
        for j in 0..side {
            let (x, y) = (i as f64 * step + rng.unit() * 600.0 + 300.0, j as f64 * step + rng.unit() * 600.0 + 300.0);
            let z = 1500.0 * (x / 23000.0).sin() + 900.0 * (y / 17000.0).cos() + rng.unit() * 120.0;
            points.push([x.round(), y.round(), z.round()]);
        }
    }
    let far = side as f64 * step;
    let boundary = json!([[0, 0], [far, 0], [far, far], [0, far]]);
    let ground = id(&run(s, "toposolid", json!({"boundary": boundary, "interval": 500})));
    // Straight into the model: more than one command takes.
    if let Some(Element::Toposolid(t)) = std::sync::Arc::make_mut(&mut s.model).elements.get_mut(ground) {
        t.shape.points = points.iter().map(|&[x, y, z]| crate::model::ShapePoint { at: P2(x, y), z, ..Default::default() }).collect();
    }
    (ground, points)
}

/// The shape point of `ground` at `from` moved to `to`, only that one named.
fn moved(s: &mut Session, ground: u64, from: P2, to: P2) {
    run(s, "edit_shape", json!({"id": ground, "change": [{"from": from, "at": to}]}));
}

#[test]
fn edit_shape_changes_only_the_points_named() {
    let mut s = plain();
    let ground = bumpy(&mut s);
    let shape = |s: &Session| toposolid_of(s, ground).shape;
    run(&mut s, "add_split_line", json!({"id": ground, "a": [3000, 4000], "b": [0, 0]}));
    let was = shape(&s);
    moved(&mut s, ground, P2(3000.0, 4000.0), P2(3200.0, 4100.0));
    let now = shape(&s);
    assert_eq!(now.points.len(), was.points.len());
    let (p, q) =
        (was.points.iter().find(|p| p.at == P2(3000.0, 4000.0)).unwrap(), now.points.iter().find(|p| p.at == P2(3200.0, 4100.0)).unwrap());
    assert_eq!((p.id, p.guid, p.z), (q.id, q.guid, q.z), "the same point, at the height it had");
    assert!(now.lines.iter().any(|l| l.a == q.at || l.b == q.at), "its split line went with it");
    // Raised where it is; then taken off, the line that ended there with it.
    run(&mut s, "edit_shape", json!({"id": ground, "change": [{"from": q.at, "z": 777}]}));
    assert!(shape(&s).points.iter().any(|p| p.z == 777.0));
    run(&mut s, "edit_shape", json!({"id": ground, "change": [{"from": q.at, "remove": true}]}));
    assert_eq!((shape(&s).points.len(), shape(&s).lines.len()), (was.points.len() - 1, was.lines.len() - 1));
    // What it can't do it says.
    let e = s.execute("edit_shape", &json!({"id": ground, "change": [{"from": [1, 1], "z": 3}]})).unwrap_err();
    assert!(e.contains("no point of the shape is at"), "{e}");
    let e = s.execute("edit_shape", &json!({"id": ground, "change": [], "points": []}));
    assert!(e.is_ok(), "an empty change is none");
}

/// The 3D view's default camera on the model, 1200 by 800 pixels.
fn camera(s: &Session) -> crate::view3d::Camera {
    crate::view3d::Scene::new(&s.model).fit(crate::view3d::AZIMUTH, crate::view3d::ELEVATION, 1200, 800)
}

/// What a click picks, looked for in every point, corner and edge, each end's height in all of them: what
/// [`crate::view3d::ShapePicks`] must find without.
fn picked_by_every_point(
    m: &crate::model::Model,
    f: &crate::model::Floor,
    reach: f64,
    q: P2,
    shown: impl Fn(crate::view3d::P3) -> P2,
) -> Vec<P2> {
    let (handles, mut edges) = crate::view3d::shape_handles(m, f);
    edges.extend(m.shape_folds(f));
    let near = handles.iter().map(|(at, p)| (*at, shown(*p).dist(q))).filter(|(_, d)| *d <= reach);
    if let Some((at, _)) = near.min_by(|a, b| a.1.total_cmp(&b.1)) {
        return vec![at];
    }
    let lift = |at: P2| handles.iter().find(|(h, _)| h.dist(at) <= crate::model::TOL).map(|(_, p)| shown(*p)).unwrap();
    let near = edges.iter().map(|&(a, b)| (a, b, geom::dist_to_segment(q, lift(a), lift(b)))).filter(|(.., d)| *d <= reach);
    near.min_by(|x, y| x.2.total_cmp(&y.2)).map_or_else(Vec::new, |(a, b, _)| vec![a, b])
}

#[test]
fn a_survey_picks_the_same_point_or_edge_as_looking_in_every_one() {
    let mut s = plain();
    let (ground, points) = big_survey(&mut s, 400);
    run(&mut s, "add_split_line", json!({"id": ground, "a": [points[0][0], points[0][1]], "b": [0, 0]}));
    let f = s.model.shapeable(ground).unwrap();
    let picks = crate::view3d::ShapePicks::of(&s.model, &f);
    assert_eq!(picks.folds.iter().map(|(e, _)| *e).collect::<Vec<_>>(), s.model.shape_folds(&f));
    let cam = camera(&s);
    let px = |p: crate::view3d::P3| {
        let (x, y, _) = cam.project(p);
        P2(x, y)
    };
    let (mut one, mut two) = (0, 0);
    let mut rng = crate::site::scatter::Rng::new(3);
    for k in 0..150 {
        // Anywhere, and every third time beside a point of it, which is seldom come upon.
        let aimed = picks.handles.get(k).filter(|_| k % 3 == 0);
        let q = aimed.map_or_else(|| P2(rng.unit() * 40000.0, rng.unit() * 40000.0), |(q, _)| P2(q.0 + 90.0, q.1 - 60.0));
        let found = picks.in_plan(q, 250.0);
        assert_eq!(found, picked_by_every_point(&s.model, &f, 250.0, q, |p| P2(p[0], p[1])), "in plan at {q:?}");
        let at = aimed.map_or_else(|| P2(rng.unit() * 1200.0, rng.unit() * 800.0), |(_, p)| P2(px(*p).0 + 1.5, px(*p).1 - 1.0));
        let seen = picks.in_3d(&cam, (at.0, at.1), 4.0);
        assert_eq!(seen, picked_by_every_point(&s.model, &f, 4.0, at, px), "in 3D at {at:?}");
        for n in [found.len(), seen.len()] {
            one += usize::from(n == 1);
            two += usize::from(n == 2);
        }
    }
    assert!(one > 10 && two > 10, "points and edges both picked: {one} and {two}");
}

/// The release builds' own check: what is under the cursor on a survey of as many points as a toposolid holds, found at each
/// of its moves. By hand, as the timings below are.
#[test]
#[ignore = "a timing, run by hand in a release build"]
fn a_hover_over_19k_points_takes_under_10_ms_in_release() {
    let mut s = plain();
    let (ground, _) = big_survey(&mut s, 18_700);
    let f = s.model.shapeable(ground).unwrap();
    let cam = camera(&s);
    let picks = crate::view3d::ShapePicks::of(&s.model, &f);
    let clock = std::time::Instant::now();
    for k in 0..50 {
        std::hint::black_box(picks.in_3d(&cam, (400.0 + 8.0 * f64::from(k), 400.0), 8.0));
    }
    let each = clock.elapsed() / 50;
    assert!(each.as_millis() < 10, "it took {each:.1?}");
}

/// The release builds' own check: a survey of as many points as a toposolid holds takes one point moved sideways, and is
/// ready to draw with its contours, in under 50 ms. By hand, as the timings below are.
#[test]
#[ignore = "a timing, run by hand in a release build"]
fn a_point_move_on_19k_points_takes_under_50_ms_in_release() {
    let mut s = plain();
    let (ground, points) = big_survey(&mut s, 18_700);
    let drawn = |s: &Session| crate::site::contours::lines(&s.model, &toposolid_of(s, ground)).len();
    drawn(&s);
    let mut best = std::time::Duration::MAX;
    let mid = points[points.len() / 2];
    for k in 0..40 {
        let at = [mid[0] + 40.0 * f64::from(k), mid[1]];
        let clock = std::time::Instant::now();
        moved(&mut s, ground, P2(at[0], at[1]), P2(at[0] + 40.0, at[1]));
        drawn(&s);
        best = best.min(clock.elapsed());
    }
    assert!(best.as_millis() < 50, "it took {best:.1?}");
}

/// The timings S-5 is measured by, printed: run by hand,
/// `cargo test --release -p bimcraft-core --lib -- --ignored timing_of_one_point_edits --nocapture`.
#[test]
#[ignore = "a timing, run by hand in a release build"]
fn timing_of_one_point_edits_on_big_surveys() {
    use std::time::Instant;
    // `toposolid` takes 10,000 points at most: the last is as many as a toposolid holds.
    for n in [1_000, 5_000, 9_800, 18_700] {
        let mut s = plain();
        let made = Instant::now();
        let (ground, points) = big_survey(&mut s, n);
        let made = made.elapsed();
        // What a plan's redraw needs after an edit: the top's pieces, and the contour lines on them.
        let redraw = |s: &Session| {
            let t = toposolid_of(s, ground);
            let at = Instant::now();
            let pieces = crate::site::topo::whole_top(&s.model, &t).len();
            let top = at.elapsed();
            let at = Instant::now();
            let lines: usize = crate::site::contours::lines(&s.model, &t).iter().map(|c| c.lines.len()).sum();
            (top, at.elapsed(), pieces, lines)
        };
        let first = redraw(&s);
        let mid = points[points.len() / 2];
        let mut edits = Vec::new();
        for (what, p) in [
            ("move", json!({"id": ground, "at": [mid[0], mid[1]], "z": mid[2] + 250.0, "absolute": true})),
            ("add", json!({"id": ground, "at": [mid[0] + 700.0, mid[1] + 700.0], "offset": 150})),
            ("sideways", json!({"id": ground, "change": [{"from": [mid[0], mid[1]], "at": [mid[0] + 300.0, mid[1] + 200.0]}]})),
        ] {
            let at = Instant::now();
            run(&mut s, if what == "sideways" { "edit_shape" } else { "add_point" }, p);
            let command = at.elapsed();
            let (top, contours, ..) = redraw(&s);
            edits.push(format!("{what}: command {command:.1?}, top {top:.1?}, contours {contours:.1?}"));
        }
        eprintln!(
            "{} points: made in {made:.1?}; first top {:.1?} ({} pieces), contours {:.1?} ({} segments); {}",
            points.len(),
            first.0,
            first.2,
            first.1,
            first.3,
            edits.join("; ")
        );
    }
}

#[test]
fn the_ground_is_read_all_over_a_toposolid_that_is_not_convex() {
    let mut s = plain();
    // An L: one flat top, which is no convex piece.
    let ell = json!([[0, 0], [10000, 0], [10000, 4000], [4000, 4000], [4000, 10000], [0, 10000]]);
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": ell, "offset": 250})));
    let at = [[2000.0, 2000.0], [8000.0, 2000.0], [2000.0, 8000.0], [3000.0, 3000.0], [9900.0, 3900.0]];
    assert_eq!(heights_at(&mut s, &at, Some(ground)), vec![250.0; 5]);
    // Off it, in the L's notch, there is none.
    assert!(heights_at(&mut s, &[[7000.0, 7000.0]], None)[0].is_nan());
}

#[test]
fn ground_at_off_the_ground_is_null_not_an_error() {
    let mut s = plain();
    slope_east(&mut s);
    let r = run(&mut s, "ground_at", json!({"points": [[5000, 5000], [50000, 50000]]}));
    assert!(r["points"][0]["z"].is_number());
    let off = &r["points"][1];
    assert_eq!(off["at"], json!([50000.0, 50000.0]));
    for key in ["id", "z", "slope", "slope_degrees", "aspect", "aspect_true"] {
        assert!(off[key].is_null(), "{key} of a point off the ground is {}", off[key]);
    }
}

#[test]
fn ground_at_reads_a_toposurface_too() {
    let mut s = plain();
    // A tent 10 m square, 2 m high at its middle, 20 m east of a toposolid.
    let points = json!([[20000, 0, 0], [30000, 0, 0], [30000, 10000, 0], [20000, 10000, 0], [25000, 5000, 2000]]);
    let surface = id(&run(&mut s, "toposurface", json!({"points": points, "triangles": [[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]]})));
    let ground = slope_east(&mut s);
    let r = run(&mut s, "ground_at", json!({"points": [[22500, 5000], [5000, 5000]]}));
    // On the tent's west face: half way up, falling west at 40 %.
    let on = &r["points"][0];
    assert_eq!(on["id"], surface);
    assert_eq!(on["z"], 1000.0);
    assert_eq!(on["slope"], 40.0);
    assert_eq!(on["aspect"], 270.0);
    assert_eq!(r["points"][1]["id"], ground);
    // Asked of the toposurface alone, the toposolid is not read; and the other way round.
    let r = run(&mut s, "ground_at", json!({"points": [[22500, 5000], [5000, 5000]], "id": surface}));
    assert_eq!(r["points"][0]["z"], 1000.0);
    assert!(r["points"][1]["z"].is_null());
    let r = run(&mut s, "ground_at", json!({"points": [[22500, 5000], [5000, 5000]], "id": ground}));
    assert!(r["points"][0]["z"].is_null());
    assert!(r["points"][1]["z"].is_number());
}

#[test]
fn interpolate_point_lies_on_the_line() {
    let mut s = plain();
    // Flat ground at the level: a point half way between one at 1 m and one at 3 m stands at 2 m.
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot()})));
    let r = run(&mut s, "interpolate_point", json!({"id": ground, "at": [5000, 5000], "from": [[2000, 5000, 1000], [8000, 5000, 3000]]}));
    assert_eq!(r["z"], 2000.0);
    assert_eq!(r["offset"], 2000.0);
    assert_eq!(heights_at(&mut s, &[[5000.0, 5000.0]], Some(ground)), vec![2000.0]);
    assert_eq!(toposolid_of(&s, ground).shape.points.len(), 1);
    // Off the line in plan, it takes the height of its foot on it; past an end, the line carried on.
    let r = run(&mut s, "interpolate_point", json!({"id": ground, "at": [3500, 8000], "from": [[2000, 5000, 1000], [8000, 5000, 3000]]}));
    assert_eq!(r["z"], 1500.0);
    let r = run(&mut s, "interpolate_point", json!({"id": ground, "at": [9500, 2000], "from": [[2000, 5000, 1000], [8000, 5000, 3000]]}));
    assert_eq!(r["z"], 3500.0);
    // Three points: on the plane through them. z = 0.1 x + 0.2 y.
    let plane = json!([[0, 0, 0], [10000, 0, 1000], [0, 10000, 2000]]);
    let r = run(&mut s, "interpolate_point", json!({"id": ground, "at": [4000, 1000], "from3": plane}));
    assert_eq!(r["z"], 600.0);
    // A point there already takes the height: no second point.
    let before = toposolid_of(&s, ground).shape.points.len();
    let r = run(&mut s, "interpolate_point", json!({"id": ground, "at": [4000, 1000], "from": [[0, 0, 100], [10000, 0, 100]]}));
    assert_eq!(r["z"], 100.0);
    assert_eq!(toposolid_of(&s, ground).shape.points.len(), before);
    // A point given as [x, y] is the ground's own height there.
    let r = run(&mut s, "interpolate_point", json!({"id": ground, "at": [6500, 5000], "from": [[5000, 5000], [8000, 5000, 5000]]}));
    assert_eq!(r["z"], 3500.0, "half way from the 2 m there to 5 m");
    // Refused: two points that are one, three in a line, neither or both, a point outside.
    let e = refused(&mut s, "interpolate_point", json!({"id": ground, "at": [1000, 1000], "from": [[2000, 5000, 0], [2000, 5000, 900]]}));
    assert!(e.contains("one in plan"), "{e}");
    let line = json!([[0, 0, 0], [5000, 5000, 100], [10000, 10000, 300]]);
    let e = refused(&mut s, "interpolate_point", json!({"id": ground, "at": [1000, 1000], "from3": line}));
    assert!(e.contains("in one line"), "{e}");
    let e = refused(&mut s, "interpolate_point", json!({"id": ground, "at": [1000, 1000]}));
    assert!(e.contains("give `from`"), "{e}");
    let e = refused(&mut s, "interpolate_point", json!({"id": ground, "at": [1000, 1000], "from": [[0, 0, 0]]}));
    assert!(e.contains("`from` is 2 points"), "{e}");
    let e = refused(&mut s, "interpolate_point", json!({"id": ground, "at": [90000, 1000], "from": [[0, 0, 0], [10000, 0, 10]]}));
    assert!(!e.is_empty());
    // A floor's shape takes one too.
    let slab = floor(&mut s, json!([[20000, 0], [24000, 0], [24000, 4000], [20000, 4000]]), 0.0);
    let r = run(&mut s, "interpolate_point", json!({"id": slab, "at": [22000, 2000], "from": [[20000, 0, 0], [24000, 4000, 80]]}));
    assert_eq!(r["z"], 40.0);
}

#[test]
fn grade_sets_a_linear_slope() {
    let mut s = plain();
    // A hump: graded from its west edge to its east at 2 %, the ground along the line is one straight line.
    let ground = hump(&mut s, "Level 1");
    let r = run(&mut s, "grade", json!({"id": ground, "from": [1000, 5000, 100], "to_xy": [9000, 5000], "slope": 2}));
    assert_eq!(r["from"], json!([1000.0, 5000.0, 100.0]));
    assert_eq!(r["to"], json!([9000.0, 5000.0, 260.0]));
    assert_eq!((r["length"].clone(), r["rise"].clone(), r["grade"].clone()), (json!(8000.0), json!(160.0), json!(2.0)));
    assert_eq!(r["grade_degrees"], 1.15);
    // The hump's own point at the middle lay on the line: it took the grade's height.
    assert_eq!(r["points"], 3);
    let along: Vec<[f64; 2]> = (0..=16).map(|k| [1000.0 + 500.0 * f64::from(k), 5000.0]).collect();
    let read = heights_at(&mut s, &along, Some(ground));
    for (q, z) in along.iter().zip(&read) {
        assert!((z - (100.0 + 0.02 * (q[0] - 1000.0))).abs() < 0.02, "at {q:?}: {z}");
    }
    let t = toposolid_of(&s, ground);
    assert_eq!(t.shape.lines.len(), 1, "a split line along the grade");
    // To a height given: 1 m up over 5 m, across the first grade, which it crosses at a point both run through.
    let r = run(&mut s, "grade", json!({"id": ground, "from": [3000, 2000, 0], "to": [3000, 7000, 1000]}));
    assert_eq!(r["grade"], 20.0);
    assert_eq!(r["points"], 3, "its ends and the crossing");
    let across: Vec<[f64; 2]> = (0..=10).map(|k| [3000.0, 2000.0 + 500.0 * f64::from(k)]).collect();
    let read = heights_at(&mut s, &across, Some(ground));
    for (q, z) in across.iter().zip(&read) {
        assert!((z - 0.2 * (q[1] - 2000.0)).abs() < 0.02, "at {q:?}: {z}");
    }
    assert_eq!(toposolid_of(&s, ground).shape.lines.len(), 2);
    // Ends given as [x, y] keep the ground's heights: the line between them made straight.
    let before = heights_at(&mut s, &[[6000.0, 1000.0], [9000.0, 4000.0]], Some(ground));
    let r = run(&mut s, "grade", json!({"id": ground, "from": [6000, 1000], "to": [9000, 4000]}));
    assert!((r["rise"].as_f64().unwrap() - (before[1] - before[0])).abs() < 0.02, "{r}");
    let mid = heights_at(&mut s, &[[7500.0, 2500.0]], Some(ground))[0];
    assert!((mid - (before[0] + before[1]) / 2.0).abs() < 0.02, "{mid}");
    // Refused: one point, a height and a slope both, no far end, a line that leaves the ground.
    let e = refused(&mut s, "grade", json!({"id": ground, "from": [1000, 1000, 0], "to": [1000, 1000, 500]}));
    assert!(e.contains("one point in plan"), "{e}");
    let e = refused(&mut s, "grade", json!({"id": ground, "from": [1000, 1000, 0], "to": [5000, 1000, 500], "slope": 3}));
    assert!(e.contains("takes no `slope`"), "{e}");
    let e = refused(&mut s, "grade", json!({"id": ground, "from": [1000, 1000, 0]}));
    assert!(e.contains("give `to`"), "{e}");
    let e = refused(&mut s, "grade", json!({"id": ground, "from": [1000, 1000, 0], "to": [15000, 1000, 500]}));
    assert!(e.contains("leaves the element's outline"), "{e}");
    // One undo step each.
    run(&mut s, "undo", json!({}));
    assert_eq!(toposolid_of(&s, ground).shape.lines.len(), 2);
}

/// How high the top of floor `id` stands at each of `at`: the piece of its top over the point.
fn floor_top_at(s: &Session, id: u64, at: &[[f64; 2]]) -> Vec<f64> {
    let m = &s.model;
    let f = m.shapeable(id as crate::model::Id).unwrap_or_else(|e| panic!("{id}: {e}"));
    let faces = m.floor_faces(&f);
    at.iter()
        .map(|q| {
            let q = P2(q[0], q[1]);
            let near = |r: &[P2]| geom::contains(r, q) || geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(q, a, b) <= 1.0);
            faces.iter().find(|(r, _)| near(r)).map_or(f64::NAN, |(_, plane)| plane.at(q))
        })
        .collect()
}

#[test]
fn a_floor_from_the_toposolid_matches_its_heights_at_every_vertex() {
    let mut s = plain();
    let ground = survey(&mut s);
    // An L of floor across the ground's folds, 100 mm over it.
    let outline = json!([[1200, 800], [8300, 800], [8300, 4100], [4600, 4100], [4600, 9100], [1200, 9100]]);
    let r = run(&mut s, "floor_from_toposolid", json!({"toposolid": ground, "boundary": outline, "offset": 100}));
    let floor = id(&r);
    assert!(r["simplified"].is_null(), "{r}");
    assert_eq!(r["off_ground"], 0);
    assert!(r["points"].as_u64().unwrap() > 12 && r["lines"].as_u64().unwrap() > 8, "{r}");
    assert!(matches!(s.model.elements.get(floor as crate::model::Id), Some(Element::Floor(_))));
    // At every vertex of the ground inside it, at its own corners, and at points between: the ground's height and 100.
    let mut at: Vec<[f64; 2]> =
        vec![[1200.0, 800.0], [8300.0, 800.0], [8300.0, 4100.0], [4600.0, 4100.0], [4600.0, 9100.0], [1200.0, 9100.0]];
    at.extend([[2500.0, 2500.0], [5000.0, 2500.0], [7500.0, 2500.0], [2500.0, 5000.0], [2500.0, 7500.0]]);
    let mut rng = crate::site::scatter::Rng::new(3);
    for _ in 0..60 {
        let q = [1300.0 + rng.unit() * 6900.0, 900.0 + rng.unit() * 8100.0];
        if q[0] < 4500.0 || q[1] < 4000.0 {
            at.push(q);
        }
    }
    let ground_z = heights_at(&mut s, &at, Some(ground));
    let floor_z = floor_top_at(&s, floor, &at);
    for k in 0..at.len() {
        assert!(
            (floor_z[k] - ground_z[k] - 100.0).abs() < 0.05,
            "at {:?}: the floor {} over the ground {}",
            at[k],
            floor_z[k],
            ground_z[k]
        );
    }
    // Over a sub-division it follows the sub-division's top.
    run(&mut s, "subdivide", json!({"id": ground, "boundary": [[2000, 2000], [4000, 2000], [4000, 4000], [2000, 4000]], "offset": 300}));
    let r = run(
        &mut s,
        "floor_from_toposolid",
        json!({"toposolid": ground, "boundary": [[1500, 1500], [4500, 1500], [4500, 4500], [1500, 4500]]}),
    );
    let inner = [[3000.0, 3000.0], [2500.0, 3500.0]];
    let (g, f) = (heights_at(&mut s, &inner, None), floor_top_at(&s, id(&r), &inner));
    for k in 0..2 {
        assert!((f[k] - g[k]).abs() < 0.05, "over the sub-division at {:?}: {} against {}", inner[k], f[k], g[k]);
    }
    // Refused: no toposolid, a sub-division named, a floor nowhere over the ground.
    let e = refused(&mut s, "floor_from_toposolid", json!({"boundary": outline}));
    assert!(e.contains("`toposolid`"), "{e}");
    let sub = run(&mut s, "elements", json!({"category": "toposolid"}))["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| !e["host"].is_null())
        .map(id)
        .unwrap();
    let e = refused(&mut s, "floor_from_toposolid", json!({"toposolid": sub, "boundary": outline}));
    assert!(e.contains("is a sub-division"), "{e}");
    let e = refused(
        &mut s,
        "floor_from_toposolid",
        json!({"toposolid": ground, "boundary": [[20000, 0], [24000, 0], [24000, 4000], [20000, 4000]]}),
    );
    assert!(e.contains("nowhere over the toposolid"), "{e}");
}

#[test]
fn shape_by_topography_keeps_the_floors_own_points_outside_the_ground() {
    let mut s = plain();
    let ground = slope_east(&mut s);
    // A floor half on the ground (x up to 10 m) and half past it, with a point of its own out there.
    let slab = floor(&mut s, json!([[6000, 2000], [14000, 2000], [14000, 6000], [6000, 6000]]), 0.0);
    run(&mut s, "add_point", json!({"id": slab, "at": [12000, 4000], "z": 250}));
    run(&mut s, "add_point", json!({"id": slab, "at": [8000, 4000], "z": 40}));
    let r = run(&mut s, "shape_by_topography", json!({"id": slab, "toposolid": ground, "offset": 50}));
    assert_eq!(r["off_ground"], 2, "its two corners past the ground");
    // Over the ground it lies on it, 50 up: the ground's 0.2 x.
    let on = [[6000.0, 2000.0], [8000.0, 4000.0], [9500.0, 5500.0], [10000.0, 3000.0]];
    for (q, z) in on.iter().zip(floor_top_at(&s, slab, &on)) {
        assert!((z - (0.2 * q[0] + 50.0)).abs() < 0.05, "at {q:?}: {z}");
    }
    // Past it, its own point is as it was.
    let f = s.model.shapeable(slab as crate::model::Id).unwrap();
    let own = f.shape.points.iter().find(|x| x.at == P2(12000.0, 4000.0)).expect("its own point");
    assert_eq!(own.z, 250.0);
    assert!(!f.shape.points.iter().any(|x| x.at == P2(8000.0, 4000.0) && x.z == 40.0), "the one over the ground took the ground's height");
    // A toposolid is not laid on a toposolid; a floor nowhere over the ground is refused.
    let e = refused(&mut s, "shape_by_topography", json!({"id": ground, "toposolid": ground}));
    assert!(e.contains("is a toposolid"), "{e}");
    let away = floor(&mut s, json!([[30000, 0], [34000, 0], [34000, 4000], [30000, 4000]]), 0.0);
    let e = refused(&mut s, "shape_by_topography", json!({"id": away, "toposolid": ground}));
    assert!(e.contains("nowhere over the toposolid"), "{e}");
}

#[test]
fn the_point_cap_simplifies_and_reports() {
    let mut s = plain();
    // A survey of 2,500 points: more than a floor's 2,000.
    let (ground, points) = big_survey(&mut s, 2500);
    let far = 50.0 * 2000.0;
    let outline = json!([[100, 100], [far - 100.0, 100], [far - 100.0, far - 100.0], [100, far - 100.0]]);
    let r = run(&mut s, "floor_from_toposolid", json!({"toposolid": ground, "boundary": outline}));
    let from = r["simplified"]["from"].as_u64().unwrap();
    let to = r["simplified"]["to"].as_u64().unwrap();
    assert!(from > 2000 && to <= 2000 && to > 1500, "{r}");
    assert_eq!(r["points"], to);
    assert_eq!(r["lines"], 0, "the folds' lines are left out");
    // Still near the ground: within a few hundred millimetres of a survey whose points stand 2 m apart.
    let at: Vec<[f64; 2]> = points.iter().step_by(97).map(|p| [p[0], p[1]]).collect();
    let (g, f) = (heights_at(&mut s, &at, Some(ground)), floor_top_at(&s, id(&r), &at));
    let worst = g.iter().zip(&f).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    assert!(worst < 400.0, "{worst} mm off the ground");
}

/// The colour a plan of the lowest level has at each model point of `at`, drawn 800 px square over the plot.
fn plan_colours(s: &Session, view: &str, at: &[[f64; 2]]) -> Vec<(u8, u8, u8)> {
    let key = s.model.levels().iter().find(|(_, l)| l.name == view).map(|(id, _)| *id).unwrap_or_else(|| panic!("no level {view}"));
    let shown = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800 };
    let d = crate::render::draw(&s.model, key, shown);
    let png = crate::render::png(&d).unwrap();
    let pm = tiny_skia::Pixmap::decode_png(&png).unwrap();
    at.iter()
        .map(|q| {
            let (x, y) = shown.px(P2(q[0], q[1]));
            let c = pm.pixel(x as u32, y as u32).unwrap();
            (c.red(), c.green(), c.blue())
        })
        .collect()
}

/// Ground whose top rises at 10 % west of x = 5 m and at 50 % east of it.
fn two_slopes(s: &mut Session) -> u64 {
    let points = json!([[0, 0, 0], [0, 10000, 0], [5000, 0, 500], [5000, 10000, 500], [10000, 0, 3000], [10000, 10000, 3000]]);
    id(&run(s, "toposolid", json!({"boundary": plot(), "points": points, "interval": 0})))
}

#[test]
fn slope_bands_colour_exactly_at_their_boundary() {
    let mut s = plain();
    let ground = two_slopes(&mut s);
    let bands = json!([{"from": 0, "to": 20, "color": [20, 200, 20]}, {"from": 20, "to": 100, "color": [200, 20, 20]}]);
    let r = run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "slope", "bands": bands}}));
    assert_eq!(r["surface_analysis"]["kind"], "slope");
    assert_eq!(r["surface_analysis"]["shown"].as_array().unwrap().len(), 2);
    // A pixel either side of the fold at x = 5 m: one band's colour, then the other's.
    let got = plan_colours(&s, "Level 1", &[[4960.0, 5000.0], [5040.0, 5000.0], [1000.0, 2000.0], [9000.0, 8000.0]]);
    assert_eq!(got, vec![(20, 200, 20), (200, 20, 20), (20, 200, 20), (200, 20, 20)]);
    // By elevation the bands' edges are the contours: the top is 250 mm at x = 2.5 m, and 1 m at x = 6 m.
    let bands = json!([{"from": 0, "to": 250, "color": [10, 10, 250]}, {"from": 250, "to": 1000, "color": [250, 250, 10]}, {"from": 1000, "to": 3000, "color": [250, 10, 250]}]);
    run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "elevation", "bands": bands}}));
    let got = plan_colours(&s, "Level 1", &[[2460.0, 3000.0], [2540.0, 3000.0], [5960.0, 7000.0], [6040.0, 7000.0]]);
    assert_eq!(got, vec![(10, 10, 250), (250, 250, 10), (250, 250, 10), (250, 10, 250)], "cut inside a facet, not averaged over it");
    // By aspect: it all falls west (270°); a band through north holds none of it, the western sector all.
    let bands = json!([{"from": 315, "to": 45, "color": [1, 2, 3]}, {"from": 225, "to": 315, "color": [40, 50, 60]}]);
    run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "aspect", "bands": bands}}));
    assert_eq!(plan_colours(&s, "Level 1", &[[2000.0, 2000.0], [8000.0, 8000.0]]), vec![(40, 50, 60), (40, 50, 60)]);
    // No bands given: six made over the ground's range, in steps a person would choose.
    let r = run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "elevation", "ids": [ground]}}));
    let shown = r["surface_analysis"]["shown"].as_array().unwrap();
    assert_eq!(shown.len(), 6);
    assert_eq!((shown[0]["from"].clone(), shown[0]["to"].clone(), shown[5]["to"].clone()), (json!(0.0), json!(500.0), json!(3000.0)));
    assert_eq!(r["surface_analysis"]["bands"], json!([]), "the made ones are not stored");
    assert_eq!(r["surface_analysis"]["ids"], json!([ground]));
    // Off again, the ground is its own colour.
    run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": null}));
    assert_eq!(plan_colours(&s, "Level 1", &[[2000.0, 2000.0]]), vec![(255, 255, 255)]);
    // Refused: a kind that is none, a band back to front, something that is no ground.
    let e = refused(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "wetness"}}));
    assert!(e.contains("elevation, slope, aspect or cutfill"), "{e}");
    let e = refused(
        &mut s,
        "graphics",
        json!({"view": "Level 1", "surface_analysis": {"kind": "slope", "bands": [{"from": 30, "to": 10, "color": [0, 0, 0]}]}}),
    );
    assert!(e.contains("band 0 runs from 30 to 10"), "{e}");
    let level = s.model.levels()[0].0;
    let e = refused(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "slope", "ids": [level]}}));
    assert!(e.contains("toposolids and toposurfaces, not a level"), "{e}");
}

#[test]
fn cutfill_colours_cut_and_fill() {
    let mut s = plain();
    run(&mut s, "phase", json!({"name": "Design"}));
    // Level ground at 1 m, graded: its west dug to 400 mm, its east filled to 1.8 m, the middle left.
    let points = json!([[0, 0, 1000], [0, 10000, 1000], [10000, 0, 1000], [10000, 10000, 1000]]);
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot(), "points": points, "interval": 0})));
    let proposed = id(&run(&mut s, "graded_region", json!({"id": ground})));
    for (x, z) in [(0, 400), (3000, 1000), (7000, 1000), (10000, 1800)] {
        for y in [0, 10000] {
            run(&mut s, "add_point", json!({"id": proposed, "at": [x, y], "z": z, "absolute": true}));
        }
    }
    let bands = json!([{"from": -1000, "to": -1, "color": [220, 30, 30]}, {"from": 1, "to": 1000, "color": [30, 30, 220]}]);
    run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "cutfill", "bands": bands}}));
    let got = plan_colours(&s, "Level 1", &[[1000.0, 5000.0], [9000.0, 5000.0], [5000.0, 5000.0]]);
    assert_eq!(got[0], (220, 30, 30), "cut where the proposed ground lies under the existing");
    assert_eq!(got[1], (30, 30, 220), "fill where it stands over it");
    assert_eq!(got[2], (255, 255, 255), "neither where nothing changed: in no band, not coloured");
    // With the bands made for it too, ground that is as it was is in neither cut nor fill: it is not coloured.
    run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "cutfill"}}));
    assert_eq!(plan_colours(&s, "Level 1", &[[5000.0, 5000.0]]), vec![(255, 255, 255)]);
    // The bands made for it: three of cut and three of fill, as deep either way as the deeper (800 mm: steps of 500).
    let r = run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "cutfill"}}));
    let shown = r["surface_analysis"]["shown"].as_array().unwrap();
    assert_eq!(shown.len(), 6);
    assert_eq!((shown[0]["from"].clone(), shown[2]["to"].clone(), shown[5]["to"].clone()), (json!(-1500.0), json!(0.0), json!(1500.0)));
}

#[test]
fn the_legend_lists_the_bands() {
    let mut s = plain();
    two_slopes(&mut s);
    // No analysis yet: nothing to list.
    let e = refused(&mut s, "legend", json!({"view": "Level 1", "at": [12000, 9000], "kind": "surface_analysis"}));
    assert!(e.contains("no analysis colours to list"), "{e}");
    let bands = json!([{"from": 0, "to": 20, "color": [20, 200, 20]}, {"from": 20, "to": 100, "color": [200, 20, 20]}]);
    run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "slope", "bands": bands}}));
    let r = run(&mut s, "legend", json!({"view": "Level 1", "at": [12000, 9000], "kind": "surface_analysis"}));
    assert_eq!((r["kind"].clone(), r["of"].clone(), r["bands"].clone()), (json!("legend"), json!("surface_analysis"), json!(2)));
    let legend = id(&r);
    let table = |s: &Session| match s.model.elements.get(legend as crate::model::Id) {
        Some(Element::Table(t)) => t.clone(),
        other => panic!("{other:?}"),
    };
    let t = table(&s);
    assert_eq!(t.columns[0].heading, "Slope");
    let rows: Vec<&str> = t.rows.iter().map(|r| r[0].value.as_str()).collect();
    assert_eq!(rows, vec!["0 – 20 %", "20 – 100 %"]);
    assert_eq!(t.types, vec!["#14c814", "#c81414"]);
    // Drawn, each row has its band's colour beside it.
    let level = s.model.levels()[0].0;
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 9000.0, cy: 6000.0, width: 900, height: 900 };
    let d = crate::render::draw(&s.model, level, view);
    let fills: Vec<crate::render::Rgb> = d
        .prims
        .iter()
        .enumerate()
        .filter(|(i, _)| d.owners.get(*i) == Some(&Some(legend as crate::model::Id)))
        .filter_map(|(_, p)| match p {
            crate::render::Prim::Fill { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert!(fills.contains(&crate::render::Rgb(20, 200, 20)) && fills.contains(&crate::render::Rgb(200, 20, 20)), "{fills:?}");
    // The view's bands changed: the legend lists them as they are now.
    run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "elevation"}}));
    let t = table(&s);
    assert_eq!(t.columns[0].heading, "Elevation");
    assert_eq!(t.rows.len(), 6);
    assert_eq!(t.rows[0][0].value, "0 – 500");
    // A legend of types still takes its category, and `kind` is for this alone.
    let e = refused(&mut s, "legend", json!({"view": "Level 1", "at": [0, 0], "kind": "walls"}));
    assert!(e.contains("`kind` is surface_analysis"), "{e}");
}

#[test]
fn analysis_is_the_views_own() {
    let mut s = plain();
    two_slopes(&mut s);
    let bands = json!([{"from": 0, "to": 100, "color": [20, 200, 20]}]);
    run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "slope", "bands": bands}}));
    // Level 2's plan looks down on the same ground and is not coloured; nor does it say it has an analysis.
    let upper = s.model.levels().iter().find(|(_, l)| l.name == "Level 2").map(|(id, _)| *id).unwrap();
    run(&mut s, "modify", json!({"id": upper, "view_range": {"bottom": -4000, "depth": -4000}}));
    assert_eq!(plan_colours(&s, "Level 1", &[[2000.0, 2000.0]]), vec![(20, 200, 20)]);
    assert_eq!(plan_colours(&s, "Level 2", &[[2000.0, 2000.0]]), vec![(255, 255, 255)]);
    assert!(run(&mut s, "graphics", json!({"view": "Level 2"}))["surface_analysis"].is_null());
    // A template holds none: it is a view's own.
    run(&mut s, "template", json!({"name": "Site", "from": "Level 1"}));
    let e = refused(&mut s, "template", json!({"name": "Site", "surface_analysis": {"kind": "slope"}}));
    assert!(e.contains("surface_analysis"), "{e}");
    // Saved and read again, the view keeps its colours.
    let text = serde_json::to_string(&*s.model).unwrap();
    let (m, left_out) = crate::model::Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let level = m.levels()[0].0;
    let kept = crate::graphics::graphics_of(&m, level).and_then(|g| g.surface_analysis.clone()).expect("the view's analysis");
    assert_eq!(kept.kind, crate::site::colours::Kind::Slope);
    assert_eq!(kept.bands.len(), 1);
    // The ground deleted, the view's colours name nothing and nothing fails.
    let ground = run(&mut s, "elements", json!({"category": "toposolid"}))["elements"][0]["id"].clone();
    run(&mut s, "graphics", json!({"view": "Level 1", "surface_analysis": {"kind": "slope", "ids": [ground]}}));
    run(&mut s, "delete", json!({"ids": [ground]}));
    assert_eq!(plan_colours(&s, "Level 1", &[[2000.0, 2000.0]]), vec![(255, 255, 255)]);
}

#[test]
fn grading_one_place_changes_the_ground_nowhere_else() {
    let mut s = plain();
    run(&mut s, "phase", json!({"name": "Design"}));
    // A survey on a square grid: every four neighbours lie on one circle, so either diagonal of a cell would do.
    let mut points = Vec::new();
    for i in 0..=10 {
        for j in 0..=10 {
            let (x, y) = (f64::from(i) * 1000.0, f64::from(j) * 1000.0);
            points.push(json!([x, y, (300.0 * (x / 2100.0).sin() + 200.0 * (y / 1700.0).cos()).round()]));
        }
    }
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": plot(), "points": points, "interval": 0})));
    let proposed = id(&run(&mut s, "graded_region", json!({"id": ground})));
    // One point raised in one cell, off the grid.
    run(&mut s, "add_point", json!({"id": proposed, "at": [2400, 7600], "offset": 500}));
    let r = run(&mut s, "cut_fill", json!({"id": proposed}));
    assert_eq!(r["cut_m3"], 0.0, "{r}");
    // What it fills is its own cell's: a pyramid on a 1 m square, 500 mm high, a sixth of a cubic metre.
    assert!((r["fill_m3"].as_f64().unwrap() - 0.167).abs() < 0.002, "{r}");
    // Away from that cell the two grounds are one: the same height everywhere, to the hundredth of a millimetre.
    let mut rng = crate::site::scatter::Rng::new(11);
    let at: Vec<[f64; 2]> = (0..400)
        .map(|_| [rng.unit() * 10000.0, rng.unit() * 10000.0])
        .filter(|q| !(q[0] > 1990.0 && q[0] < 3010.0 && q[1] > 6990.0 && q[1] < 8010.0))
        .collect();
    let (was, now) = (heights_at(&mut s, &at, Some(ground)), heights_at(&mut s, &at, Some(proposed)));
    for k in 0..at.len() {
        assert!((was[k] - now[k]).abs() < 0.011, "at {:?}: {} is now {}", at[k], was[k], now[k]);
    }
}

// ---- Paths, curbs and terraces (`site::path`) ----

/// Ground over a 20 m square rising 10 % to the east: its top is `0.1 x`.
fn long_slope(s: &mut Session) -> u64 {
    let points = json!([[0, 0, 0], [0, 20000, 0], [20000, 0, 2000], [20000, 20000, 2000]]);
    id(&run(s, "toposolid", json!({"boundary": square(0.0, 20000.0), "points": points, "interval": 0})))
}

#[test]
fn a_path_follows_the_ground_lengthwise_and_tilts_across() {
    let mut s = plain();
    let ground = long_slope(&mut s);
    // A path 3 m wide running east up the slope along y = 10 m, falling 2 % to its right (south).
    let r = run(&mut s, "path", json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000]], "width": 3000, "cross_slope": 2}));
    let path = id(&r);
    assert_eq!(r["name"], "Path 1");
    assert_eq!(r["area_m2"], 48.0);
    assert_eq!(r["length"], 16000.0);
    assert_eq!(r["boundary"], json!([[2000.0, 8500.0], [18000.0, 8500.0], [18000.0, 11500.0], [2000.0, 11500.0]]));
    let t = toposolid_of(&s, path);
    assert_eq!(t.host, Some(s.model.guid(ground as crate::model::Id)));
    // Along its centreline it is the ground: 0.1 x. Across, 2 %: 30 mm down at its right edge, 30 up at its left.
    // (Read a hair inside its edges: on an edge the higher of the two grounds that meet there is read.)
    let at = [[5000.0, 10000.0], [15000.0, 10000.0], [5000.0, 8510.0], [5000.0, 11490.0], [15000.0, 9000.0]];
    let got = heights_at(&mut s, &at, None);
    let want = [500.0, 1500.0, 470.2, 529.8, 1480.0];
    for k in 0..at.len() {
        assert!((got[k] - want[k]).abs() < 0.02, "at {:?}: {}, not {}", at[k], got[k], want[k]);
    }
    // The ground beside it is as it was, and each spot has one top.
    assert_eq!(heights_at(&mut s, &[[5000.0, 5000.0], [5000.0, 14000.0]], None), vec![500.0, 500.0]);
    // Raised 100 mm, and falling the other way.
    run(&mut s, "modify", json!({"id": path, "offset": 100, "path": {"cross_slope": -2}}));
    let got = heights_at(&mut s, &[[5000.0, 10000.0], [5000.0, 8510.0], [5000.0, 11490.0]], None);
    for (z, want) in got.iter().zip([600.0, 629.8, 570.2]) {
        assert!((z - want).abs() < 0.02, "{got:?}");
    }
    // Its solid lies in the ground it cuts: the two together hold what the ground alone held, and the path's raise.
    let whole = all_volume(&s);
    assert!((whole - (400.0e6 * 300.0 + 48.0e6 * 100.0)).abs() < 1.0e6, "{whole}");
    // A path of two legs is mitred at its corner.
    let r = run(
        &mut s,
        "path",
        json!({"host": ground, "centreline": [[2000, 2000], [8000, 2000], [8000, 6000]], "width": 2000, "name": "Lane"}),
    );
    assert_eq!(
        r["boundary"],
        json!([[2000.0, 1000.0], [9000.0, 1000.0], [9000.0, 6000.0], [7000.0, 6000.0], [7000.0, 3000.0], [2000.0, 3000.0]])
    );
    assert_eq!(r["area_m2"], 20.0);
}

#[test]
fn a_crowned_path_falls_both_ways() {
    let mut s = plain();
    let ground = long_slope(&mut s);
    let path = id(&run(
        &mut s,
        "path",
        json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000]], "width": 6000, "cross_slope": 2.5, "crown": true}),
    ));
    // 3 m either side of the crown: 75 mm down at each edge, 25 mm a metre off the centreline.
    let at = [[10000.0, 10000.0], [10000.0, 7010.0], [10000.0, 12990.0], [10000.0, 9000.0], [10000.0, 11000.0]];
    let got = heights_at(&mut s, &at, Some(ground));
    for (z, want) in got.iter().zip([1000.0, 925.25, 925.25, 975.0, 975.0]) {
        assert!((z - want).abs() < 0.02, "{got:?}");
    }
    assert!(toposolid_of(&s, path).path.is_some_and(|p| p.crown));
}

#[test]
fn a_path_leaving_the_ground_is_refused() {
    let mut s = plain();
    let ground = long_slope(&mut s);
    let e = refused(&mut s, "path", json!({"host": ground, "centreline": [[2000, 10000], [22000, 10000]], "width": 3000, "name": "Drive"}));
    assert!(e.contains("Path Drive runs outside its toposolid at (22000, 8500)"), "{e}");
    // Its edge, not its centreline, past the ground's.
    let e = refused(&mut s, "path", json!({"host": ground, "centreline": [[2000, 1000], [18000, 1000]], "width": 3000, "name": "Drive"}));
    assert!(e.contains("Path Drive runs outside its toposolid at"), "{e}");
    // A width of none, a slope past 20 %, a fall deeper than the path, a turn too sharp, an outline that crosses itself.
    let e = refused(&mut s, "path", json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000]], "width": 0}));
    assert!(e.contains("over 0 and up to 100000 mm wide"), "{e}");
    let e =
        refused(&mut s, "path", json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000]], "width": 3000, "cross_slope": 25}));
    assert!(e.contains("-20 to 20 %"), "{e}");
    let e =
        refused(&mut s, "path", json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000]], "width": 16000, "cross_slope": 10}));
    assert!(e.contains("takes its edge 800 mm down, and it is 300 mm thick"), "{e}");
    let e = refused(&mut s, "path", json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000], [2000, 10100]], "width": 3000}));
    assert!(e.contains("turns back on itself too sharply"), "{e}");
    let hook = json!([[4000, 4000], [10000, 4000], [10000, 6000], [6000, 6000], [6000, 2000]]);
    let e = refused(&mut s, "path", json!({"host": ground, "centreline": hook, "width": 1000}));
    assert!(e.contains("crosses itself at"), "{e}");
    let e = refused(&mut s, "path", json!({"host": ground, "width": 3000}));
    assert!(e.contains("give `centreline`"), "{e}");
    // An area path is a sub-division as it is.
    let r =
        run(&mut s, "path", json!({"host": ground, "boundary": [[4000, 4000], [8000, 4000], [8000, 8000], [4000, 8000]], "name": "Court"}));
    assert_eq!(r["area_m2"], 16.0);
    assert!(toposolid_of(&s, id(&r)).path.is_none());
}

#[test]
fn editing_the_centreline_re_derives_the_boundary() {
    let mut s = plain();
    let ground = long_slope(&mut s);
    let path = id(&run(&mut s, "path", json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000]], "width": 3000})));
    // A new line and a new width: the outline is worked out again, the rest of its own kept.
    run(&mut s, "modify", json!({"id": path, "path": {"centreline": [[4000, 6000], [16000, 6000]], "width": 2000}}));
    let t = toposolid_of(&s, path);
    assert_eq!(t.boundary, vec![P2(4000.0, 5000.0), P2(16000.0, 5000.0), P2(16000.0, 7000.0), P2(4000.0, 7000.0)]);
    assert_eq!(t.path.as_ref().map(|p| p.width), Some(2000.0));
    // One that would leave the ground is refused, and the path is as it was.
    let e = refused(&mut s, "modify", json!({"id": path, "path": {"centreline": [[4000, 6000], [26000, 6000]]}}));
    assert!(e.contains("runs outside its toposolid"), "{e}");
    // An area has no centreline to edit.
    let court = id(&run(&mut s, "path", json!({"host": ground, "boundary": [[4000, 12000], [8000, 12000], [8000, 16000], [4000, 16000]]})));
    let e = refused(&mut s, "modify", json!({"id": court, "path": {"width": 2000}}));
    assert!(e.contains("is not a path by its centreline"), "{e}");
    // Saved and read again, the path is a path.
    let text = serde_json::to_string(&*s.model).unwrap();
    let (m, left_out) = crate::model::Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert!(
        matches!(m.elements.get(path as crate::model::Id), Some(Element::Toposolid(t)) if t.path.as_ref().is_some_and(|p| p.width == 2000.0))
    );
}

#[test]
fn a_curb_runs_along_the_path_edge_at_its_reveal() {
    let mut s = plain();
    let ground = long_slope(&mut s);
    let curbs = json!({"left": true, "right": {"height": 250, "width": 120, "reveal": 100, "profile": "splayed"}});
    let r = run(&mut s, "path", json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000]], "width": 3000, "curbs": curbs}));
    let path = id(&r);
    assert_eq!(r["curb_m"], 32.0);
    let t = toposolid_of(&s, path);
    let stretches = crate::site::path::stretches(&s.model, &t);
    assert_eq!(stretches.len(), 2);
    // The left one against the path's left edge (y = 11.5 m), 150 wide outward, its top 150 over the path there.
    let left = stretches.iter().find(|x| x.a[1] == 11500.0).expect("the left curb");
    assert_eq!((left.a_out, left.b_out), (P2(2000.0, 11650.0), P2(18000.0, 11650.0)));
    assert_eq!(left.reveal, [150.0, 150.0]);
    assert!((left.a[2] - 200.0).abs() < 0.02 && (left.b[2] - 1800.0).abs() < 0.02, "the path's top along its edge: {left:?}");
    let right = stretches.iter().find(|x| x.a[1] == 8500.0).expect("the right curb");
    assert_eq!(right.a_out, P2(2000.0, 8380.0));
    assert_eq!((right.reveal, right.height), ([100.0, 100.0], 250.0));
    // In 3D each is a closed solid from its foot to its top.
    let solids = crate::view3d::solids(&s.model);
    let mine: Vec<&crate::view3d::Solid> = solids.iter().filter(|x| x.owner() == path as crate::model::Id).collect();
    assert_eq!(mine.len(), 3, "the path's ground and two curbs");
    let boxes: Vec<(f64, f64)> = mine
        .iter()
        .filter(|x| matches!(x, crate::view3d::Solid::Mesh { cut: true, .. }))
        .map(|x| x.triangles().iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2]))))
        .collect();
    assert_eq!(boxes.len(), 2);
    // The left: from 300 under its top at the low end (200 + 150 - 300) to its top at the high end (1800 + 150).
    assert!(boxes.iter().any(|(lo, hi)| (lo - 50.0).abs() < 0.02 && (hi - 1950.0).abs() < 0.02), "{boxes:?}");
    // A plan draws each curb's two top edges.
    let level = s.model.levels()[0].0;
    let view = crate::render::View { angle: 0.0, scale: 0.03, cx: 10000.0, cy: 10000.0, width: 800, height: 800 };
    let d = crate::render::draw(&s.model, level, view);
    let lines = lines_of(&d, path, crate::render::Part::Projection);
    let has = |a: P2, b: P2| {
        let (pa, pb) = (view.px(a), view.px(b));
        lines.iter().any(|l| l.len() == 2 && ((l[0] == pa && l[1] == pb) || (l[0] == pb && l[1] == pa)))
    };
    assert!(has(P2(2000.0, 11650.0), P2(18000.0, 11650.0)) && has(P2(2000.0, 8380.0), P2(18000.0, 8380.0)), "{} lines", lines.len());
    // A section across the path cuts both curbs.
    let sec = id(&run(&mut s, "section", json!({"start": [10000, 6000], "end": [10000, 14000]})));
    let view = crate::render::section_fit(&s.model, sec, 1600, 800);
    let d = crate::render::section(&s.model, sec, view);
    // Inside the left curb, over the path's top: along the section 11.5 m + 75 from the line's start at y = 6 m, read from
    // its other end; the path's top there is 1030 (1000, and 2 %... none here: level across), the curb's 1150.
    let cut = |s_along: f64, z: f64| d.pick(view.px(P2(s_along, z)), 0.5);
    assert_eq!(cut(14000.0 - 11575.0, 1100.0), Some(path as crate::model::Id), "the left curb's section");
    assert_eq!(cut(14000.0 - 8440.0, 1050.0), Some(path as crate::model::Id), "the right curb's section");
    assert_eq!(cut(14000.0 - 10000.0, 1100.0), None, "over the path, between them, nothing");
    // Taken off, and a curb with a material the project has not.
    run(&mut s, "modify", json!({"id": path, "path": {"curbs": {"left": null}}}));
    assert_eq!(crate::site::path::stretches(&s.model, &toposolid_of(&s, path)).len(), 1);
    let e = refused(&mut s, "modify", json!({"id": path, "path": {"curbs": {"left": {"material": "Granite"}}}}));
    assert!(e.contains("no material `Granite`"), "{e}");
    let e = refused(&mut s, "modify", json!({"id": path, "path": {"curbs": {"left": {"reveal": 500}}}}));
    assert!(e.contains("`reveal` of 500 mm: 0 up to its height"), "{e}");
}

#[test]
fn curbs_meet_where_paths_cross() {
    let mut s = plain();
    let ground = long_slope(&mut s);
    let both = json!({"left": true, "right": true});
    // A road east-west and a lane across it north-south, each 3 m wide with curbs: where one passes through the other
    // its curbs stop, so the crossing is clear.
    let road =
        id(&run(&mut s, "path", json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000]], "width": 3000, "curbs": both})));
    let lane =
        id(&run(&mut s, "path", json!({"host": ground, "centreline": [[10000, 13000], [10000, 18000]], "width": 3000, "curbs": both})));
    let lane_curbs = crate::site::path::stretches(&s.model, &toposolid_of(&s, lane));
    assert_eq!(lane_curbs.len(), 2);
    // The road's north curb is cut where the lane's mouth could be; here the lane starts 1.5 m north of the road's edge,
    // so the road's curbs run whole: 16 m each.
    let road_len = crate::site::path::length(&s.model, &toposolid_of(&s, road));
    assert!((road_len - 32000.0).abs() < 0.1, "{road_len}");
    // The lane brought down to the road's edge: its curbs end at the road, and the road's north curb opens for it.
    run(&mut s, "modify", json!({"id": lane, "path": {"centreline": [[10000, 11500], [10000, 18000]]}}));
    let road_curbs = crate::site::path::stretches(&s.model, &toposolid_of(&s, road));
    let north: Vec<&crate::site::path::Stretch> = road_curbs.iter().filter(|x| x.a[1] == 11500.0).collect();
    assert_eq!(north.len(), 2, "cut in two by the lane's mouth: {north:?}");
    let open: f64 = 16000.0 - north.iter().map(|x| (x.b[0] - x.a[0]).abs()).sum::<f64>();
    assert!((open - 3000.0).abs() < 0.1, "{open} mm left open for the lane");
    assert!(north.iter().all(|x| x.a[0].max(x.b[0]) <= 8500.01 || x.a[0].min(x.b[0]) >= 11499.99));
    // The road's south curb is whole.
    assert_eq!(road_curbs.iter().filter(|x| x.a[1] == 8500.0).count(), 1);
}

#[test]
fn a_curb_ramp_drops_to_zero_at_the_codes_slope() {
    let mut s = plain();
    let ground = long_slope(&mut s);
    // The project's building code allows a ramp its `slope_max`: a 150 mm kerb comes down over 150 / that.
    let slope = s.model.rules::<crate::codes::checks::RampRules>().slope_max;
    assert!(slope > 0.0);
    let rise = 150.0 / (slope / 100.0);
    // A dropped kerb 1.2 m wide, 8 m along the right curb.
    let curbs = json!({"right": {"ramps": [{"at": 8000, "width": 1200}]}});
    let path =
        id(&run(&mut s, "path", json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000]], "width": 3000, "curbs": curbs})));
    let stretches = crate::site::path::stretches(&s.model, &toposolid_of(&s, path));
    // Five stretches: full, coming down, flush, going up, full.
    assert_eq!(stretches.len(), 5, "{stretches:?}");
    let by_x = |x: f64| stretches.iter().find(|st| st.a[0].min(st.b[0]) <= x && x <= st.a[0].max(st.b[0])).expect("a stretch there");
    assert_eq!(by_x(3000.0).reveal, [150.0, 150.0]);
    assert_eq!(by_x(10000.0).reveal, [0.0, 0.0], "flush with the path over the ramp's width");
    let down = by_x(2000.0 + 8000.0 - 600.0 - rise / 2.0);
    assert!((down.reveal[0] - 150.0).abs() < 0.01 && down.reveal[1].abs() < 0.01, "{down:?}");
    assert!(((down.b[0] - down.a[0]).abs() - rise).abs() < 0.01, "it comes down over {rise} mm, not {}", (down.b[0] - down.a[0]).abs());
    assert_eq!(by_x(17000.0).reveal, [150.0, 150.0]);
    // Its solid is whole all along: every stretch a closed solid.
    for st in &stretches {
        let tris = crate::site::path::solid(st);
        assert!(tris.len() >= 8, "{st:?}");
        let mut edges: std::collections::BTreeMap<([i64; 3], [i64; 3]), i32> = std::collections::BTreeMap::new();
        let key = |p: [f64; 3]| p.map(|v| (v * 100.0).round() as i64);
        for t in &tris {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (a, b) = (key(a), key(b));
                *edges.entry(if a <= b { (a, b) } else { (b, a) }).or_default() += 1;
            }
        }
        assert!(edges.values().all(|n| *n == 2), "a stretch's solid is closed: {st:?}");
    }
    // A code that allows a gentler ramp makes it come down over more.
    run(&mut s, "building_code", json!({"rules": {"ramps": {"slope_max": 5}}}));
    let stretches = crate::site::path::stretches(&s.model, &toposolid_of(&s, path));
    let down = stretches.iter().find(|st| st.reveal[0] > st.reveal[1]).expect("the way down");
    assert!(((down.b[0] - down.a[0]).abs() - 3000.0).abs() < 0.01, "150 mm at 5 % is 3 m: {down:?}");
}

#[test]
fn curb_length_schedules() {
    let mut s = plain();
    let ground = long_slope(&mut s);
    run(
        &mut s,
        "path",
        json!({"host": ground, "centreline": [[2000, 10000], [18000, 10000]], "width": 3000, "curbs": {"left": true}, "name": "Road"}),
    );
    // A paved court with a curb along three of its sides.
    let court = id(&run(
        &mut s,
        "path",
        json!({"host": ground, "boundary": [[4000, 14000], [10000, 14000], [10000, 18000], [4000, 18000]], "name": "Court"}),
    ));
    let r = run(&mut s, "path_curb", json!({"id": court, "from": 1, "to": 0}));
    assert_eq!(r["curbs"], 1);
    assert_eq!(r["curb_m"], 14.0);
    let r = run(&mut s, "schedule", json!({"name": "Paving", "category": "toposolid", "fields": ["Name", "Path Length", "Curb Length"]}));
    let rows: Vec<Value> = r["rows"].as_array().cloned().unwrap_or_default();
    let row = |name: &str| rows.iter().find(|row| row[0] == json!(name)).unwrap_or_else(|| panic!("no row of {name}: {r}")).clone();
    // Lengths, in the project's units: millimetres.
    assert_eq!((row("Road")[1].clone(), row("Road")[2].clone()), (json!(16000.0), json!(16000.0)), "{r}");
    assert_eq!(row("Court")[2], json!(14000.0), "{r}");
    // All the way round, then none.
    run(&mut s, "path_curb", json!({"id": court, "remove": true}));
    assert_eq!(run(&mut s, "path_curb", json!({"id": court}))["curb_m"], 20.0);
    assert_eq!(run(&mut s, "path_curb", json!({"id": court, "remove": true}))["curbs"], 0);
    // Refused: on the toposolid itself, a corner it has not.
    let e = refused(&mut s, "path_curb", json!({"id": ground}));
    assert!(e.contains("a toposolid of its own"), "{e}");
    let e = refused(&mut s, "path_curb", json!({"id": court, "from": 0, "to": 9}));
    assert!(e.contains("`to` is a corner of its outline, 0 to 3"), "{e}");
    // IFC: the road's curb is a kerb, a proxy that says so, with its length.
    let ifc = crate::ifc::export(&s.model);
    let kerbs: Vec<&str> = ifc.lines().filter(|l| l.contains("=IFCBUILDINGELEMENTPROXY(") && l.contains(",'Kerb',")).collect();
    assert_eq!(kerbs.len(), 1, "{kerbs:?}");
    assert!(kerbs[0].contains("'Road kerb'"));
}

#[test]
fn terraces_make_flat_steps_between_walls() {
    let mut s = plain();
    let ground = long_slope(&mut s);
    // Three lines across the slope, at x = 4, 10 and 16 m: two terraces between them, level at 700 and 1300.
    let lines = json!([[[4000, 2000], [4000, 18000]], [[10000, 2000], [10000, 18000]], [[16000, 2000], [16000, 18000]]]);
    let r = run(&mut s, "terrace", json!({"host": ground, "lines": lines, "heights": [700, 1300]}));
    let terraces: Vec<u64> = r["terraces"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    assert_eq!(terraces.len(), 2);
    assert_eq!(r["walls"].as_array().unwrap().len(), 3);
    assert_eq!(toposolid_of(&s, terraces[0]).flat_top, Some(700.0));
    assert_eq!(toposolid_of(&s, terraces[0]).name, "Terrace 1");
    // Each terrace is level, whatever the ground was under it: cut where it stood higher, filled where lower.
    let at = [[5000.0, 10000.0], [9000.0, 10000.0], [11000.0, 5000.0], [15000.0, 15000.0], [2000.0, 10000.0], [18000.0, 10000.0]];
    assert_eq!(heights_at(&mut s, &at, None), vec![700.0, 700.0, 1300.0, 1300.0, 200.0, 1800.0]);
    // The ground's solid under them: the first terrace's fill stands on the ground at its low side (the ground 400 there,
    // the terrace's own 300 down from 700), and its high side is cut into the ground.
    let t = toposolid_of(&s, terraces[0]);
    let slabs = crate::site::topo::slabs(&s.model, &t);
    let (lo, hi) = slabs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), sl| {
        sl.ring.iter().fold((lo, hi), |(lo, hi), q| (lo.min(sl.bottom.at(*q)), hi.max(sl.top.at(*q))))
    });
    assert!((lo - 400.0).abs() < 0.02 && (hi - 700.0).abs() < 0.02, "from {lo} to {hi}");
    // Nothing overlaps: the ground and the terraces together fill each spot once, from the ground's bottom to the top.
    let ground_t = toposolid_of(&s, ground);
    let host_slabs = crate::site::topo::slabs(&s.model, &ground_t);
    let under =
        |q: P2| host_slabs.iter().filter(|sl| geom::contains(&sl.ring, q)).map(|sl| (sl.bottom.at(q), sl.top.at(q))).collect::<Vec<_>>();
    // Where the terrace is cut in (x = 9 m: the ground was 900, the terrace's bottom 400): the ground is left from its
    // bottom (600) down... its type is 300 thick, so nothing of it is left over 600; it stands from 600 to 400? No: its
    // bottom is 300 under its own top, 600, over the terrace's bottom, so none of it is left there.
    assert!(under(P2(9000.0, 10000.0)).is_empty(), "{:?}", under(P2(9000.0, 10000.0)));
    // Where it is filled (x = 5 m: the ground 500, the terrace's bottom 400): the ground is cut down to 400, from its
    // bottom at 200.
    let left = under(P2(5000.0, 10000.0));
    assert_eq!(left.len(), 1, "{left:?}");
    assert!((left[0].0 - 200.0).abs() < 0.02 && (left[0].1 - 400.0).abs() < 0.02, "{left:?}");
    // The middle wall stands between the two terraces: its top at the higher, 1300, its foot under the lower, 700.
    let wall = r["walls"][1].as_u64().unwrap();
    let (base, top) = heights(&s, wall);
    assert!((top - 1300.0).abs() < 1.0 && (base - 700.0).abs() < 1.0, "from {base} to {top}");
    // Moved, a terrace is level at its new height; a pad is one made by Sub-Divide.
    run(&mut s, "modify", json!({"id": terraces[1], "flat_top": 1500}));
    assert_eq!(heights_at(&mut s, &[[13000.0, 9000.0]], None), vec![1500.0]);
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert!(ids_of(&mut s, "toposolid").len() == 1, "one undo step takes the terraces and their walls back");
    let pad = run(
        &mut s,
        "subdivide",
        json!({"id": ground, "boundary": [[6000, 6000], [9000, 6000], [9000, 9000], [6000, 9000]], "flat_top": 1000}),
    );
    assert_eq!(heights_at(&mut s, &[[7000.0, 7000.0]], None), vec![1000.0]);
    assert_eq!(pad["top"], json!([1000.0, 1000.0]));
    // Refused: heights that do not match the lines, lines that cross, a line off the ground.
    let e = refused(&mut s, "terrace", json!({"host": ground, "lines": lines, "heights": [700]}));
    assert!(e.contains("`heights` is the level of each terrace"), "{e}");
    let crossed = json!([[[4000, 2000], [14000, 18000]], [[14000, 2000], [4000, 18000]]]);
    let e = refused(&mut s, "terrace", json!({"host": ground, "lines": crossed, "heights": [700]}));
    assert!(!e.is_empty());
}

fn ids_of(s: &mut Session, category: &str) -> Vec<u64> {
    run(s, "elements", json!({"category": category}))["elements"].as_array().map(|a| a.iter().map(id).collect()).unwrap_or_default()
}
