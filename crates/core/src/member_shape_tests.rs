//! Slanted columns, curved and sloped beams and their ends' cuts, through the commands every front end drives
//! (`member_shape.rs`).

use serde_json::{Value, json};

use crate::element_json;
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::graphics::testing::run;
use crate::ids::Id;
use crate::member_axis::P3;
use crate::model::Element;
use crate::render::{self, View};
use crate::view3d::Scene;

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

fn made(s: &mut Session, id: &str, p: Value) -> u64 {
    let r = run(s, id, p);
    r["id"].as_u64().or_else(|| r["ids"][0].as_u64()).unwrap()
}

/// A level at 3000, a 300 × 400 column type `C`, a 300 × 600 beam type `B`, both of concrete, and stacked ones of each.
fn project() -> Session {
    let mut s = Session::new();
    run(&mut s, "level", json!({"name": "L2", "elevation": 3000}));
    for (category, name, depth) in [("structuralcolumn", "C", 400), ("beam", "B", 600)] {
        run(&mut s, "type", json!({"category": category, "name": name, "width": 300, "depth": depth, "material": "Concrete"}));
        run(
            &mut s,
            "type",
            json!({"category": category, "name": "Stack", "segments": [
                {"width": 300, "depth": 400, "material": "Concrete", "length": 1000, "finish": {"thickness": 20}}, {"profile": "HEB 300"}]}),
        );
    }
    s
}

fn boxed(s: &Session) -> (P3, P3) {
    Scene::new(&s.model).bounds().unwrap()
}

fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

/// What the plan of `level` has at `q`.
fn picked(s: &Session, level: Id, q: P2) -> Option<Id> {
    let view = View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 1600, height: 1600 };
    render::draw(&s.model, level, view).pick(view.px(q), 2.0)
}

fn volume(s: &Session, id: u64) -> f64 {
    let e = s.model.elements.get(id as Id).unwrap();
    s.model.member_parts(e).iter().flat_map(|p| s.model.member_solids(p)).map(|l| l.volume()).sum()
}

#[test]
fn a_column_leans_at_its_angle_and_keeps_it_when_its_level_moves() {
    let mut s = project();
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "C", "top_level": "L2", "slant": {"angle": 45}}));
    let (lo, hi) = boxed(&s);
    // Cut level: as wide at its foot as its slanting section is there, and 3000 over at its top.
    let half = 150.0 * 2_f64.sqrt();
    near(lo[0], -half, 1e-3);
    near(hi[0], 3000.0 + half, 1e-3);
    assert_eq!((lo[2], hi[2]), (0.0, 3000.0));
    near(element_json(&s.model, id)["length"].as_f64().unwrap(), 3000.0 * 2_f64.sqrt(), 0.01);
    near(volume(&s, id), 300.0 * 400.0 * 3000.0 * 2_f64.sqrt(), 100.0);
    let level = s.model.levels().iter().find(|(_, l)| l.name == "L2").unwrap().0;
    run(&mut s, "modify", json!({"id": level, "elevation": 4000}));
    near(boxed(&s).1[0], 4000.0 + half, 1e-3);
    // The way it leans turns with it, and a point its top is over says both.
    run(&mut s, "modify", json!({"id": id, "angle": 90}));
    near(boxed(&s).1[1], 4000.0 + half, 1e-3);
    run(&mut s, "modify", json!({"id": id, "slant": {"to": [0, -4000]}}));
    let slant = element_json(&s.model, id)["slant"].clone();
    assert_eq!((&slant["angle"], &slant["toward"]), (&json!(45.0), &json!(180.0)));
    run(&mut s, "modify", json!({"id": id, "slant": null}));
    assert!(element_json(&s.model, id).get("slant").is_none());
    near(boxed(&s).1[1], 150.0, 1e-3);
}

