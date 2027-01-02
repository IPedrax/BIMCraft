//! Dimensions driven through commands as a front end drives them: to points as well as lines (the ends of walls, their
//! faces' corners, detail lines and grids), aligned along the points or linear (horizontal or vertical), and following what
//! they measure.

use serde_json::{Value, json};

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
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

/// The one element a command made.
fn made(v: &Value) -> Id {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("nothing made in {v}"))
}

/// A box of four walls, 8000 by 6000 on their centre lines, 200 mm thick: south, east, north, west.
fn house(s: &mut Session) -> Vec<Id> {
    let r = run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    r["ids"].as_array().map(|ids| ids.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

fn values(s: &mut Session, id: Id) -> Value {
    crate::commands::element_json(&s.model, id)["values"].clone()
}

#[test]
fn a_dimension_measures_between_two_endpoints_aligned_horizontal_or_vertical() {
    let mut s = Session::new();
    let w = house(&mut s);
    // The south wall's start, its centre line's west end, to the east wall's end, at the north-east corner.
    let (from, to) = (json!({"id": w[0], "point": "start"}), json!({"id": w[1], "point": "end"}));
    let aligned = run(&mut s, "dimension", json!({"refs": [from, to], "at": [3000, 4000]}));
    assert_eq!(aligned["values"], json!([10000.0]));
    let across = run(&mut s, "dimension", json!({"kind": "linear", "orient": "horizontal", "refs": [from, to], "at": [0, 9000]}));
    assert_eq!(across["values"], json!([8000.0]));
    let up = run(&mut s, "dimension", json!({"kind": "linear", "orient": "vertical", "refs": [from, to], "at": [12000, 0]}));
    assert_eq!(up["values"], json!([6000.0]));
    // Without an orientation, a linear one runs as `at` says: past the points' east or west, vertical; else horizontal.
    let auto = run(&mut s, "dimension", json!({"kind": "linear", "refs": [from, to], "at": [11000, 3000]}));
    assert_eq!(auto["values"], json!([6000.0]));
    assert_eq!(crate::commands::element_json(&s.model, id_of(&auto))["orient"], json!("vertical"));
    let auto = run(&mut s, "dimension", json!({"kind": "linear", "refs": [from, to], "at": [4000, -2000]}));
    assert_eq!(auto["values"], json!([8000.0]));
    // The east wall moves east: all of them follow.
    run(&mut s, "move", json!({"ids": [w[1]], "by": [1000, 0]}));
    assert_eq!(values(&mut s, id_of(&across)), json!([9000.0]));
    assert_eq!(values(&mut s, id_of(&up)), json!([6000.0]));
    let v = values(&mut s, id_of(&aligned))[0].as_f64().unwrap_or_default();
    assert!((v - 9000f64.hypot(6000.0)).abs() < 0.01, "{v}");
}

#[test]
fn an_endpoint_is_found_near_a_point_a_wall_face_ending_at_its_corner() {
    let mut s = Session::new();
    let w = house(&mut s);
    let a = id_of(&run(&mut s, "detail_line", json!({"start": [1000, 2000], "end": [3000, 4000]})));
    // A detail line's end, and the south wall's outer face's east end, where the walls' outlines meet: [8100, -100].
    let d = run(
        &mut s,
        "dimension",
        json!({"refs": [{"endpoint": [3010, 3990]}, {"endpoint": [8090, -90]}], "kind": "linear", "orient": "horizontal", "at": [5000, -3000]}),
    );
    assert_eq!(d["values"], json!([5100.0]));
    let refs = crate::commands::element_json(&s.model, id_of(&d))["refs"].clone();
    assert_eq!(refs[0], json!({"id": s.model.guid(a), "face": "centre", "point": "end"}));
    let corner = &refs[1];
    assert!(corner["point"].is_string() && corner["face"] != json!("centre"), "a face's end: {corner}");
    // The inner corner is the inner face's end.
    let d = run(&mut s, "dimension", json!({"refs": [{"endpoint": [7900, 100]}, {"endpoint": [100, 100]}], "at": [4000, 1000]}));
    assert_eq!(d["values"], json!([7800.0]));
    let e = err(&mut s, "dimension", json!({"refs": [{"endpoint": [4000, 3000]}, {"endpoint": [100, 100]}], "at": [0, 0]}));
    assert!(e.contains("no end"), "{e}");
    let _ = w;
}

#[test]
fn points_and_lines_dimension_together_and_lines_keep_square_to_a_linear_one() {
    let mut s = Session::new();
    let w = house(&mut s);
    let grid = id_of(&run(&mut s, "grid", json!({"start": [3000, -2000], "end": [3000, 8000]})));
    // A grid running north and a corner: square to the grid, so across it.
    let d = run(&mut s, "dimension", json!({"refs": [{"id": grid}, {"id": w[1], "point": "end"}], "at": [0, 7000]}));
    assert_eq!(d["values"], json!([5000.0]));
    let d = run(
        &mut s,
        "dimension",
        json!({"kind": "linear", "orient": "horizontal", "refs": [{"id": w[1], "point": "end"}, {"id": grid}], "at": [0, 7000]}),
    );
    assert_eq!(d["values"], json!([5000.0]));
    // A horizontal dimension can't measure to a line running east.
    let e = err(
        &mut s,
        "dimension",
        json!({"kind": "linear", "orient": "vertical", "refs": [{"id": grid}, {"id": w[1], "point": "end"}], "at": [0, 7000]}),
    );
    assert!(e.contains("square"), "{e}");
    // An orientation is a linear one's.
    let e = err(&mut s, "dimension", json!({"orient": "vertical", "refs": [{"id": grid}, {"id": w[1], "point": "end"}], "at": [0, 7000]}));
    assert!(e.contains("linear"), "{e}");
    // Two points in one place have no way to run.
    let e = err(&mut s, "dimension", json!({"refs": [{"id": w[0], "point": "end"}, {"id": w[1], "point": "start"}], "at": [0, 7000]}));
    assert!(e.contains("one place"), "{e}");
    // An angle measures between lines, not their ends.
    let e = err(&mut s, "dimension", json!({"kind": "angular", "refs": [{"id": w[0], "point": "end"}, {"id": w[1]}], "at": [0, 7000]}));
    assert!(e.contains("lines"), "{e}");
}

#[test]
fn a_mirrored_or_flipped_wall_keeps_its_dimension_on_the_same_corner() {
    let mut s = Session::new();
    let w = house(&mut s);
    let d = id_of(&run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": w[0], "point": "start"}, {"id": w[0], "point": "end"}], "at": [4000, -1000]}),
    ));
    run(&mut s, "mirror", json!({"ids": [w[0], w[1], w[2], w[3], d], "axis": [[10000, 0], [10000, 1000]]}));
    assert_eq!(values(&mut s, d), json!([8000.0]));
    let d = id_of(&run(
        &mut s,
        "dimension",
        json!({"kind": "linear", "orient": "horizontal", "refs": [{"id": w[0], "face": "left", "point": "end"}, {"id": w[2], "face": "right", "point": "start"}], "at": [16000, 9000]}),
    ));
    let before = values(&mut s, d);
    run(&mut s, "flip", json!({"ids": [w[0]]}));
    assert_eq!(values(&mut s, d), before, "the same corner");
}

#[test]
fn a_file_keeps_a_dimension_s_points_and_orientation() {
    let mut s = Session::new();
    let w = house(&mut s);
    let d = id_of(&run(
        &mut s,
        "dimension",
        json!({"kind": "linear", "orient": "vertical", "refs": [{"id": w[0], "point": "start"}, {"id": w[2], "point": "start"}], "at": [-2000, 0]}),
    ));
    let text = s.model.to_json().unwrap_or_else(|e| panic!("{e}"));
    let (m, left_out) = Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(m.elements.get(d), s.model.elements.get(d));
    assert!(text.contains(&format!("\"format\":{}", crate::model::FORMAT)), "points need format 10, and a save is the current format");
}

#[test]
fn a_narrow_dimension_moves_its_number_past_the_outer_witness_line() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": [0, 1000]})));
    let b = id_of(&run(&mut s, "detail_line", json!({"start": [350, 0], "end": [350, 1000]})));
    let c = id_of(&run(&mut s, "detail_line", json!({"start": [3000, 0], "end": [3000, 1000]})));
    let narrow = run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [175, -500]}));
    assert_eq!(narrow["values"], json!([350.0]));
    assert_eq!(narrow["auto_text_outside"], json!(true));
    let narrow = id_of(&narrow);
    let wide = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": c}], "at": [1500, -500]})));
    // Where the number stands along the dimension line, mm from its `at`: past the outer witness line when it doesn't fit.
    let along = |s: &Session, id: Id| {
        let Some(Element::Dimension(d)) = s.model.elements.get(id) else { panic!("no dimension {id}") };
        let (n, _) = s.model.crossings(d);
        crate::render::dimension_text_places(&s.model, d).first().map(|p| (p.at - d.at).dot(n))
    };
    let narrow_s = along(&s, narrow).unwrap_or(f64::MIN);
    assert!(narrow_s > 350.0, "the narrow number is past the outer witness line: {narrow_s}");
    let wide_s = along(&s, wide).unwrap_or(f64::MIN);
    assert!(wide_s.abs() < 1.0, "a number that fits stays centred between its witness lines: {wide_s}");
    // Turned off, the narrow number is centred between its witness lines as before.
    run(&mut s, "modify", json!({"id": narrow, "auto_text_outside": false}));
    assert_eq!(crate::commands::element_json(&s.model, narrow)["auto_text_outside"], json!(false));
    let narrow_s = along(&s, narrow).unwrap_or(f64::MIN);
    assert!(narrow_s.abs() < 1.0, "centred between the witness lines: {narrow_s}");
    let e = err(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [175, -500], "auto_text_outside": "no"}));
    assert!(e.contains("auto_text_outside"), "{e}");
}

