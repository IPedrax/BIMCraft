//! Walls' patterns by where their lines come out in an elevation: beds 100 mm apart, head joints 250.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::render::{Part, Prim, View};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("{v}"))
}

/// A project with a wall type whose sides show the grid.
fn gridded() -> Session {
    let mut s = Session::new();
    let lines = json!([{"angle": 0, "spacing": 100}, {"angle": 90, "spacing": 250}]);
    run(&mut s, "fill_pattern", json!({"name": "Grid", "target": "model", "lines": lines}));
    run(&mut s, "material", json!({"name": "Gridded", "surface": "Grid"}));
    let layers = json!([{"function": "structure", "material": "Gridded", "thickness": 200}]);
    run(&mut s, "type", json!({"category": "wall", "name": "Gridded", "layers": layers}));
    s
}

/// A house 6 x 4 m of four walls, their exteriors out: the south one first, then west, north and east.
fn house() -> (Session, Vec<u64>, u64) {
    let mut s = gridded();
    let points = json!([[6000, 0], [0, 0], [0, 4000], [6000, 4000]]);
    let ids = run(&mut s, "wall", json!({"points": points, "closed": true, "type": "Gridded", "height": 3000}))["ids"].clone();
    let south = id(&run(&mut s, "section", json!({"start": [0, -2000], "end": [6000, -2000]})));
    (s, ids.as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect(), south)
}

/// Where, in elevation `view`, the head joints of wall `wall` are over 250 mm and its beds over 100.
fn phase(s: &Session, view: u64, wall: u64) -> (Vec<i64>, Vec<i64>) {
    let v = View { angle: 0.0, scale: 0.25, cx: 3000.0, cy: 1500.0, width: 3000, height: 1200 };
    let d = crate::render::section_picture_and_over(&s.model, view, v, v, &[]).1;
    let (mut heads, mut beds) = (Vec::new(), Vec::new());
    for ((p, part), owner) in d.prims.iter().zip(&d.parts).zip(&d.owners) {
        let Prim::Line { pts, .. } = p else { continue };
        if *part != Part::Pattern || *owner != Some(wall) {
            continue;
        }
        let q: Vec<P2> = pts.iter().map(|q| d.view.mm(*q)).collect();
        let (a, b) = (q[0], q[q.len() - 1]);
        if (a.1 - b.1).abs() < 1.0 && (a.0 - b.0).abs() > 50.0 {
            beds.push((a.1.round() as i64).rem_euclid(100));
        } else if (a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() > 50.0 {
            heads.push((a.0.round() as i64).rem_euclid(250));
        }
    }
    for x in [&mut heads, &mut beds] {
        x.sort_unstable();
        x.dedup();
    }
    (heads, beds)
}

/// The same to a mm: a line's place in the picture is a float's.
fn is(s: &Session, view: u64, wall: u64, head: i64, bed: i64, when: &str) {
    let (heads, beds) = phase(s, view, wall);
    let near = |x: &[i64], want: i64, over: i64| {
        !x.is_empty() && x.iter().all(|a| (a - want).rem_euclid(over).min((want - a).rem_euclid(over)) <= 1)
    };
    assert!(near(&heads, head, 250) && near(&beds, bed, 100), "{when}: heads {heads:?}, beds {beds:?}, not {head} and {bed}");
}

#[test]
fn a_wall_told_where_its_pattern_starts_moves_its_own_lines_and_no_others() {
    let (mut s, w, view) = house();
    is(&s, view, w[0], 0, 0, "from the project's zero");
    // The south wall runs from its east end to its west: 120 along is 5880.
    run(&mut s, "modify", json!({"id": w[0], "surface_patterns": {"exterior": {"start": [120, 30]}}}));
    is(&s, view, w[0], 5880 % 250, 30, "told");
    let north = id(&run(&mut s, "section", json!({"start": [6000, 6000], "end": [0, 6000]})));
    is(&s, north, w[2], 6000 % 250, 0, "another wall");
    let (m, left) = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left.is_empty() && m.wall(w[0]) == s.model.wall(w[0]), "{left:?}");
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    is(&s, view, w[0], 0, 0, "undone");
    run(&mut s, "modify", json!({"id": w[0], "surface_patterns": {"exterior": {"start": [120, 30]}}}));
    run(&mut s, "modify", json!({"id": w[0], "surface_patterns": null}));
    assert!(s.model.wall(w[0]).unwrap().surface_patterns.is_none());
    for bad in [
        json!({"exterior": {"start": [1e300, 0]}}),
        json!({"exterior": {"start": [1, 2, 3]}}),
        json!({"top": {}}),
        json!({"exterior": {"angle": 1e9}}),
        json!([1, 2]),
        json!("x"),
    ] {
        assert!(s.execute("modify", &json!({"id": w[0], "surface_patterns": bad})).is_err(), "{bad}");
    }
}

