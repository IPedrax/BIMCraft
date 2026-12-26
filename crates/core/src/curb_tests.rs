//! Curbs as one swept element round a host's corners and curves: mitred, mirrored and following the host
//! ([the site](../../../docs/areas/site.md#curbs)).

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id};
use crate::view3d::P3;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} was taken: {v}"),
        Err(e) => e,
    }
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_default()
}

fn ids(v: &Value) -> Vec<Id> {
    v["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

fn curbs(s: &Session) -> Vec<Id> {
    s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Curb(_))).map(|(id, _)| *id).collect()
}

fn element(s: &mut Session, id: Id) -> Value {
    let all = run(s, "elements", json!({"category": "curb"}));
    all["elements"].as_array().and_then(|a| a.iter().find(|e| e["id"] == json!(id))).cloned().unwrap_or_else(|| panic!("no curb {id}"))
}

/// The points curb `id`'s line runs through, each [x, y, height over its level], to the millimetre.
fn line(s: &mut Session, id: Id) -> Vec<[i64; 3]> {
    let e = element(s, id);
    let points = e["points"].as_array().unwrap_or_else(|| panic!("no `points`: {e}"));
    points.iter().map(|p| [0, 1, 2].map(|k| p[k].as_f64().unwrap_or(f64::NAN).round() as i64)).collect()
}

fn square(lo: f64, hi: f64) -> Value {
    json!([[lo, lo], [hi, lo], [hi, hi], [lo, hi]])
}

fn floor(s: &mut Session, boundary: Value) -> Id {
    id(&run(s, "floor", json!({"boundary": boundary})))
}

/// The triangles curb `id` is drawn with in 3D.
fn mesh(s: &Session, id: Id) -> Vec<[P3; 3]> {
    crate::view3d::coloured(&s.model, id).into_iter().map(|t| t.0).collect()
}

/// Its volume, mm³; it must be one closed surface: each edge of its triangles walked once each way.
fn volume(tris: &[[P3; 3]]) -> f64 {
    let key = |p: &P3| p.map(|x| (x * 100.0).round() as i64);
    let mut edges: BTreeMap<([i64; 3], [i64; 3]), i32> = BTreeMap::new();
    for t in tris {
        for k in 0..3 {
            let (a, b) = (key(&t[k]), key(&t[(k + 1) % 3]));
            if a < b {
                *edges.entry((a, b)).or_default() += 1;
            } else if b < a {
                *edges.entry((b, a)).or_default() -= 1;
            }
        }
    }
    assert!(!tris.is_empty() && edges.values().all(|n| *n == 0), "not one closed surface");
    let o = tris[0][0];
    let d = |p: P3| [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
    tris.iter()
        .map(|t| {
            let [a, b, c] = t.map(d);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
        })
        .sum()
}

/// A circle of `n` sides, radius `r`, about (10 m, 10 m).
fn round(n: usize, r: f64) -> Value {
    json!(
        (0..n)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                [10000.0 + r * a.cos(), 10000.0 + r * a.sin()]
            })
            .collect::<Vec<_>>()
    )
}

#[test]
fn a_curb_round_a_floor_is_one_closed_loop_mitred_at_its_corners() {
    let mut s = Session::new();
    let f = floor(&mut s, square(1000.0, 5000.0));
    let made = ids(&run(&mut s, "curb", json!({"host": f})));
    assert_eq!(made.len(), 1, "one curb all the way round");
    assert_eq!(line(&mut s, made[0]), vec![[925, 925, 100], [5075, 925, 100], [5075, 5075, 100], [925, 5075, 100]]);
    // 150 wide round a 4 m square, 300 deep, with nothing missing at the corners and nothing inside twice.
    let want = (4300.0f64.powi(2) - 4000.0f64.powi(2)) * 300.0;
    let got = volume(&mesh(&s, made[0]));
    assert!((got - want).abs() < want * 1e-6, "{got} against {want}");
    // Its length is its centre line's, all the way round.
    assert_eq!(element(&mut s, made[0])["length"], json!(16600.0));
}

