//! A profile family's dimensions: its outline's lines, and their points, as references of its dimensions, aligned and locked
//! to its reference planes and labelled with its parameters, solved as each type sizes it (`family/profile.rs`,
//! `family/constraints.rs`). Sizes are a 1x board's, in inches: 3/4" by 3-1/2" (a 1x4) and 3/4" by 7-1/4" (a 1x8).

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::constraints::NOT_SATISFIED;
use crate::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, DimRef, Family, PROFILE_SKETCH};
use crate::geom::Region;
use crate::ids::Guid;

const INCH: f64 = 25.4;
const FACE: &str = "44444444-4444-4444-8444-000000000001";
const TOP: &str = "44444444-4444-4444-8444-000000000002";
const BOTTOM: &str = "55555555-5555-4555-8555-000000000001";
const OUT: &str = "55555555-5555-4555-8555-000000000002";
const UP: &str = "55555555-5555-4555-8555-000000000003";
const BACK: &str = "55555555-5555-4555-8555-000000000004";

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    match s.execute(c, &p) {
        Ok(r) => panic!("{c} {p} should have been refused, and did {r}"),
        Err(e) => e,
    }
}

fn g(s: &str) -> Guid {
    serde_json::from_value(json!(s)).unwrap()
}

fn plane(guid: &str, name: &str, start: [f64; 3], end: [f64; 3]) -> Value {
    json!({"guid": guid, "name": name, "start": start, "end": end, "up": [0, 0, 1]})
}

fn lock(a: Value, b: Value) -> Value {
    json!({"view": "plan", "refs": [a, b], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 0}], "alignment": true})
}

fn edge(l: &str) -> Value {
    json!({"profile": l})
}

/// A 1x board's profile family: Thickness out from the host's face (x) and Width up it (y), each between a datum and a
/// plane of its own and labelled; the outline drawn as numbers at the 1x4's size, each of its lines locked to the plane it
/// lies on. Nothing in the outline is a formula: the locks size it.
fn board() -> Value {
    let (t, w) = (0.75 * INCH, 3.5 * INCH);
    json!({
        "name": "1x Board",
        "category": "profile",
        "parameters": [{"name": "Thickness", "kind": "length", "value": t}, {"name": "Width", "kind": "length", "value": w}],
        "types": {"1x4": {}, "1x8": {"Width": 7.25 * INCH}},
        "ref_planes": [
            plane(FACE, "Face", [t, -1000.0, 0.0], [t, 1000.0, 0.0]),
            plane(TOP, "Top", [-1000.0, w, 0.0], [1000.0, w, 0.0])
        ],
        "profile": [
            {"guid": BOTTOM, "start": [0, 0], "end": [t, 0]},
            {"guid": OUT, "start": [t, 0], "end": [t, w]},
            {"guid": UP, "start": [t, w], "end": [0, w]},
            {"guid": BACK, "start": [0, w], "end": [0, 0]}
        ],
        "dimensions": [
            {"view": "plan", "refs": [{"plane": CENTER_LEFT_RIGHT}, {"plane": FACE}], "at": [0, -50, 0], "label": "Thickness"},
            {"view": "plan", "refs": [{"plane": CENTER_FRONT_BACK}, {"plane": TOP}], "at": [-50, 0, 0], "label": "Width"},
            lock(json!({"plane": CENTER_LEFT_RIGHT}), edge(BACK)),
            lock(json!({"plane": CENTER_FRONT_BACK}), edge(BOTTOM)),
            lock(json!({"plane": FACE}), edge(OUT)),
            lock(json!({"plane": TOP}), edge(UP))
        ]
    })
}

fn session() -> Session {
    let mut s = Session::new();
    run(&mut s, "family", board());
    s
}

/// The least and greatest corners of `regions`' outlines.
fn bounds(regions: &[Region]) -> [[f64; 2]; 2] {
    let mut b = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for p in regions.iter().flat_map(|r| &r.outer) {
        b[0] = [b[0][0].min(p.0), b[0][1].min(p.1)];
        b[1] = [b[1][0].max(p.0), b[1][1].max(p.1)];
    }
    b
}