#[test]
fn a_start_goes_with_the_wall_however_it_is_edited() {
    let mut s = gridded();
    let view = id(&run(&mut s, "section", json!({"start": [0, -2000], "end": [6000, -2000]})));
    let w = id(&run(&mut s, "wall", json!({"points": [[5000, 0], [1000, 0]], "type": "Gridded", "height": 3000})));
    let start = json!({"exterior": {"start": [110, 40]}, "interior": {"start": [60, 70]}});
    let other = id(&run(&mut s, "section", json!({"start": [6000, 2000], "end": [0, 2000]})));
    run(&mut s, "modify", json!({"id": w, "surface_patterns": start}));
    is(&s, view, w, 4890 % 250, 40, "as told");
    // Moved, lines and all; up with its base.
    run(&mut s, "move", json!({"ids": [w], "by": [30, 0]}));
    is(&s, view, w, 4920 % 250, 40, "moved");
    run(&mut s, "modify", json!({"id": w, "base_offset": 25}));
    is(&s, view, w, 4920 % 250, 65, "raised");
    // Stretched by its start, its joints stay on the building, as its windows do; by its end, too.
    run(&mut s, "modify", json!({"id": w, "start": [5500, 0]}));
    is(&s, view, w, 4920 % 250, 65, "its start stretched");
    run(&mut s, "modify", json!({"id": w, "end": [900, 0]}));
    is(&s, view, w, 4920 % 250, 65, "its end stretched");
    is(&s, other, w, (6000 - 4970) % 250, 95, "the other side");
    // Turned round where it stands, its finishes change places, and each finish's pattern goes with it.
    run(&mut s, "flip", json!({"ids": [w]}));
    is(&s, view, w, 4970 % 250, 95, "flipped, the interior's");
    is(&s, other, w, (6000 - 4920) % 250, 65, "flipped, the exterior's");
    run(&mut s, "flip", json!({"ids": [w]}));
    // Cut in two, the pattern runs on through.
    let two = run(&mut s, "split", json!({"id": w, "at": [3333, 0]}))["ids"].clone();
    for part in two.as_array().unwrap() {
        is(&s, view, part.as_u64().unwrap(), 4920 % 250, 65, "split");
    }
    run(&mut s, "undo", json!({}));
    // Its mirror image, from the mirrored end.
    let image = run(&mut s, "mirror", json!({"ids": [w], "axis": [[3000, 0], [3000, 1000]], "copy": false}));
    is(&s, view, w, (6000 - 4920) % 250, 65, &format!("mirrored: {image}"));
}

#[test]
fn a_wall_whose_base_alone_goes_down_keeps_its_courses() {
    let (mut s, w, view) = house();
    run(&mut s, "modify", json!({"id": w[0], "surface_patterns": {"exterior": {"start": [null, 30]}}}));
    is(&s, view, w[0], 0, 30, "told its height alone");
    run(&mut s, "modify", json!({"id": w[0], "base_offset": -140, "height": 3140}));
    is(&s, view, w[0], 0, 30, "its base down, its top where it was");
    run(&mut s, "modify", json!({"id": w[0], "base_offset": -100}));
    is(&s, view, w[0], 0, 70, "raised whole");
}