#[test]
fn a_curb_along_a_curve_is_one_smooth_sweep() {
    let mut s = Session::new();
    let f = floor(&mut s, round(48, 5000.0));
    let made = ids(&run(&mut s, "curb", json!({"host": f})));
    assert_eq!(made.len(), 1);
    let tris = mesh(&s, made[0]);
    // The ring between two 48-gons, 150 apart, 300 deep: watertight, no end faces between its facets.
    let half = std::f64::consts::PI / 48.0;
    let area = |apothem: f64| 48.0 * apothem * apothem * half.tan();
    let inner = 5000.0 * half.cos();
    let want = (area(inner + 150.0) - area(inner)) * 300.0;
    let got = volume(&tris);
    assert!((got - want).abs() < want * 1e-5, "{got} against {want}");
    assert_eq!(tris.len(), 48 * 4 * 2, "four faces swept over each facet, and nothing across it");
}

#[test]
fn a_curb_keeps_whole_where_it_turns_and_climbs_at_once() {
    let mut s = Session::new();
    let points = json!([[0, 0, 0], [0, 20000, 0], [20000, 0, 2000], [20000, 20000, 2000]]);
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": square(0.0, 20000.0), "points": points})));
    let patio = id(&run(&mut s, "hardscape", json!({"host": ground, "boundary": square(4000.0, 8000.0)})));
    let made = ids(&run(&mut s, "curb", json!({"host": patio, "type": "Splayed 150 x 300"})));
    assert_eq!(made.len(), 1);
    assert_eq!(line(&mut s, made[0]), vec![[3925, 3925, 500], [8075, 3925, 900], [8075, 8075, 900], [3925, 8075, 500]]);
    let got = volume(&mesh(&s, made[0]));
    // Its section, 45000 less the splay's triangle, along a line 4 x 4150 in plan.
    let section = 150.0 * 300.0 - 75.0 * 75.0 / 2.0;
    assert!((got / (section * 16600.0) - 1.0).abs() < 0.01, "{got}");
}

#[test]
fn curbs_added_edge_by_edge_grow_into_one_and_come_off_edge_by_edge() {
    let mut s = Session::new();
    let f = floor(&mut s, square(1000.0, 5000.0));
    let first = ids(&run(&mut s, "curb", json!({"host": f, "edges": [0]})))[0];
    assert_eq!(line(&mut s, first), vec![[1000, 925, 100], [5000, 925, 100]]);
    // The next edge's joins it at the corner, mitred, whichever of them was there first.
    assert_eq!(ids(&run(&mut s, "curb", json!({"host": f, "edges": [1]}))), vec![first]);
    assert_eq!(line(&mut s, first), vec![[1000, 925, 100], [5075, 925, 100], [5075, 5000, 100]]);
    volume(&mesh(&s, first));
    assert!(refused(&mut s, "curb", json!({"host": f, "edges": [1]})).contains("has a curb already"));
    // One before it runs into its start, and the last closes the loop.
    assert_eq!(ids(&run(&mut s, "curb", json!({"host": f, "edges": [3]}))), vec![first]);
    assert_eq!(line(&mut s, first), vec![[925, 5000, 100], [925, 925, 100], [5075, 925, 100], [5075, 5000, 100]]);
    run(&mut s, "curb", json!({"host": f, "edges": [2]}));
    assert_eq!((curbs(&s), line(&mut s, first).len()), (vec![first], 4));
    volume(&mesh(&s, first));
}

#[test]
fn a_curb_loses_an_edge_from_its_middle_and_is_two() {
    let mut s = Session::new();
    let f = floor(&mut s, json!([[0, 0], [4000, 0], [6000, 2000], [6000, 6000], [0, 6000]]));
    let one = ids(&run(&mut s, "curb", json!({"host": f, "edges": [0, 1, 2]})))[0];
    assert_eq!(line(&mut s, one).len(), 4);
    let r = run(&mut s, "curb", json!({"host": f, "edges": [1], "remove": true}));
    assert_eq!(curbs(&s).len(), 2, "{r}");
    assert_eq!(line(&mut s, one), vec![[0, -75, 100], [4000, -75, 100]]);
    let other = curbs(&s).into_iter().find(|x| *x != one).unwrap();
    assert_eq!(line(&mut s, other), vec![[6075, 2000, 100], [6075, 6000, 100]]);
    // The gap closed again, they are one.
    run(&mut s, "curb", json!({"host": f, "edges": [1]}));
    assert_eq!(curbs(&s), vec![one]);
    run(&mut s, "curb", json!({"host": f, "remove": true}));
    assert!(curbs(&s).is_empty());
}

