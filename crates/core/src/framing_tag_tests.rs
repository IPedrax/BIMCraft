//! Framing tags and callouts (`tag` with `member` or `span`) driven through commands: a framing plan's callout across a field
//! of joists or rafters, as Revit's beam system span tag reads its beam type and spacing, and a tag on one member, as Revit's
//! structural framing tag. Each through its output: `elements`' text and the plan's pixels.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::framing_floor_tests::{FE, FN, FW, YL, cabin};
use crate::geom::P2;
use crate::render;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn first(v: &Value) -> u64 {
    v["ids"][0].as_u64().or(v["id"].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

/// Element `id` as `elements` and `select` give it.
fn element(s: &mut Session, id: u64) -> Value {
    crate::element_json(&s.model, id)
}

fn text(s: &mut Session, id: u64) -> String {
    element(s, id)["text"].as_str().unwrap_or_default().to_string()
}

/// The keys of host `id`'s members of `role`, in the order `framing` gives them.
fn keys(s: &mut Session, id: u64, role: &str) -> Vec<String> {
    let r = run(s, "framing", json!({"id": id}));
    r["members"]
        .as_array()
        .map(|ms| ms.iter().filter(|m| m["role"] == role).filter_map(|m| m["key"].as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn p2(v: &Value) -> P2 {
    P2(v[0].as_f64().unwrap_or(f64::NAN), v[1].as_f64().unwrap_or(f64::NAN))
}

#[test]
fn a_callout_across_a_framed_floor_reads_its_framing_type_and_follows_it() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let tag = first(&run(&mut s, "tag", json!({"id": floor, "span": true})));
    // Metric: the section as sawn and the spacing, in the project's units.
    assert_eq!(text(&mut s, tag), "38x184 JOISTS @ 407 O.C.");
    // The type's size, as a Revit beam type's name, and its spacing changed: the callout follows, never stored.
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin Floor", "size": "2x8", "spacing": 304.8}));
    assert_eq!(text(&mut s, tag), "2x8 JOISTS @ 305 O.C.");
    // Imperial: the spacing in inches, as framing plans write it.
    run(&mut s, "units", json!({"length": "ft-in"}));
    assert_eq!(text(&mut s, tag), "2x8 JOISTS @ 12\" O.C.");
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin Floor", "size": null, "spacing": 406.4}));
    // With no size given, a stock section by its nominal size and any other as it is.
    assert_eq!(text(&mut s, tag), "2x8 JOISTS @ 16\" O.C.");
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin Floor", "thickness": 44.45}));
    assert_eq!(text(&mut s, tag), "1 3/4\" x 7 1/4\" JOISTS @ 16\" O.C.");
}

#[test]
fn a_callout_lies_square_to_the_joists_across_the_field_and_turns_with_them() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let tag = first(&run(&mut s, "tag", json!({"id": floor, "span": true})));
    let e = element(&mut s, tag);
    let (a, b) = (p2(&e["span"][0]), p2(&e["span"][1]));
    // The joists run north, so the callout runs east and west, from the first joist to the last.
    assert!((a.1 - b.1).abs() < 1e-6, "level: {a:?} {b:?}");
    // In the middle of a bay, between the middle beam and the north one, rather than over a beam.
    assert!(a.1 > YL + 1000.0 && a.1 < FN - 1000.0, "across the middle of a bay: {a:?}");
    assert!(a.0.min(b.0) > FW && a.0.min(b.0) < FW + 100.0, "from the first joist: {a:?} {b:?}");
    assert!(a.0.max(b.0) < FE && a.0.max(b.0) > FE - 100.0, "to the last: {a:?} {b:?}");
    // The joists turned east: a callout placed now runs north and south.
    run(&mut s, "frame", json!({"id": floor, "type": "Cabin Floor", "angle": 0}));
    let turned = first(&run(&mut s, "tag", json!({"id": floor, "span": true})));
    let e = element(&mut s, turned);
    let (a, b) = (p2(&e["span"][0]), p2(&e["span"][1]));
    assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() > 5000.0, "upright: {a:?} {b:?}");
}

#[test]
fn a_callout_placed_on_a_line_counts_what_it_crosses_and_is_drawn_with_its_text() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let y = 1500.0;
    let tag = first(&run(&mut s, "tag", json!({"id": floor, "span": [[1000, y], [4000, y]]})));
    assert_eq!(element(&mut s, tag)["span"], json!([[1000.0, y], [4000.0, y]]));
    let view = render::View { angle: 0.0, scale: 0.08, cx: 3600.0, cy: 3000.0, width: 700, height: 600 };
    let ink = |s: &Session| {
        let d = render::draw(&s.model, 100000, view);
        let pm = tiny_skia::Pixmap::decode_png(&render::png(&d).unwrap()).unwrap();
        // The span line's row, between joists, where nothing else is drawn.
        let (u0, v) = view.px(P2(1100.0, y));
        let (u1, _) = view.px(P2(3900.0, y));
        (u0.round() as u32..u1.round() as u32)
            .filter(|u| (-2..=2).any(|dv| pm.pixel(*u, (v.round() as i32 + dv) as u32).is_some_and(|c| c.red() < 120)))
            .count()
    };
    let with = ink(&s);
    run(&mut s, "delete", json!({"ids": [tag]}));
    let without = ink(&s);
    assert!(with > without + 100, "a line along the callout: {with} against {without}");
}

#[test]
fn a_tag_on_one_joist_reads_its_section_stays_through_an_edit_that_keeps_its_key_and_goes_with_its_member() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    // A joist that a wider spacing (1200) leaves out, the easternmost of them: found on a second cabin framed so.
    let mut wide = Session::new();
    let wide_floor = cabin(&mut wide);
    run(&mut wide, "type", json!({"category": "framing", "name": "Cabin Floor", "spacing": 1200}));
    let kept = keys(&mut wide, wide_floor, "joist");
    let f = crate::framing::tags::framing(&s.model, floor).unwrap();
    let east = |m: &crate::framing::Member| crate::geom::centroid(&f.ring(m)).0;
    let joists = f.members.iter().filter(|m| m.role == crate::framing::Role::Joist && !kept.contains(&m.key));
    let lost = joists.max_by(|a, b| east(a).total_cmp(&east(b))).unwrap();
    let (last, middle) = (lost.key.clone(), crate::geom::centroid(&f.ring(lost)));
    let tag = first(&run(&mut s, "tag", json!({"id": floor, "member": last})));
    assert_eq!(text(&mut s, tag), "38x184");
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin Floor", "size": "2x8"}));
    assert_eq!(text(&mut s, tag), "2x8", "the type's size");
    // Its head follows the member: its middle, up and to the right.
    let at = p2(&element(&mut s, tag)["at"]);
    assert!((at.0 - middle.0 - 400.0).abs() < 1e-6 && (at.1 - middle.1 - 400.0).abs() < 1e-6, "{at:?} by {middle:?}");
    // Moved by hand, it keeps where it was put from its member.
    run(&mut s, "move", json!({"ids": [tag], "by": [-200, 0]}));
    assert!((p2(&element(&mut s, tag)["at"]).0 - (at.0 - 200.0)).abs() < 1e-6);
    // Spacing wider, fewer joists: the member it named is gone. The edit isn't refused, and the tag is drawn nowhere and
    // points at nothing until its member is back.
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin Floor", "spacing": 1200}));
    assert!(!keys(&mut s, floor, "joist").contains(&last), "the last station's joist is gone");
    let e = element(&mut s, tag);
    assert_eq!(e["at"], Value::Null, "{e}");
    assert_eq!(e["text"], "?", "{e}");
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin Floor", "spacing": 1220.0 / 3.0}));
    assert_eq!(text(&mut s, tag), "2x8", "back with its member");
}

