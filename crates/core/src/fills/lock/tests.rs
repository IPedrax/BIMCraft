use serde_json::{Value, json};

use super::{PatternLock, Place, along, of, onto};
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, Model};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

fn pattern(s: &Session, id: Id) -> (P2, f64, Option<PatternLock>) {
    s.model.elements.get(id).and_then(|e| of(&s.model, e, Place::Plan)).unwrap_or_else(|| panic!("{id} has no pattern"))
}

/// A floor with a tile pattern, a wall along y = 0 beside it, and the floor's pattern locked to the wall as it lies.
fn floor_and_wall() -> (Session, Id, Id) {
    let mut s = Session::new();
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": [[0, 1000], [4000, 1000], [4000, 4000], [0, 4000]]})));
    let wall = id_of(&run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]})));
    run(&mut s, "align_pattern", json!({"id": floor, "lock": {"id": wall}}));
    (s, floor, wall)
}

fn angle_is(s: &Session, id: Id, want: f64) {
    let (.., angle, _) = pattern(s, id);
    assert!((angle - want).abs() < 1e-3, "{angle}, not {want}");
}

#[test]
fn a_pattern_turns_the_short_way_onto_a_line_and_lies_on_it() {
    let line = (P2(600.0, 0.0), P2(600.0, 3000.0));
    // The same way: across alone, whichever way round the line is given.
    for to in [(P2(650.0, 0.0), P2(650.0, 1.0)), (P2(650.0, 9.0), P2(650.0, 1.0))] {
        assert_eq!(onto(P2(0.0, 0.0), line, to), (P2(50.0, 0.0), 0.0));
    }
    for (way, turn) in [(80.0f64, -10.0), (100.0, 10.0), (260.0, -10.0), (280.0, 10.0), (0.0, -90.0)] {
        let (sin, cos) = way.to_radians().sin_cos();
        let to = (P2(100.0, 200.0), P2(100.0 + 500.0 * cos, 200.0 + 500.0 * sin));
        let (at, angle) = onto(P2(0.0, 0.0), line, to);
        assert!((angle - turn).abs() < 1e-6, "{way}: {angle}");
        // The line, going with the pattern, lies on what it was turned to.
        for p in [line.0, line.1] {
            let q = at + super::turned_about(p, P2(0.0, 0.0), angle.to_radians());
            assert!((q - to.0).cross(P2(cos, sin)).abs() < 0.01, "{way}: {q:?}");
        }
    }
}

#[test]
fn a_locked_pattern_follows_its_wall_and_an_unlocked_one_stays() {
    let (mut s, floor, wall) = floor_and_wall();
    let loose = id_of(&run(&mut s, "floor", json!({"boundary": [[0, 5000], [4000, 5000], [4000, 8000], [0, 8000]]})));
    run(&mut s, "move", json!({"ids": [wall], "by": [300, 70]}));
    // Across the wall alone: its joints along it stay where they were.
    assert_eq!(pattern(&s, floor).0, P2(0.0, 70.0));
    run(&mut s, "rotate", json!({"ids": [wall], "about": [0, 0], "angle": 30}));
    angle_is(&s, floor, 30.0);
    assert_eq!(pattern(&s, loose), (P2(0.0, 0.0), 0.0, None));
    // One step back, and forward.
    run(&mut s, "undo", json!({}));
    angle_is(&s, floor, 0.0);
    run(&mut s, "redo", json!({}));
    angle_is(&s, floor, 30.0);
    // The wall given the other way round turns nothing.
    let before = pattern(&s, floor);
    run(&mut s, "flip", json!({"ids": [wall]}));
    assert!((pattern(&s, floor).1 - before.1).abs() < 1e-3);
}