#[test]
fn a_dimension_type_says_whether_narrow_numbers_move_outside_and_a_dimension_may_differ() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": [0, 1000]})));
    let b = id_of(&run(&mut s, "detail_line", json!({"start": [350, 0], "end": [350, 1000]})));
    let mut place = |more: serde_json::Value| {
        let mut p = json!({"refs": [{"id": a}, {"id": b}], "at": [175, -500]});
        for (k, v) in more.as_object().unwrap() {
            p[k] = v.clone();
        }
        id_of(&run(&mut s, "dimension", p))
    };
    let (one, two) = (place(json!({})), place(json!({"auto_text_outside": true})));
    let outside = |s: &Session, id: Id| {
        let Some(Element::Dimension(d)) = s.model.elements.get(id) else { panic!("no dimension {id}") };
        let (n, _) = s.model.crossings(d);
        let drawn = crate::render::dimension_text_places(&s.model, d)[0];
        let out = (drawn.at - d.at).dot(n) > 300.0;
        assert_eq!(crate::commands::element_json(&s.model, id)["auto_text_outside"], json!(out), "it says how it is drawn");
        out
    };
    assert!(outside(&s, one) && outside(&s, two));
    // Off on the type, both keep their numbers inside: saying what the type says is no setting of its own.
    let ty = |s: &mut Session, on: bool| run(s, "dimension_type", json!({"name": crate::dims::DIAGONAL, "auto_text_outside": on}));
    ty(&mut s, false);
    assert!(!outside(&s, one) && !outside(&s, two));
    // One differs, whatever the type is put to, in a saved file too.
    run(&mut s, "modify", json!({"id": two, "auto_text_outside": true}));
    assert!(!outside(&s, one) && outside(&s, two));
    let (m, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty() && m.dimension_types == s.model.dimension_types, "{left_out:?}");
    assert_eq!(m.elements.get(two), s.model.elements.get(two));
    ty(&mut s, true);
    run(&mut s, "modify", json!({"id": one, "auto_text_outside": false}));
    assert!(!outside(&s, one) && outside(&s, two));
    // Put back to what the type says, it follows the type again.
    run(&mut s, "modify", json!({"id": one, "auto_text_outside": true}));
    ty(&mut s, false);
    assert!(!outside(&s, one));
    let e = err(&mut s, "modify", json!({"id": one, "auto_text_outside": "no"}));
    assert!(e.contains("boolean"), "{e}");
    // An older file's types say nothing, and its dimensions only no.
    let old: crate::dims::DimensionType = serde_json::from_value(json!({})).unwrap();
    assert!(old.auto_text_outside);
}

#[test]
fn a_dimension_number_can_be_dragged_and_gets_a_leader_when_far() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": [0, 1000]})));
    let b = id_of(&run(&mut s, "detail_line", json!({"start": [3000, 0], "end": [3000, 1000]})));
    let id = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [1500, -500]})));
    let level = s.model.levels().first().map(|l| l.0).unwrap_or_default();
    let dim = |s: &Session| match s.model.elements.get(id) {
        Some(crate::model::Element::Dimension(d)) => d.clone(),
        _ => panic!("no dimension"),
    };
    let places = crate::render::dimension_text_places(&s.model, &dim(&s));
    assert_eq!(places.len(), 1);
    assert!(!places[0].leader, "a number on its line has no leader");
    let start = places[0].at;
    let d0 = crate::render::plan(&s.model, level, 800, 600);
    let lines = |d: &crate::render::Drawing| {
        (0..d.prims.len())
            .filter(|&i| {
                d.owners.get(i) == Some(&Some(id))
                    && d.parts.get(i) != Some(&crate::render::Part::Text)
                    && matches!(&d.prims[i], crate::render::Prim::Line { .. })
            })
            .count()
    };
    let before_lines = lines(&d0);
    // Far enough from the segment's centre: the number moves and a leader joins it to the segment.
    run(&mut s, "dimension_text", json!({"id": id, "segment": 0, "offset": [0, 1500]}));
    let d = dim(&s);
    assert_eq!(d.text_offset(0), Some([0.0, 1500.0]));
    let places = crate::render::dimension_text_places(&s.model, &d);
    assert!((places[0].at - (start + crate::geom::P2(0.0, 1500.0))).length() < 1e-6, "{:?}", places[0].at);
    assert!(places[0].leader, "a number far from its line has a leader");
    let d1 = crate::render::plan(&s.model, level, 800, 600);
    assert_eq!(lines(&d1), before_lines + 1, "one leader line");
    // A short move keeps it close and draws no leader.
    run(&mut s, "dimension_text", json!({"id": id, "segment": 0, "offset": [200, 0]}));
    let d = dim(&s);
    let places = crate::render::dimension_text_places(&s.model, &d);
    assert!(!places[0].leader, "a short move has no leader");
    // null puts the number back where the dimension lays it.
    run(&mut s, "dimension_text", json!({"id": id, "segment": 0, "offset": null}));
    let d = dim(&s);
    assert_eq!(d.text_offset(0), None);
    assert!(d.texts.is_empty());
    let e = err(&mut s, "dimension_text", json!({"id": id, "offset": [0, 100]}));
    assert!(e.contains("segment"), "{e}");
    let e = err(&mut s, "dimension_text", json!({"id": id, "segment": 0, "offset": "up"}));
    assert!(e.contains("offset"), "{e}");
}

/// The leader dimension `id` draws from its segment's centre in the plan, and the box of all its words, model mm.
fn leader_and_words(s: &Session, id: Id) -> (Option<P2>, [P2; 2]) {
    use crate::render::{Part, Prim};
    let Some(Element::Dimension(dim)) = s.model.elements.get(id) else { panic!("no dimension") };
    let anchor = crate::render::dimension_text_places(&s.model, dim)[0].anchor;
    let level = s.model.levels()[0].0;
    let d = crate::render::plan(&s.model, level, 1600, 1200);
    let (mut lo, mut hi, mut leader) = (P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN), None);
    for (i, p) in d.prims.iter().enumerate().filter(|(i, _)| d.owners[*i] == Some(id)) {
        let pts: Vec<P2> = match p {
            Prim::Fill { rings, .. } => rings.iter().flatten().map(|p| d.view.mm(*p)).collect(),
            Prim::Line { pts, .. } => pts.iter().map(|p| d.view.mm(*p)).collect(),
            _ => Vec::new(),
        };
        if d.parts.get(i) == Some(&Part::Text) {
            for q in pts {
                (lo, hi) = (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)));
            }
        } else if matches!(p, Prim::Line { .. }) && pts[0].dist(anchor) < 1.0 {
            assert!(leader.replace(pts[1]).is_none(), "one leader");
        }
    }
    (leader, [lo, hi])
}

/// Issue 1419: the leader ran to the number through the text below it.
#[test]
fn a_leader_ends_at_the_text_above_and_below_its_number_not_through_it() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": [0, 1000]})));
    let b = id_of(&run(&mut s, "detail_line", json!({"start": [3000, 0], "end": [3000, 1000]})));
    run(&mut s, "dimension_type", json!({"name": "Clear", "background": "transparent"}));
    let id = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [1500, -500], "type": "Clear"})));
    let size = s.model.dimension_types["Clear"].text_size * crate::graphics::scale_of(&s.model, s.model.levels()[0].0);
    let mut drag = |above: &str, below: &str, offset: [f64; 2]| {
        run(&mut s, "dimension_text", json!({"id": id, "segment": 0, "above": above, "below": below, "offset": offset}));
        let (leader, [lo, hi]) = leader_and_words(&s, id);
        (leader, lo, hi)
    };
    // Dragged up, the leader comes from under and stops at the words below the number; dragged down, at those above it.
    let (leader, lo, _) = drag("", "BELOW LABEL", [400.0, 3000.0]);
    let end = leader.expect("a leader");
    assert!(end.1 < lo.1 + 0.1 * size && end.1 > lo.1 - 0.5 * size, "{end:?} meets the words from under, at {}", lo.1);
    let (leader, _, hi) = drag("ABOVE LABEL", "", [400.0, -3000.0]);
    let end = leader.expect("a leader");
    assert!(end.1 > hi.1 - 0.1 * size && end.1 < hi.1 + 0.5 * size, "{end:?} meets the words from over, at {}", hi.1);
    // On the side its number faces, and with no words but the number, it ends at the number as ever.
    for (above, below) in [("ABOVE LABEL", ""), ("", "")] {
        let (leader, lo, _) = drag(above, below, [0.0, 3000.0]);
        let end = leader.expect("a leader");
        assert!(end.1 < lo.1 + 0.1 * size && end.1 > lo.1 - 0.5 * size, "{end:?} meets the number from under, at {}", lo.1);
    }
    // From beside, at the side of the widest.
    let (leader, lo, _) = drag("ABOVE LABEL", "BELOW LABEL", [6000.0, 0.0]);
    let end = leader.expect("a leader");
    assert!(end.0 < lo.0 + 0.1 * size && end.0 > lo.0 - 0.5 * size, "{end:?} meets the words from the left, at {}", lo.0);
    // Its segment's centre under the words themselves, there is nothing to join.
    assert_eq!(drag("", "BELOW LABEL", [2.0 * size, 0.0]).0, None);
    assert!(drag("", "", [2.0 * size, 0.0]).0.is_some());
}

#[test]
fn a_dimension_to_points_draws_its_witness_lines_from_the_points() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "detail_line", json!({"start": [-3000, 3000], "end": [-1000, 1000]})));
    let b = id_of(&run(&mut s, "detail_line", json!({"start": [4000, 1000], "end": [6000, 3000]})));
    run(
        &mut s,
        "dimension",
        json!({"kind": "linear", "orient": "horizontal", "refs": [{"id": a, "point": "end"}, {"id": b, "point": "start"}], "at": [0, -2000]}),
    );
    let level = s.model.levels().first().map(|l| l.0).unwrap_or_default();
    let d = crate::render::plan(&s.model, level, 800, 600);
    let png = crate::render::png(&d).unwrap_or_default();
    let pm = tiny_skia::Pixmap::decode_png(&png).unwrap_or_else(|e| panic!("{e}"));
    let dark = |p: crate::geom::P2| {
        let (x, y) = d.view.px(p);
        pm.pixel(x as u32, y as u32).is_some_and(|c| c.red() < 200 && c.green() < 200 && c.blue() < 200)
    };
    assert!(dark(crate::geom::P2(1500.0, -2000.0)), "the dimension line, horizontal");
    assert!(dark(crate::geom::P2(-1000.0, -500.0)), "a witness line down from the first point");
    assert!(dark(crate::geom::P2(4000.0, -500.0)), "and from the second");
}