fn near(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> bool {
    a.iter().flatten().zip(b.iter().flatten()).all(|(x, y)| (x - y).abs() < 1e-6)
}

#[test]
fn a_profile_locked_to_its_planes_takes_each_types_size() {
    let s = session();
    let f = &s.model.families["1x Board"];
    for (t, w) in [("1x4", 3.5), ("1x8", 7.25)] {
        let got = bounds(&f.profile_regions(t, &BTreeMap::new()).unwrap());
        assert!(near(got, [[0.0, 0.0], [0.75 * INCH, w * INCH]]), "{t}: {got:?}");
    }
    // Nothing solved is stored: the file keeps the outline as it was drawn.
    assert_eq!(f.profile[2].curve, board_drawn().profile[2].curve);
}

fn board_drawn() -> Family {
    session().model.families["1x Board"].clone()
}

#[test]
fn a_hosts_value_reaches_a_locked_profile_through_its_sweep() {
    let mut s = session();
    let f = s.model.families["1x Board"].clone();
    // As a sweep's `params` seeds it: 5-1/2" wide, a 1x6.
    let seeds = BTreeMap::from([("Width".to_string(), crate::family::Val::Number(5.5 * INCH))]);
    let got = bounds(&f.profile_regions("1x4", &seeds).unwrap());
    assert!(near(got, [[0.0, 0.0], [0.75 * INCH, 5.5 * INCH]]), "{got:?}");
    // And a project's wall sweep of the 1x8 is 7-1/4" tall.
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "height": 3000}));
    let w = s.model.elements.iter().find_map(|(id, e)| matches!(e, crate::model::Element::Wall(_)).then_some(*id)).unwrap();
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "1x Board", "type": "1x8", "height": 2400}));
    let built = crate::walls::sweeps::built(&s.model, w, None);
    let (lo, hi) = built.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), b| (lo.min(b.bottom), hi.max(b.top)));
    assert!((hi - lo - 7.25 * INCH).abs() < 1e-6, "{lo} to {hi}");
}

#[test]
fn a_profiles_dimensions_read_and_write_its_lines_as_profile_references() {
    let s = session();
    let f = &s.model.families["1x Board"];
    assert!(f.dimensions.iter().any(|d| d.refs.contains(&DimRef::Sketch(PROFILE_SKETCH, g(OUT)))));
    let written = serde_json::to_value(f).unwrap();
    assert!(written["dimensions"].as_array().unwrap().iter().any(|d| d["refs"][1] == json!({"profile": OUT})), "{written}");
    let again: Family = serde_json::from_value(written).unwrap();
    assert_eq!(again.dimensions, f.dimensions);
    // A point of a line too.
    let p: DimRef = serde_json::from_value(json!({"profile": OUT, "point": "end"})).unwrap();
    assert_eq!(p, DimRef::Point(PROFILE_SKETCH, g(OUT), crate::family::Spot::End));
    assert_eq!(serde_json::to_value(p).unwrap(), json!({"profile": OUT, "point": "end"}));
}

#[test]
fn a_profiles_dimension_to_a_line_it_hasnt_or_that_cant_hold_is_refused_saying_so() {
    let mut s = Session::new();
    let mut v = board();
    v["dimensions"][5] = lock(json!({"plane": TOP}), edge("55555555-5555-4555-8555-0000000000ff"));
    let e = err(&mut s, "family", v);
    assert!(e.contains("dimension 6"), "{e}");
    // Locked to Face and to Center (Left/Right) at once, the outline's out line can't be both.
    let mut v = board();
    v["dimensions"].as_array_mut().unwrap().push(lock(json!({"plane": CENTER_LEFT_RIGHT}), edge(OUT)));
    let e = err(&mut Session::new(), "family", v);
    assert!(e.contains(NOT_SATISFIED) || e.contains("over-constrained") || e.contains("adds nothing"), "{e}");
    assert!(!e.contains("form 1"), "a profile has no forms: {e}");
}