#[test]
fn a_pattern_locks_to_grids_and_column_faces() {
    let mut s = Session::new();
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]]})));
    let grid = id_of(&run(&mut s, "grid", json!({"start": [0, -500], "end": [5000, -500]})));
    let column = id_of(&run(&mut s, "column", json!({"at": [2000, -900]})));
    for (to, moved) in [(json!({"id": grid}), grid), (json!({"id": column, "face": "left"}), column)] {
        run(&mut s, "align_pattern", json!({"id": floor, "lock": to}));
        let (at, ..) = pattern(&s, floor);
        run(&mut s, "move", json!({"ids": [moved], "by": [0, 40]}));
        assert!(pattern(&s, floor).0.dist(at + P2(0.0, 40.0)) < 0.02, "{to}");
        // What Align finds along the line it was given.
        let on = s.model.reference_line(&pattern(&s, floor).2.unwrap().to).unwrap();
        assert!(along(&s.model, floor, moved, on).is_some(), "{to}");
        assert!(along(&s.model, floor, moved, (on.0 + P2(0.0, 5.0), on.1 + P2(0.0, 5.0))).is_none(), "{to}");
    }
    // Its own isn't one: that goes where the floor goes.
    assert!(err(&mut s, "align_pattern", json!({"id": floor, "lock": {"id": floor}})).contains("own lines"));
}

#[test]
fn a_wall_moved_by_a_locked_dimension_takes_the_pattern_in_the_same_command() {
    let (mut s, floor, wall) = floor_and_wall();
    let far = id_of(&run(&mut s, "wall", json!({"points": [[0, -3000], [4000, -3000]]})));
    run(&mut s, "align", json!({"id": far, "reference": [[0, -2900], [4000, -2900]], "line": [[0, -3000], [4000, -3000]]}));
    let dim = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": far}, {"id": wall}], "at": [2000, -1000]})));
    run(&mut s, "dimension_constraint", json!({"id": dim, "locked": [0]}));
    run(&mut s, "move", json!({"ids": [far], "by": [0, 100]}));
    let y = match s.model.elements.get(wall) {
        Some(Element::Wall(w)) => w.start.1,
        _ => panic!("no wall"),
    };
    assert!((y - 100.0).abs() < 0.01, "{y}");
    assert!((pattern(&s, floor).0.1 - 100.0).abs() < 0.02, "{:?}", pattern(&s, floor));
}

#[test]
fn a_pattern_turned_by_hand_is_unlocked_and_the_reply_says_so() {
    let (mut s, floor, wall) = floor_and_wall();
    // Slid along the wall it still lies as locked.
    let v = run(&mut s, "modify", json!({"id": floor, "pattern_origin": [120, 0]}));
    assert!(v.get("unlocked").is_none() && pattern(&s, floor).2.is_some(), "{v}");
    let v = run(&mut s, "rotate_pattern", json!({"id": floor, "about": [120, 0], "angle": 15}));
    assert_eq!(v["unlocked"], json!([{"id": floor, "from": wall}]), "{v}");
    assert_eq!(pattern(&s, floor), (P2(120.0, 0.0), 15.0, None));
    run(&mut s, "rotate", json!({"ids": [wall], "about": [0, 0], "angle": 30}));
    angle_is(&s, floor, 15.0);
    // Aligned to something else is by hand too; and `modify` unlocks it where it lies.
    run(&mut s, "align_pattern", json!({"id": floor, "lock": {"id": wall}}));
    let v = run(&mut s, "modify", json!({"id": floor, "pattern_lock": null}));
    assert_eq!(v["unlocked"][0]["id"], json!(floor), "{v}");
    angle_is(&s, floor, 15.0);
}

#[test]
fn a_pattern_moved_along_its_line_stays_locked_and_moved_off_it_is_unlocked() {
    let (mut s, floor, wall) = floor_and_wall();
    let (at, angle, _) = pattern(&s, floor);
    let v = run(&mut s, "move_pattern", json!({"id": floor, "by": [120, 0]}));
    assert!(v.get("unlocked").is_none(), "{v}");
    assert!((pattern(&s, floor).0.0 - at.0 - 120.0).abs() < 0.02 && pattern(&s, floor).2.is_some());
    let v = run(&mut s, "move_pattern", json!({"id": floor, "by": [0, 35.5]}));
    assert_eq!(v["unlocked"], json!([{"id": floor, "from": wall}]), "{v}");
    let now = pattern(&s, floor);
    assert!(now.0.dist(at + P2(120.0, 35.5)) < 0.02 && now.1 == angle && now.2.is_none(), "{now:?}");
    assert!(err(&mut s, "move_pattern", json!({"id": floor})).contains("by"));
    assert!(err(&mut s, "move_pattern", json!({"id": wall, "by": [1, 1]})).contains("`view`"));
}