#[test]
fn a_diameter_dimension_measures_across_a_round_column_a_circle_or_a_curved_wall() {
    let mut s = Session::new();
    let col = id_of(&run(&mut s, "column", json!({"at": [5000, 3000], "type": "Round 300"})));
    let d = run(&mut s, "dimension", json!({"kind": "diameter", "refs": [{"id": col}], "at": [5600, 3600]}));
    assert_eq!(d["values"], json!([300.0]));
    let round = id_of(&run(&mut s, "detail_line", json!({"centre": [8000, 0], "radius": 1200})));
    let d = run(&mut s, "dimension", json!({"kind": "diameter", "refs": [{"id": round}], "at": [9500, 0]}));
    assert_eq!(d["values"], json!([2400.0]));
    // A point on a round column's edge finds it.
    let d = run(&mut s, "dimension", json!({"kind": "diameter", "refs": [[5150, 3000]], "at": [5600, 2400]}));
    assert_eq!(d["values"], json!([300.0]));
    let straight = id_of(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": [1000, 0]})));
    let e = err(&mut s, "dimension", json!({"kind": "diameter", "refs": [{"id": straight}], "at": [0, 0]}));
    assert!(e.contains("diameter") && e.contains("round"), "{e}");
}

#[test]
fn an_arc_length_dimension_measures_along_a_curved_wall_or_an_arc_and_follows_it() {
    let mut s = Session::new();
    // A half circle 3000 mm round its centre line, 200 mm thick.
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "arc": 180}))["ids"][0].as_u64().unwrap_or_default();
    let pi = std::f64::consts::PI;
    let length = |s: &mut Session, refs: Value| {
        let d = run(s, "dimension", json!({"kind": "arc_length", "refs": refs, "at": [3000, -4000]}));
        (id_of(&d), d["values"][0].as_f64().unwrap_or_default())
    };
    let (centre, v) = length(&mut s, json!([{"id": wall}]));
    assert!((v - pi * 3000.0).abs() < 0.01, "{v}");
    let (_, inner) = length(&mut s, json!([{"id": wall, "face": "left"}]));
    let (_, outer) = length(&mut s, json!([{"id": wall, "face": "right"}]));
    let (lo, hi) = (inner.min(outer), inner.max(outer));
    assert!((lo - pi * 2900.0).abs() < 0.01 && (hi - pi * 3100.0).abs() < 0.01, "{inner} {outer}");
    // An arc drawn as a detail line, by a point on it.
    run(&mut s, "detail_line", json!({"start": [10000, 0], "end": [12000, 0], "arc": 90}));
    let d = run(&mut s, "dimension", json!({"kind": "arc_length", "refs": [[11000, -414.21]], "at": [11000, -2000]}));
    let r = 1000.0 * 2f64.sqrt();
    assert!((d["values"][0].as_f64().unwrap_or_default() - r * pi / 2.0).abs() < 0.01, "{d}");
    // The wall's end moves: the arc it measures grows.
    run(&mut s, "modify", json!({"id": wall, "end": [8000, 0]}));
    let v = values(&mut s, centre)[0].as_f64().unwrap_or_default();
    assert!((v - pi * 4000.0).abs() < 0.01, "{v}");
    // A straight wall has no arc, nor a circle ends.
    let straight = run(&mut s, "wall", json!({"points": [[0, 9000], [6000, 9000]]}))["ids"][0].as_u64().unwrap_or_default();
    let e = err(&mut s, "dimension", json!({"kind": "arc_length", "refs": [{"id": straight}], "at": [0, 0]}));
    assert!(e.contains("straight"), "{e}");
    let round = id_of(&run(&mut s, "detail_line", json!({"centre": [8000, 9000], "radius": 1200})));
    let e = err(&mut s, "dimension", json!({"kind": "arc_length", "refs": [{"id": round}], "at": [0, 0]}));
    assert!(e.contains("circle"), "{e}");
}

#[test]
fn diameter_and_arc_length_dimensions_draw_across_and_round() {
    let mut s = Session::new();
    // A circle round [0, 0], and a quarter arc round [10000, 0] from east to north, 2000 mm out.
    run(&mut s, "detail_line", json!({"centre": [0, 0], "radius": 1500}));
    run(&mut s, "detail_line", json!({"start": [12000, 0], "end": [10000, 2000], "arc": 90}));
    run(&mut s, "dimension", json!({"kind": "diameter", "refs": [[1500, 0]], "at": [3000, 0]}));
    run(&mut s, "dimension", json!({"kind": "arc_length", "refs": [[12000, 10]], "at": [13000, 0]}));
    let level = s.model.levels().first().map(|l| l.0).unwrap_or_default();
    let d = crate::render::plan(&s.model, level, 800, 600);
    let png = crate::render::png(&d).unwrap_or_default();
    let pm = tiny_skia::Pixmap::decode_png(&png).unwrap_or_else(|e| panic!("{e}"));
    let dark = |p: crate::geom::P2| {
        let (x, y) = d.view.px(p);
        pm.pixel(x as u32, y as u32).is_some_and(|c| c.red() < 200 && c.green() < 200 && c.blue() < 200)
    };
    assert!(dark(crate::geom::P2(-700.0, 0.0)), "the diameter's line crosses the circle");
    let on = |t: f64| crate::geom::P2(10000.0 + 3000.0 * t.to_radians().cos(), 3000.0 * t.to_radians().sin());
    assert!(dark(on(30.0)) && dark(on(60.0)), "the arc length's line, an arc 3000 mm round");
    assert!(!dark(on(120.0)), "only as far round as the arc sweeps");
}

#[test]
fn a_project_starts_with_dimension_types_and_a_dimension_takes_its_kind_s() {
    let mut s = Session::new();
    let w = house(&mut s);
    let listed = run(&mut s, "dimension_type", json!({}));
    assert!(listed["types"][crate::dims::DIAGONAL]["tick"] == "diagonal", "{listed}");
    assert!(listed["types"][crate::dims::ARROW]["tick"] == "arrow", "{listed}");
    let d = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": w[1]}, {"id": w[3]}], "at": [4000, 3000]})));
    assert_eq!(crate::commands::element_json(&s.model, d)["type"], json!(crate::dims::DIAGONAL));
    let col = id_of(&run(&mut s, "column", json!({"at": [4000, 3000], "type": "Round 300"})));
    let r = id_of(&run(&mut s, "dimension", json!({"kind": "radial", "refs": [{"id": col}], "at": [4500, 3500]})));
    assert_eq!(crate::commands::element_json(&s.model, r)["type"], json!(crate::dims::ARROW));
    // Made like another, its own values; renamed, what is of it follows; deleted only once nothing is.
    let made = run(
        &mut s,
        "dimension_type",
        json!({"name": "Site", "like": crate::dims::DIAGONAL, "tick": "dot", "text_size": 3.5, "units": "m", "decimals": 3}),
    );
    assert_eq!(made["type"]["tick"], json!("dot"));
    run(&mut s, "modify", json!({"id": d, "type": "Site"}));
    assert_eq!(crate::commands::element_json(&s.model, d)["labels"], json!(["8.000"]));
    run(&mut s, "dimension_type", json!({"name": "Site", "rename": "Survey"}));
    assert_eq!(crate::commands::element_json(&s.model, d)["type"], json!("Survey"));
    let e = err(&mut s, "dimension_type", json!({"name": "Survey", "delete": true}));
    assert!(e.contains(&d.to_string()), "{e}");
    let e = err(&mut s, "dimension_type", json!({"name": "Survey", "tick_size": -1}));
    assert!(e.contains("tick size"), "{e}");
    let e = err(&mut s, "dimension", json!({"refs": [{"id": w[1]}, {"id": w[3]}], "at": [4000, 3000], "type": "Nope"}));
    assert!(e.contains("no dimension type"), "{e}");
}

#[test]
fn a_lower_dimension_label_keeps_the_types_gap_on_both_axes() {
    use crate::render::{Part, Prim, View};

    for (orient, end, at, normal) in
        [("horizontal", [400, 0], [200, -100], P2(0.0, 1.0)), ("vertical", [0, 400], [100, 200], P2(-1.0, 0.0))]
    {
        let mut s = Session::new();
        let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Edge", "scale": 10})));
        let line = id_of(&run(&mut s, "detail_line", json!({"view": view, "start": [0, 0], "end": end})));
        run(
            &mut s,
            "dimension_type",
            json!({"name": "Edge size", "like": crate::dims::DIAGONAL, "font": crate::text::SANS, "text_size": 2.5,
                "text_offset": 0.8, "background": "transparent", "units": "mm", "decimals": 0}),
        );
        let id = id_of(&run(
            &mut s,
            "dimension",
            json!({"view": view, "kind": "linear", "orient": orient, "at": at, "type": "Edge size",
                "refs": [{"id": line, "point": "start"}, {"id": line, "point": "end"}]}),
        ));
        run(&mut s, "dimension_text", json!({"id": id, "below": "TEST"}));
        // Measure the outlines actually drawn, in paper millimetres perpendicular to the dimension line.
        let clearance = |s: &Session| {
            let origin = P2(f64::from(at[0]), f64::from(at[1]));
            let frame = View { scale: 1.0, cx: origin.0, cy: origin.1, width: 800, height: 800, angle: 0.0 };
            let d = crate::render::drafting(&s.model, view, frame);
            let mut gaps = [f64::INFINITY; 2];
            for (i, prim) in d.prims.iter().enumerate() {
                if d.owners[i] != Some(id) || d.parts[i] != Part::Text {
                    continue;
                }
                let distance = |&p| (frame.mm(p) - origin).dot(normal) / 10.0;
                let mut bounds = (f64::INFINITY, f64::NEG_INFINITY);
                let mut record = |x: f64| bounds = (bounds.0.min(x), bounds.1.max(x));
                match prim {
                    Prim::Fill { rings, .. } => rings.iter().flatten().map(distance).for_each(&mut record),
                    Prim::Line { pts, .. } => pts.iter().map(distance).for_each(&mut record),
                    _ => continue,
                }
                let (low, high) = bounds;
                assert!(low > 0.0 || high < 0.0, "{orient}: glyph crosses the dimension line at {bounds:?}");
                if low > 0.0 {
                    gaps[0] = gaps[0].min(low);
                } else {
                    gaps[1] = gaps[1].min(-high);
                }
            }
            assert!(gaps.iter().all(|g| g.is_finite() && *g > 0.0), "{orient}: {gaps:?}");
            gaps
        };
        let before = clearance(&s);
        run(&mut s, "dimension_type", json!({"name": "Edge size", "text_offset": 1.2}));
        let after = clearance(&s);
        for i in 0..2 {
            assert!((after[i] - before[i] - 0.4).abs() < 1e-3, "{orient}: {before:?} to {after:?}");
        }
    }
}