#[test]
fn a_profile_line_it_no_longer_has_takes_its_dimensions_with_it() {
    let mut s = session();
    let t = 0.75 * INCH;
    // The outline given again by place keeps its lines' GUIDs, and its dimensions.
    let mut lines = board()["profile"].clone();
    for l in lines.as_array_mut().unwrap() {
        l.as_object_mut().unwrap().remove("guid");
    }
    run(&mut s, "family", json!({"name": "1x Board", "profile": lines}));
    assert_eq!(s.model.families["1x Board"].dimensions.len(), 6);
    // A triangle of new lines in its place loses the lines it no longer has, and the locks on them.
    run(
        &mut s,
        "family",
        json!({"name": "1x Board", "profile": [
            {"guid": BOTTOM, "start": [0, 0], "end": [t, 0]},
            {"guid": "66666666-6666-4666-8666-000000000001", "start": [t, 0], "end": [0, 50]},
            {"guid": "66666666-6666-4666-8666-000000000002", "start": [0, 50], "end": [0, 0]}
        ]}),
    );
    let f = &s.model.families["1x Board"];
    assert!(f.dimensions.iter().all(|d| !d.refs.iter().any(|r| r.names(g(OUT)) || r.names(g(UP)) || r.names(g(BACK)))));
    assert!(f.dimensions.iter().any(|d| d.refs.iter().any(|r| r.names(g(BOTTOM)))), "the bottom line's lock stays");
}

/// The board drawn with nothing locked, and its Face plane an inch out.
fn loose_board() -> Value {
    let mut v = board();
    v["name"] = json!("Loose Board");
    v["dimensions"] = json!([]);
    v["parameters"] = json!([]);
    v["types"] = json!({"1x4": {}});
    v["ref_planes"][0] = plane(FACE, "Face", [INCH, -1000.0, 0.0], [INCH, 1000.0, 0.0]);
    v
}

#[test]
fn align_moves_a_profiles_line_onto_a_plane_as_its_outline_and_refuses_a_locked_one_saying_so() {
    use crate::family::constraints::{Edit, align};
    let mut s = Session::new();
    run(&mut s, "family", loose_board());
    let f = s.model.families["Loose Board"].clone();
    let v = f.values("1x4", &BTreeMap::new()).unwrap();
    // The face onto Face: both its ends go an inch out, as the twin's outline (its one form) says.
    let edits = align(&f, &v, &DimRef::Plane(g(FACE)), &DimRef::Sketch(PROFILE_SKETCH, g(OUT))).unwrap();
    let moved: Vec<f64> = edits
        .iter()
        .flat_map(|e| match e {
            Edit::Point(0, _, _, p) => vec![p[0]],
            Edit::LineEnds(l, a, b) if *l == g(OUT) => vec![a[0], b[0]],
            _ => vec![],
        })
        .collect();
    assert!(!moved.is_empty() && moved.iter().all(|x| (x - INCH).abs() < 1e-6), "{edits:?}");
    // The board's face is locked to its own Face: Align onto Center (Left/Right) can't move it, and says so of the profile.
    let s = session();
    let f = &s.model.families["1x Board"];
    let v = f.values("1x4", &BTreeMap::new()).unwrap();
    let e = align(f, &v, &DimRef::Plane(CENTER_LEFT_RIGHT), &DimRef::Sketch(PROFILE_SKETCH, g(OUT))).unwrap_err();
    assert!(!e.message.contains("form 1") && !e.message.contains(&PROFILE_SKETCH.to_string()), "{}", e.message);
}