#[test]
fn a_tag_names_a_member_the_host_has_and_a_callout_a_framed_host() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    assert!(s.execute("tag", &json!({"id": floor, "member": "joist/nowhere"})).is_err());
    assert!(s.execute("tag", &json!({"id": floor, "member": "x", "span": true})).is_err(), "a member or a callout, not both");
    assert!(s.execute("tag", &json!({"id": floor, "span": [[0, 0], [0, 0]]})).is_err(), "a line of no length");
    assert!(s.execute("tag", &json!({"id": floor, "span": [[0, 0], [1e12, 0]]})).is_err(), "out of range");
    assert!(s.execute("tag", &json!({"id": floor, "span": "east"})).is_err());
    let r = run(&mut s, "unframe", json!({"id": floor}));
    assert!(r.is_object());
    assert!(s.execute("tag", &json!({"id": floor, "span": true})).is_err(), "an unframed floor has no field to call out");
}

#[test]
fn a_framed_roofs_callout_reads_its_rafters_on_the_slope_given() {
    let mut s = Session::new();
    let (roof, _) = crate::framing_roof_tests::cabin(&mut s, json!({}));
    let tag = first(&run(&mut s, "tag", json!({"id": roof, "span": true})));
    assert_eq!(text(&mut s, tag), "38x235 RAFTERS @ 407 O.C.");
    let e = element(&mut s, tag);
    let (a, b) = (p2(&e["span"][0]), p2(&e["span"][1]));
    // The shed's rafters run north and south: the callout runs east and west.
    assert!((a.1 - b.1).abs() < 1e-6 && (a.0 - b.0).abs() > 5000.0, "{a:?} {b:?}");
    assert!(s.execute("tag", &json!({"id": roof, "span": true, "slope": 7})).is_err(), "the shed has one slope");
}

#[test]
fn a_callout_goes_with_its_floor_through_move_rotate_mirror_and_copy() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let tag = first(&run(&mut s, "tag", json!({"id": floor, "span": [[1000, 1500], [4000, 1500]]})));
    let span = |s: &mut Session, id: u64| {
        let e = element(s, id);
        (p2(&e["span"][0]), p2(&e["span"][1]))
    };
    // Moved, the floor takes its callout with it, as a tag goes with what it tags.
    run(&mut s, "move", json!({"ids": [floor], "by": [1000, 0]}));
    let (a, b) = span(&mut s, tag);
    assert!(a.dist(P2(2000.0, 1500.0)) < 1e-6 && b.dist(P2(5000.0, 1500.0)) < 1e-6, "{a:?} {b:?}");
    assert_eq!(text(&mut s, tag), "38x184 JOISTS @ 407 O.C.");
    // Turned a quarter, the joists run east and the callout north, still across them.
    run(&mut s, "rotate", json!({"ids": [floor], "about": [0, 0], "angle": 90}));
    let (a, b) = span(&mut s, tag);
    assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() > 2900.0, "upright: {a:?} {b:?}");
    assert_eq!(text(&mut s, tag), "38x184 JOISTS @ 407 O.C.", "it still crosses the joists");
    // Mirrored with it.
    run(&mut s, "mirror", json!({"ids": [floor], "axis": [[0, 0], [0, 1000]]}));
    let (a2, b2) = span(&mut s, tag);
    assert!((a2.0 + a.0).abs() < 1e-6 && (b2.0 + b.0).abs() < 1e-6, "mirrored: {a2:?} {b2:?}");
    // Copied with the floor, the copy names the copied floor and stands as far over.
    let r = run(&mut s, "copy", json!({"ids": [floor, tag], "by": [0, 20000]}));
    let made: Vec<u64> = r["ids"].as_array().map(|v| v.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    let copy = made.iter().copied().find(|id| element(&mut s, *id)["category"] == "tag").unwrap_or_else(|| panic!("{r}"));
    let (a3, _) = span(&mut s, copy);
    assert!(a3.dist(a2 + P2(0.0, 20000.0)) < 1e-6, "{a3:?}");
    assert_eq!(text(&mut s, copy), "38x184 JOISTS @ 407 O.C.");
}