#[test]
fn a_floor_moved_or_turned_with_its_pattern_locked_keeps_the_pattern_on_the_wall() {
    let (mut s, floor, _) = floor_and_wall();
    run(&mut s, "move", json!({"ids": [floor], "by": [0, 130]}));
    run(&mut s, "rotate", json!({"ids": [floor], "about": [0, 0], "angle": 20}));
    let (at, angle, lock) = pattern(&s, floor);
    assert!(lock.is_some() && at.1.abs() < 0.02 && angle.abs() < 0.02, "{at:?} {angle}");
}

#[test]
fn deleting_what_a_pattern_is_locked_to_unlocks_it_where_it_lies() {
    let (mut s, floor, wall) = floor_and_wall();
    run(&mut s, "rotate", json!({"ids": [wall], "about": [0, 0], "angle": 30}));
    let (at, angle, _) = pattern(&s, floor);
    let v = run(&mut s, "delete", json!({"ids": [wall]}));
    assert_eq!(v["unlocked"], json!([{"id": floor, "from": wall}]), "{v}");
    assert_eq!(pattern(&s, floor), (at, angle, None));
    run(&mut s, "undo", json!({}));
    assert!(pattern(&s, floor).2.is_some());
}

#[test]
fn a_detail_line_locks_only_a_region_of_its_own_view() {
    let mut s = Session::new();
    run(&mut s, "filled_region_type", json!({"name": "Tiles", "foreground": "Tile 300"}));
    let sq = json!([[[0, 0], [3000, 0]], [[3000, 0], [3000, 3000]], [[3000, 3000], [0, 3000]], [[0, 3000], [0, 0]]]);
    let region = id_of(&run(&mut s, "filled_region", json!({"sketch": sq, "type": "Tiles"})));
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]]})));
    let line = id_of(&run(&mut s, "detail_line", json!({"start": [0, -200], "end": [3000, -200]})));
    run(&mut s, "align_pattern", json!({"id": region, "lock": {"id": line}}));
    assert!(err(&mut s, "align_pattern", json!({"id": floor, "lock": {"id": line}})).contains("one view"));
    run(&mut s, "move", json!({"ids": [line], "by": [0, 25]}));
    assert_eq!(pattern(&s, region).0, P2(0.0, 25.0));
}

#[test]
fn a_copy_keeps_its_lock_only_with_its_reference() {
    let (mut s, floor, wall) = floor_and_wall();
    let floors = |m: &Model| -> Vec<Id> { m.elements.iter().filter(|(_, e)| matches!(e, Element::Floor(_))).map(|(i, _)| *i).collect() };
    run(&mut s, "copy", json!({"ids": [floor], "by": [0, 5000]}));
    let alone = *floors(&s.model).last().unwrap();
    assert_eq!(pattern(&s, alone).2, None);
    run(&mut s, "copy", json!({"ids": [floor, wall], "by": [0, 9000]}));
    let both = *floors(&s.model).last().unwrap();
    let to = pattern(&s, both).2.unwrap_or_else(|| panic!("the copy lost its lock")).to.id;
    assert_ne!(s.model.elements.id(to), Some(wall));
    // The first is as it was.
    assert_eq!(pattern(&s, floor).2.and_then(|l| s.model.elements.id(l.to.id)), Some(wall));
    // Copied and pasted, and mirrored, alike.
    run(&mut s, "copy_to_clipboard", json!({"ids": [floor]}));
    run(&mut s, "paste", json!({"view": 100000, "by": [20000, 0]}));
    assert_eq!(pattern(&s, *floors(&s.model).last().unwrap()).2, None);
    run(&mut s, "mirror", json!({"ids": [floor], "axis": [[0, -5000], [100, -5000]], "copy": true}));
    assert_eq!(pattern(&s, *floors(&s.model).last().unwrap()).2, None);
}

