use serde_json::{Value, json};

use super::{Slope, SlopePattern, slopes};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, Roof};
use crate::render::{Drawing, Part, Prim, View, draw};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

/// A session with a roof type of courses 200 mm apart up the slope and, `seams` apart, lines up it.
fn slated(seams: f64) -> Session {
    let mut s = Session::new();
    let lines = json!([{"angle": 0, "spacing": 200}, {"angle": 90, "spacing": seams}]);
    run(&mut s, "fill_pattern", json!({"name": "Slates", "target": "model", "lines": lines}));
    run(&mut s, "material", json!({"name": "Slate", "surface": "Slates"}));
    run(&mut s, "type", json!({"category": "roof", "name": "Slated", "layers": [{"material": "Slate", "thickness": 100}]}));
    s
}

/// 8 in 12, in degrees.
const PITCH: f64 = 33.690_067_525_979_785;

const HIP: [[f64; 2]; 4] = [[0.0, 0.0], [10000.0, 0.0], [10000.0, 6000.0], [0.0, 6000.0]];

fn hip(s: &mut Session, more: Value) -> Id {
    let mut p = json!({"boundary": HIP, "slope": PITCH, "type": "Slated", "overhang": 0, "level": 100001});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    run(s, "roof", p)["id"].as_u64().unwrap()
}

fn roof(s: &Session, id: Id) -> &Roof {
    match s.model.elements.get(id) {
        Some(Element::Roof(r)) => r,
        other => panic!("{other:?}"),
    }
}

fn plan(s: &Session) -> Drawing {
    let view = View { angle: 0.0, scale: 0.1, cx: 5000.0, cy: 3000.0, width: 1600, height: 1200 };
    draw(&s.model, 100001, view)
}

/// The lines of `id`'s pattern in `d`, in its view's mm.
fn lines(d: &Drawing, id: Id) -> Vec<(P2, P2)> {
    (d.prims.iter().zip(&d.owners).zip(&d.parts))
        .filter(|((_, o), part)| **o == Some(id) && **part == Part::Pattern)
        .filter_map(|((p, _), _)| match p {
            Prim::Line { pts, .. } if pts.len() == 2 => Some((d.view.mm(pts[0]), d.view.mm(pts[1]))),
            _ => None,
        })
        .collect()
}

/// How far to the left of `way` the lines of `all` that run along it and pass within `area` lie, in order.
fn across(all: &[(P2, P2)], way: P2, area: &[P2]) -> Vec<f64> {
    let way = way.unit();
    let mut out: Vec<f64> = all
        .iter()
        .filter(|(a, b)| a.dist(*b) > 50.0 && (*b - *a).unit().cross(way).abs() < 2e-3 && geom::contains(area, (*a + *b) * 0.5))
        .map(|(a, b)| way.cross((*a + *b) * 0.5))
        .collect();
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 2.0);
    out
}

/// The slope to the south of the hip roof, in plan, clear of its hips.
const SOUTH: [P2; 4] = [P2(200.0, -1.0), P2(9800.0, -1.0), P2(7100.0, 2900.0), P2(2900.0, 2900.0)];

fn beside(all: &[f64], at: f64) -> bool {
    all.iter().any(|x| (x - at).abs() < 1.0)
}

fn slope(s: &Session, id: Id, edge: usize) -> Slope {
    slopes(&s.model, roof(s, id)).into_iter().find(|s| s.edges.contains(&edge)).unwrap()
}

#[test]
fn a_plan_shows_each_slopes_courses_as_close_as_they_are_from_above() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({}));
    let all = lines(&plan(&s), id);
    let courses = across(&all, P2(1.0, 0.0), &SOUTH);
    assert!(courses.len() > 10, "{courses:?}");
    for w in courses.windows(2) {
        assert!((w[1] - w[0] - 200.0 * PITCH.to_radians().cos()).abs() < 1.0, "166.4 apart: {courses:?}");
    }
    assert!(beside(&courses, 0.0) || beside(&courses, 166.41), "from the eave: {courses:?}");
    let seams = across(&all, P2(0.0, 1.0), &SOUTH);
    assert!(seams.windows(2).all(|w| (w[1] - w[0] - 600.0).abs() < 1.0) && beside(&seams, -4800.0), "{seams:?}");
    // On the slope to the east the courses run north.
    let east = [P2(10001.0, 300.0), P2(10001.0, 5700.0), P2(7200.0, 3000.0)];
    assert!(across(&all, P2(0.0, 1.0), &east).len() > 10);
}