#[test]
fn ends_are_cut_square_to_the_line_or_at_an_angle() {
    let mut s = project();
    let id =
        made(&mut s, "structural_column", json!({"at": [0, 0], "type": "C", "height": 3000, "slant": {"angle": 30, "base": "square"}}));
    // Square to its line, one side of its foot dips under the level.
    near(boxed(&s).0[2], -150.0 * 30_f64.to_radians().sin(), 1e-3);
    // What isn't named stays; null gives an end back its own cut.
    run(&mut s, "modify", json!({"id": id, "slant": {"top": "square"}}));
    let slant = element_json(&s.model, id)["slant"].clone();
    assert_eq!((&slant["angle"], &slant["base"], &slant["top"]), (&json!(30.0), &json!("square"), &json!("square")));
    run(&mut s, "modify", json!({"id": id, "slant": {"base": null, "top": null}}));
    assert_eq!((boxed(&s).0[2], boxed(&s).1[2]), (0.0, 3000.0));
    run(&mut s, "delete", json!({"ids": [id]}));
    // A sloped beam: upright at its ends unless told, then square.
    let b = made(&mut s, "beam", json!({"points": [[0, 0], [4000, 0]], "type": "B", "offset": 3000, "end_offset": 6000}));
    near(boxed(&s).1[0], 4000.0, 1e-3);
    let plain = volume_of(&s, b);
    run(&mut s, "modify", json!({"id": b, "curve": {"start": "square", "end": "square"}}));
    assert!(boxed(&s).1[0] > 4000.0 - 1e-6 && boxed(&s).0[0] < -1.0 || boxed(&s).0[0] > -400.0);
    near(volume_of(&s, b) / plain, 1.0, 0.05);
    // A mitre of 45°.
    run(&mut s, "modify", json!({"id": b, "end_offset": 3000, "curve": {"start": null, "end": {"turn": 45}}}));
    near(boxed(&s).1[0], 4150.0, 1e-3);
    near(volume(&s, b), 300.0 * 600.0 * 4000.0, 10.0);
}

fn volume_of(s: &Session, id: u64) -> f64 {
    let mut tris = Vec::new();
    crate::view3d::solids_of(&s.model, id as Id).iter().for_each(|x| x.tris(&mut tris));
    tris.iter().map(|t| &t.p).map(|[a, b, c]| crate::view3d::dot(*a, crate::view3d::cross(*b, *c)) / 6.0).sum::<f64>().abs()
}

#[test]
fn a_beam_bows_in_plan_and_arches() {
    let mut s = project();
    let id = made(&mut s, "beam", json!({"points": [[0, 0], [6000, 0]], "type": "B", "offset": 3000, "curve": {"bow": 180}}));
    // Half a circle turning left leaves to the right: 3000 over, and half its width.
    let (lo, hi) = boxed(&s);
    near(lo[1], -3150.0, 5.0);
    assert_eq!((lo[2], hi[2]), (2400.0, 3000.0));
    near(element_json(&s.model, id)["length"].as_f64().unwrap(), std::f64::consts::PI * 3000.0, 0.01);
    // The plan draws the strip it covers, not the box between its ends.
    let ring = s.model.member_footprint(s.model.elements.get(id as Id).unwrap(), 0.0);
    // In pieces of 5 degrees: a chord each, a little short of its arc.
    near(geom::area(&ring) / (std::f64::consts::PI * 3000.0 * 300.0), 1.0, 0.002);
    assert!(!geom::contains(&ring, P2(3000.0, 0.0)) && geom::contains(&ring, P2(3000.0, -3000.0)));
    let level = s.model.levels()[0].0;
    // It is picked on its arc, dashed over the first level's plan, and not on the line between its ends.
    assert_eq!(picked(&s, level, P2(3000.0, -3000.0)), Some(id as Id));
    assert_eq!(picked(&s, level, P2(3000.0, 0.0)), None);
    // Arched, it rises over its line, and climbs too.
    run(&mut s, "modify", json!({"id": id, "end_offset": 4000, "curve": {"bow": {"turn": 90, "upright": true}}}));
    let (lo, hi) = boxed(&s);
    assert!(hi[2] > 4200.0, "{lo:?} {hi:?}");
    near(lo[1], -150.0, 1e-6);
}