#[test]
fn a_roofs_callout_goes_with_its_roof() {
    let mut s = Session::new();
    let (roof, _) = crate::framing_roof_tests::cabin(&mut s, json!({}));
    let tag = first(&run(&mut s, "tag", json!({"id": roof, "span": true})));
    let before = p2(&element(&mut s, tag)["span"][0]);
    run(&mut s, "move", json!({"ids": [roof], "by": [500, -300]}));
    let after = p2(&element(&mut s, tag)["span"][0]);
    assert!(after.dist(before + P2(500.0, -300.0)) < 1e-6, "{before:?} {after:?}");
    assert_eq!(text(&mut s, tag), "38x235 RAFTERS @ 407 O.C.");
}

#[test]
fn a_callout_that_crosses_no_member_reads_a_question_mark() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    // Along a joist's line north of the floor, crossing none.
    let tag = first(&run(&mut s, "tag", json!({"id": floor, "span": [[1000, 8000], [4000, 8000]]})));
    assert_eq!(text(&mut s, tag), "?");
}

#[test]
fn a_tag_on_a_joist_names_its_station_so_a_new_spacing_moves_it_to_that_stations_joist() {
    // Grid joists are keyed by their station from the start of the field (`joist/<n>`): a tag names the nth joist, and when
    // the spacing changes it stays on the nth joist, wherever that now stands, as a lasting key can only say.
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let f = crate::framing::tags::framing(&s.model, floor).unwrap();
    let joist = f.members.iter().find(|m| m.key.starts_with("joist/")).map(|m| m.key.clone()).unwrap();
    let tag = first(&run(&mut s, "tag", json!({"id": floor, "member": joist})));
    let before = p2(&element(&mut s, tag)["at"]);
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin Floor", "spacing": 609.6}));
    let after = p2(&element(&mut s, tag)["at"]);
    assert_eq!(text(&mut s, tag), "38x184", "still a joist");
    assert!(keys(&mut s, floor, "joist").contains(&joist));
    let f = crate::framing::tags::framing(&s.model, floor).unwrap();
    let now = crate::geom::centroid(&f.ring(crate::framing::tags::member(&f, &joist).unwrap()));
    assert!(after.dist(now + P2(400.0, 400.0)) < 1e-6, "on the station's joist now: {after:?} by {now:?} (was {before:?})");
}

/// A plan with a tag on each joist of a 20 m floor (51 of them): each tag reads the floor's framing, which the derived cache works out once.
/// `cargo test -p bimcraft-core --lib framing_tag_tests::timing -- --ignored --nocapture`
#[test]
#[ignore]
fn timing_a_plan_of_a_tag_on_every_joist_of_a_twenty_metre_floor() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "floor", "name": "2x8 Floor", "layers": [
            {"function": "substrate", "material": "Timber", "thickness": 18},
            {"function": "structure", "material": "Timber", "thickness": 184}]}),
    );
    run(&mut s, "type", json!({"category": "framing", "name": "Joists", "spacing": 406.4}));
    let floor = first(&run(&mut s, "floor", json!({"boundary": [[0, 0], [20000, 0], [20000, 6000], [0, 6000]], "type": "2x8 Floor"})));
    run(&mut s, "frame", json!({"id": floor, "type": "Joists", "angle": 90}));
    let joists: Vec<String> = keys(&mut s, floor, "joist").into_iter().collect();
    for k in &joists {
        run(&mut s, "tag", json!({"id": floor, "member": k}));
    }
    let view = render::View { angle: 0.0, scale: 0.04, cx: 10000.0, cy: 3000.0, width: 1000, height: 400 };
    // The same plan with no tags, for a baseline.
    let mut bare = (*s.model).clone();
    bare.elements.retain(|_, e| !matches!(e, crate::model::Element::Tag(_)));
    let t = std::time::Instant::now();
    let d = render::draw(&bare, 100000, view);
    let bare_drawn = t.elapsed();
    let t = std::time::Instant::now();
    let _ = render::png(&d);
    println!("no tags: drawn in {bare_drawn:?}, lettered in {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let d = render::draw(&s.model, 100000, view);
    let drawn = t.elapsed();
    let t = std::time::Instant::now();
    let _ = render::png(&d);
    println!("{} tags: drawn in {drawn:?}, lettered in {:?}", joists.len(), t.elapsed());
}