#[test]
fn a_plan_and_an_elevation_show_the_same_courses() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({}));
    let check = |s: &mut Session| {
        let v = run(s, "section", json!({"start": [0, -3000], "end": [10000, -3000]}))["id"].as_u64().unwrap();
        let view = crate::render::section_fit(&s.model, v, 1600, 1000);
        let seen = lines(&crate::render::section_picture_and_over(&s.model, v, view, view, &[]).1, id);
        let mut heights: Vec<f64> = seen.iter().filter(|(a, b)| a.dist(*b) > 400.0 && (a.1 - b.1).abs() < 2.0).map(|(a, _)| a.1).collect();
        heights.sort_by(f64::total_cmp);
        heights.dedup_by(|a, b| (*a - *b).abs() < 20.0);
        let top = slope(s, id, 0).top;
        let courses = across(&lines(&plan(s), id), P2(1.0, 0.0), &SOUTH);
        let up: Vec<f64> = courses.iter().map(|y| top.at(P2(5000.0, *y))).collect();
        assert!(up.len() > 8, "{up:?}");
        let near = view.scale.recip() * 1.5;
        for z in &up {
            assert!(heights.iter().any(|h| (h - z).abs() < near), "{z} of the plan isn't among {heights:?}");
        }
    };
    check(&mut s);
    // Moved in plan, turned in none: both show it.
    let v = run(&mut s, "move_pattern", json!({"id": id, "edge": 0, "by": [0, 50]}));
    assert_eq!((v["edge"].clone(), v["faces"].clone()), (json!(0), json!("1 of 4")), "{v}");
    check(&mut s);
}

#[test]
fn a_seam_is_laid_on_a_line_in_a_plan_and_a_course_in_an_elevation() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({}));
    // By a line of it, its slope is found.
    let v = run(&mut s, "align_pattern", json!({"id": id, "line": [[4800, 500], [4800, 1500]], "to": [[5000, 0], [5000, 9]]}));
    assert_eq!((v["edge"].clone(), v["faces"].clone()), (json!(0), Value::Null), "{v}");
    let is = roof(&s, id).surface_patterns.clone();
    assert!(is.len() == 1 && is[0].start.1.is_none() && is[0].angle == 0.0, "its courses stay at the eave: {is:?}");
    let seams = across(&lines(&plan(&s), id), P2(0.0, 1.0), &SOUTH);
    assert!(beside(&seams, -5000.0), "{seams:?}");
    // The first course over the eave, laid at 300 mm over it as an elevation shows it.
    let v = run(&mut s, "section", json!({"start": [0, -3000], "end": [10000, -3000]}))["id"].as_u64().unwrap();
    let eave = slope(&s, id, 0).top.at(P2(5000.0, 0.0));
    let course = eave + 200.0 * PITCH.to_radians().sin();
    let (line, to) = (json!([[2900, course], [3100, course]]), json!([[0, eave + 300.0], [9, eave + 300.0]]));
    run(&mut s, "align_pattern", json!({"id": id, "view": v, "edge": 0, "line": line, "to": to}));
    let top = slope(&s, id, 0).top;
    let up: Vec<f64> = across(&lines(&plan(&s), id), P2(1.0, 0.0), &SOUTH).iter().map(|y| top.at(P2(5000.0, *y)) - eave).collect();
    assert!(up.iter().any(|z| (z - 300.0).abs() < 1.5), "{up:?}");
}

#[test]
fn an_angle_typed_in_a_plan_is_the_angle_the_plan_shows() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({}));
    run(&mut s, "rotate_pattern", json!({"id": id, "edge": 0, "about": [5000, 1000], "angle": 30}));
    let way = P2(30f64.to_radians().cos(), 30f64.to_radians().sin());
    let all = lines(&plan(&s), id);
    assert!(across(&all, way, &SOUTH).len() > 5, "{:?}", roof(&s, id).surface_patterns);
    let is = roof(&s, id).surface_patterns[0].angle;
    let on = (30f64.to_radians().tan() / PITCH.to_radians().cos()).atan().to_degrees();
    assert!((is - on).abs() < 1e-3, "{is} on the slope, not {on}");
    // The others' courses are as they were.
    let north = SOUTH.map(|p| P2(p.0, 6000.0 - p.1));
    assert!(across(&all, P2(1.0, 0.0), &north).len() > 10);
}