#[test]
fn a_dimension_s_own_text_goes_round_its_value_or_replaces_it() {
    let mut s = Session::new();
    let w = house(&mut s);
    let grid = id_of(&run(&mut s, "grid", json!({"start": [4000, -2000], "end": [4000, 8000]})));
    let d = id_of(&run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": w[3]}, {"id": grid}, {"id": w[1]}], "at": [0, -1000], "prefix": "(", "suffix": ")", "above": "TYP.", "below": "CL"}),
    ));
    let shown = crate::commands::element_json(&s.model, d);
    assert_eq!(shown["labels"], json!(["(4000)", "(4000)"]));
    assert_eq!((shown["above"].clone(), shown["below"].clone()), (json!("TYP."), json!("CL")));
    // Equal segments show EQ, Revit's Equality Display.
    run(&mut s, "modify", json!({"id": d, "equality": true}));
    assert_eq!(crate::commands::element_json(&s.model, d)["labels"], json!(["EQ", "EQ"]));
    run(&mut s, "modify", json!({"id": d, "equality": false, "replace": "VARIES"}));
    assert_eq!(crate::commands::element_json(&s.model, d)["labels"], json!(["VARIES", "VARIES"]));
    let e = err(&mut s, "modify", json!({"id": d, "prefix": "a\nb"}));
    assert!(e.contains("prefix"), "{e}");
    // A radius and a diameter say what they are, as their type's symbols.
    let col = id_of(&run(&mut s, "column", json!({"at": [2000, 3000], "type": "Round 300"})));
    let r = id_of(&run(&mut s, "dimension", json!({"kind": "radial", "refs": [{"id": col}], "at": [2500, 3500]})));
    assert_eq!(crate::commands::element_json(&s.model, r)["labels"], json!(["R 150"]));
    let r = id_of(&run(&mut s, "dimension", json!({"kind": "diameter", "refs": [{"id": col}], "at": [2500, 3500]})));
    assert_eq!(crate::commands::element_json(&s.model, r)["labels"], json!(["Ø 300"]));
    // Baseline and ordinate strings show what each witness line is from the first.
    run(&mut s, "dimension_type", json!({"name": "Ordinate", "string": "ordinate"}));
    run(&mut s, "modify", json!({"id": d, "replace": "", "prefix": "", "suffix": "", "type": "Ordinate"}));
    assert_eq!(crate::commands::element_json(&s.model, d)["labels"], json!(["0", "4000", "8000"]));
    run(&mut s, "dimension_type", json!({"name": "Ordinate", "string": "baseline"}));
    assert_eq!(crate::commands::element_json(&s.model, d)["labels"], json!(["4000", "8000"]));
}

#[test]
fn diagonal_ticks_agree_across_a_chain_and_adjacent_dimensions_but_arrows_still_face_out() {
    use crate::pen::Pen;
    use crate::render::{Prim, View, draw};

    for (orient, along) in [("horizontal", P2(1.0, 0.0)), ("vertical", P2(0.0, 1.0))] {
        let mut s = Session::new();
        let refs = [0.0, 3000.0, 6000.0].map(|x| {
            let start = along * x;
            let id = id_of(&run(&mut s, "detail_line", json!({"start": start, "end": start + along.perp() * 500.0})));
            json!({"id": id, "point": "start"})
        });
        run(&mut s, "dimension_type", json!({"name": "Ticks", "tick": "diagonal", "tick_pen": 11}));
        // The two single dimensions share a witness line. One was picked in reverse order.
        for (points, offset) in [(json!(refs), 1500), (json!([refs[0], refs[1]]), 1000), (json!([refs[2], refs[1]]), 1000)] {
            run(
                &mut s,
                "dimension",
                json!({"kind": "linear", "orient": orient, "refs": points,
                "at": along.perp() * f64::from(offset), "type": "Ticks"}),
            );
        }
        let view = View { angle: 0.0, scale: 0.1, cx: 2500.0, cy: 2500.0, width: 1000, height: 1000 };
        let ticks = |s: &Session| {
            let d = draw(&s.model, 100000, view);
            d.prims
                .iter()
                .zip(&d.pens)
                .filter_map(|(p, pen)| match p {
                    Prim::Line { pts, .. } if *pen == Some(Pen(11)) => Some(pts.iter().map(|p| view.mm(*p)).collect::<Vec<_>>()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let slashes = ticks(&s);
        assert_eq!(slashes.len(), 3 + 2 + 2);
        for tick in slashes {
            let [a, b] = tick[..] else { panic!("expected a slash, got {tick:?}") };
            let v = (b - a).unit();
            assert!(v.dot(along) * v.dot(along.perp()) > 0.49, "{orient}: {tick:?}");
        }
        run(&mut s, "dimension_type", json!({"name": "Ticks", "tick": "open_arrow"}));
        let arrows = ticks(&s);
        assert_eq!(arrows.len(), 4 + 2 + 2);
        let mut directions = Vec::new();
        for arrow in arrows {
            let [a, tip, b] = arrow[..] else { panic!("expected an arrow, got {arrow:?}") };
            let station = (tip.dot(along) / 3000.0).round() as i32;
            let direction = (tip - (a + b) * 0.5).dot(along);
            directions.push((station, direction > 0.0));
        }
        directions.sort_unstable();
        assert_eq!(directions, [(0, false), (0, false), (1, false), (1, false), (1, true), (1, true), (2, true), (2, true)]);
    }
}

#[test]
fn a_dimension_s_type_draws_its_ticks_its_lines_and_its_strings() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": [0, 3000]})));
    let b = id_of(&run(&mut s, "detail_line", json!({"start": [4000, 0], "end": [4000, 3000]})));
    let c = id_of(&run(&mut s, "detail_line", json!({"start": [8000, 0], "end": [8000, 3000]})));
    run(&mut s, "dimension_type", json!({"name": "Baseline", "string": "baseline", "baseline_spacing": 10}));
    run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}, {"id": c}], "at": [2000, -2000], "type": "Baseline"}));
    let level = s.model.levels().first().map(|l| l.0).unwrap_or_default();
    let d = crate::render::plan(&s.model, level, 800, 600);
    let png = crate::render::png(&d).unwrap_or_default();
    let pm = tiny_skia::Pixmap::decode_png(&png).unwrap_or_else(|e| panic!("{e}"));
    let dark = |(x, y): (f32, f32)| pm.pixel(x as u32, y as u32).is_some_and(|c| c.red() < 200 && c.green() < 200 && c.blue() < 200);
    // The first line from a to b at `at`, the next, a to c, 10 mm of paper further out (down the page).
    let first = d.view.px(crate::geom::P2(6000.0, -2000.0));
    // A mm of paper, in model mm.
    let mm = f64::from(d.k) / d.view.scale * crate::sheet::DENSITY;
    let below = d.view.px(crate::geom::P2(6000.0, -2000.0 - 10.0 * mm));
    assert!(!dark(first), "a to b ends at b: nothing past it on the first line");
    assert!(dark(below), "a to c, one baseline spacing out");
}

#[test]
fn a_dimension_from_before_dimension_types_opens_in_its_kind_s_type() {
    let mut s = Session::new();
    let w = house(&mut s);
    let d = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": w[1]}, {"id": w[3]}], "at": [4000, 3000]})));
    let col = id_of(&run(&mut s, "column", json!({"at": [4000, 3000], "type": "Round 300"})));
    let r = id_of(&run(&mut s, "dimension", json!({"kind": "radial", "refs": [{"id": col}], "at": [4500, 3500]})));
    let mut v: Value = serde_json::from_str(&s.model.to_json().unwrap_or_default()).unwrap_or_default();
    v["format"] = json!(9);
    if let Some(o) = v.as_object_mut() {
        o.remove("dimension_types");
    }
    for e in v["elements"].as_object_mut().into_iter().flat_map(|es| es.values_mut()) {
        if let Some(o) = e.as_object_mut().filter(|o| o.get("category") == Some(&json!("dimension"))) {
            o.remove("type");
        }
    }
    let (m, left_out) = Model::read(&v.to_string()).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    let ty = |id: Id| match m.elements.get(id) {
        Some(crate::model::Element::Dimension(d)) => d.type_name.clone(),
        _ => String::new(),
    };
    assert_eq!((ty(d), ty(r)), (crate::dims::DIAGONAL.to_string(), crate::dims::ARROW.to_string()));
}