/// Upstream's floors kept `framing_angle` through a rotate or a mirror, so a turned floor's joists still ran the old way.
/// They turn with it now, as a Revit beam system's direction does.
#[test]
fn a_rotated_or_mirrored_floor_turns_its_joists_with_it() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    run(&mut s, "frame", json!({"id": floor, "type": "Cabin Floor", "angle": 30}));
    let angle = |s: &Session| match s.model.elements.get(floor) {
        Some(crate::model::Element::Floor(f)) => f.framing_angle.unwrap_or(f64::NAN),
        _ => f64::NAN,
    };
    // Lines, so an angle and its opposite are the same joists.
    let same = |a: f64, b: f64| ((a - b).rem_euclid(180.0)).min((b - a).rem_euclid(180.0)) < 1e-6;
    run(&mut s, "rotate", json!({"ids": [floor], "about": [0, 0], "angle": 45}));
    assert!(same(angle(&s), 75.0), "rotated: {}", angle(&s));
    // Mirrored about a north-south line, 75 degrees from east becomes 105.
    run(&mut s, "mirror", json!({"ids": [floor], "axis": [[0, 0], [0, 1000]]}));
    assert!(same(angle(&s), 105.0), "mirrored: {}", angle(&s));
    // And the joists the framing lays out run that way.
    let f = crate::framing::tags::framing(&s.model, floor).unwrap();
    let joist = f.members.iter().find(|m| m.key.starts_with("joist/")).unwrap();
    let ring = f.ring(joist);
    let longest =
        (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])).max_by(|a, b| a.0.dist(a.1).total_cmp(&b.0.dist(b.1))).unwrap();
    let run_deg = (longest.1.1 - longest.0.1).atan2(longest.1.0 - longest.0.0).to_degrees();
    assert!(same(run_deg, 105.0), "joists run at {run_deg}");
}

#[test]
fn a_callouts_line_ends_where_its_span_does_at_any_zoom_and_only_its_arrows_and_words_grow() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let (a, b) = (P2(1000.0, 1500.0), P2(4000.0, 1500.0));
    run(&mut s, "tag", json!({"id": floor, "span": [[a.0, a.1], [b.0, b.1]]}));
    // Zoomed in close (the annotation factor well above 1) and out to a whole 1:100 plan (well below).
    for scale in [0.5, 0.02] {
        let view = render::View { angle: 0.0, scale, cx: 2500.0, cy: 1500.0, width: 1600, height: 1000 };
        let d = render::draw(&s.model, 100000, view);
        assert!((d.k - 1.0).abs() > 0.2, "the annotation factor is not 1 at {scale}: {}", d.k);
        let (pa, pb) = (view.px(a), view.px(b));
        let near = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).hypot(p.1 - q.1) < 0.5;
        let line = d.prims.iter().any(|p| match p {
            render::Prim::Line { pts, .. } => pts.len() == 2 && near(pts[0], pa) && near(pts[1], pb),
            _ => false,
        });
        assert!(line, "at {scale} the callout's line runs from {pa:?} to {pb:?}");
        // Each arrowhead's tip stays at its end of the line.
        for tip in [pa, pb] {
            let headed = d.prims.iter().any(|p| match p {
                render::Prim::Fill { rings, .. } => rings.iter().any(|r| r.len() == 3 && near(r[0], tip)),
                _ => false,
            });
            assert!(headed, "at {scale} an arrowhead at {tip:?}");
        }
    }
}

#[test]
fn on_a_hipped_slope_the_callout_stops_at_the_last_rafter_that_reaches_it_not_the_jacks_by_the_corners() {
    let mut s = Session::new();
    let _ = crate::framing_roof_tests::cabin(&mut s, json!({}));
    let hip = first(&run(
        &mut s,
        "roof",
        json!({"boundary": [[40000, 0], [48000, 0], [48000, 5000], [40000, 5000]], "level": "Level 1", "offset": 2400, "slope": 30,
               "type": "2x10 Roof"}),
    ));
    run(&mut s, "frame", json!({"id": hip, "type": "Cabin Roof"}));
    // The long slopes have the most rafters: a trapezoid whose hips close in from the corners at 45 degrees in plan.
    let tag = first(&run(&mut s, "tag", json!({"id": hip, "span": true})));
    let e = element(&mut s, tag);
    let (a, b) = (p2(&e["span"][0]), p2(&e["span"][1]));
    assert!((a.1 - b.1).abs() < 1e-6, "level: {a:?} {b:?}");
    let y = if a.1 < 2500.0 { a.1 } else { 5000.0 - a.1 };
    // Within the hips at that height, give or take a rafter's spacing: not out over the corners.
    let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
    assert!(lo > 40000.0 + y - 410.0 && hi < 48000.0 - y + 410.0, "{a:?} {b:?} at {y}");
    // It reads the slope's rafters by the type's size, whatever a hip rafter's depth.
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin Roof", "size": "2x10"}));
    assert_eq!(text(&mut s, tag), "2x10 RAFTERS @ 407 O.C.");
}