#[test]
fn two_types_of_curb_meet_in_a_mitre_at_a_corner() {
    let mut s = Session::new();
    let f = floor(&mut s, square(1000.0, 5000.0));
    let a = ids(&run(&mut s, "curb", json!({"host": f, "edges": [0]})))[0];
    let b = ids(&run(&mut s, "curb", json!({"host": f, "edges": [1], "type": "Splayed 150 x 300"})))[0];
    assert_ne!(a, b, "another type is another curb");
    // Each is cut on the line halving the corner at (5000, 1000): nothing of the one past it, nor of the other.
    let over = |s: &Session, id: Id, sign: f64| mesh(s, id).iter().flatten().all(|p| sign * ((p[0] - 5000.0) + (p[1] - 1000.0)) <= 0.01);
    assert!(over(&s, a, 1.0) && over(&s, b, -1.0), "{:?} {:?}", mesh(&s, a), mesh(&s, b));
    assert!(mesh(&s, a).iter().flatten().any(|p| (p[0] - 5150.0).abs() < 0.01 && (p[1] - 850.0).abs() < 0.01), "out to the corner");
}

/// How far the top of curb `id`, at height `z`, reaches along y at x = `x`: from, to.
fn top_at(s: &Session, id: Id, x: f64, z: f64) -> (f64, f64) {
    let on = |t: &[P3; 3]| t.iter().all(|p| (p[2] - z).abs() < 0.01);
    let ys: Vec<f64> = mesh(s, id)
        .iter()
        .filter(|t| on(t))
        .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
        .filter(|(a, b)| (a[0] - x) * (b[0] - x) < 0.0)
        .map(|(a, b)| a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]))
        .collect();
    (ys.iter().copied().fold(f64::INFINITY, f64::min).round(), ys.iter().copied().fold(f64::NEG_INFINITY, f64::max).round())
}

#[test]
fn space_mirrors_a_curb_where_it_stands() {
    let mut s = Session::new();
    let f = floor(&mut s, square(1000.0, 5000.0));
    let one = ids(&run(&mut s, "curb", json!({"host": f, "edges": [0], "type": "Splayed 150 x 300"})))[0];
    let was = line(&mut s, one);
    // Between y 850 and 1000, against the floor's edge, its splay on the floor's side.
    assert_eq!(top_at(&s, one, 3000.0, 100.0), (850.0, 925.0));
    let r = run(&mut s, "flip", json!({"ids": [one], "cycle": "auto"}));
    assert_eq!(r["flipped"], json!([one]), "{r}");
    // It hasn't moved: its splay is on the other side.
    assert_eq!(line(&mut s, one), was);
    assert_eq!(top_at(&s, one, 3000.0, 100.0), (925.0, 1000.0));
    volume(&mesh(&s, one));
    // It stays so as the floor changes, and is turned back by the same.
    run(&mut s, "modify", json!({"id": f, "boundary": [[1000, 0], [5000, 0], [5000, 5000], [1000, 5000]]}));
    assert_eq!(top_at(&s, one, 3000.0, 100.0), (-75.0, 0.0));
    run(&mut s, "flip", json!({"ids": [one]}));
    assert_eq!(top_at(&s, one, 3000.0, 100.0), (-150.0, -75.0));
    // Drawn free, the same.
    let free = ids(&run(&mut s, "curb", json!({"points": [[0, 9000], [4000, 9000]], "type": "Splayed 150 x 300"})))[0];
    assert_eq!(top_at(&s, free, 2000.0, 0.0), (8925.0, 9000.0));
    run(&mut s, "flip", json!({"ids": [free]}));
    assert_eq!(top_at(&s, free, 2000.0, 0.0), (9000.0, 9075.0));
    // A square one would look the same, on an edge or off it, and says so.
    let plain = ids(&run(&mut s, "curb", json!({"points": [[0, 12000], [4000, 12000]]})))[0];
    let square = ids(&run(&mut s, "curb", json!({"host": f, "edges": [2]})))[0];
    for id in [plain, square] {
        assert!(refused(&mut s, "flip", json!({"ids": [id]})).contains("the same either way"));
    }
}

/// How far from (10 m, 10 m) the points of curb `id`'s line are: the least, the most.
fn radii(s: &mut Session, id: Id) -> (i64, i64) {
    let of: Vec<f64> = line(s, id).iter().map(|p| (p[0] as f64 - 10000.0).hypot(p[1] as f64 - 10000.0)).collect();
    (of.iter().copied().fold(f64::INFINITY, f64::min).round() as i64, of.iter().copied().fold(0.0, f64::max).round() as i64)
}