#[test]
fn a_pattern_line_lies_on_a_line_of_the_elevation_and_its_wall_alone_moves() {
    let (mut s, w, view) = house();
    let align =
        |s: &mut Session, line: Value, to: Value| run(s, "align_pattern", json!({"view": view, "id": w[0], "line": line, "to": to}));
    // A head joint to a window's jamb at 1333, its beds as they were and told nothing of.
    let r = align(&mut s, json!([[1250, 100], [1250, 200]]), json!([[1333, 900], [1333, 2000]]));
    assert_eq!((r["ids"].clone(), r["side"].clone(), r["start"][1].clone()), (json!([w[0]]), json!("exterior"), json!(null)), "{r}");
    is(&s, view, w[0], 1333 % 250, 0, "a head joint");
    align(&mut s, json!([[0, 200], [900, 200]]), json!([[4000, 245], [5000, 245]]));
    is(&s, view, w[0], 1333 % 250, 45, "a bed joint");
    assert!(w[1..].iter().all(|w| s.model.wall(*w).unwrap().surface_patterns.is_none()));
    // Turned about a point of the view and back.
    let angle = |s: &Session| s.model.wall(w[0]).unwrap().surface_patterns.exterior.angle;
    run(&mut s, "rotate_pattern", json!({"view": view, "id": w[0], "about": [2000, 1000], "angle": 30}));
    assert_eq!(angle(&s), 30.0);
    run(&mut s, "rotate_pattern", json!({"view": view, "id": w[0], "about": [2000, 1000], "angle": -30}));
    is(&s, view, w[0], 1333 % 250, 45, "turned and back");
    // Moved: up alone leaves the joints, along alone the courses, and every wall next to it.
    run(&mut s, "move_pattern", json!({"view": view, "id": w[0], "by": [0, 10]}));
    is(&s, view, w[0], 1333 % 250, 55, "moved up");
    run(&mut s, "move_pattern", json!({"view": view, "id": w[0], "by": [20, -10]}));
    is(&s, view, w[0], 1353 % 250, 45, "moved along and down");
    assert!(w[1..].iter().all(|w| s.model.wall(*w).unwrap().surface_patterns.is_none()));
    // Another view of the same side shows it there too: the wall holds it, not the view.
    let wider = id(&run(&mut s, "section", json!({"start": [-1000, -3000], "end": [7000, -3000]})));
    assert_eq!(phase(&s, wider, w[0]), (vec![(1353 + 1000) % 250], vec![45]));
    for (bad, why) in [
        (json!({"view": view, "id": w[1], "line": [[0, 0], [100, 0]], "to": [[0, 5], [9, 5]]}), "away from this view"),
        (json!({"view": view, "id": w[0], "line": [[0, 0], [0, 0]], "to": [[0, 5], [9, 5]]}), "no length"),
        (json!({"view": view, "id": w[0], "line": [[0, 0]], "to": [[0, 5], [9, 5]]}), "two points"),
        (json!({"id": w[0], "line": [[0, 0], [100, 0]], "to": [[0, 5], [9, 5]]}), "give the section or elevation `view`"),
        (json!({"id": w[0], "side": "exterior", "line": [[0, 0], [100, 0]], "to": [[0, 5], [9, 5]]}), "`view` that `line`"),
        (json!({"id": w[0], "side": "top", "lock": {"id": w[1]}}), "exterior or interior"),
        (json!({"view": view, "id": w[0], "lock": {"id": w[0]}}), "own lines"),
        (json!({"view": view, "id": w[0], "lock": {"id": w[2]}}), "never meets it"),
    ] {
        let e = s.execute("align_pattern", &bad).unwrap_err();
        assert!(e.contains(why), "{bad}: {e}");
    }
}

/// How steep the pattern lines of `wall` that aren't upright are in elevation `view`, as `phase` finds them: rise over run.
fn slopes(s: &Session, view: u64, wall: u64) -> Vec<f64> {
    let v = View { angle: 0.0, scale: 0.25, cx: 3000.0, cy: 4000.0, width: 3000, height: 2400 };
    let d = crate::render::section_picture_and_over(&s.model, view, v, v, &[]).1;
    let mut out = Vec::new();
    for ((p, part), owner) in d.prims.iter().zip(&d.parts).zip(&d.owners) {
        let Prim::Line { pts, .. } = p else { continue };
        let q: Vec<P2> = pts.iter().map(|q| d.view.mm(*q)).collect();
        let (a, b) = (q[0], q[q.len() - 1]);
        if *part == Part::Pattern && *owner == Some(wall) && a.dist(b) > 300.0 {
            out.push((b.1 - a.1) / (b.0 - a.0));
        }
    }
    out
}