#[test]
fn a_dormers_roof_hides_the_courses_under_it() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({}));
    let base = roof(&s, id).offset;
    let on = json!([[4000, 800], [6000, 800], [6000, 4000], [4000, 4000]]);
    run(
        &mut s,
        "roof",
        json!({"boundary": on, "slope": 20, "gables": [0, 2], "offset": base + 1200.0, "join": id, "overhang": 0, "level": 100001}),
    );
    let over = [P2(4300.0, 900.0), P2(5700.0, 900.0), P2(5700.0, 1500.0), P2(4300.0, 1500.0)];
    let all = lines(&plan(&s), id);
    let there = |(a, b): &(P2, P2)| (0..=20).any(|i| geom::contains(&over, *a + (*b - *a) * (f64::from(i) / 20.0)));
    assert!(!all.iter().any(there), "courses under the dormer");
    assert!(!across(&all, P2(1.0, 0.0), &[P2(800.0, 100.0), P2(3900.0, 100.0), P2(3900.0, 1500.0), P2(800.0, 1500.0)]).is_empty());
}

#[test]
fn a_slope_keeps_its_pattern_when_the_edges_are_numbered_again_and_a_gable_drops_it_by_name() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({}));
    run(&mut s, "move_pattern", json!({"id": id, "edge": 2, "by": [100, 0]}));
    let was = slope(&s, id, 2).starts();
    // The same outline from another corner: the slope to the north rises from edge 1 now.
    let turned = json!([HIP[1], HIP[2], HIP[3], HIP[0]]);
    run(&mut s, "modify", json!({"id": id, "boundary": turned}));
    let is = roof(&s, id).surface_patterns.clone();
    assert_eq!(is.iter().map(|p| p.edge).collect::<Vec<_>>(), [1]);
    assert!((slope(&s, id, 1).starts()[0] - was[0]).abs() < 0.01);
    let v = run(&mut s, "modify", json!({"id": id, "gables": [1]}));
    assert_eq!(v["patterns_dropped"], json!([{"id": id, "edge": 1}]), "{v}");
    assert!(roof(&s, id).surface_patterns.is_empty());
    run(&mut s, "undo", json!({}));
    assert_eq!(roof(&s, id).surface_patterns, is);
}

#[test]
fn a_roof_moved_turned_and_mirrored_takes_its_pattern_along() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({}));
    run(&mut s, "modify", json!({"id": id, "surface_patterns": [{"edge": 0, "start": [1000, 100], "angle": 20}]}));
    let at = slope(&s, id, 0).starts();
    run(&mut s, "move", json!({"ids": [id], "by": [300, 0]}));
    assert!((slope(&s, id, 0).starts()[0] - at[0] - 300.0).abs() < 0.01);
    run(&mut s, "move", json!({"ids": [id], "by": [-300, 0]}));
    run(&mut s, "mirror", json!({"ids": [id], "axis": [[5000, 0], [5000, 100]], "copy": false}));
    let now = slope(&s, id, 0);
    assert!((now.starts()[0] - (10000.0 - at[0])).abs() < 0.01 && (now.starts()[1] - at[1]).abs() < 0.01, "{now:?} {at:?}");
    assert_eq!(now.is.angle, -20.0);
}

#[test]
fn two_pitches_keep_each_course_on_its_own_side_of_the_hip() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({"slopes": [45, 0, 0, 0]}));
    let r = roof(&s, id);
    let all = slopes(&s.model, r);
    assert_eq!(all.len(), 4);
    // Every line lies in a piece of the top of one slope alone.
    let prisms = s.model.roof_prisms(r);
    for (a, b) in lines(&plan(&s), id) {
        let of = |p: P2| prisms.iter().filter(|(ring, ..)| geom::contains(ring, p)).map(|(.., top)| *top).next();
        let inset = |t: f64| a + (b - a) * t;
        if let (Some(p), Some(q)) = (of(inset(0.05)), of(inset(0.95)))
            && a.dist(b) > 200.0
        {
            assert!(super::same_plane(&p, &q, a), "{a:?} {b:?} crosses a hip");
        }
    }
}