#[test]
fn a_curb_goes_round_a_circular_hole_in_a_hardscape() {
    let mut s = Session::new();
    let f = id(&run(&mut s, "hardscape", json!({"boundary": square(4000.0, 16000.0), "openings": [round(48, 2000.0)]})));
    // A click on the hole's edge takes the whole circle; its edges are counted on from the outline's.
    let at = P2(10000.0 + 2000.0 * 0.0654f64.cos(), 10000.0 + 2000.0 * 0.0654f64.sin());
    let picked = crate::site::curb::edges_at(&s.model, at, 50.0, false).expect("the hole's edge");
    assert_eq!((picked.host, picked.edges.clone()), (f, (4..52).collect::<Vec<usize>>()));
    let one = ids(&run(&mut s, "curb", json!({"host": f, "edges": picked.edges})));
    assert_eq!(one.len(), 1, "one curb all the way round it");
    // Inside the hole and against its edge.
    let (from, to) = radii(&mut s, one[0]);
    assert!(from >= 1920 && to <= 1926, "{from} to {to}");
    assert_eq!(line(&mut s, one[0]).len(), 48);
    volume(&mesh(&s, one[0]));
    assert!(crate::site::curb::edges_at(&s.model, at, 50.0, true).is_some_and(|p| p.edges.len() == 48), "Remove from Edges takes it");
    // Every edge that has none yet: the outline's, a curb of its own.
    let rest = ids(&run(&mut s, "curb", json!({"host": f})));
    assert_eq!((rest.len(), curbs(&s).len()), (1, 2));
    assert_eq!(line(&mut s, rest[0])[0], [3925, 3925, 100]);
    assert!(refused(&mut s, "curb", json!({"host": f})).contains("already"));
    assert!(refused(&mut s, "curb", json!({"host": f, "edges": [52]})).contains("52"));
    // Its splay is on the paving's side, as round the outline.
    let hole = curbs(&s)[0];
    run(&mut s, "modify", json!({"id": hole, "type": "Splayed 150 x 300"}));
    let tops: Vec<f64> =
        mesh(&s, hole).iter().flatten().filter(|p| (p[2] - 100.0).abs() < 0.01).map(|p| (p[0] - 10000.0).hypot(p[1] - 10000.0)).collect();
    assert!(tops.iter().all(|r| *r < 1930.0), "the splay is cut from the edge's side");
    run(&mut s, "curb", json!({"host": f, "edges": (4..52).collect::<Vec<usize>>(), "remove": true}));
    assert_eq!(curbs(&s), rest);
}

#[test]
fn a_curb_round_a_hole_follows_it() {
    let mut s = Session::new();
    let small = json!([[5000, 5000], [6000, 5000], [6000, 6000], [5000, 6000]]);
    let f = id(&run(&mut s, "hardscape", json!({"boundary": square(4000.0, 16000.0), "openings": [small, round(24, 2000.0)]})));
    let all = ids(&run(&mut s, "curb", json!({"host": f})));
    assert_eq!(all.len(), 3);
    let [outer, square_one, hole] = [all[0], all[1], all[2]];
    let (_, was) = radii(&mut s, hole);
    // Made bigger, by another count of sides.
    run(&mut s, "modify", json!({"id": f, "openings": [small, round(48, 3000.0)]}));
    let (from, to) = radii(&mut s, hole);
    assert!(was < 1935 && from > 2900 && to <= 2930, "{was}, {from} to {to}");
    // The other hole filled in: its curb goes with it, the rest stay where they are.
    let outline = line(&mut s, outer);
    run(&mut s, "modify", json!({"id": f, "openings": [round(48, 3000.0)]}));
    assert_eq!(curbs(&s), vec![outer, hole], "not {square_one}");
    assert_eq!((radii(&mut s, hole), line(&mut s, outer)), ((from, to), outline.clone()));
    // A corner put in the outline: the hole's edges are counted from another number, and its curb is where it was.
    run(&mut s, "modify", json!({"id": f, "boundary": [[4000, 4000], [10000, 3000], [16000, 4000], [16000, 16000], [4000, 16000]]}));
    assert_eq!((radii(&mut s, hole), line(&mut s, outer).len()), ((from, to), 5));
    // Moved with the hardscape, and copied with it.
    run(&mut s, "move", json!({"ids": [f], "by": [1000, 0]}));
    assert!(line(&mut s, hole).iter().all(|p| ((p[0] as f64 - 11000.0).hypot(p[1] as f64 - 10000.0) - 2925.0).abs() < 8.0));
    let made = ids(&run(&mut s, "copy", json!({"ids": [f, outer, hole], "by": [30000, 0]})));
    let on: Vec<Id> = made.iter().copied().filter(|x| curbs(&s).contains(x)).collect();
    assert!(on.len() == 2 && on.iter().all(|x| !element(&mut s, *x)["host"].is_null()), "{made:?}");
    run(&mut s, "mirror", json!({"ids": [f], "axis": [[0, 0], [0, 1000]], "copy": false}));
    assert!(line(&mut s, hole).iter().all(|p| ((p[0] as f64 + 11000.0).hypot(p[1] as f64 - 10000.0) - 2925.0).abs() < 8.0));
}