/// Host `id`'s edits, as `framing` lists them.
fn edits(s: &mut Session, id: u64) -> Vec<Value> {
    run(s, "framing", json!({"id": id}))["edits"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_floors_joist_takes_a_mark_that_its_tag_reads_and_that_lasts_through_a_file_and_a_copy() {
    // Revit's structural framing tag can read a beam's Mark; a framing plan names a joist that differs (a doubled one under a
    // wall, a header) by it. Floors and roofs keep marks in the same member edits a wall keeps.
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let joist = keys(&mut s, floor, "joist").into_iter().next().unwrap_or_else(|| panic!("no joist"));
    let r = run(&mut s, "tag", json!({"id": floor, "member": joist, "label": "Mark"}));
    let tag = first(&r);
    assert_eq!(text(&mut s, tag), "?", "no mark yet");
    assert!(r["warnings"][0].as_str().is_some_and(|w| w.contains("no mark yet") && w.contains(&joist)), "the reply says so: {r}");
    run(&mut s, "framing_member", json!({"id": floor, "key": joist, "mark": "J1"}));
    assert_eq!(text(&mut s, tag), "J1");
    let e = edits(&mut s, floor);
    assert_eq!((e.len(), e[0]["key"].as_str(), e[0]["mark"].as_str()), (1, Some(joist.as_str()), Some("J1")));
    assert!(e[0]["guid"].as_str().is_some_and(|g| !g.is_empty()), "the edit is a part with a GUID: {e:?}");
    // A plain tag on the same joist still reads its section.
    let plain = first(&run(&mut s, "tag", json!({"id": floor, "member": joist})));
    assert_eq!(text(&mut s, plain), "38x184");
    // Saved and read back.
    let file = s.model.to_json().unwrap_or_else(|e| panic!("{e}"));
    let back = crate::model::Model::read(&file).unwrap_or_else(|e| panic!("{e}")).0;
    let kept = crate::framing::edit::of(&back, floor, &joist).and_then(|e| e.mark.clone());
    assert_eq!(kept.as_deref(), Some("J1"));
    // Copied, the copy's joist keeps its mark.
    let r = run(&mut s, "copy", json!({"ids": [floor], "by": [0, 20000]}));
    let copy = first(&r);
    assert_eq!(crate::framing::edit::of(&s.model, copy, &joist).and_then(|e| e.mark.clone()).as_deref(), Some("J1"));
    // Null takes it away and the edit with it; the tag asks again.
    run(&mut s, "framing_member", json!({"id": floor, "key": joist, "mark": null}));
    assert_eq!(text(&mut s, tag), "?");
    assert!(edits(&mut s, floor).is_empty());
}

#[test]
fn a_roofs_rafter_takes_a_mark_too() {
    let mut s = Session::new();
    let (roof, _) = crate::framing_roof_tests::cabin(&mut s, json!({}));
    let r = run(&mut s, "framing", json!({"id": roof}));
    let key = r["members"][0]["key"].as_str().map(str::to_string).unwrap_or_else(|| panic!("{r}"));
    run(&mut s, "framing_member", json!({"id": roof, "key": key, "mark": "R2"}));
    let r = run(&mut s, "tag", json!({"id": roof, "member": key, "label": "Mark"}));
    assert_eq!(text(&mut s, first(&r)), "R2");
    assert!(r["warnings"].as_array().is_some_and(Vec::is_empty), "marked: no warning {r}");
}

#[test]
fn a_floors_members_take_only_a_mark_and_a_mark_is_checked() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let joist = keys(&mut s, floor, "joist").into_iter().next().unwrap_or_else(|| panic!("no joist"));
    for p in [
        json!({"id": floor, "key": joist, "plies": 2}),
        json!({"id": floor, "key": joist, "section": [38, 235]}),
        json!({"id": floor, "key": joist, "exclude": true}),
        json!({"id": floor, "key": "joist/nowhere", "mark": "J1"}),
        json!({"id": floor, "key": joist, "mark": 7}),
        json!({"id": floor, "key": joist, "mark": "x".repeat(crate::model::MAX_TEXT + 1)}),
        json!({"id": floor, "key": joist}),
    ] {
        assert!(s.execute("framing_member", &p).is_err(), "refused: {p}");
    }
    assert!(edits(&mut s, floor).is_empty(), "nothing kept");
    // Only Mark is a member tag's label, and a callout takes none.
    assert!(s.execute("tag", &json!({"id": floor, "member": joist, "label": "Comments"})).is_err());
    assert!(s.execute("tag", &json!({"id": floor, "span": true, "label": "Mark"})).is_err());
    // A mark in a file, on a floor, can't carry a size: the check refuses it, as it refuses a hand-edited one.
    let mut m = (*s.model).clone();
    if let Some(crate::model::Element::Floor(f)) = m.elements.get_mut(floor) {
        f.framing_edits.push(crate::framing::edit::MemberEdit { key: joist.clone(), plies: Some(2), ..Default::default() });
    }
    assert!(m.check().is_err(), "a floor's member edit is a mark only");
}

#[test]
fn a_framing_tag_points_at_its_members_start_middle_or_end_and_follows_that_point() {
    // Revit's framing tag's Tag Location: the start, middle or end of the beam.
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let joist = keys(&mut s, floor, "joist").into_iter().next().unwrap_or_else(|| panic!("no joist"));
    let at = |s: &mut Session, id: u64| p2(&element(s, id)["at"]);
    let mut tags = Vec::new();
    for a in ["start", "middle", "end"] {
        tags.push(first(&run(&mut s, "tag", json!({"id": floor, "member": joist, "attach": a, "offset": [0, 0]}))));
    }
    let f = crate::framing::tags::framing(&s.model, floor).unwrap();
    let [a, b] = crate::framing::tags::member_axis(&f, crate::framing::tags::member(&f, &joist).unwrap());
    let (start, middle, end) = (at(&mut s, tags[0]), at(&mut s, tags[1]), at(&mut s, tags[2]));
    assert!(start.dist(a) < 1e-6 && end.dist(b) < 1e-6, "{start:?} {end:?} on {a:?} {b:?}");
    assert!(middle.dist((a + b) * 0.5) < 1e-6, "{middle:?}");
    assert!(a.dist(b) > 1000.0, "a joist's length apart");
    assert_eq!(element(&mut s, tags[0])["attach"], "start");
    // Moved with everything under it, the end's tag stays at the end.
    let all: Vec<u64> = s
        .model
        .elements
        .iter()
        .filter(|(_, e)| !matches!(e, crate::model::Element::Tag(_)) && e.category() != "level")
        .map(|(id, _)| *id)
        .collect();
    run(&mut s, "move", json!({"ids": all, "by": [0, 500]}));
    assert!(at(&mut s, tags[2]).dist(b + P2(0.0, 500.0)) < 1e-6);
    // Placing words are a member's tag's: refused elsewhere.
    for p in [
        json!({"id": floor, "member": joist, "attach": "top"}),
        json!({"id": floor, "span": true, "attach": "start"}),
        json!({"id": floor, "span": true, "orientation": "model"}),
        json!({"id": floor, "attach": "end"}),
        json!({"id": floor, "member": joist, "orientation": "along"}),
    ] {
        assert!(s.execute("tag", &p).is_err(), "refused: {p}");
    }
}

#[test]
fn a_model_framing_tag_letters_along_its_member_and_a_level_one_across_the_page() {
    // Revit's Rotate with Component: the joists run north, so a Model tag reads up the page.
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let joist = keys(&mut s, floor, "joist").into_iter().next().unwrap_or_else(|| panic!("no joist"));
    let level = first(&run(&mut s, "tag", json!({"id": floor, "member": joist})));
    let turned = first(&run(&mut s, "tag", json!({"id": floor, "member": joist, "orientation": "model", "offset": [-600, 0]})));
    assert_eq!(element(&mut s, turned)["orientation"], "model");
    let view = render::View { angle: 0.0, scale: 0.08, cx: 3600.0, cy: 3000.0, width: 700, height: 600 };
    let d = render::draw(&s.model, 100000, view);
    // The extent of each tag's lettering on screen: wide for the level one, tall for the turned one.
    let extent = |id: u64| {
        let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for (p, o) in d.prims.iter().zip(&d.owners) {
            if *o != Some(id) {
                continue;
            }
            let pts: Vec<(f32, f32)> = match p {
                render::Prim::Line { pts, .. } => pts.clone(),
                _ => Vec::new(),
            };
            for (x, y) in pts {
                (lo, hi) = ((lo.0.min(x), lo.1.min(y)), (hi.0.max(x), hi.1.max(y)));
            }
        }
        (hi.0 - lo.0, hi.1 - lo.1)
    };
    let (lw, lh) = extent(level);
    let (tw, th) = extent(turned);
    assert!(lw > lh && th > tw, "level {lw}x{lh}, turned {tw}x{th}");
}

#[test]
fn a_framing_tag_takes_revits_orientation_when_made_and_when_modified() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let joist = keys(&mut s, floor, "joist").into_iter().next().unwrap_or_else(|| panic!("no joist"));
    let tag = |s: &Session, id: u64| match s.model.elements.get(id) {
        Some(crate::model::Element::Tag(t)) => t.clone(),
        _ => panic!("{id} is no tag"),
    };
    let turn = |s: &Session, id: u64, view: f64| render::tag_turn(&s.model, &tag(s, id), view);
    let t = first(&run(&mut s, "tag", json!({"id": floor, "member": joist, "orientation": "vertical"})));
    assert_eq!(element(&mut s, t)["orientation"], "vertical");
    assert_eq!(turn(&s, t, 30.0), 90.0, "up the page, however the view is turned");
    // Modified to Model it lies along its joist, which runs north, and turns with the view.
    run(&mut s, "modify", json!({"id": t, "orientation": "model"}));
    assert!((turn(&s, t, 0.0) - 90.0).abs() < 1e-6, "{}", turn(&s, t, 0.0));
    assert!((turn(&s, t, -30.0) - 60.0).abs() < 1e-6, "{}", turn(&s, t, -30.0));
    assert_eq!(element(&mut s, t)["turn"].as_f64().map(f64::abs), Some(90.0));
    // Many at once take it too, and a callout, which lies on its line, refuses it however it is given.
    let many = run(&mut s, "tag", json!({"category": "framing", "roles": ["joist"], "orientation": "vertical"}));
    let ids: Vec<u64> = many["ids"].as_array().map(|v| v.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    assert!(!ids.is_empty() && ids.iter().all(|id| turn(&s, *id, 0.0) == 90.0));
    let callout = first(&run(&mut s, "tag", json!({"id": floor, "span": true})));
    let e = s.execute("modify", &json!({"id": callout, "orientation": "vertical"})).unwrap_err();
    assert!(e.contains("lies on its line"), "{e}");
}

#[test]
fn tagging_framing_by_category_tags_each_member_shown_once_of_the_roles_asked() {
    // Revit's Beam Annotations: every beam in the view, those already tagged left alone.
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let joists = keys(&mut s, floor, "joist");
    let r = run(&mut s, "tag", json!({"category": "framing", "roles": ["joist"], "orientation": "model", "attach": "start"}));
    let ids: Vec<u64> = r["ids"].as_array().map(|v| v.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    assert_eq!(ids.len(), joists.len());
    let named: std::collections::BTreeSet<String> =
        ids.iter().map(|id| element(&mut s, *id)["member"].as_str().unwrap_or_default().to_string()).collect();
    assert_eq!(named, joists.iter().cloned().collect());
    assert!(ids.iter().all(|id| element(&mut s, *id)["attach"] == "start" && element(&mut s, *id)["orientation"] == "model"));
    // Again: nothing left untagged of those.
    assert!(s.execute("tag", &json!({"category": "framing", "roles": ["joist"]})).is_err());
    // Every role: the rest of the members.
    let all = run(&mut s, "framing", json!({"id": floor}))["members"].as_array().map_or(0, Vec::len);
    let rest = run(&mut s, "tag", json!({"category": "framing", "ids": [floor]}));
    assert_eq!(rest["ids"].as_array().map_or(0, Vec::len), all - joists.len());
    assert!(s.execute("tag", &json!({"category": "framing", "roles": ["truss"]})).is_err(), "no such role");
    assert!(s.execute("tag", &json!({"category": "framing", "label": "Type"})).is_err());
}

#[test]
fn a_mark_on_members_of_different_sizes_is_kept_with_a_warning() {
    // As Revit warns that elements share a Mark, never refusing it.
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let joists = keys(&mut s, floor, "joist");
    let warned = |r: &Value| -> Vec<String> {
        r["warnings"].as_array().map(|w| w.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
    };
    run(&mut s, "framing_member", json!({"id": floor, "key": joists[0], "mark": "J1"}));
    let r = run(&mut s, "framing_member", json!({"id": floor, "key": joists[1], "mark": "J1"}));
    assert!(!warned(&r).iter().any(|w| w.contains("`J1`")), "alike: no warning {r}");
    // A wall's stud, a 2x4, given the joists' mark: warned of, and kept.
    let wall =
        first(&run(&mut s, "wall", json!({"points": [[0, -20000], [6000, -20000]], "type": "Timber Frame - 134mm", "height": 2700})));
    run(&mut s, "frame", json!({"id": wall, "type": crate::framing::DEFAULT_TYPE}));
    let r = run(&mut s, "framing_member", json!({"id": wall, "key": "stud/start", "mark": "J1"}));
    assert!(warned(&r).iter().any(|w| w.contains("`J1`") && w.contains(&joists[0])), "{r}");
    assert_eq!(crate::framing::edit::of(&s.model, wall, "stud/start").and_then(|e| e.mark.clone()).as_deref(), Some("J1"), "kept");
}

#[test]
fn species_and_grade_on_a_framing_type_reach_its_callouts_tags_and_schedule_rows() {
    // A framing plan writes the lumber after the size: `2x8 DF-L No.2 JOISTS @ 16" O.C.`, text the engineer gives.
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let callout = first(&run(&mut s, "tag", json!({"id": floor, "span": true})));
    let joist = keys(&mut s, floor, "joist").into_iter().next().unwrap_or_else(|| panic!("no joist"));
    let tag = first(&run(&mut s, "tag", json!({"id": floor, "member": joist})));
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin Floor", "size": "2x8", "species": "DF-L", "grade": "No.2"}));
    assert_eq!(text(&mut s, callout), "2x8 DF-L No.2 JOISTS @ 407 O.C.");
    assert_eq!(text(&mut s, tag), "2x8 DF-L No.2");
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "Lumber", "category": "framingmember", "fields": ["Key", "Size", "Species", "Grade", "Plies"],
               "filters": [{"field": "Key", "op": "equals", "value": joist}]}),
    );
    assert_eq!(r["rows"][0], json!([joist, "2x8", "DF-L", "No.2", 1.0]), "{r}");
    // Taken away, the plan reads the size alone again.
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin Floor", "species": null, "grade": null}));
    assert_eq!(text(&mut s, callout), "2x8 JOISTS @ 407 O.C.");
    for bad in [json!(""), json!("x".repeat(crate::model::MAX_TEXT + 1))] {
        assert!(s.execute("type", &json!({"category": "framing", "name": "Cabin Floor", "species": bad})).is_err(), "{bad}");
    }
    // A type without them writes neither.
    let saved = s.model.to_json().unwrap_or_else(|e| panic!("{e}"));
    assert!(!saved.contains("\"species\"") && !saved.contains("\"grade\""));
}