/// A roof rising north from its south eave at `pitch` degrees, and on it a dormer's two side walls, running up the slope, sided.
fn dormer(pitch: f64) -> (Session, u64, [u64; 2], [u64; 2]) {
    let mut s = Session::new();
    run(&mut s, "fill_pattern", json!({"name": "Siding", "target": "model", "lines": [{"angle": 0, "spacing": 150}]}));
    run(&mut s, "material", json!({"name": "Sided", "surface": "Siding"}));
    let layers = json!([{"function": "structure", "material": "Sided", "thickness": 100}]);
    run(&mut s, "type", json!({"category": "wall", "name": "Sided", "layers": layers}));
    let boundary = json!([[0, 0], [8000, 0], [8000, 8000], [0, 8000]]);
    let roof = id(&run(&mut s, "roof", json!({"boundary": boundary, "slope": pitch, "gables": [1, 3], "level": "Level 1"})));
    let wall = |s: &mut Session, x: f64| {
        id(&run(s, "wall", json!({"points": [[x, 500], [x, 3500]], "type": "Sided", "height": 5000, "level": "Level 1"})))
    };
    let walls = [wall(&mut s, 3000.0), wall(&mut s, 5000.0)];
    // From the west and from the east.
    let west = id(&run(&mut s, "section", json!({"start": [-2000, 6000], "end": [-2000, 0]})));
    let east = id(&run(&mut s, "section", json!({"start": [10000, 0], "end": [10000, 6000]})));
    (s, roof, walls, [west, east])
}

fn all_slope(s: &Session, view: u64, wall: u64, want: f64, when: &str) {
    let got = slopes(s, view, wall);
    assert!(!got.is_empty() && got.iter().all(|x| (x - want).abs() < 0.01), "{when}: {got:?}, not {want}");
}

#[test]
fn a_dormers_siding_locked_to_the_main_roofs_slope_follows_its_pitch() {
    let (mut s, roof, [left, right], [west, east]) = dormer(30.0);
    let rise = |pitch: f64| pitch.to_radians().tan();
    all_slope(&s, west, left, 0.0, "level at first");
    // Seen from the west the roof falls to the right, and from the east to the left.
    let slope = |view: u64| if view == west { -1.0 } else { 1.0 };
    for (view, wall) in [(west, left), (east, right)] {
        let to = json!([[1000, 4000], [2000, 4000.0 + slope(view) * 1000.0 * rise(30.0)]]);
        let lock = json!({"id": roof, "face": {"edge": 0}});
        let r = run(&mut s, "align_pattern", json!({"view": view, "id": wall, "line": [[0, 3900], [1000, 3900]], "to": to, "lock": lock}));
        assert!(!r["pattern_lock"].is_null() && r["pattern_lock"]["turned"].as_f64().unwrap_or(0.0).abs() < 0.01, "{r}");
        all_slope(&s, view, wall, slope(view) * rise(30.0), "aligned");
    }
    // The other side of a cheek, which the other cheek hides, keeps its level lines.
    assert_eq!(s.model.wall(left).unwrap().surface_patterns.interior, super::SidePattern::default());
    run(&mut s, "modify", json!({"id": roof, "slope": 40}));
    all_slope(&s, west, left, -rise(40.0), "the pitch changed");
    all_slope(&s, east, right, rise(40.0), "the pitch changed");
    run(&mut s, "undo", json!({}));
    all_slope(&s, west, left, -rise(30.0), "one step back");
    // Saved and read back.
    let (m, left_out) = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty() && m.wall(left) == s.model.wall(left), "{left_out:?}");
    // Turned round where it stands, its finishes change places, and the slope goes with the finish it was on.
    run(&mut s, "flip", json!({"ids": [left]}));
    let turned = |s: &Session| s.model.wall(left).unwrap().surface_patterns.exterior.angle;
    assert!((turned(&s) - 30.0).abs() < 0.01, "flipped, seen from behind: {}", turned(&s));
    all_slope(&s, west, left, 0.0, "the other finish");
    run(&mut s, "modify", json!({"id": roof, "slope": 35}));
    assert!((turned(&s) - 35.0).abs() < 0.01, "still locked: {}", turned(&s));
    // By hand, it lets go, and says from what.
    let r = run(&mut s, "rotate_pattern", json!({"view": west, "id": right, "about": [0, 0], "angle": 5}));
    assert!(r.get("unlocked").is_none(), "the side seen from the west was never locked: {r}");
    let r = run(&mut s, "rotate_pattern", json!({"view": east, "id": right, "about": [0, 0], "angle": 5}));
    assert_eq!((r["unlocked"][0]["from"].clone(), r["unlocked"][0]["side"].clone()), (json!(roof), json!("interior")), "{r}");
    // The roof gone, the other lets go too and lies as it lay.
    let r = run(&mut s, "delete", json!({"ids": [roof]}));
    assert_eq!(r["unlocked"][0]["id"], json!(left), "{r}");
    assert!((s.model.wall(left).unwrap().surface_patterns.exterior.angle.abs() - 35.0).abs() < 0.01);
}