#[test]
fn a_curb_follows_the_edges_of_its_hardscape() {
    let mut s = Session::new();
    let f = id(&run(&mut s, "hardscape", json!({"boundary": square(1000.0, 5000.0)})));
    let one = ids(&run(&mut s, "curb", json!({"host": f, "edges": [0, 1]})))[0];
    // The south edge pulled a metre south.
    run(&mut s, "modify", json!({"id": f, "boundary": [[1000, 0], [5000, 0], [5000, 5000], [1000, 5000]]}));
    assert_eq!(line(&mut s, one), vec![[1000, -75, 100], [5075, -75, 100], [5075, 5000, 100]]);
    // A point put in that edge: both halves keep it.
    run(&mut s, "modify", json!({"id": f, "boundary": [[1000, 0], [3000, -1000], [5000, 0], [5000, 5000], [1000, 5000]]}));
    let bent = line(&mut s, one);
    assert_eq!((curbs(&s).len(), bent.len(), bent[3]), (1, 4, [5075, 5000, 100]), "{bent:?}");
    // The outline drawn again from another corner, the other way round.
    let sketch = json!([[[1000, 5000], [5000, 5000]], [[5000, 5000], [5000, 0]], [[5000, 0], [1000, 0]], [[1000, 0], [1000, 5000]]]);
    run(&mut s, "edit_boundary", json!({"id": f, "sketch": sketch}));
    assert_eq!(line(&mut s, one), vec![[1000, -75, 100], [5075, -75, 100], [5075, 5000, 100]]);
    // Raised, moved, turned and mirrored with it.
    run(&mut s, "modify", json!({"id": f, "offset": 200}));
    assert_eq!(line(&mut s, one)[0], [1000, -75, 300]);
    run(&mut s, "move", json!({"ids": [f], "by": [1000, 500]}));
    assert_eq!(line(&mut s, one), vec![[2000, 425, 300], [6075, 425, 300], [6075, 5500, 300]]);
    run(&mut s, "rotate", json!({"ids": [f, one], "about": [0, 0], "angle": 90}));
    assert_eq!(line(&mut s, one), vec![[-425, 2000, 300], [-425, 6075, 300], [-5500, 6075, 300]]);
    // Undone, it is where it was.
    run(&mut s, "undo", json!({}));
    assert_eq!(line(&mut s, one)[0], [2000, 425, 300]);
    run(&mut s, "mirror", json!({"ids": [f], "axis": [[0, 0], [0, 1000]], "copy": false}));
    let got = line(&mut s, one);
    assert_eq!(got.first().map(|p| p[1]).max(got.last().map(|p| p[1])), Some(5500), "{got:?}");
    assert!(got.contains(&[-6075, 425, 300]), "{got:?}");
    volume(&mesh(&s, one));
}

#[test]
fn a_curb_along_a_path_follows_its_centreline_and_width() {
    let mut s = Session::new();
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": square(0.0, 20000.0)})));
    let path = id(&run(&mut s, "hardscape", json!({"host": ground, "centreline": [[2000, 10000], [12000, 10000]], "width": 2000})));
    // Along its south side alone.
    let one = ids(&run(&mut s, "curb", json!({"host": path, "edges": [0]})))[0];
    assert_eq!(line(&mut s, one), vec![[2000, 8925, 100], [12000, 8925, 100]]);
    run(&mut s, "modify", json!({"id": path, "hardscape": {"width": 3000}}));
    assert_eq!(line(&mut s, one), vec![[2000, 8425, 100], [12000, 8425, 100]]);
    // The line bent at a new point: the curb runs along the whole of that side, and not round the ends.
    run(&mut s, "modify", json!({"id": path, "hardscape": {"centreline": [[2000, 10000], [8000, 10000], [12000, 14000]]}}));
    let got = line(&mut s, one);
    assert_eq!((curbs(&s).len(), got.len(), got[0]), (1, 3, [2000, 8425, 100]), "{got:?}");
}