#[test]
fn an_arc_length_dimension_measures_between_two_points_on_its_arc() {
    let mut s = Session::new();
    // A quarter circle 2000 round [0, 0], from east to north, and two lines ending on it at 30° and 60°.
    let arc = id_of(&run(&mut s, "detail_line", json!({"start": [2000, 0], "end": [0, 2000], "arc": 90})));
    let on = |deg: f64| [2000.0 * deg.to_radians().cos(), 2000.0 * deg.to_radians().sin()];
    let a = id_of(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": on(30.0)})));
    let b = id_of(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": on(60.0)})));
    let pi = std::f64::consts::PI;
    let refs = json!([{"id": arc}, {"id": a, "point": "end"}, {"id": b, "point": "end"}]);
    let d = run(&mut s, "dimension", json!({"kind": "arc_length", "refs": refs, "at": [2500, 2500]}));
    let v = d["values"][0].as_f64().unwrap_or_default();
    assert!((v - 2000.0 * pi / 6.0).abs() < 0.01, "{v}");
    // In either order.
    let refs = json!([{"id": arc}, {"id": b, "point": "end"}, {"id": a, "point": "end"}]);
    let v =
        run(&mut s, "dimension", json!({"kind": "arc_length", "refs": refs, "at": [2500, 2500]}))["values"][0].as_f64().unwrap_or_default();
    assert!((v - 2000.0 * pi / 6.0).abs() < 0.01, "{v}");
    // A point off the arc, and one point alone, are refused.
    let off = id_of(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": [500, 500]})));
    let e = err(
        &mut s,
        "dimension",
        json!({"kind": "arc_length", "refs": [{"id": arc}, {"id": a, "point": "end"}, {"id": off, "point": "end"}], "at": [0, 0]}),
    );
    assert!(e.contains("on the arc"), "{e}");
    let e = err(&mut s, "dimension", json!({"kind": "arc_length", "refs": [{"id": arc}, {"id": a, "point": "end"}], "at": [0, 0]}));
    assert!(e.contains("two points"), "{e}");
    // The second line turns to 80°: the dimension follows.
    let id = id_of(&d);
    run(&mut s, "modify", json!({"id": b, "end": on(80.0)}));
    let v = values(&mut s, id)[0].as_f64().unwrap_or_default();
    assert!((v - 2000.0 * pi * 50.0 / 180.0).abs() < 0.01, "{v}");
}

#[test]
fn a_segment_of_a_dimension_has_text_of_its_own_over_the_dimension_s() {
    let mut s = Session::new();
    let w = house(&mut s);
    let g = id_of(&run(&mut s, "grid", json!({"start": [2000, -2000], "end": [2000, 8000]})));
    let d = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": w[3]}, {"id": g}, {"id": w[1]}], "at": [0, -1000], "suffix": " mm"})));
    // The second segment, west to east: its own prefix, text under it, and the dimension's suffix still.
    run(&mut s, "dimension_text", json!({"id": d, "segment": 1, "prefix": "~", "below": "CLEAR"}));
    let shown = crate::commands::element_json(&s.model, d);
    assert_eq!(shown["labels"], json!(["2000 mm", "~6000 mm"]));
    let dim = match s.model.elements.get(d) {
        Some(crate::model::Element::Dimension(x)) => x.clone(),
        _ => panic!("no dimension"),
    };
    assert_eq!(s.model.dimension_extra(&dim, 1), ("".to_string(), "CLEAR".to_string()));
    // Its replacement replaces it alone; the whole dimension's, without `segment`.
    run(&mut s, "dimension_text", json!({"id": d, "segment": 0, "replace": "VARIES"}));
    assert_eq!(crate::commands::element_json(&s.model, d)["labels"], json!(["VARIES", "~6000 mm"]));
    run(&mut s, "dimension_text", json!({"id": d, "suffix": ""}));
    assert_eq!(crate::commands::element_json(&s.model, d)["labels"], json!(["VARIES", "~6000"]));
    // Cleared, a segment's text goes.
    run(&mut s, "dimension_text", json!({"id": d, "segment": 0, "replace": ""}));
    assert_eq!(crate::commands::element_json(&s.model, d)["texts"].as_array().map(Vec::len), Some(1));
    // Which segment a point is over: what a double click on a number edits.
    assert_eq!(
        (
            s.model.dimension_segment_at(&dim, crate::geom::P2(1000.0, -900.0)),
            s.model.dimension_segment_at(&dim, crate::geom::P2(5000.0, -900.0))
        ),
        (0, 1)
    );
    let e = err(&mut s, "dimension_text", json!({"id": d, "segment": 7, "prefix": "x"}));
    assert!(e.contains("segment"), "{e}");
    let e = err(&mut s, "dimension_text", json!({"id": w[0], "prefix": "x"}));
    assert!(e.contains("dimension"), "{e}");
}

#[test]
fn a_locked_segment_keeps_its_length_what_it_measures_moving_together() {
    let mut s = Session::new();
    let w = house(&mut s);
    let g = id_of(&run(&mut s, "grid", json!({"start": [2000, -2000], "end": [2000, 8000]})));
    // West wall to grid, 2000; grid to east wall, 6000. The first locked.
    let d = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": w[3]}, {"id": g}, {"id": w[1]}], "at": [0, -1000]})));
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": [0]}));
    // The west wall moves west: the grid goes with it, 2000 off; the east wall stays.
    run(&mut s, "move", json!({"ids": [w[3]], "by": [-500, 0]}));
    assert_eq!(values(&mut s, d), json!([2000.0, 6500.0]));
    // The grid moves: the west wall follows it.
    run(&mut s, "move", json!({"ids": [g], "by": [300, 0]}));
    assert_eq!(values(&mut s, d), json!([2000.0, 6200.0]));
    // Unlocked, it doesn't.
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": []}));
    run(&mut s, "move", json!({"ids": [g], "by": [300, 0]}));
    assert_eq!(values(&mut s, d), json!([2300.0, 5900.0]));
    // Undo takes a move and what followed it back as one step.
    run(&mut s, "undo", json!({}));
    assert_eq!(values(&mut s, d), json!([2000.0, 6200.0]));
}

#[test]
fn an_equal_dimension_spreads_its_inner_references_evenly_and_keeps_them_so() {
    let mut s = Session::new();
    let w = house(&mut s);
    let a = id_of(&run(&mut s, "grid", json!({"start": [1000, -2000], "end": [1000, 8000]})));
    let b = id_of(&run(&mut s, "grid", json!({"start": [5000, -2000], "end": [5000, 8000]})));
    let d = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": w[3]}, {"id": a}, {"id": b}, {"id": w[1]}], "at": [0, -1000]})));
    // EQ: the grids go to the thirds of the walls' 8000.
    let r = run(&mut s, "dimension_constraint", json!({"id": d, "equal": true}));
    assert!(r.is_object());
    let v = values(&mut s, d);
    let near = |v: &Value, x: f64| v.as_array().is_some_and(|a| a.iter().all(|y| (y.as_f64().unwrap_or_default() - x).abs() < 0.01));
    assert!(near(&v, 8000.0 / 3.0), "{v}");
    // The east wall moves: they stay a third apart.
    run(&mut s, "move", json!({"ids": [w[1]], "by": [900, 0]}));
    let v = values(&mut s, d);
    assert!(near(&v, 8900.0 / 3.0), "{v}");
    // A grid dragged is put back where equal says.
    run(&mut s, "move", json!({"ids": [a], "by": [400, 0]}));
    assert!(near(&values(&mut s, d), 8900.0 / 3.0));
    // Locked, the whole string moves with a wall that moves.
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": [0, 1, 2]}));
    run(&mut s, "move", json!({"ids": [w[1]], "by": [300, 0]}));
    assert!(near(&values(&mut s, d), 8900.0 / 3.0));
    // Locked segments of lengths that differ can't be made equal: refused, and nothing changes.
    let two = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": w[3]}, {"id": a}, {"id": w[1]}], "at": [0, 7000]})));
    run(&mut s, "dimension_constraint", json!({"id": two, "locked": [0, 1]}));
    let before = values(&mut s, two);
    let e = err(&mut s, "dimension_constraint", json!({"id": two, "equal": true}));
    assert!(e.contains("constraint"), "{e}");
    assert_eq!(values(&mut s, two), before);
    // Only aligned and linear dimensions of more than one segment are equal.
    let one = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": w[3]}, {"id": w[1]}], "at": [0, 7000]})));
    let e = err(&mut s, "dimension_constraint", json!({"id": one, "equal": true}));
    assert!(e.contains("segments"), "{e}");
}

#[test]
fn a_dimension_measures_between_structural_column_faces_and_centre_lines() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "structural_column", json!({"at": [3000, 3000]})));
    let b = id_of(&run(&mut s, "structural_column", json!({"at": [7000, 5000]})));
    // Across the column (its line running north): centre to centre is 4000 east.
    let across =
        id_of(&run(&mut s, "dimension", json!({"refs": [{"id": a, "face": "across"}, {"id": b, "face": "across"}], "at": [5000, 4000]})));
    assert_eq!(values(&mut s, across), json!([4000.0]));
    // Its east and west faces: 3700 between them.
    let faces =
        id_of(&run(&mut s, "dimension", json!({"refs": [{"id": a, "face": "end"}, {"id": b, "face": "start"}], "at": [5000, 4000]})));
    assert_eq!(values(&mut s, faces), json!([3700.0]));
    // Its centre line running east: 2000 north.
    let along = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [5000, 4000]})));
    assert_eq!(values(&mut s, along), json!([2000.0]));
    // A point on a face finds it, as a wall's face does.
    let near = id_of(&run(&mut s, "dimension", json!({"refs": [[3150, 3050], [6850, 5050]], "at": [5000, 4000]})));
    assert_eq!(values(&mut s, near), json!([3700.0]));
    // The column moves: the dimensions follow it.
    run(&mut s, "move", json!({"ids": [b], "by": [1000, 0]}));
    assert_eq!(values(&mut s, across), json!([5000.0]));
    assert_eq!(values(&mut s, faces), json!([4700.0]));
    assert_eq!(values(&mut s, along), json!([2000.0]));
}

#[test]
fn a_column_running_up_through_a_plan_is_dimensioned_on_it_as_the_plan_draws_it() {
    let mut s = Session::new();
    // Two storeys tall, standing on Level 1: Level 2's plan cuts it, and draws it.
    let tall = id_of(&run(&mut s, "structural_column", json!({"at": [3000, 3000], "height": 7000})));
    let own = id_of(&run(&mut s, "structural_column", json!({"at": [7000, 5000], "level": "Level 2"})));
    // One storey tall, up to Level 2: its plan's cut is above it.
    run(&mut s, "structural_column", json!({"at": [12_000, 3000]}));
    let upper = json!({"level": "Level 2", "at": [5000, 4000]});
    let on = |refs: Value| {
        let mut p = upper.clone();
        p["refs"] = refs;
        p
    };
    // A point on each one's face finds it on Level 2's plan: the east face of the tall one, the west face of its own.
    let d = run(&mut s, "dimension", on(json!([[3150, 3050], [6850, 5050]])));
    assert_eq!(d["values"], json!([3700.0]));
    let refs = crate::commands::element_json(&s.model, id_of(&d))["refs"].clone();
    let (tall, own) = (s.model.guid(tall), s.model.guid(own));
    assert_eq!(refs, json!([{"id": tall, "face": "end"}, {"id": own, "face": "start"}]));
    // A corner of it, as an endpoint.
    let mut ends = on(json!([{"endpoint": [3140, 3140]}, {"endpoint": [6860, 5140]}]));
    ends["kind"] = json!("linear");
    ends["orient"] = json!("horizontal");
    assert_eq!(run(&mut s, "dimension", ends)["values"], json!([3700.0]));
    // The one-storey column is not in Level 2's plan, nor is Level 2's own column in Level 1's.
    let e = err(&mut s, "dimension", on(json!([[11_850, 3050], [6850, 5050]])));
    assert!(e.contains("column"), "{e}");
    let e = err(&mut s, "dimension", json!({"refs": [[3150, 3050], [6850, 5050]], "at": [5000, 4000]}));
    assert!(e.contains("[6850, 5050]"), "{e}");
}

#[test]
fn a_round_column_running_up_through_a_plan_takes_a_diameter_dimension_on_it() {
    let mut s = Session::new();
    run(&mut s, "column", json!({"at": [5000, 3000], "type": "Round 300", "height": 7000}));
    let d = run(&mut s, "dimension", json!({"kind": "diameter", "level": "Level 2", "refs": [[5150, 3000]], "at": [5600, 2400]}));
    assert_eq!(d["values"], json!([300.0]));
}

#[test]
fn a_mirrored_column_keeps_its_dimensions_on_the_same_faces_and_ends() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "structural_column", json!({"at": [3000, 3000]})));
    let b = id_of(&run(&mut s, "structural_column", json!({"at": [7000, 5000]})));
    // Their facing caps, 3700 apart; their north and south faces, 1700; their across lines' near ends, 1700 north.
    let faces = run(&mut s, "dimension", json!({"refs": [{"id": a, "face": "end"}, {"id": b, "face": "start"}], "at": [5000, 4000]}));
    let sides = run(&mut s, "dimension", json!({"refs": [{"id": a, "face": "left"}, {"id": b, "face": "right"}], "at": [5000, 4000]}));
    let ends = run(
        &mut s,
        "dimension",
        json!({"kind": "linear", "orient": "vertical", "refs": [{"id": a, "face": "across", "point": "end"}, {"id": b, "face": "across", "point": "start"}], "at": [9000, 4000]}),
    );
    let dims = [id_of(&faces), id_of(&sides), id_of(&ends)];
    let all = |s: &mut Session, dims: &[Id]| dims.iter().map(|&d| values(s, d)).collect::<Vec<_>>();
    let kept = vec![json!([3700.0]), json!([1700.0]), json!([1700.0])];
    assert_eq!(all(&mut s, &dims), kept);
    // Mirror turns a column by its reflection: its angle's direction is reflected, so its left and right swap, and the ends
    // of what runs across it; the dimensions stay on the faces that face each other.
    let mirrored = run(&mut s, "mirror", json!({"ids": [a, b, dims[0], dims[1], dims[2]], "axis": [[0, 0], [0, 1000]], "copy": true}));
    let copies: Vec<Id> = mirrored["ids"].as_array().map(|v| v.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    let copied: Vec<Id> =
        copies.into_iter().filter(|id| matches!(s.model.elements.get(*id), Some(crate::model::Element::Dimension(_)))).collect();
    assert_eq!(all(&mut s, &copied), kept, "{mirrored}");
    run(&mut s, "mirror", json!({"ids": [a, b], "axis": [[0, 0], [0, 1000]]}));
    assert_eq!(all(&mut s, &dims), kept);
}