#[test]
fn a_group_lets_go_of_a_reference_outside_it_and_keeps_one_inside() {
    let (mut s, floor, _) = floor_and_wall();
    run(&mut s, "create_group", json!({"ids": [floor], "name": "Alone"}));
    assert_eq!(pattern(&s, floor).2, None);
    let (mut s, floor, wall) = floor_and_wall();
    run(&mut s, "create_group", json!({"ids": [floor, wall], "name": "Both"}));
    assert!(pattern(&s, floor).2.is_some());
}

#[test]
fn a_lock_is_saved_and_read_back() {
    let (s, floor, _) = floor_and_wall();
    let text = serde_json::to_string(&*s.model).unwrap();
    let m: Model = serde_json::from_str(&text).unwrap();
    assert_eq!(m.elements.get(floor).and_then(|e| of(&m, e, Place::Plan)), Some(pattern(&s, floor)));
}

#[test]
fn what_cannot_be_aligned_turned_or_locked_says_why_and_changes_nothing() {
    let (mut s, floor, wall) = floor_and_wall();
    let was = pattern(&s, floor);
    for (c, p, says) in [
        ("align_pattern", json!({"id": floor}), "lock"),
        ("align_pattern", json!({"id": floor, "line": [[0, 0], [1, 0]]}), "to"),
        ("align_pattern", json!({"id": floor, "line": [[0, 0], [0, 0]], "to": [[0, 0], [1, 0]]}), "no length"),
        ("align_pattern", json!({"id": wall, "lock": {"id": floor}}), "pattern"),
        ("align_pattern", json!({"id": floor, "lock": {"id": 1}}), ""),
        ("align_pattern", json!({"id": floor, "lock": {"id": wall, "face": "sideways"}}), "lock"),
        ("rotate_pattern", json!({"id": floor, "about": [0, 0]}), "angle"),
        ("rotate_pattern", json!({"id": floor, "about": [0, 0], "angle": 1e300}), "angle"),
        ("rotate_pattern", json!({"id": floor, "about": [1e300, 0], "angle": 10}), ""),
        ("rotate_pattern", json!({"id": wall, "about": [0, 0], "angle": 10}), "pattern"),
    ] {
        let e = err(&mut s, c, p.clone());
        assert!(e.contains(says), "{p}: {e}");
        assert_eq!(pattern(&s, floor), was, "{p}");
    }
}

#[test]
fn a_flipped_wall_moves_no_pattern_locked_to_its_face() {
    for face in ["left", "right", "centre"] {
        let (mut s, floor, wall) = floor_and_wall();
        run(&mut s, "align_pattern", json!({"id": floor, "lock": {"id": wall, "face": face}}));
        run(&mut s, "rotate", json!({"ids": [wall], "about": [0, 0], "angle": 20}));
        let before = pattern(&s, floor);
        run(&mut s, "flip", json!({"ids": [wall]}));
        let now = pattern(&s, floor);
        assert!(now.0.dist(before.0) < 0.02 && (now.1 - before.1).abs() < 0.01, "{face}: {before:?} {now:?}");
        // And it is still locked, to the face beside it.
        run(&mut s, "rotate", json!({"ids": [wall], "about": [0, 0], "angle": -20}));
        angle_is(&s, floor, 0.0);
    }
}