/// One point of a survey large enough to be triangulated only round it (`edit_shape {change}`): the paving on that ground
/// lies on it again and its curb goes with it, as the whole shape given anew leaves them.
#[test]
fn a_curb_follows_its_hardscape_when_one_point_of_the_ground_changes() {
    let grid = |x: i32, y: i32| (f64::from(x) * 1000.0, f64::from(y) * 1000.0);
    // The ground's points, the one at `was` at `now` instead.
    let points = |was: (i32, i32), now: [f64; 3]| -> Value {
        let at = |x, y| {
            if (x, y) == was { json!({"at": [now[0], now[1]], "z": now[2]}) } else { json!({"at": grid(x, y), "z": 10 * ((x * y) % 7)}) }
        };
        (0..=20).flat_map(|x| (0..=20).map(move |y| (x, y))).map(|(x, y)| at(x, y)).collect::<Vec<_>>().into()
    };
    let site = || {
        let mut s = Session::new();
        let ground = id(&run(&mut s, "toposolid", json!({"boundary": square(0.0, 20000.0)})));
        run(&mut s, "edit_shape", json!({"id": ground, "points": points((9, 9), [9000.0, 9000.0, 40.0])}));
        let paving = id(&run(&mut s, "hardscape", json!({"host": ground, "boundary": square(6500.0, 12500.0)})));
        let round = ids(&run(&mut s, "curb", json!({"host": paving})))[0];
        let edge = ids(&run(&mut s, "curb", json!({"host": ground, "edges": [0]})))[0];
        (s, ground, round, edge)
    };
    let steps: [((i32, i32), Value, [f64; 3]); 3] = [
        // Beside the paving's west edge: raised, then moved sideways too.
        ((6, 9), json!({"from": [6000, 9000], "z": 900}), [6000.0, 9000.0, 900.0]),
        ((7, 9), json!({"from": [7000, 9000], "at": [6800, 9300], "z": 700}), [6800.0, 9300.0, 700.0]),
        // On the ground's own south edge.
        ((10, 0), json!({"from": [10000, 0], "z": 600}), [10000.0, 0.0, 600.0]),
    ];
    for (was, change, now) in steps {
        let (mut one, ground, round, edge) = site();
        let before = (line(&mut one, round), line(&mut one, edge));
        run(&mut one, "edit_shape", json!({"id": ground, "change": [change]}));
        let after = (line(&mut one, round), line(&mut one, edge));
        assert!(if was.1 == 0 { before.1 != after.1 } else { before.0 != after.0 }, "{was:?}: the curb stayed as it was");
        assert!(!element(&mut one, round)["host"].is_null() && !element(&mut one, edge)["host"].is_null());
        volume(&mesh(&one, round));
        let (mut whole, ground, round, edge) = site();
        // The point (9, 9) is at its own height in `points` too, unless it is the one changed.
        run(&mut whole, "edit_shape", json!({"id": ground, "points": points(was, now)}));
        assert_eq!((line(&mut whole, round), line(&mut whole, edge)), after, "{was:?}: as the whole shape gives");
        // Undone, both are where they were.
        run(&mut one, "undo", json!({}));
        assert_eq!((line(&mut one, round), line(&mut one, edge)), before);
    }
}

#[test]
fn a_curb_goes_its_own_way_when_it_is_moved_and_with_its_host_when_that_is_deleted() {
    let mut s = Session::new();
    let f = floor(&mut s, square(1000.0, 5000.0));
    let one = ids(&run(&mut s, "curb", json!({"host": f, "edges": [0]})))[0];
    assert_eq!(element(&mut s, one)["host"], json!(f));
    // Moved by itself it is a curb drawn free, which the floor's edges move no more; and the edge takes another.
    run(&mut s, "move", json!({"ids": [one], "by": [0, -3000]}));
    assert!(element(&mut s, one)["host"].is_null());
    run(&mut s, "modify", json!({"id": f, "boundary": [[1000, 500], [5000, 500], [5000, 5000], [1000, 5000]]}));
    assert_eq!(line(&mut s, one), vec![[1000, -2075, 100], [5000, -2075, 100]]);
    let two = ids(&run(&mut s, "curb", json!({"host": f, "edges": [0]})))[0];
    assert_ne!(one, two);
    // Copied with the floor, the copy is on the copy; copied alone, it is free.
    let made = ids(&run(&mut s, "copy", json!({"ids": [two, f], "by": [10000, 0]})));
    let (copy, on) = made.iter().partition::<Vec<Id>, _>(|x| curbs(&s).contains(x));
    assert_eq!(element(&mut s, copy[0])["host"], json!(on[0]));
    let alone = ids(&run(&mut s, "copy", json!({"ids": [two], "by": [0, 20000]})))[0];
    assert!(element(&mut s, alone)["host"].is_null());
    // The floor deleted, its curb stands where it did, a curb drawn free.
    let was = line(&mut s, two);
    run(&mut s, "delete", json!({"ids": [f]}));
    assert_eq!((line(&mut s, two), element(&mut s, two)["host"].clone()), (was, Value::Null));
    assert_eq!(element(&mut s, copy[0])["host"], json!(on[0]), "the copy keeps its own");
}