/// Types for the footings below: a pad 1200 along its angle by 800 across it, and a strip 600 wide.
fn footing_types(s: &mut Session) {
    run(s, "type", json!({"category": "footing", "name": "Pad", "width": 1200, "depth": 800}));
    run(s, "type", json!({"category": "stripfooting", "name": "Strip", "width": 600, "depth": 300}));
}

/// A dimension between the lines `a` and `b` of elements, through `at`.
fn between(s: &mut Session, a: (Id, &str), b: (Id, &str), at: [f64; 2]) -> Id {
    id_of(&run(s, "dimension", json!({"refs": [{"id": a.0, "face": a.1}, {"id": b.0, "face": b.1}], "at": at})))
}

#[test]
fn a_dimension_measures_an_isolated_footings_faces_and_follows_it() {
    let mut s = Session::new();
    footing_types(&mut s);
    let pad = id_of(&run(&mut s, "footing", json!({"at": [0, 0], "type": "Pad"})));
    let other = id_of(&run(&mut s, "footing", json!({"at": [5000, 0], "type": "Pad"})));
    let deep = between(&mut s, (pad, "left"), (pad, "right"), [-1000.0, 0.0]);
    let wide = between(&mut s, (pad, "start"), (pad, "end"), [0.0, -1000.0]);
    let apart = between(&mut s, (pad, "across"), (other, "across"), [2500.0, -1000.0]);
    let all = |s: &mut Session| [deep, wide, apart].map(|d| values(s, d));
    assert_eq!(all(&mut s), [json!([800.0]), json!([1200.0]), json!([5000.0])]);
    // Its type made bigger, and a footing moved.
    run(&mut s, "type", json!({"category": "footing", "name": "Pad", "width": 1500, "depth": 1000}));
    run(&mut s, "move", json!({"ids": [other], "by": [250, 0]}));
    assert_eq!(all(&mut s), [json!([1000.0]), json!([1500.0]), json!([5250.0])]);
    // A point on a face finds it, and a corner as an endpoint.
    let near = run(&mut s, "dimension", json!({"refs": [[760, 100], [4490, 100]], "at": [2500, -1500]}));
    assert_eq!(near["values"], json!([3750.0]));
    let ends = json!({"refs": [{"endpoint": [-745, 495]}, {"endpoint": [745, 505]}], "at": [0, 1500]});
    assert_eq!(run(&mut s, "dimension", ends)["values"], json!([1500.0]));
    // A round one has its centre lines and its edge.
    run(&mut s, "type", json!({"category": "footing", "name": "Round", "width": 900, "round": true}));
    let round = id_of(&run(&mut s, "footing", json!({"at": [0, 5000], "type": "Round"})));
    let e = err(&mut s, "dimension", json!({"refs": [{"id": round, "face": "left"}, {"id": round, "face": "right"}], "at": [-1000, 5000]}));
    assert!(e.contains("round footing"), "{e}");
}

#[test]
fn a_dimension_measures_a_strip_footings_faces_and_follows_it() {
    let mut s = Session::new();
    footing_types(&mut s);
    // An L: east, then north.
    let ids = run(&mut s, "strip_footing", json!({"points": [[0, 0], [6000, 0], [6000, 4000]], "type": "Strip"}))["ids"].clone();
    let (south, east) = (ids[0].as_u64().unwrap(), ids[1].as_u64().unwrap());
    let wide = between(&mut s, (south, "left"), (south, "right"), [-1000.0, 0.0]);
    let long = between(&mut s, (south, "start"), (east, "right"), [3000.0, -1000.0]);
    assert_eq!([wide, long].map(|d| values(&mut s, d)), [json!([600.0]), json!([6300.0])]);
    // Its outer face runs to the corner the plan draws, where the two are mitred.
    let corner = crate::model::Reference {
        point: Some(crate::model::End::End),
        ..crate::model::Reference::line(s.model.guid(south), crate::model::Face::Right)
    };
    let at = s.model.reference_point(&corner).unwrap();
    assert!(at.dist(crate::geom::P2(6300.0, -300.0)) < 1e-6, "{at:?}");
    run(&mut s, "type", json!({"category": "stripfooting", "name": "Strip", "width": 750}));
    assert_eq!([wide, long].map(|d| values(&mut s, d)), [json!([750.0]), json!([6375.0])]);
    // Points on its faces find them.
    let near = run(&mut s, "dimension", json!({"refs": [[3000, 380], [3000, -370]], "at": [-1500, 0]}));
    assert_eq!(near["values"], json!([750.0]));
    // Mirrored, it keeps them on the faces they were on.
    run(&mut s, "mirror", json!({"ids": [south, east], "axis": [[0, 0], [1000, 0]]}));
    assert_eq!([wide, long].map(|d| values(&mut s, d)), [json!([750.0]), json!([6375.0])]);
    let Some(crate::model::Element::Dimension(d)) = s.model.elements.get(wide) else { panic!("no dimension") };
    let faces: Vec<_> = d.refs.iter().map(|r| r.face).collect();
    assert_eq!(faces, [crate::model::Face::Right, crate::model::Face::Left]);
    let e = err(&mut s, "dimension", json!({"refs": [{"id": south, "face": "across"}, {"id": south}], "at": [0, 0]}));
    assert!(e.contains("strip"), "{e}");
}

#[test]
fn a_point_on_a_wall_over_its_footing_is_still_on_the_wall() {
    let mut s = Session::new();
    footing_types(&mut s);
    // The footing is there first: its centre line lies with the wall's.
    let strip = made(&run(&mut s, "strip_footing", json!({"points": [[0, 0], [6000, 0]], "type": "Strip"})));
    let wall = made(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]})));
    let far = made(&run(&mut s, "wall", json!({"points": [[0, 4000], [6000, 4000]]})));
    let d = run(&mut s, "dimension", json!({"refs": [[3000, 0], [3000, 4000]], "at": [-1000, 2000]}));
    let of = |s: &Session, d: &Value| {
        let refs = crate::commands::element_json(&s.model, id_of(d))["refs"].clone();
        [0, 1].map(|i| refs[i]["id"].clone())
    };
    let [wall, far, strip] = [wall, far, strip].map(|id| json!(s.model.guid(id)));
    assert_eq!(of(&s, &d), [wall, far.clone()]);
    // Its own edge, which the wall's faces don't reach, is the footing's.
    let d = run(&mut s, "dimension", json!({"refs": [[3000, 305], [3000, 4000]], "at": [-1500, 2000]}));
    assert_eq!((d["values"].clone(), of(&s, &d)), (json!([3700.0]), [strip, far]));
    // Under the plan's view depth it isn't there to find.
    run(&mut s, "strip_footing", json!({"points": [[0, 9000], [6000, 9000]], "type": "Strip", "offset": -1500}));
    let e = err(&mut s, "dimension", json!({"refs": [[3000, 9300], [3000, 8700]], "at": [-1000, 9000]}));
    assert!(e.contains("no wall face"), "{e}");
}

#[test]
fn a_project_with_a_dimension_of_a_footing_opens_as_it_was() {
    let mut s = Session::new();
    footing_types(&mut s);
    let strip = made(&run(&mut s, "strip_footing", json!({"points": [[0, 0], [6000, 0]], "type": "Strip"})));
    let d = between(&mut s, (strip, "left"), (strip, "right"), [-1000.0, 0.0]);
    // A build that reads up to 75 refuses the file as one from a newer BIMCraft.
    let file: Value = serde_json::from_str(&s.model.to_json().unwrap_or_default()).unwrap_or_default();
    assert!(file["format"].as_u64().is_some_and(|f| f >= 76), "{}", file["format"]);
    let (m, left_out) = Model::read(&file.to_string()).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(crate::commands::element_json(&m, d)["values"], json!([600.0]));
}

#[test]
fn a_project_with_a_dimension_across_a_column_is_saved_in_format_18_and_opens_as_it_was() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "structural_column", json!({"at": [3000, 3000]})));
    let b = id_of(&run(&mut s, "structural_column", json!({"at": [7000, 5000]})));
    let d =
        id_of(&run(&mut s, "dimension", json!({"refs": [{"id": a, "face": "across"}, {"id": b, "face": "across"}], "at": [5000, 4000]})));
    // `across` is new in 18: a build that reads up to 17 refuses the file as one from a newer BIMCraft, not with "unknown variant".
    let file: Value = serde_json::from_str(&s.model.to_json().unwrap_or_default()).unwrap_or_default();
    assert!(file["format"].as_u64().is_some_and(|f| f >= 18), "{}", file["format"]);
    let (m, left_out) = Model::read(&file.to_string()).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(crate::commands::element_json(&m, d)["values"], json!([4000.0]));
}

/// Two stud walls 8000 mm apart on their location lines (their centres), each with its exterior outward: stone 100, air 25,
/// sheathing 12.7, studs 140 (the only structure layer, so the core) and board 12.7, 290.4 mm in all. The west wall runs
/// north and the east one south, so each one's left, its exterior, faces out.
fn stud_walls(s: &mut Session) -> (Id, Id) {
    run(
        s,
        "type",
        json!({"category": "wall", "name": "Stone on studs", "layers": [
            {"function": "finish", "thickness": 100},
            {"function": "thermal", "thickness": 25},
            {"function": "substrate", "thickness": 12.7},
            {"function": "structure", "thickness": 140},
            {"function": "finish", "thickness": 12.7}
        ]}),
    );
    let wall = |s: &mut Session, a: [f64; 2], b: [f64; 2]| {
        run(s, "wall", json!({"points": [a, b], "type": "Stone on studs"}))["ids"][0].as_u64().unwrap_or_default()
    };
    let west = wall(s, [0.0, 0.0], [0.0, 6000.0]);
    let east = wall(s, [8000.0, 6000.0], [8000.0, 0.0]);
    (west, east)
}

fn close(v: &Value, want: f64) -> bool {
    v[0].as_f64().is_some_and(|x| (x - want).abs() < 1e-6)
}