#[test]
fn a_shaped_stack_is_one_element_whose_segments_follow_its_line() {
    let mut s = project();
    let c = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Stack", "height": 3000, "slant": {"angle": 20, "toward": 90}}));
    let e = s.model.elements.get(c as Id).unwrap();
    let parts = s.model.member_parts(e);
    let paths: Vec<_> = parts.iter().map(|p| s.model.member_path(p).unwrap()).collect();
    assert_eq!(paths.len(), 2);
    let (end, start) = (paths[0].stations[1].at, paths[1].stations[0].at);
    (0..3).for_each(|k| near(end[k], start[k], 1e-6));
    near(end[1], 1000.0 * 20_f64.to_radians().tan(), 1e-6);
    let step = json!([{"width": 300, "depth": 600, "length": 1000}, {"width": 200, "depth": 400}]);
    run(&mut s, "type", json!({"category": "beam", "name": "Step", "segments": step}));
    let b = made(
        &mut s,
        "beam",
        json!({"points": [[0, 5000], [6000, 5000]], "type": "Step", "offset": 3000, "curve": {"bow": {"turn": 100, "upright": true}}}),
    );
    let e = s.model.elements.get(b as Id).unwrap();
    let whole = s.model.member_length(e);
    let parts = s.model.member_parts(e);
    near(s.model.member_length(&parts[0]), 1000.0, 1e-6);
    near(parts.iter().map(|p| s.model.member_length(p)).sum(), whole, 1e-6);
    let paths: Vec<_> = parts.iter().map(|p| s.model.member_path(p).unwrap()).collect();
    let (end, start) = (paths[0].stations.last().unwrap(), paths[1].stations.first().unwrap());
    (0..3).for_each(|k| {
        near(end.at[k], start.at[k], 1e-6);
        near(end.along[k], start.along[k], 1e-6);
    });
    assert_eq!(s.model.elements.values().filter(|e| e.category() == "beam").count(), 1);
    // In plan each segment is as wide as its own section: a step where they meet, no taper.
    let ring = s.model.member_footprint(s.model.elements.get(b as Id).unwrap(), 0.0);
    let widths: Vec<f64> =
        parts.iter().map(|p| s.model.member_footprint(p, 0.0).iter().map(|q| q.1).fold(f64::NEG_INFINITY, f64::max) - 5000.0).collect();
    assert!(widths[0] != widths[1], "{widths:?}");
    assert!(ring.iter().all(|q| widths.iter().any(|w| ((q.1 - 5000.0).abs() - w).abs() < 1e-6)), "{ring:?}");
    // Its joint tilts, and neither outline doubles back over the other there.
    let (right, left) = ring.split_at(ring.len() / 2);
    assert!(right.windows(2).all(|w| w[1].0 >= w[0].0) && left.windows(2).all(|w| w[1].0 <= w[0].0), "{ring:?}");
}

#[test]
fn a_plan_cuts_a_slanted_column_where_it_is_at_that_height() {
    let mut s = project();
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "C", "height": 3000, "slant": {"angle": 45}}));
    let e = s.model.elements.get(id as Id).unwrap();
    let [ring] = <[_; 1]>::try_from(s.model.member_cut_at(e, 1200.0, 0.0)).unwrap();
    let middle = ring.iter().fold(P2(0.0, 0.0), |a, q| a + *q) * (1.0 / ring.len() as f64);
    near(middle.0, 1200.0, 1e-6);
    near(geom::area(&ring), 300.0 * 2_f64.sqrt() * 400.0, 1e-3);
    // It is picked there, and not where its foot is.
    let level = s.model.levels()[0].0;
    assert_eq!(picked(&s, level, P2(1200.0, 0.0)), Some(id as Id));
    assert_eq!(picked(&s, level, P2(-100.0, 0.0)), None);
    // A room is bounded by it where it is at the height rooms are found at.
    let z = s.model.level(level).unwrap().computation_height;
    let rings = s.model.bounding_columns(level);
    let middle = rings[0].iter().fold(P2(0.0, 0.0), |a, q| a + *q) * (1.0 / rings[0].len() as f64);
    near(middle.0, z, 1e-6);
}

/// The lines a plan draws of `id` that are no cut: how far they reach along x in the model, solid and dashed.
fn past_the_cut(s: &Session, id: u64, up: bool) -> [Option<(f64, f64)>; 2] {
    let level = s.model.levels()[0].0;
    let d = if up { render::ceiling_plan(&s.model, level, 1600, 1600) } else { render::plan(&s.model, level, 1600, 1600) };
    let (zero, one) = (d.view.px(P2(0.0, 0.0)).0, d.view.px(P2(1000.0, 0.0)).0);
    let mut out = [None, None];
    for (i, prim) in d.prims.iter().enumerate() {
        let render::Prim::Line { pts, dash, .. } = prim else { continue };
        if d.owners[i] != Some(id as Id) || d.parts[i] != render::Part::Projection {
            continue;
        }
        let slot: &mut Option<(f64, f64)> = &mut out[usize::from(dash.is_some())];
        for p in pts {
            let x = f64::from((p.0 - zero) / (one - zero)) * 1000.0;
            *slot = Some(slot.map_or((x, x), |(lo, hi)| (lo.min(x), hi.max(x))));
        }
    }
    out
}