#[test]
fn a_wider_type_keeps_a_curb_against_its_edge() {
    let mut s = Session::new();
    let f = floor(&mut s, square(1000.0, 5000.0));
    let one = ids(&run(&mut s, "curb", json!({"host": f})))[0];
    run(&mut s, "type", json!({"category": "curb", "name": "Curb 150 x 300", "width": 250, "lift": 50}));
    assert_eq!(line(&mut s, one)[0], [875, 875, 50]);
}

#[test]
fn a_curb_drawn_on_from_its_end_is_one_curb_and_closes_where_it_began() {
    let mut s = Session::new();
    let one = ids(&run(&mut s, "curb", json!({"points": [[0, 0], [4000, 0]]})))[0];
    for (a, b) in [([4000, 0], [4000, 3000]), ([4000, 3000], [0, 3000])] {
        assert_eq!(ids(&run(&mut s, "curb", json!({"points": [a, b]}))), vec![one]);
    }
    assert_eq!(line(&mut s, one).len(), 4);
    run(&mut s, "curb", json!({"points": [[0, 3000], [0, 0]]}));
    assert_eq!((curbs(&s), line(&mut s, one).len()), (vec![one], 4));
    let want = (4150.0 * 3150.0 - 3850.0 * 2850.0) * 300.0;
    let got = volume(&mesh(&s, one));
    assert!((got - want).abs() < want * 1e-6, "{got} against {want}");
    // Another type, or one off its end, is a curb of its own.
    run(&mut s, "curb", json!({"points": [[9000, 0], [12000, 0]]}));
    run(&mut s, "curb", json!({"points": [[12000, 0], [12000, 3000]], "type": "Splayed 150 x 300"}));
    assert_eq!(curbs(&s).len(), 3);
}

#[test]
fn a_curb_round_a_floor_is_drawn_picked_cut_and_exported_as_a_ring() {
    let mut s = Session::new();
    let f = floor(&mut s, square(1000.0, 5000.0));
    let one = ids(&run(&mut s, "curb", json!({"host": f})))[0];
    // In plan: picked on its band, not over the floor inside it.
    let view = crate::render::View { scale: 0.1, cx: 3000.0, cy: 3000.0, width: 800, height: 800, angle: 0.0 };
    let d = crate::render::draw(&s.model, 100000, view);
    assert!(d.pick_all(view.px(P2(3000.0, 850.0)), 2.0).contains(&one), "its outer edge");
    assert!(!d.pick_all(view.px(P2(3000.0, 3000.0)), 2.0).contains(&one), "not the middle of the floor");
    // A box cut level through it fills its band alone.
    run(&mut s, "section_box", json!({"min": [0, 0, -2000], "max": [6000, 6000, 50]}));
    let look = crate::graphics::Look::of_3d(&s.model);
    let caps = crate::view3d::CapSource::new(&s.model).caps(&s.model, &look, (50.0, crate::graphics::Detail::Fine));
    let area: f64 =
        caps.tris.iter().filter(|t| t.owner == one && t.normal[2] > 0.5).map(|t| geom::area(&t.p.map(|p| P2(p[0], p[1]))).abs()).sum();
    let want = 4300.0f64.powi(2) - 4000.0f64.powi(2);
    assert!((area - want).abs() < 1.0, "{area} against {want}");
    // Its bounds hold all of it, and IFC writes it whole, a curb of its type.
    let crate::bounds::Bounds::Box([lo, hi]) = crate::bounds::primitive(&s.model, one) else { panic!("no bounds") };
    assert!(lo[0] <= 850.0 && lo[1] <= 850.0 && lo[2] <= -200.0 && hi[0] >= 5150.0 && hi[1] >= 5150.0 && hi[2] >= 100.0);
    let file = crate::ifc::export(&s.model);
    let member = file.lines().find(|l| l.contains("=IFCMEMBER(")).expect("a member");
    assert!(member.contains(".USERDEFINED.") && member.contains("'CURB'"), "{member}");
    assert!(file.contains("IFCTRIANGULATEDFACESET"), "its swept body");
    // Saved and read, it is the same curb.
    let text = serde_json::to_string(&s.model).unwrap();
    let (read, left_out) = crate::model::Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(read.elements.get(one), s.model.elements.get(one));
}