#[test]
fn a_dimension_measures_to_a_walls_core_faces_core_centre_and_layer_lines() {
    let mut s = Session::new();
    let (west, east) = stud_walls(&mut s);
    // The exterior faces of the studs: each 7.5 mm outside its wall's centre (145.2 - 100 - 25 - 12.7).
    let core = run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": west, "face": "core-left"}, {"id": east, "face": "core-left"}], "at": [4000, 3000]}),
    );
    assert!(close(&core["values"], 8015.0), "{}", core["values"]);
    // The interior faces of the core, and its centre lines, 62.5 mm inside each wall's centre.
    let inside = run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": west, "face": "core-right"}, {"id": east, "face": "core-right"}], "at": [4000, 2000]}),
    );
    assert!(close(&inside["values"], 8000.0 - 2.0 * 132.5), "{}", inside["values"]);
    let centre = run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": west, "face": "core-centre"}, {"id": east, "face": "core-center"}], "at": [4000, 1000]}),
    );
    assert!(close(&centre["values"], 8000.0 - 2.0 * 62.5), "{}", centre["values"]);
    // A layer's line by its GUID in the type: the studs' exterior face again, and the stone's back, its interior face.
    let layers = s.model.types.wall.get("Stone on studs").map(|t| t.layers.clone()).unwrap_or_default();
    let (stone, studs) = (layers[0].guid, layers[3].guid);
    let stud = run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": west, "face": {"layer": studs}}, {"id": east, "face": {"layer": studs}}], "at": [4000, 4000]}),
    );
    assert!(close(&stud["values"], 8015.0), "{}", stud["values"]);
    let back = run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": west, "face": {"layer-inside": stone}}, {"id": east, "face": {"layer-inside": stone}}], "at": [4000, 5000]}),
    );
    assert!(close(&back["values"], 8000.0 + 2.0 * 45.2), "{}", back["values"]);
    // A point picks the nearest line: on the studs' face, the core's face, which comes before the layer it shares a line with.
    let picked = run(&mut s, "dimension", json!({"refs": [[-7.5, 3000], [8007.5, 3000]], "at": [4000, 500]}));
    let refs = crate::commands::element_json(&s.model, id_of(&picked))["refs"].clone();
    assert_eq!(refs[0]["face"], json!("core-left"), "{refs}");
    // The east wall moves: they follow.
    run(&mut s, "move", json!({"ids": [east], "by": [1000, 0]}));
    assert!(close(&values(&mut s, id_of(&core)), 9015.0));
    assert!(close(&values(&mut s, id_of(&stud)), 9015.0));
    // A chain of three: the studs' face of each wall and the grid between them.
    let grid = id_of(&run(&mut s, "grid", json!({"start": [4000, -1000], "end": [4000, 7000]})));
    let chain = run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": west, "face": {"layer": studs}}, {"id": grid}, {"id": east, "face": {"layer": studs}}], "at": [4000, 5500]}),
    );
    // Another type for the east wall, which has no such layer: as Revit, the change goes through and the dimensions to that
    // layer lose it, the reply warning; one left with a single reference is deleted. The core's faces stay, its core's.
    run(&mut s, "type", json!({"category": "wall", "name": "Block", "layers": [{"function": "structure", "thickness": 200}]}));
    let r = run(&mut s, "modify", json!({"id": east, "type": "Block"}));
    let warning = r["warning"].as_str().unwrap_or_default().to_string();
    assert!(warning.contains(&id_of(&stud).to_string()) && warning.contains("deleted"), "{warning}");
    assert!(warning.contains(&id_of(&chain).to_string()) && warning.contains("lost"), "{warning}");
    assert!(s.model.elements.get(id_of(&stud)).is_none(), "the studs' dimension went");
    assert!(close(&values(&mut s, id_of(&chain)), 4007.5), "the chain keeps the west studs and the grid");
    assert!(close(&values(&mut s, id_of(&core)), 9107.5), "{}", values(&mut s, id_of(&core)));
    // Undo brings both back as they were: one step.
    run(&mut s, "undo", json!({}));
    assert!(s.model.elements.get(id_of(&stud)).is_some());
    // A layer the type doesn't have is refused, saying what to do.
    let e =
        err(&mut s, "dimension", json!({"refs": [{"id": west, "face": {"layer": crate::ids::Guid::new()}}, {"id": east}], "at": [0, 0]}));
    assert!(e.contains("no layer") && e.contains("another"), "{e}");
}

#[test]
fn a_flipped_wall_keeps_its_dimensions_on_the_same_side_of_its_core_and_layers() {
    let mut s = Session::new();
    let (west, east) = stud_walls(&mut s);
    let studs = s.model.types.wall.get("Stone on studs").map(|t| t.layers[3].guid).unwrap_or_default();
    let core = run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": west, "face": "core-left"}, {"id": east, "face": "core-left"}], "at": [4000, 3000]}),
    );
    let stud = run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": west, "face": {"layer": studs}}, {"id": east, "face": {"layer": studs}}], "at": [4000, 4000]}),
    );
    run(&mut s, "flip", json!({"ids": [west]}));
    let refs = |s: &Session, id: Id| crate::commands::element_json(&s.model, id)["refs"][0]["face"].clone();
    assert_eq!(refs(&s, id_of(&core)), json!("core-right"));
    assert_eq!(refs(&s, id_of(&stud)), json!({"layer-inside": studs}));
}

#[test]
fn a_walls_core_and_layer_lines_are_offered_once_each_after_its_faces() {
    let mut s = Session::new();
    let (west, _) = stud_walls(&mut s);
    let faces: Vec<crate::model::Face> = s.model.reference_lines(west).into_iter().map(|(r, _)| r.face).collect();
    use crate::model::Face as F;
    let layers = s.model.types.wall.get("Stone on studs").map(|t| t.layers.clone()).unwrap_or_default();
    // The core's faces and centre, then each layer's exterior face that isn't already one of those (the studs' is the core's,
    // the stone's the wall's own exterior face).
    assert_eq!(
        faces,
        vec![
            F::Centre,
            F::Left,
            F::Right,
            F::Start,
            F::End,
            F::CoreLeft,
            F::CoreRight,
            F::CoreCentre,
            F::Layer(layers[1].guid),
            F::Layer(layers[2].guid)
        ]
    );
    // A wall of one layer has no lines across it but its own.
    let plain = run(&mut s, "wall", json!({"points": [[0, 10000], [5000, 10000]]}))["ids"][0].as_u64().unwrap_or_default();
    assert_eq!(s.model.reference_lines(plain).len(), 5);
}

#[test]
fn a_dimension_to_a_layer_stays_on_it_when_the_types_layers_are_given_again_with_one_more_or_less() {
    let mut s = Session::new();
    let (west, east) = stud_walls(&mut s);
    let layers = |s: &Session| s.model.types.wall.get("Stone on studs").map(|t| t.layers.clone()).unwrap_or_default();
    let sheathing = layers(&s)[2].guid;
    let d = id_of(&run(
        &mut s,
        "dimension",
        json!({"refs": [{"id": west, "face": {"layer": sheathing}}, {"id": east, "face": {"layer": sheathing}}], "at": [4000, 4000]}),
    ));
    assert!(close(&values(&mut s, d), 8040.4), "{}", values(&mut s, d));
    let given = |extra: bool, sheathing: bool| {
        let mut l = vec![json!({"function": "finish", "thickness": 100}), json!({"function": "thermal", "thickness": 25})];
        if sheathing {
            l.push(json!({"function": "substrate", "thickness": 12.7}));
        }
        l.push(json!({"function": "structure", "thickness": 140}));
        l.push(json!({"function": "finish", "thickness": 12.7}));
        if extra {
            l.insert(0, json!({"function": "finish", "thickness": 20}));
        }
        json!({"category": "wall", "name": "Stone on studs", "layers": l})
    };
    // A finish added outside, the layers given without GUIDs (as a script would): each layer that was keeps its GUID, the
    // new one has its own, and the dimension still measures to the sheathing, 10 mm nearer each wall's centre.
    let r = run(&mut s, "type", given(true, true));
    assert!(r.get("warning").is_none(), "{r}");
    let now = layers(&s);
    assert_eq!(now.iter().position(|l| l.guid == sheathing), Some(3));
    assert!(!now[0].guid.is_nil() && now[0].guid != sheathing);
    assert!(close(&values(&mut s, d), 8020.4), "{}", values(&mut s, d));
    // The sheathing taken out: its dimension goes, with a warning, not onto another layer.
    let r = run(&mut s, "type", given(true, false));
    assert!(r["warning"].as_str().is_some_and(|w| w.contains(&d.to_string()) && w.contains("deleted")), "{r}");
    assert!(s.model.elements.get(d).is_none());
    run(&mut s, "undo", json!({}));
    // Given with their GUIDs, the layers may move: the sheathing's dimension goes with it.
    let mut rows: Vec<Value> =
        layers(&s).iter().map(|l| json!({"guid": l.guid, "function": l.function, "thickness": l.thickness})).collect();
    rows.swap(2, 3);
    let r = run(&mut s, "type", json!({"category": "wall", "name": "Stone on studs", "layers": rows}));
    assert!(r.get("warning").is_none(), "{r}");
    assert_eq!(layers(&s).iter().position(|l| l.guid == sheathing), Some(2));
    assert!(close(&values(&mut s, d), 8070.4), "{}", values(&mut s, d));
}

/// A midpoint is half way along what it is on, a curved wall's and an arc's on the curve; it follows, and a flipped wall's
/// stays its middle.
#[test]
fn a_dimension_measures_to_a_midpoint_which_follows_and_lies_on_a_curve() {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].as_u64().unwrap_or_default();
    let refs = json!([{"id": w, "point": "start"}, {"id": w, "point": "midpoint"}]);
    let d = id_of(&run(&mut s, "dimension", json!({"kind": "linear", "orient": "horizontal", "refs": refs, "at": [1000, -800]})));
    assert_eq!(values(&mut s, d), json!([2000.0]));
    run(&mut s, "move", json!({"ids": [w], "by": [1000, 0], "end": "end"}));
    assert_eq!(values(&mut s, d), json!([2500.0]));
    let same = json!([{"id": w, "point": "midpoint"}, {"id": w, "point": "midpoint"}]);
    assert!(err(&mut s, "dimension", json!({"refs": same, "at": [0, 500]})).contains("midpoint"));
    // Half a circle of radius 2000 from (0, 5000) to (4000, 5000): its middle is 2000 off the chord.
    let half = run(&mut s, "wall", json!({"points": [[0, 5000], [4000, 5000]], "arc": 180}))["ids"][0].as_u64().unwrap_or_default();
    let line = id_of(&run(&mut s, "detail_line", json!({"start": [0, 12000], "end": [4000, 12000], "arc": 180})));
    for id in [half, line] {
        let refs = json!([{"id": id, "point": "start"}, {"id": id, "point": "midpoint"}]);
        let d = id_of(&run(&mut s, "dimension", json!({"kind": "linear", "orient": "vertical", "refs": refs, "at": [-900, 5000]})));
        assert!((values(&mut s, d)[0].as_f64().unwrap_or_default() - 2000.0).abs() < 1.0, "{}", values(&mut s, d));
    }
}