#[test]
fn a_reply_gives_the_lock_as_it_is_after_and_modify_only_takes_one_off() {
    let (mut s, floor, wall) = floor_and_wall();
    let lock = json!(pattern(&s, floor).2);
    let why = err(&mut s, "modify", json!({"id": floor, "pattern_lock": lock}));
    assert!(why.contains("align_pattern"), "{why}");
    // Slid along the wall, it holds; moved across, it doesn't.
    let slid = run(&mut s, "align_pattern", json!({"id": floor, "line": [[0, 0], [0, 1000]], "to": [[50, 0], [50, 1000]]}));
    assert!(!slid["pattern_lock"].is_null() && slid.get("unlocked").is_none(), "{slid}");
    let moved = run(&mut s, "align_pattern", json!({"id": floor, "line": [[0, 0], [1000, 0]], "to": [[0, 50], [1000, 50]]}));
    assert!(moved["pattern_lock"].is_null() && moved["unlocked"][0]["from"] == json!(wall), "{moved}");
    // Half a turn is said as 180, and a curved wall is refused as one.
    let half = run(&mut s, "rotate_pattern", json!({"id": floor, "about": [0, 0], "angle": 180}));
    assert_eq!(half["pattern_angle"], json!(180.0));
    let round = id_of(&run(&mut s, "wall", json!({"points": [[0, -5000], [4000, -5000]], "arc": 90})));
    let why = err(&mut s, "align_pattern", json!({"id": floor, "lock": {"id": round}}));
    assert!(why.contains("is curved"), "{why}");
}

/// A ceiling 6 m by 3.6 m in 600 mm tiles, its south-west corner at the project's zero, and how far the tile lines of `s`'s one
/// ceiling that run along `way` stand to its left.
fn tiled_ceiling(boundary: Value) -> (Session, Id) {
    let mut s = Session::new();
    let ceiling = id_of(&run(&mut s, "ceiling", json!({"boundary": boundary, "type": "Tile 600 x 600"})));
    (s, ceiling)
}

fn tiles(m: &Model, id: Id, way: P2) -> Vec<f64> {
    use crate::render::{Part, Prim, View, draw_ceiling};
    let view = View { angle: 0.0, scale: 0.1, cx: 3000.0, cy: 1800.0, width: 2000, height: 2000 };
    let d = draw_ceiling(m, m.levels()[0].0, view);
    let mut out: Vec<f64> = (d.prims.iter().zip(&d.owners).zip(&d.parts))
        .filter(|((_, o), part)| **o == Some(id) && **part == Part::Tiles)
        .filter_map(|((p, _), _)| match p {
            Prim::Line { pts, .. } => Some((view.mm(pts[0]), view.mm(pts[1]))),
            _ => None,
        })
        .filter(|(a, b)| (*b - *a).unit().cross(way).abs() < 1e-3)
        .map(|(a, _)| way.cross(a))
        .collect();
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    out
}

fn beside(lines: &[f64], at: f64) -> bool {
    lines.iter().any(|x| (x - at).abs() < 0.5)
}