/// A framed wall 6 m long with a window 1000 wide at 1500 and one 1500 wide at 4200.
fn walled(s: &mut Session) -> (u64, [u64; 2]) {
    let w = first(&run(s, "wall", json!({"points": [[0, 0], [6000, 0]], "type": "Timber Frame - 134mm", "height": 2700})));
    run(s, "type", json!({"category": "window", "name": "1000 x 1200", "width": 1000, "height": 1200, "sill": 900}));
    run(s, "type", json!({"category": "window", "name": "1500 x 1200", "width": 1500, "height": 1200, "sill": 900}));
    let a = first(&run(s, "window", json!({"wall": w, "offset": 1500, "type": "1000 x 1200"})));
    let b = first(&run(s, "window", json!({"wall": w, "offset": 4200, "type": "1500 x 1200"})));
    run(s, "frame", json!({"id": w, "type": crate::framing::DEFAULT_TYPE}));
    (w, [a, b])
}

#[test]
fn a_walls_headers_tag_as_headers_by_their_rules_size_and_a_header_schedule_lists_their_openings() {
    let mut s = Session::new();
    let (w, [narrow, wide]) = walled(&mut s);
    let r = run(&mut s, "tag", json!({"category": "framing", "ids": [w], "roles": ["header"]}));
    let tags: Vec<u64> = r["ids"].as_array().map(|v| v.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    assert_eq!(tags.len(), 2, "{r}");
    let read = |s: &mut Session| {
        let mut t: Vec<String> = tags.iter().map(|id| text(s, *id)).collect();
        t.sort();
        t
    };
    // As sawn until the rules name their sizes: two plies, the header's word.
    assert_eq!(read(&mut s), ["(2) 38x184 HDR", "(2) 38x235 HDR"]);
    run(
        &mut s,
        "type",
        json!({"category": "framing", "name": crate::framing::DEFAULT_TYPE, "headers": [
            {"up_to": 1250, "depth": 184, "plies": 2, "size": "2x8"}, {"depth": 235, "plies": 2, "size": "2x10"}]}),
    );
    assert_eq!(read(&mut s), ["(2) 2x10 HDR", "(2) 2x8 HDR"]);
    // The header schedule: the Framing Members schedule of headers, with their openings and widths.
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "Headers", "category": "framingmember", "fields": ["Opening", "Header Length", "Plies", "Size"],
               "sort": ["Header Length"], "filters": [{"field": "Role", "op": "equals", "value": "header"}]}),
    );
    let rows = r["rows"].as_array().cloned().unwrap_or_default();
    assert_eq!(rows.len(), 2, "{r}");
    // An opening reads as people know it: by its mark (windows are numbered as they're placed).
    assert_eq!((rows[0][0].as_str(), rows[0][2].as_f64(), rows[0][3].as_str()), (Some("1"), Some(2.0), Some("2x8")), "{r}");
    assert_eq!((rows[1][0].as_str(), rows[1][3].as_str()), (Some("2"), Some("2x10")), "{r}");
    assert!(rows[0][1].as_f64() < rows[1][1].as_f64() && rows[0][1].as_f64() > Some(1000.0), "widths: {rows:?}");
    // The rows still pick their members, and a marked opening reads its mark.
    let picked = r["elements"].as_array().map_or(0, Vec::len);
    assert_eq!(picked, 2, "{r}");
    run(&mut s, "modify", json!({"id": narrow, "mark": "W7"}));
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "Headers by Opening", "category": "framingmember", "fields": ["Opening"],
        "filters": [{"field": "Role", "op": "equals", "value": "header"}]}),
    );
    let mut names: Vec<String> = r["rows"].as_array().into_iter().flatten().filter_map(|row| row[0].as_str().map(String::from)).collect();
    names.sort();
    assert_eq!(names, ["2", "W7"], "{r}");
    let _ = wide;
    // A header size is checked as a size is.
    let e = s.execute(
        "type",
        &json!({"category": "framing", "name": crate::framing::DEFAULT_TYPE, "headers": [{"depth": 235, "plies": 2, "size": " "}]}),
    );
    assert!(e.is_err());
}