#[test]
fn a_roof_says_why_a_pattern_cant_be_laid() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({"gables": [1]}));
    let mut no = |c: &str, p: Value, why: &str| {
        let e = s.execute(c, &p).expect_err("accepted");
        assert!(e.contains(why), "{e}");
    };
    no("move_pattern", json!({"id": id, "by": [10, 0]}), "`edge`");
    no("move_pattern", json!({"id": id, "edge": 1, "by": [10, 0]}), "no slope");
    no("move_pattern", json!({"id": id, "edge": 9, "by": [10, 0]}), "no slope");
    no("move_pattern", json!({"id": id, "edge": 0.5, "by": [10, 0]}), "`edge`");
    no("align_pattern", json!({"id": id, "edge": 0, "lock": {"id": 100000}}), "isn't locked");
    no("modify", json!({"id": id, "surface_patterns": [{"edge": 1, "angle": 10}]}), "edge 1");
    no("modify", json!({"id": id, "surface_patterns": [{"edge": 0, "start": [1e12, 0]}]}), "start");
    no("modify", json!({"id": id, "surface_patterns": [{"edge": 0, "angle": 1e9}]}), "angle");
    no("modify", json!({"id": id, "surface_patterns": [{"edge": 0}, {"edge": 0}]}), "twice");
    let v = run(&mut s, "section", json!({"start": [10000, 9000], "end": [0, 9000]}))["id"].as_u64().unwrap();
    let e = s.execute("move_pattern", &json!({"id": id, "view": v, "edge": 0, "by": [10, 0]})).unwrap_err();
    assert!(e.contains("faces away"), "{e}");
}

#[test]
fn two_edges_in_one_line_are_one_slope() {
    let mut s = slated(600.0);
    let split = json!([[0, 0], [5000, 0], [10000, 0], [10000, 6000], [0, 6000]]);
    let id = run(&mut s, "roof", json!({"boundary": split, "slope": PITCH, "type": "Slated", "overhang": 0, "level": 100001}))["id"]
        .as_u64()
        .unwrap();
    let edges: Vec<Vec<usize>> = slopes(&s.model, roof(&s, id)).into_iter().map(|s| s.edges).collect();
    if edges.contains(&vec![0, 1]) {
        run(&mut s, "move_pattern", json!({"id": id, "edge": 1, "by": [10, 0]}));
        run(&mut s, "move_pattern", json!({"id": id, "edge": 0, "by": [10, 0]}));
        assert_eq!(roof(&s, id).surface_patterns.len(), 1);
    } else {
        // Its outline is tidied to one edge.
        assert_eq!(edges.len(), 4, "{edges:?}");
    }
    let is: SlopePattern = serde_json::from_value(json!({"edge": 0, "start": [null, 40]})).unwrap();
    assert_eq!((is.start.0, is.start.1), (None, Some(40.0)));
}

#[test]
fn a_roof_under_another_shows_none_of_its_pattern_there() {
    let mut s = slated(600.0);
    let main = hip(&mut s, json!({"offset": 3000}));
    // A porch whose top runs 600 in under the main roof's eave, and one across it that stands higher at its ridge alone.
    let porch = json!({"boundary": [[3000, -2000], [7000, -2000], [7000, 600], [3000, 600]], "slope": 10, "gables": [1, 2, 3],
        "type": "Slated", "overhang": 0, "level": 100001, "offset": 2000});
    let porch = run(&mut s, "roof", porch)["id"].as_u64().unwrap();
    let d = plan(&s);
    let inside = |id: Id, area: &[P2]| lines(&d, id).iter().filter(|(a, b)| geom::contains(area, (*a + *b) * 0.5)).count();
    let overlap = [P2(3010.0, 10.0), P2(6990.0, 10.0), P2(6990.0, 590.0), P2(3010.0, 590.0)];
    let open = [P2(3010.0, -1990.0), P2(6990.0, -1990.0), P2(6990.0, -10.0), P2(3010.0, -10.0)];
    assert_eq!(inside(porch, &overlap), 0);
    assert!(inside(porch, &open) > 5 && inside(main, &overlap) > 2);
    // Lifted over it, the porch hides the main roof's.
    run(&mut s, "modify", json!({"id": porch, "offset": 6000}));
    let d = plan(&s);
    let inside = |id: Id, area: &[P2]| lines(&d, id).iter().filter(|(a, b)| geom::contains(area, (*a + *b) * 0.5)).count();
    assert!(inside(main, &overlap) == 0 && inside(porch, &overlap) > 2);
    // Hidden in the plan, it hides nothing.
    run(&mut s, "graphics", json!({"view": 100001, "hide_elements": [porch]}));
    let d = plan(&s);
    let inside = |id: Id, area: &[P2]| lines(&d, id).iter().filter(|(a, b)| geom::contains(area, (*a + *b) * 0.5)).count();
    assert!(inside(main, &overlap) > 2 && inside(porch, &overlap) == 0);
}