#[test]
fn a_slopes_lock_keeps_to_its_edge_when_the_footprint_is_redrawn_and_ends_with_the_slope() {
    let (mut s, roof, [left, _], [west, _]) = dormer(30.0);
    run(&mut s, "align_pattern", json!({"id": left, "side": "exterior", "lock": {"id": roof, "face": {"edge": 0}}}));
    // A corner added on the north side renumbers nothing south; one before the south eave does.
    let boundary = json!([[0, 8000], [0, 0], [8000, 0], [8000, 8000]]);
    run(&mut s, "modify", json!({"id": roof, "boundary": boundary, "gables": [0, 2]}));
    let to = |s: &Session| s.model.wall(left).unwrap().surface_patterns.exterior.lock.map(|l| l.to.face);
    assert_eq!(to(&s), Some(crate::model::Face::Edge(1)));
    let _ = west;
    let r = run(&mut s, "modify", json!({"id": roof, "gables": [0, 1, 2]}));
    assert_eq!(to(&s), None, "{r}");
    assert_eq!(r["unlocked"][0]["id"], json!(left), "{r}");
}

#[test]
fn a_view_sees_the_main_roofs_slope_edge_on_and_a_side_is_changed_with_the_others_lock_left() {
    let (mut s, roof, [left, _], [west, _]) = dormer(45.0);
    let slopes = super::slopes(&s.model, west, roof);
    // The slopes north and south, each its top and its underside; the gables have none.
    assert_eq!(slopes.len(), 4, "{slopes:?}");
    let (r, (a, b)) = slopes[0];
    assert!((((b.1 - a.1) / (b.0 - a.0)).abs() - 1.0).abs() < 1e-6, "{a:?} {b:?}");
    let mid = (a + b) * 0.5;
    assert_eq!(super::reference_at(&s.model, west, None, mid, 20.0).map(|(r, _)| r), Some(r));
    assert!(super::reference_at(&s.model, west, None, mid + P2(0.0, 2000.0), 20.0).is_none());
    run(&mut s, "align_pattern", json!({"id": left, "side": "exterior", "lock": {"id": roof, "face": {"edge": 0}}}));
    run(&mut s, "modify", json!({"id": left, "surface_patterns": {"interior": {"angle": 10}}}));
    let now = s.model.wall(left).unwrap().surface_patterns;
    assert!(now.exterior.lock.is_some() && now.interior.angle == 10.0, "{now:?}");
    run(&mut s, "modify", json!({"id": left, "surface_patterns": {"exterior": {"lock": null}}}));
    let now = s.model.wall(left).unwrap().surface_patterns.exterior;
    assert!(now.lock.is_none(), "{now:?}");
    let lock = json!({"to": {"id": s.model.guid(roof), "face": {"edge": 0}}});
    let e = s.execute("modify", &json!({"id": left, "surface_patterns": {"exterior": {"lock": lock}}})).unwrap_err();
    assert!(e.contains("`align_pattern` with `lock`"), "{e}");
}

#[test]
fn a_line_with_a_lock_alone_is_laid_on_the_slope_itself_and_a_view_and_a_side_may_agree() {
    let (mut s, roof, [left, _], [west, _]) = dormer(37.0);
    let slope = json!({"id": roof, "face": {"edge": 0}});
    let line = json!([[1000, 3900], [2000, 3900]]);
    let e = s.execute("align_pattern", &json!({"id": left, "view": west, "side": "interior", "line": line, "lock": slope})).unwrap_err();
    assert!(e.contains("shows the exterior side"), "{e}");
    let r = run(&mut s, "align_pattern", json!({"id": left, "view": west, "side": "exterior", "line": line, "lock": slope}));
    assert_eq!((r["angle"].clone(), r["pattern_lock"]["turned"].clone()), (json!(-37.0), json!(null)), "{r}");
    let e = s.execute("rotate_pattern", &json!({"id": left, "about": [0, 0], "angle": 5})).unwrap_err();
    assert!(e.contains("`view`") && !e.contains("`side`"), "{e}");
}