#[test]
fn a_dragged_number_snaps_to_its_row_its_middle_its_own_place_and_other_moved_numbers() {
    let mut s = Session::new();
    let lines: Vec<Id> =
        [0, 350, 8000].iter().map(|x| id_of(&run(&mut s, "detail_line", json!({"start": [x, 0], "end": [x, 1000]})))).collect();
    let refs: Vec<_> = lines.iter().map(|id| json!({"id": id})).collect();
    let a = id_of(&run(&mut s, "dimension", json!({"refs": refs, "at": [4000, -1000]})));
    let b = id_of(&run(&mut s, "dimension", json!({"refs": refs, "at": [4000, -3000]})));
    // One further off than a number lends its row to, and one that reads the other way.
    run(&mut s, "dimension_text", json!({"id": b, "segment": 1, "offset": [2000, 600]}));
    let key = s.model.levels()[0].0;
    let snaps = |s: &Session, segment| crate::render::TextSnaps::of(&s.model, a, segment, key, false).unwrap();
    let near = |p: P2, x: f64, y: f64| assert!(p.dist(P2(x, y)) < 1e-6, "{p:?} for {x}, {y}");
    let wide = snaps(&s, 1);
    // Nothing near: where it is let go.
    let free = wide.at(P2(900.0, 500.0), 80.0);
    near(free.offset, 900.0, 500.0);
    assert!(!free.normal && free.guides == [None, None]);
    // Its own row, then its segment's middle, then both: its own place.
    let row = wide.at(P2(900.0, 50.0), 80.0);
    near(row.offset, 900.0, 0.0);
    assert!(row.guides[0].is_none() && row.guides[1].is_some() && !row.normal);
    let middle = wide.at(P2(-50.0, 500.0), 80.0);
    near(middle.offset, 0.0, 500.0);
    assert!(middle.guides[0].is_some() && middle.guides[1].is_none());
    let own = wide.at(P2(30.0, -40.0), 80.0);
    near(own.offset, 0.0, 0.0);
    assert!(own.normal);
    // The number moved on the string below lends its row (1400 under this one's) and its column.
    let other = wide.at(P2(1200.0, -1370.0), 80.0);
    near(other.offset, 1200.0, -1400.0);
    assert!(other.guides[1].is_some_and(|(from, _)| from.1 < -2000.0));
    near(wide.at(P2(1950.0, -700.0), 80.0).offset, 2000.0, -700.0);
    // A number too narrow for its segment has its own place past the witness line, off its segment's middle.
    let place = crate::render::dimension_text_places(
        &s.model,
        match s.model.elements.get(a) {
            Some(Element::Dimension(d)) => d,
            _ => panic!("no dimension"),
        },
    )[0];
    let aside = place.at - place.base;
    assert!(aside.length() > 200.0);
    let narrow = snaps(&s, 0).at(aside + P2(40.0, 40.0), 80.0);
    assert!(narrow.normal);
    near(narrow.offset, aside.0, aside.1);
}

#[test]
fn a_witness_line_keeps_a_gap_of_its_own_through_edits_copies_and_a_file() {
    let mut s = Session::new();
    let a = made(&run(&mut s, "wall", json!({"points": [[0, 0], [0, 3000]]})));
    let b = made(&run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 3000]]})));
    let c = made(&run(&mut s, "wall", json!({"points": [[9000, 0], [9000, 3000]]})));
    let refs = json!([{"id": a}, {"id": b}, {"id": c}]);
    let id = made(&run(&mut s, "dimension", json!({"refs": refs, "at": [2000, -2000]})));
    let dim = |s: &Session, id: Id| match s.model.elements.get(id) {
        Some(Element::Dimension(d)) => d.clone(),
        e => panic!("{e:?}"),
    };
    let start = |s: &Session, id: Id, i: usize| {
        let d = dim(s, id);
        crate::render::witness_lines(&s.model, &d).into_iter().find(|w| w.of == d.refs[i]).and_then(|w| w.end).unwrap().1
    };
    let natural = start(&s, id, 1);
    run(&mut s, "dimension", json!({"id": id, "gaps": [{"ref": 1, "gap": 800}]}));
    assert!((start(&s, id, 1) + 800.0).abs() < 1e-6, "{}", start(&s, id, 1));
    assert_eq!(start(&s, id, 0), natural, "the others start where their type says");
    // It stays when another reference goes, and goes with its own.
    run(&mut s, "dimension", json!({"id": id, "refs": [{"id": b}, {"id": c}]}));
    assert_eq!(dim(&s, id).gaps.len(), 1);
    assert!((start(&s, id, 0) + 800.0).abs() < 1e-6);
    // A copy with its walls keeps it, on the copies.
    let copy = run(&mut s, "copy", json!({"ids": [b, c, id], "by": [0, 9000]}));
    let made_ids: Vec<Id> = serde_json::from_value(copy["ids"].clone()).unwrap();
    let copied = made_ids.into_iter().find(|i| matches!(s.model.elements.get(*i), Some(Element::Dimension(_)))).unwrap();
    assert!((start(&s, copied, 0) - 8200.0).abs() < 1e-6, "{}", start(&s, copied, 0));
    // In a file and back.
    let text = serde_json::to_string(&*s.model).unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.elements.get(id), s.model.elements.get(id));
    // Null goes back to the type's; what is no gap is refused.
    for (gap, says) in [(json!(-1), "gap"), (json!(1e12), "gap"), (json!("far"), "gap")] {
        assert!(err(&mut s, "dimension", json!({"id": id, "gaps": [{"ref": 0, "gap": gap}]})).contains(says));
    }
    assert!(err(&mut s, "dimension", json!({"id": id, "gaps": [{"ref": 2, "gap": 5}]})).contains("0 to 1"));
    run(&mut s, "dimension", json!({"id": id, "gaps": [{"ref": 0, "gap": null}]}));
    assert!(dim(&s, id).gaps.is_empty());
    // Deleting the wall it measures takes the reference and the gap.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    run(&mut s, "dimension", json!({"id": id, "gaps": [{"ref": 0, "gap": 500}, {"ref": 1, "gap": 600}]}));
    run(&mut s, "delete", json!({"ids": [b]}));
}

#[test]
fn a_walls_lines_are_gone_through_in_the_order_they_stand_as_a_temporary_dimensions_are() {
    use crate::model::{Face, Reference};
    for (points, far) in [(json!([[0, 0], [0, 4000]]), 3000), (json!([[0, 4000], [0, 0]]), 3000), (json!([[0, 0], [0, 4000]]), -3000)] {
        let mut s = Session::new();
        let wall = made(&run(&mut s, "wall", json!({"points": points, "type": "Exterior - 300mm"})));
        let line = made(&run(&mut s, "detail_line", json!({"start": [far, 0], "end": [far, 4000]})));
        let id = made(&run(&mut s, "dimension", json!({"refs": [{"id": wall, "face": "core-centre"}, {"id": line}], "at": [500, -2000]})));
        let Some(Element::Dimension(d)) = s.model.elements.get(id) else { panic!("no dimension") };
        let mut d = d.clone();
        let at = d.refs.iter().position(|r| r.id == s.model.guid(wall)).unwrap();
        let (mut faces, mut offs) = (Vec::new(), Vec::new());
        for _ in 0..12 {
            let r: Reference = s.model.next_reference(&d, at).unwrap();
            d.refs[at] = r;
            if faces.contains(&r.face) {
                assert_eq!(Some(&r.face), faces.first(), "round again, to the first");
                break;
            }
            faces.push(r.face);
            offs.push((s.model.reference_line(&r).unwrap().0.0 - f64::from(far)).abs());
        }
        // Farther from the rest of the dimension each time, but where it comes round from the far face to the near one.
        assert_eq!(offs.windows(2).filter(|x| x[1] < x[0]).count(), 1, "{offs:?}");
        for face in [Face::Left, Face::Right, Face::CoreRight] {
            assert!(faces.contains(&face), "{faces:?}");
        }
        assert!(faces.iter().any(|f| matches!(f, Face::Layer(_))), "its layers too: {faces:?}");
    }
}

#[test]
fn the_lines_of_a_walls_thickness_dimension_come_in_one_order_wherever_the_wall_stands() {
    use crate::model::Face;
    let order = |x: i32| {
        let mut s = Session::new();
        let wall = made(&run(&mut s, "wall", json!({"points": [[x, 0], [x, 4000]], "type": "Exterior - 300mm"})));
        let refs = json!([{"id": wall, "face": "left"}, {"id": wall, "face": "right"}]);
        let id = made(&run(&mut s, "dimension", json!({"refs": refs, "at": [x, -2000]})));
        let Some(Element::Dimension(d)) = s.model.elements.get(id) else { panic!("no dimension") };
        let mut d = d.clone();
        let at = d.refs.iter().position(|r| r.face == Face::Right).unwrap();
        let mut offs = Vec::new();
        for _ in 0..5 {
            d.refs[at] = s.model.next_reference(&d, at).unwrap();
            offs.push((s.model.reference_line(&d.refs[at]).unwrap().0.0 - f64::from(x)).round());
        }
        offs
    };
    assert_eq!(order(-9000), order(9000));
}

#[test]
fn the_next_line_of_a_window_is_its_left_jamb_then_its_right_and_a_wall_passes_what_is_measured() {
    use crate::model::{Face, Reference};
    let mut s = Session::new();
    // Drawn from east to west: the window's start is on the right.
    let wall = made(&run(&mut s, "wall", json!({"points": [[8000, 0], [0, 0]]})));
    let window = made(&run(&mut s, "window", json!({"host": wall, "at": [4000, 0]})));
    let end = made(&run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000]]})));
    let id = made(&run(&mut s, "dimension", json!({"refs": [{"id": end}, {"id": window}], "at": [2000, -2000]})));
    let mut next = |at: usize| {
        let Some(Element::Dimension(d)) = s.model.elements.get(id) else { panic!("no dimension") };
        let r = s.model.next_reference(d, at);
        let mut refs = d.refs.clone();
        if let Some(r) = r {
            refs[at] = r;
            run(&mut s, "dimension", json!({"id": id, "refs": refs}));
        }
        (r.map(|r: Reference| r.face), values(&mut s, id)[0].as_f64().unwrap())
    };
    let (left, right, centre) = (next(1), next(1), next(1));
    assert_eq!([left.0, right.0, centre.0], [Some(Face::End), Some(Face::Start), Some(Face::Centre)]);
    assert!(left.1 < centre.1 && centre.1 < right.1, "{left:?} {centre:?} {right:?}");
    // A wall of one layer: its two faces, no core apart from them.
    assert_eq!([next(0).0, next(0).0, next(0).0], [Some(Face::Left), Some(Face::Right), Some(Face::Centre)]);
    // Its thickness dimensioned, each side has only the centre line left, and then passes the other side.
    let refs = json!([{"id": end, "face": "left"}, {"id": end, "face": "right"}]);
    let id = made(&run(&mut s, "dimension", json!({"refs": refs, "at": [2000, 2000]})));
    let Some(Element::Dimension(d)) = s.model.elements.get(id) else { panic!("no dimension") };
    assert_eq!(s.model.next_reference(d, 0).map(|r| r.face), Some(Face::Centre));
}