#[test]
fn one_slopes_pattern_given_leaves_the_others_as_they_are() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({}));
    let mut set = |p: Value| {
        run(&mut s, "modify", json!({"id": id, "surface_patterns": p}));
        roof(&s, id).surface_patterns.clone()
    };
    set(json!([{"edge": 0, "start": [100, 50]}, {"edge": 1, "start": [null, 80], "angle": 20}]));
    let is = set(json!([{"edge": 2, "angle": 5}]));
    assert_eq!(
        is.iter().map(|p| (p.edge, p.start.1, p.angle)).collect::<Vec<_>>(),
        [(0, Some(50.0), 0.0), (1, Some(80.0), 20.0), (2, None, 5.0)]
    );
    let is = set(json!([{"edge": 1, "angle": 30}, {"edge": 0, "start": null}]));
    assert_eq!(is.iter().map(|p| (p.edge, p.start.1, p.angle)).collect::<Vec<_>>(), [(1, Some(80.0), 30.0), (2, None, 5.0)]);
    assert!(set(json!([])).is_empty());
}

#[test]
fn a_ridge_and_an_eave_are_lines_to_align_to() {
    let mut s = slated(600.0);
    let id = hip(&mut s, json!({}));
    let v = run(&mut s, "section", json!({"start": [0, -3000], "end": [10000, -3000]}))["id"].as_u64().unwrap();
    let ridge = slope(&s, id, 0).top.at(P2(5000.0, 3000.0));
    let (a, b) = super::edge_at(&s.model, None, id, P2(5000.0, 2990.0), 50.0).unwrap();
    assert!((a.1 - 3000.0).abs() < 0.1 && (b.1 - 3000.0).abs() < 0.1, "{a:?} {b:?}");
    let (a, b) = super::edge_at(&s.model, Some(v), id, P2(5000.0, ridge - 5.0), 50.0).unwrap();
    assert!((a.1 - ridge).abs() < 0.1 && (b.1 - ridge).abs() < 0.1 && a.dist(b) > 3000.0, "{a:?} {b:?}");
    assert!(super::edge_at(&s.model, None, id, P2(5000.0, 1500.0), 50.0).is_none());
    // The slopes to either side are seen edge on: by their tops, their undersides being behind the slope in front.
    let sides = crate::fills::side::slopes(&s.model, v, id);
    let (_, (a, b)) = sides[1];
    let under = (a + b) * 0.5;
    let found = crate::fills::side::reference_at(&s.model, v, Some(id), under, 1000.0).unwrap().1;
    assert!(sides.iter().step_by(2).any(|(_, l)| *l == found) && found != (a, b), "{found:?} {sides:?}");
    assert!(crate::fills::side::reference_at(&s.model, v, Some(id), under, 5.0).is_none());
}

#[test]
fn a_flat_roof_and_a_slope_behind_a_section_say_so() {
    let mut s = slated(600.0);
    let flat = hip(&mut s, json!({"slope": 0}));
    let e = s.execute("move_pattern", &json!({"id": flat, "by": [10, 0]})).unwrap_err();
    assert!(e.contains("no slopes"), "{e}");
    let id = hip(&mut s, json!({}));
    let v = run(&mut s, "section", json!({"start": [0, 4000], "end": [10000, 4000]}))["id"].as_u64().unwrap();
    let e = s.execute("move_pattern", &json!({"id": id, "view": v, "edge": 0, "by": [10, 0]})).unwrap_err();
    assert!(e.contains("behind"), "{e}");
}