#[test]
fn a_ceilings_tiles_run_through_its_middle_until_they_are_laid_and_then_stay() {
    let (mut s, c) = tiled_ceiling(json!([[0, 0], [6000, 0], [6000, 3600], [0, 3600]]));
    let east = P2(1.0, 0.0);
    let up = |s: &Session| tiles(&s.model, c, east);
    assert!(beside(&up(&s), 1800.0) && beside(&up(&s), 1200.0), "{:?}", up(&s));
    // Stretched, they still run through its middle.
    run(&mut s, "modify", json!({"id": c, "boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]]}));
    assert!(beside(&up(&s), 2000.0), "{:?}", up(&s));
    run(&mut s, "move_pattern", json!({"id": c, "by": [0, 50]}));
    assert!(beside(&up(&s), 2050.0) && !beside(&up(&s), 2000.0), "{:?}", up(&s));
    // Laid, they stay where they are on the building.
    run(&mut s, "modify", json!({"id": c, "boundary": [[0, 0], [6000, 0], [6000, 3600], [0, 3600]]}));
    assert!(beside(&up(&s), 2050.0), "{:?}", up(&s));
    run(&mut s, "move", json!({"ids": [c], "by": [0, 100]}));
    assert!(beside(&up(&s), 2150.0), "{:?}", up(&s));
    // Null puts them through its middle again.
    run(&mut s, "modify", json!({"id": c, "pattern_origin": null, "pattern_angle": 0}));
    assert!(beside(&up(&s), 1900.0), "{:?}", up(&s));
}

#[test]
fn a_ceilings_tiles_turned_stay_centred_and_go_with_it() {
    let (mut s, c) = tiled_ceiling(json!([[0, 0], [6000, 0], [6000, 3600], [0, 3600]]));
    run(&mut s, "rotate_pattern", json!({"id": c, "about": [3000, 1800], "angle": 45}));
    let Some(Element::Ceiling(is)) = s.model.elements.get(c) else { panic!("no ceiling") };
    assert_eq!((is.pattern_origin, is.pattern_angle), (None, 45.0), "centred, and turned");
    let way = P2(1.0, 1.0).unit();
    let lines = tiles(&s.model, c, way);
    assert!(beside(&lines, way.cross(P2(3000.0, 1800.0))) && tiles(&s.model, c, P2(1.0, 0.0)).is_empty(), "{lines:?}");
    // Corner to corner: every line there is one, whichever tile it is.
    let half = P2(3000.0, 1800.0);
    let reach = way.cross(P2(-half.0, half.1));
    assert_eq!(lines.len(), 2 * (reach / 600.0).floor() as usize + 1, "{lines:?}");
    run(&mut s, "rotate", json!({"ids": [c], "about": [3000, 1800], "angle": 45}));
    assert!(beside(&tiles(&s.model, c, P2(0.0, 1.0)), -3000.0));
    // Turned about elsewhere, they start where that puts them.
    run(&mut s, "rotate_pattern", json!({"id": c, "about": [0, 0], "angle": 10}));
    assert!(matches!(s.model.elements.get(c), Some(Element::Ceiling(c)) if c.pattern_origin.is_some()));
}

#[test]
fn a_ceilings_tiles_are_laid_on_a_wall_and_locked_to_it() {
    let (mut s, c) = tiled_ceiling(json!([[0, 0], [6000, 0], [6000, 3600], [0, 3600]]));
    let wall = id_of(&run(&mut s, "wall", json!({"points": [[0, -500], [6000, -500]]})));
    let (line, to) = (json!([[0, 1800], [6000, 1800]]), json!([[0, -500], [6000, -500]]));
    run(&mut s, "align_pattern", json!({"id": c, "line": line, "to": to, "lock": {"id": wall}}));
    let up = |s: &Session| tiles(&s.model, c, P2(1.0, 0.0));
    assert!(beside(&up(&s), 100.0) && beside(&up(&s), 700.0), "{:?}", up(&s));
    run(&mut s, "move", json!({"ids": [wall], "by": [0, 30]}));
    assert!(beside(&up(&s), 130.0), "{:?}", up(&s));
    let v = run(&mut s, "move_pattern", json!({"id": c, "by": [0, 10]}));
    assert_eq!(v["unlocked"][0]["id"], json!(c), "{v}");
    run(&mut s, "undo", json!({}));
    // Its wall gone, they stay where they lay.
    run(&mut s, "delete", json!({"ids": [wall]}));
    assert!(beside(&up(&s), 130.0) && pattern(&s, c).2.is_none(), "{:?}", up(&s));
}

#[test]
fn a_ceilings_pattern_and_its_tiles_lie_together_and_nonsense_is_refused() {
    let (mut s, c) = tiled_ceiling(json!([[0, 0], [6000, 0], [6000, 3600], [0, 3600]]));
    // Nudged from where the tiles are, whichever of the two is under the cursor.
    run(&mut s, "move_pattern", json!({"id": c, "by": [50, 0]}));
    assert_eq!(pattern(&s, c).0, P2(3050.0, 1800.0));
    for bad in [json!({"pattern_origin": [1e12, 0]}), json!({"pattern_angle": 1e300}), json!({"pattern_origin": "middle"})] {
        let mut p = bad.clone();
        p["id"] = json!(c);
        err(&mut s, "modify", p);
    }
    // One with no tiles has its material's pattern to lay, from the project's zero.
    let plain = id_of(&run(&mut s, "ceiling", json!({"boundary": [[10000, 0], [12000, 0], [12000, 2000], [10000, 2000]]})));
    assert_eq!(pattern(&s, plain).0, P2(0.0, 0.0));
    // Saved and read back, laid and locked by nobody.
    let text = serde_json::to_string(&*s.model).unwrap();
    let back = Model::read(&text).unwrap().0;
    assert_eq!(back.elements.get(c), s.model.elements.get(c));
}