#[test]
fn a_curb_all_round_fills_only_itself_in_plan() {
    let mut s = Session::new();
    let f = floor(&mut s, square(1000.0, 5000.0));
    let one = ids(&run(&mut s, "curb", json!({"host": f})))[0];
    let level = s.model.levels()[0].0;
    run(&mut s, "detail", json!({"view": level, "detail": "fine"}));
    let view = crate::render::View { angle: 0.0, scale: 0.1, cx: 3000.0, cy: 3000.0, width: 600, height: 600 };
    let drawing = crate::render::draw(&s.model, level, view);
    // A canvas fills each ring of a fill by itself: none of the curb's may go round the floor's middle.
    let mut filled = 0;
    for (prim, _) in drawing.prims.iter().zip(&drawing.owners).filter(|(_, owner)| **owner == Some(one)) {
        let crate::render::Prim::Fill { rings, .. } = prim else { continue };
        for ring in rings {
            let ring: Vec<P2> = ring.iter().map(|q| P2(f64::from(q.0), f64::from(q.1))).collect();
            assert!(!geom::contains(&ring, P2(300.0, 300.0)), "{ring:?}");
            filled += 1;
        }
    }
    assert!(filled >= 4, "its four sides are filled: {filled}");
}

#[test]
fn a_curb_line_that_isnt_one_is_refused() {
    let mut s = Session::new();
    let one = ids(&run(&mut s, "curb", json!({"points": [[0, 0], [4000, 0], [4000, 3000]]})))[0];
    let beam = ids(&run(&mut s, "beam", json!({"points": [[0, 9000], [4000, 9000]]})))[0];
    // An edge its host hasn't got is none it could follow: it is off its host, as it lies.
    let f = floor(&mut s, square(20000.0, 24000.0));
    let on = ids(&run(&mut s, "curb", json!({"host": f, "edges": [0]})))[0];
    let host = s.model.guid(f);
    run(&mut s, "modify", json!({"id": on, "start": [20000, 19000], "curb": {"host": host, "edges": [u64::MAX]}}));
    assert!(element(&mut s, on)["host"].is_null());
    for (id, p) in [
        (one, json!({"bends": [[1e12, 0, 0]]})),
        (one, json!({"host": "00000000-0000-4000-8000-000000000000"})),
        (one, json!({"bends": [], "closed": true})),
        (beam, json!({"flip": true})),
    ] {
        refused(&mut s, "modify", json!({"id": id, "curb": p}));
    }
}

#[test]
fn a_curb_goes_with_its_floor_into_a_group_and_onto_the_clipboard() {
    let mut s = Session::new();
    let f = floor(&mut s, square(1000.0, 5000.0));
    let one = ids(&run(&mut s, "curb", json!({"host": f, "edges": [0, 1]})))[0];
    // Pasted with its floor, on that; alone in another place, free.
    let placed = run(&mut s, "copy", json!({"ids": [f, one], "by": [0, 10000]}));
    assert_eq!(ids(&placed).len(), 2, "{placed}");
    let group = run(&mut s, "create_group", json!({"ids": [f, one], "name": "Patio"}));
    let g = id(&group);
    assert!(g > 0, "{group}");
    run(&mut s, "copy", json!({"ids": [g], "by": [20000, 0]}));
    let far = curbs(&s).into_iter().find(|x| line(&mut s.clone(), *x)[0][0] > 15000).expect("the group's copy has its curb");
    assert_eq!(line(&mut s, far), vec![[21000, 925, 100], [25075, 925, 100], [25075, 5000, 100]]);
    let host = element(&mut s, far)["host"].as_u64().unwrap();
    assert!(host != f && host != 0, "on the copy's floor");
    volume(&mesh(&s, far));
}
