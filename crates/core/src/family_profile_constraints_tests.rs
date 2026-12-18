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