/// Half what a level plane cuts of a 300 wide column leaning 45°.
const HALF: f64 = 150.0 * std::f64::consts::SQRT_2;

#[test]
fn a_plan_shows_what_of_a_slanted_column_is_under_its_cut_and_dashed_what_is_over_it() {
    let mut s = project();
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "C", "height": 3000, "slant": {"angle": 45}}));
    let level = s.model.levels()[0].0;
    let range = render::plan_range_of(&s.model, s.model.guid(level), s.model.guid(level), false);
    let [under, over] = past_the_cut(&s, id, false);
    let (under, over) = (under.unwrap(), over.unwrap());
    near(under.0, -HALF, 2.0);
    assert!(under.1 <= range.cut + HALF + 2.0, "{under:?}");
    near(over.1, range.top.min(3000.0) + HALF, 2.0);
    assert!(over.0 >= range.cut - HALF - 2.0, "{over:?}");
    // It is picked by what is under the cut too.
    let view = View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 1600, height: 1600 };
    assert_eq!(render::draw(&s.model, level, view).pick(view.px(P2(-HALF, 0.0)), 2.0), Some(id as Id));

    // The type says in which line, or that it isn't shown.
    let type_says = |s: &mut Session, v: Value| run(s, "type", json!({"category": "structural_column", "name": "C", "above_cut": v}));
    type_says(&mut s, json!("none"));
    let [solid, dashed] = past_the_cut(&s, id, false);
    assert_eq!((solid, dashed), (Some(under), None));
    type_says(&mut s, json!("Solid"));
    let [solid, dashed] = past_the_cut(&s, id, false);
    assert_eq!((solid.map(|x| (x.0.round(), x.1.round())), dashed), (Some((under.0.round(), over.1.round())), None));
    type_says(&mut s, json!("Long Dash"));
    assert_eq!(past_the_cut(&s, id, false)[1], Some(over));
    // A pattern it names is renamed with it, and not deleted under it.
    run(&mut s, "line_pattern", json!({"name": "Long Dash", "rename": "Overhead"}));
    assert_eq!(s.model.types.structural_column["C"].above_cut.as_deref(), Some("Overhead"));
    assert!(fails(&mut s, "line_pattern", json!({"name": "Overhead", "delete": true})).contains("above_cut"));
    let e = fails(&mut s, "type", json!({"category": "structural_column", "name": "C", "above_cut": "Nothing"}));
    assert!(e.contains("no line pattern `Nothing`"), "{e}");
    fails(&mut s, "type", json!({"category": "footing", "name": "F", "width": 900, "above_cut": "Solid"}));
    // Changing something else keeps it; null puts the usual one back.
    run(&mut s, "type", json!({"category": "structural_column", "name": "C", "width": 310}));
    assert_eq!(s.model.types.structural_column["C"].above_cut.as_deref(), Some("Overhead"));
    type_says(&mut s, Value::Null);
    assert_eq!(s.model.types.structural_column["C"].above_cut, None);
}

#[test]
fn a_ceiling_plan_shows_what_of_a_slanted_column_is_over_its_cut() {
    let mut s = project();
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "C", "height": 3000, "slant": {"angle": 45}}));
    let [seen, dashed] = past_the_cut(&s, id, true);
    let seen = seen.unwrap();
    let level = s.model.guid(s.model.levels()[0].0);
    let range = render::plan_range_of(&s.model, level, level, true);
    near(seen.1, range.top.min(3000.0) + HALF, 2.0);
    assert!(seen.0 >= range.cut - HALF - 2.0 && dashed.is_none(), "{seen:?} {dashed:?}");
    // A ceiling it goes through hides what is over it.
    let under = f64::midpoint(range.cut, 3000.0);
    let c = made(&mut s, "ceiling", json!({"boundary": [[-5000, -5000], [6000, -5000], [6000, 5000], [-5000, 5000]], "height": under}));
    let Some(Element::Ceiling(c)) = s.model.elements.get(c as Id) else { panic!("no ceiling") };
    let under = s.model.ceiling_heights_at(c, None).0;
    near(past_the_cut(&s, id, true)[0].unwrap().1, under + HALF, 2.0);
}