#[test]
fn a_beams_tag_reads_its_type() {
    // A beam (Revit's structural framing) is tagged by its type's name, as a beam type names its size.
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "beam", "name": "3-2x10", "width": 114, "depth": 235}));
    let beam = first(&run(&mut s, "beam", json!({"points": [[0, 0], [4000, 0]], "type": "3-2x10"})));
    let tag = first(&run(&mut s, "tag", json!({"ids": [beam]})));
    assert_eq!(text(&mut s, tag), "3-2x10");
}

#[test]
fn a_header_reads_the_size_of_the_rule_its_openings_width_picked_not_the_first_of_its_depth() {
    // Two rules alike in depth and plies, a 2x10 up to 1250 and an LVL of that depth above: the wide opening's header is the LVL.
    let mut s = Session::new();
    let (w, _) = walled(&mut s);
    run(
        &mut s,
        "type",
        json!({"category": "framing", "name": crate::framing::DEFAULT_TYPE, "headers": [
            {"up_to": 1250, "depth": 235, "plies": 2, "size": "2x10"}, {"depth": 235, "plies": 2, "size": "LVL"}]}),
    );
    let r = run(&mut s, "tag", json!({"category": "framing", "ids": [w], "roles": ["header"]}));
    let mut read: Vec<String> =
        r["ids"].as_array().map(|v| v.iter().filter_map(Value::as_u64).map(|id| text(&mut s, id)).collect()).unwrap_or_default();
    read.sort();
    assert_eq!(read, ["(2) 2x10 HDR", "(2) LVL HDR"]);
}