/// A start told stays on the building where a locked dimension moves the wall joined at this one's start, as where it is moved by hand.
#[test]
fn a_start_stays_put_when_a_locked_dimension_stretches_the_wall() {
    let (mut s, _, [left, _], _) = dormer(30.0);
    run(&mut s, "modify", json!({"id": left, "surface_patterns": {"exterior": {"start": [700, null]}}}));
    let wall = |s: &mut Session, points: Value| id(&run(s, "wall", json!({"points": points, "level": "Level 1"})));
    let front = wall(&mut s, json!([[1000, 500], [3000, 500]]));
    let post = wall(&mut s, json!([[0, -2000], [8000, -2000]]));
    let refs = json!([{"id": post, "face": "centre"}, {"id": front, "face": "centre"}]);
    let d = id(&run(&mut s, "dimension", json!({"refs": refs, "at": [2000, -500], "level": "Level 1"})));
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": [0]}));
    run(&mut s, "move", json!({"ids": [post], "by": [0, 300]}));
    let w = s.model.wall(left).unwrap();
    assert_eq!((w.start, w.end), (P2(3000.0, 800.0), P2(3000.0, 3500.0)), "stretched");
    assert_eq!(w.surface_patterns.exterior.start.0, Some(400.0));
}

/// The heights in elevation `view` of the beds of wall `wall`, in order.
fn beds(s: &Session, view: u64, wall: u64) -> Vec<f64> {
    let v = View { angle: 0.0, scale: 0.25, cx: 3000.0, cy: 1500.0, width: 3000, height: 1200 };
    let d = crate::render::section_picture_and_over(&s.model, view, v, v, &[]).1;
    let mut out: Vec<f64> = (d.prims.iter().zip(&d.parts).zip(&d.owners))
        .filter(|((_, part), owner)| **part == Part::Pattern && **owner == Some(wall))
        .filter_map(|((p, _), _)| match p {
            Prim::Line { pts, .. } => Some((d.view.mm(pts[0]), d.view.mm(pts[pts.len() - 1]))),
            _ => None,
        })
        .filter(|(a, b)| (a.1 - b.1).abs() < 1.0 && (a.0 - b.0).abs() > 500.0)
        .map(|(a, _)| a.1)
        .collect();
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 5.0);
    out
}

#[test]
fn a_slanted_walls_courses_are_laid_up_its_side_and_moved_aligned_and_locked_as_any() {
    for slant in [-20.0f64, 20.0] {
        let mut s = gridded();
        let wall = id(&run(&mut s, "wall", json!({"points": [[6000, 0], [0, 0]], "type": "Gridded", "height": 3000, "slant": slant})));
        let view = id(&run(&mut s, "section", json!({"start": [0, -4000], "end": [6000, -4000]})));
        let near = |all: &[f64], z: f64| all.iter().any(|b| (b - z).abs() < 1.5);
        let is = beds(&s, view, wall);
        let apart = 100.0 * slant.to_radians().cos();
        assert!(is.len() > 25 && near(&is, 10.0 * apart), "{apart} apart as they are seen: {is:?}");
        run(&mut s, "move_pattern", json!({"id": wall, "view": view, "by": [0, 30]}));
        assert!(near(&beds(&s, view, wall), 10.0 * apart + 30.0), "{:?}", beds(&s, view, wall));
        // Laid on the level over it and locked there, one of its beds goes where the level goes.
        let from = 10.0 * apart + 30.0;
        let level = 100001;
        let line = json!([[0, from], [1000, from]]);
        run(&mut s, "align_pattern", json!({"id": wall, "view": view, "line": line, "lock": {"id": level}}));
        let up = |s: &Session| s.model.level(level).unwrap().elevation;
        let on = |s: &Session| {
            let from = up(s);
            beds(s, view, wall).iter().any(|b| ((b - from) / apart - ((b - from) / apart).round()).abs() * apart < 1.5)
        };
        assert!(on(&s), "{:?}", beds(&s, view, wall));
        let to = up(&s) + 37.0;
        run(&mut s, "modify", json!({"id": level, "elevation": to}));
        assert!(on(&s), "{} {:?}", up(&s), beds(&s, view, wall));
        // A turn is as the view shows it.
        run(&mut s, "rotate_pattern", json!({"id": wall, "view": view, "about": [3000, 1500], "angle": 90}));
        let head = beds(&s, view, wall);
        assert!(head.windows(2).all(|w| (w[1] - w[0] - 2.5 * apart).abs() < 3.0), "{head:?}");
    }
}