#[test]
fn a_plan_shows_the_wider_segments_of_a_stack_over_and_under_its_cut() {
    let mut s = project();
    run(
        &mut s,
        "type",
        json!({"category": "structural_column", "name": "Hammer", "segments": [
            {"width": 800, "depth": 800, "length": 500}, {"width": 300, "depth": 300, "length": 1200}, {"width": 600, "depth": 600}]}),
    );
    let id = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "Hammer", "height": 3000}));
    let [under, over] = past_the_cut(&s, id, false);
    near(under.unwrap().1, 400.0, 2.0);
    near(over.unwrap().1, 300.0, 2.0);
    // An upright column of one section is its cut alone, as it always was.
    let plain = made(&mut s, "structural_column", json!({"at": [3000, 0], "type": "C", "height": 3000}));
    assert_eq!(past_the_cut(&s, plain, false), [None, None]);
}

#[test]
fn a_plan_shows_a_beam_cut_its_own_way_from_its_start_to_the_cut() {
    let mut s = project();
    let id = made(
        &mut s,
        "beam",
        json!({"points": [[0, 0], [4000, 0]], "type": "B", "offset": 600, "end_offset": 3000, "curve": {"start": "square"}}),
    );
    let [under, _] = past_the_cut(&s, id, false);
    let under = under.unwrap();
    assert!(under.0 < 100.0 && under.1 > 500.0 && under.1 < 3000.0, "{under:?}");
}

#[test]
fn a_mirror_turns_a_lean_and_a_bow_over() {
    let mut s = project();
    let c =
        made(&mut s, "structural_column", json!({"at": [1000, 1000], "type": "C", "height": 3000, "slant": {"angle": 30, "toward": 30}}));
    let b = made(
        &mut s,
        "beam",
        json!({"points": [[1000, 3000], [5000, 3000]], "type": "B", "offset": 3000, "curve": {"bow": 60, "end": {"turn": 20}}}),
    );
    let (lo, hi) = boxed(&s);
    run(&mut s, "mirror", json!({"ids": [c, b], "axis": [[0, 0], [1000, 0]], "copy": false}));
    let (lo2, hi2) = boxed(&s);
    for (a, b) in [(lo[0], lo2[0]), (hi[0], hi2[0]), (lo[1], -hi2[1]), (hi[1], -lo2[1]), (lo[2], lo2[2]), (hi[2], hi2[2])] {
        near(a, b, 1e-6);
    }
}

#[test]
fn bars_follow_a_shaped_member_and_stay_inside_its_core() {
    let mut s = project();
    let c = made(
        &mut s,
        "structural_column",
        json!({"at": [500, 0], "angle": 20, "type": "C", "height": 3000, "slant": {"angle": 35, "toward": 50}}),
    );
    let b = made(
        &mut s,
        "beam",
        json!({"points": [[0, 5000], [6000, 5000]], "type": "B", "offset": 3000, "curve": {"bow": 90, "end": {"turn": 30}}}),
    );
    run(
        &mut s,
        "reinforce",
        json!({"host": c, "cover": 30, "bars": {"diameter": 16, "x": 2, "y": 2}, "stirrup": {"diameter": 8, "spacing": 200}}),
    );
    run(
        &mut s,
        "reinforce",
        json!({"host": b, "cover": 30, "bottom": {"count": 2, "diameter": 16}, "stirrup": {"diameter": 8, "spacing": 200}}),
    );
    let m = &s.model;
    for id in [c, b] {
        let e = m.elements.get(id as Id).unwrap();
        let host = m.guid(id as Id);
        let bars: Vec<_> = m
            .elements
            .values()
            .filter_map(|x| if let crate::model::Element::Rebar(r) = x { Some(r) } else { None })
            .filter(|r| r.host == Some(host))
            .collect();
        assert!(bars.len() > 5, "{}", bars.len());
        let ((lo, hi), corners) = (m.member_heights(e).unwrap(), m.member_footprint(e, 0.0));
        for p in bars.iter().flat_map(|r| &r.path) {
            assert!(p[2] > lo && p[2] < hi && geom::contains(&corners, P2(p[0], p[1])), "{p:?} is outside {id}");
            // Inside the section where the plane at its height cuts it.
            if id == c {
                let ring = m.member_cut_at(e, p[2], 0.0).remove(0);
                assert!(geom::contains(&ring, P2(p[0], p[1])), "{p:?} is out of the column");
            }
        }
    }
}