#[test]
fn an_eq_dimension_on_a_profiles_lines_keeps_a_plane_halfway_between_them() {
    const MID: &str = "44444444-4444-4444-8444-000000000003";
    let mut v = loose_board();
    let t = 0.75 * INCH;
    v["name"] = json!("Even Board");
    v["parameters"] = json!([{"name": "Half", "kind": "length", "value": t / 2.0}]);
    v["types"] = json!({"1x4": {}, "5/4x4": {"Half": INCH / 2.0}});
    v["ref_planes"] = json!([plane(MID, "Middle", [t / 2.0, -1000.0, 0.0], [t / 2.0, 1000.0, 0.0])]);
    v["dimensions"] = json!([
        {"view": "plan", "refs": [{"plane": CENTER_LEFT_RIGHT}, {"plane": MID}], "at": [0, -50, 0], "label": "Half"},
        lock(json!({"plane": CENTER_LEFT_RIGHT}), edge(BACK)),
        lock(json!({"plane": CENTER_FRONT_BACK}), edge(BOTTOM)),
        {"view": "plan", "refs": [edge(BACK), {"plane": MID}, edge(OUT)], "at": [0, -80, 0], "equal": true}
    ]);
    let mut s = Session::new();
    run(&mut s, "family", v);
    let f = &s.model.families["Even Board"];
    for (ty, thick) in [("1x4", t), ("5/4x4", INCH)] {
        let got = bounds(&f.profile_regions(ty, &BTreeMap::new()).unwrap());
        assert!(near(got, [[0.0, 0.0], [thick, 3.5 * INCH]]), "{ty}: {got:?}");
    }
}