#[test]
fn a_callouts_lettering_is_cleared_of_the_joists_it_lies_over_as_a_framing_plan_masks_it() {
    let mut s = Session::new();
    let floor = cabin(&mut s);
    let tag = first(&run(&mut s, "tag", json!({"id": floor, "span": [[500, 1500], [5000, 1500]]})));
    let view = render::View { angle: 0.0, scale: 0.15, cx: 2750.0, cy: 1500.0, width: 1600, height: 1000 };
    let d = render::draw(&s.model, 100000, view);
    let owned = |id: u64| d.prims.iter().zip(&d.owners).enumerate().filter(move |(_, (_, o))| **o == Some(id));
    // Its lettering: the lines it owns other than the callout's own line, which is its longest.
    let lines: Vec<(usize, Vec<(f32, f32)>)> = owned(tag)
        .filter_map(|(i, (p, _))| match p {
            render::Prim::Line { pts, .. } => Some((i, pts.clone())),
            _ => None,
        })
        .collect();
    let long = |pts: &[(f32, f32)]| pts.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum::<f32>() > 300.0;
    let letters: Vec<&(usize, Vec<(f32, f32)>)> = lines.iter().filter(|(_, pts)| !long(pts)).collect();
    assert!(!letters.is_empty(), "the callout is lettered");
    // A paper fill under the lettering, over every joist: drawn after the floor's lines and before the first letter, round all of them.
    let first_letter = letters.iter().map(|(i, _)| *i).min().unwrap_or(0);
    let last_floor = owned(floor).map(|(i, _)| i).max().unwrap_or(0);
    let inside = |ring: &[(f32, f32)], q: (f32, f32)| {
        crate::geom::contains(
            &ring.iter().map(|p| P2(f64::from(p.0), f64::from(p.1))).collect::<Vec<_>>(),
            P2(f64::from(q.0), f64::from(q.1)),
        )
    };
    let mask = owned(tag).find(|(i, (p, _))| {
        *i > last_floor
            && *i < first_letter
            && matches!(p, render::Prim::Fill { rings, color } if *color == render::PAPER
                && rings.iter().any(|r| letters.iter().all(|(_, pts)| pts.iter().all(|q| inside(r, *q)))))
    });
    assert!(mask.is_some(), "a paper fill under the callout's lettering, over the joists");
}