#[test]
fn a_finish_goes_round_a_shaped_member_outside_its_core() {
    let mut s = project();
    let c = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "C", "height": 3000, "slant": {"angle": 40}}));
    let core = volume(&s, c);
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "C", "finish": {"thickness": 25}}));
    near(volume(&s, c), core, 1e-3);
    let bands = s.model.member_bands(c as Id, None);
    let long = s.model.member_length(s.model.elements.get(c as Id).unwrap());
    near(bands.iter().map(|b| b.volume()).sum(), (350.0 * 450.0 - 300.0 * 400.0) * long, 100.0);
    near(boxed(&s).0[1], -225.0, 1e-3);
}

#[test]
fn shaped_members_come_back_from_ifc_and_from_a_file() {
    let mut s = project();
    let c = made(
        &mut s,
        "structural_column",
        json!({"at": [500, 700], "angle": 30, "type": "Stack", "height": 3000, "base_offset": 100, "slant": {"angle": 25, "toward": 70, "top": {"turn": 10, "tilt": 5}}}),
    );
    let b = made(
        &mut s,
        "beam",
        json!({"points": [[0, 0], [6000, 1000]], "type": "B", "offset": 3000, "end_offset": 3500, "curve": {"bow": -70, "start": "square"}}),
    );
    let text = serde_json::to_string(&*s.model).unwrap();
    assert_eq!(crate::model::Model::from_json(&text).unwrap().elements, s.model.elements);
    let path = std::env::temp_dir().join(format!("bimcraft-shaped-{}.ifc", std::process::id()));
    run(&mut s, "save", json!({"path": path}));
    let text = crate::bimc::read_to_string(&path).unwrap();
    std::fs::remove_file(path).ok();
    assert_eq!((text.matches("=IFCCOLUMN(").count(), text.matches("=IFCBEAM(").count()), (1, 1));
    let read = crate::import::ifc(text.as_bytes(), "x").unwrap();
    assert!(read.skipped.is_empty(), "{:?}", read.skipped);
    let back = read.model;
    let of = |cat: &str| back.elements.iter().find(|(_, e)| e.category() == cat).map(|(id, _)| *id).unwrap_or_else(|| panic!("no {cat}"));
    let (was, now) = (element_json(&s.model, c), element_json(&back, of("structuralcolumn")));
    for k in ["angle", "slant", "height", "base_offset", "type"] {
        assert_eq!(was[k], now[k], "{k}");
    }
    (0..2).for_each(|k| near(was["at"][k].as_f64().unwrap(), now["at"][k].as_f64().unwrap(), 1e-3));
    let (was, now) = (element_json(&s.model, b), element_json(&back, of("beam")));
    for k in ["curve", "offset", "end_offset", "justify", "type", "length"] {
        assert_eq!(was[k], now[k], "{k}");
    }
}

#[test]
fn what_cannot_stand_is_refused_with_what_to_do() {
    let mut s = project();
    let c = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "C", "height": 3000}));
    let b = made(&mut s, "beam", json!({"points": [[0, 5000], [6000, 5000]], "type": "B", "offset": 3000}));
    for (id, p, says) in [
        (c, json!({"slant": {"angle": 85}}), "80"),
        (c, json!({"slant": {"angle": -5}}), "0 to 80"),
        (c, json!({"slant": {"angle": 10, "base": "plumb"}}), "plumb"),
        (c, json!({"slant": {"angle": 10, "top": {"turn": 89}}}), "75"),
        (c, json!({"slant": {"lean": 10}}), "lean"),
        (c, json!({"slant": {"angle": 10, "to": [5, 5]}}), "not both"),
        (b, json!({"curve": {"bow": 400}}), "350"),
        (b, json!({"curve": {"bow": {"turn": 200, "upright": true}}}), "180"),
        (b, json!({"curve": {"start": "level"}}), "level"),
        (b, json!({"curve": {"bow": "left"}}), "bow"),
    ] {
        let mut q = p.clone();
        q["id"] = json!(id);
        let why = fails(&mut s, "modify", q);
        assert!(why.contains(says), "{p}: {why}");
    }
    assert!(fails(&mut s, "beam", json!({"points": [[0, 0], [100, 0]], "type": "B", "curve": {"bow": 180}})).contains("radius"));
    assert!(
        fails(&mut s, "beam", json!({"points": [[0, 0], [1000, 0], [2000, 0]], "type": "B", "curve": {"bow": 30}})).contains("2 points")
    );
    assert!(fails(&mut s, "strip_footing", json!({"points": [[0, 0], [1000, 0]], "curve": {"bow": 30}})).contains("beam"));
}