#[test]
fn a_locked_profile_comes_back_from_its_file_as_it_went() {
    let mut s = session();
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "height": 3000}));
    let w = s.model.elements.iter().find_map(|(id, e)| matches!(e, crate::model::Element::Wall(_)).then_some(*id)).unwrap();
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "1x Board", "type": "1x8", "height": 2400}));
    let text = serde_json::to_string(&s.model).unwrap();
    let (back, left_out) = crate::model::Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let (a, b) = (&s.model.families["1x Board"], &back.families["1x Board"]);
    assert_eq!(a.dimensions, b.dimensions);
    assert_eq!(a.profile.len(), b.profile.len());
    assert!(b.forms.is_empty(), "the outline is stored as a profile, never as its twin's form");
    let got = bounds(&b.profile_regions("1x8", &BTreeMap::new()).unwrap());
    assert!(near(got, [[0.0, 0.0], [0.75 * INCH, 7.25 * INCH]]), "{got:?}");
    assert!(text.contains(r#"{"profile":"55555555-5555-4555-8555-000000000002"}"#), "its references written as profile lines");
}

#[test]
fn hostile_profile_references_are_refused_and_never_panic() {
    let bad = [
        json!({"profile": "not a guid"}),
        json!({"profile": OUT, "point": "nowhere"}),
        json!({"profile": OUT, "plane": FACE}),
        json!({"profile": OUT, "form": OUT}),
        json!({"profile": null}),
    ];
    for r in bad {
        let mut v = board();
        v["dimensions"][2] = lock(json!({"plane": CENTER_LEFT_RIGHT}), r.clone());
        let mut s = Session::new();
        assert!(s.execute("family", &v).is_err(), "{r} should be refused");
        assert!(!s.model.families.contains_key("1x Board"), "nothing made of it");
    }
    // A lock on a profile line of a family that isn't a profile names a form it hasn't.
    let mut s = session();
    let e = err(
        &mut s,
        "family",
        json!({"name": "Not a Profile", "category": "generic", "types": {"A": {}},
               "dimensions": [lock(json!({"plane": CENTER_LEFT_RIGHT}), edge(OUT))]}),
    );
    assert!(!e.is_empty());
}

/// A symbolic line's points as numbers, as the type `t` flexes the board.
fn symbol_points(f: &Family, t: &str, i: usize) -> Vec<[f64; 2]> {
    let v = f.values(t, &BTreeMap::new()).unwrap();
    let flexed = f.flexed(&v).unwrap();
    flexed.symbols[i]
        .line
        .iter()
        .map(|p| {
            p.clone().map(|e| match e {
                crate::family::Expr::Number(x) => x,
                other => panic!("a number, not {other:?}"),
            })
        })
        .collect()
}

#[test]
fn a_profiles_symbolic_lines_follow_the_corners_and_planes_its_locks_move() {
    let (t, w) = (0.75 * INCH, 3.5 * INCH);
    let mut b = board();
    // Blocking drawn as numbers at the 1x4's size: a diagonal corner to corner, a tick down from the Top plane, and one
    // drawn by formulas, which stay the formulas' to say.
    b["symbols"] = json!([
        {"line": [[0, 0], [t, w]]},
        {"line": [[t / 2.0, w], [t / 2.0, w - 10.0]]},
        {"line": [[0, "Width / 2"], [t, "Width / 2"]]}
    ]);
    let mut s = Session::new();
    run(&mut s, "family", b);
    let f = s.model.families["1x Board"].clone();
    let close = |a: &[[f64; 2]], b: &[[f64; 2]]| a.iter().flatten().zip(b.iter().flatten()).all(|(x, y)| (x - y).abs() < 1e-6);
    let w8 = 7.25 * INCH;
    // The 1x4 is as drawn.
    assert!(close(&symbol_points(&f, "1x4", 0), &[[0.0, 0.0], [t, w]]));
    // The 1x8: the diagonal's top end stays on the corner as Top carries it up, the tick's end on Top goes with the plane
    // and its other end stays where it was drawn.
    let got = symbol_points(&f, "1x8", 0);
    assert!(close(&got, &[[0.0, 0.0], [t, w8]]), "{got:?}");
    let got = symbol_points(&f, "1x8", 1);
    assert!(close(&got, &[[t / 2.0, w8], [t / 2.0, w - 10.0]]), "{got:?}");
    let v = f.values("1x8", &BTreeMap::new()).unwrap();
    let formula = f.flexed(&v).unwrap().symbols[2].line[0][1].clone();
    assert_eq!(formula, crate::family::Expr::Formula("Width / 2".into()));
    // Nothing solved is stored.
    assert_eq!(s.model.families["1x Board"].symbols[0].line[1][1], crate::family::Expr::Number(w));
}

#[test]
fn a_symbolic_point_where_two_moved_planes_cross_goes_with_both() {
    // A profile with no outline at the planes' crossing: a symbolic tick from where Face and Top cross.
    let (t, w) = (0.75 * INCH, 3.5 * INCH);
    let mut b = board();
    b["profile"] = json!([
        {"start": [-50, -50], "end": [-40, -50]}, {"start": [-40, -50], "end": [-40, -40]},
        {"start": [-40, -40], "end": [-50, -40]}, {"start": [-50, -40], "end": [-50, -50]}
    ]);
    b["dimensions"] = json!([]);
    b["symbols"] = json!([{"line": [[t, w], [0, 0]]}]);
    let mut s = Session::new();
    run(&mut s, "family", b);
    let f = s.model.families["1x Board"].clone();
    // Both planes moved, as a solve would move them: Face out 10, Top up 20.
    let mut moved = f.clone();
    for p in &mut moved.planes {
        let by = if p.guid == g(FACE) {
            [10.0, 0.0]
        } else if p.guid == g(TOP) {
            [0.0, 20.0]
        } else {
            continue;
        };
        p.start = [p.start[0] + by[0], p.start[1] + by[1], p.start[2]];
        p.end = [p.end[0] + by[0], p.end[1] + by[1], p.end[2]];
    }
    let v = f.values("1x4", &BTreeMap::new()).unwrap();
    let got = f.symbols_following(&moved, &v);
    assert_eq!(got[0].line[0], [crate::family::Expr::Number(t + 10.0), crate::family::Expr::Number(w + 20.0)], "both shifts");
    assert_eq!(got[0].line[1], [crate::family::Expr::Number(0.0), crate::family::Expr::Number(0.0)], "on no moved plane: stays");
}