/// A finish marked new on a leaning column or a bowed beam is washed in a plan as an upright column's is.
#[test]
fn a_new_finish_on_a_shaped_member_is_marked_in_plan() {
    let mut s = project();
    let level = 100000;
    let column = made(&mut s, "structural_column", json!({"at": [0, 0], "type": "C", "height": 3000, "slant": {"angle": 15}}));
    let beam = made(&mut s, "beam", json!({"points": [[3000, 0], [9000, 0]], "type": "B", "offset": 1500, "curve": {"bow": 60}}));
    let marked = json!([{"function": "finish", "material": "Brick", "thickness": 20, "new": true}]);
    let last = s.model.phases.last().unwrap().clone();
    let over =
        json!({"name": "Compare", "new": "overridden", "existing": "by-category", "demolished": "overridden", "temporary": "overridden"});
    run(&mut s, "phase_filter", over);
    run(&mut s, "graphics", json!({"view": level, "phase": last, "phase_filter": "Compare"}));
    let washed = |s: &Session| {
        let view = View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 0.0, width: 1600, height: 1600 };
        let d = render::draw(&s.model, level, view);
        let wash = render::Rgb(((200u16 + 3 * 255) / 4) as u8, ((40u16 + 3 * 255) / 4) as u8, ((30u16 + 3 * 255) / 4) as u8);
        d.prims.iter().flat_map(|p| p.paint()).filter(|p| matches!(p, render::Prim::Fill { color, .. } if *color == wash)).count()
    };
    for id in [column, beam] {
        let before = washed(&s);
        run(&mut s, "member_composition", json!({"id": id, "phase": last, "side": "left", "layers": marked}));
        assert!(washed(&s) > before, "{id}");
    }
}

#[test]
#[ignore = "draws pictures to look at, where BIMCRAFT_SHOTS says"]
fn plan_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let mut s = project();
    run(
        &mut s,
        "type",
        json!({"category": "structural_column", "name": "Hammer", "segments": [
            {"width": 800, "depth": 800, "length": 500}, {"width": 300, "depth": 300, "length": 1200}, {"width": 600, "depth": 600}]}),
    );
    run(&mut s, "type", json!({"category": "structural_column", "name": "Steel", "profile": "HEB 300", "above_cut": "Dash Dot"}));
    run(&mut s, "type", json!({"category": "structural_column", "name": "Round", "width": 400, "round": true}));
    for (k, p) in [
        json!({"type": "C", "slant": {"angle": 30}}),
        json!({"type": "Steel", "slant": {"angle": 30, "toward": 20}}),
        json!({"type": "Round", "slant": {"angle": 40, "toward": -15}}),
        json!({"type": "Hammer"}),
        json!({"type": "Stack", "slant": {"angle": 30}}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut p = p;
        (p["at"], p["height"]) = (json!([0, 1500 * k]), json!(3000));
        made(&mut s, "structural_column", p);
    }
    made(&mut s, "beam", json!({"points": [[-3500, 0], [-3500, 6000]], "type": "B", "offset": 300, "end_offset": 3000}));
    let level = s.model.levels()[0].0;
    for (what, d) in [("plan", render::plan(&s.model, level, 1400, 1400)), ("ceiling", render::ceiling_plan(&s.model, level, 1400, 1400))] {
        std::fs::write(std::path::Path::new(&folder).join(format!("slant-{what}.png")), render::png(&d).unwrap()).unwrap();
    }
}
