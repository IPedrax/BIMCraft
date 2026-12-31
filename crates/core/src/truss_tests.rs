//! Trusses: a line from bearing to bearing whose pieces are worked out under the roof over it (`truss`). It follows its roof,
//! says what doesn't fit rather than refuse an edit, draws in plan, in 3D and in IFC, and is scheduled.

use serde_json::{Value, json};
use std::sync::Arc;

use crate::engine::Session;
use crate::framing::Role;
use crate::geom::{self, P2};
use crate::ids::Id;
use crate::model::{Element, Model};
use crate::truss::{Shape, Truss};
use crate::view3d::P3;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn err(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    match s.execute(id, &p) {
        Ok(r) => panic!("{id} {p} should have been refused, and did {r}"),
        Err(e) => {
            assert_eq!(*s.model, *before, "a refused {id} changes nothing");
            e
        }
    }
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap() as Id
}

fn truss(m: &Model, id: Id) -> &Truss {
    let Some(Element::Truss(t)) = m.elements.get(id) else { panic!("no truss {id}") };
    t
}

fn worked(s: &Session, id: Id) -> Shape {
    of(&s.model, id)
}

fn of(m: &Model, id: Id) -> Shape {
    let laid = crate::truss::worked(m, id).unwrap().as_ref().clone().unwrap_or_else(|e| panic!("truss {id}: {e}"));
    laid.places[0].shape.as_ref().clone()
}

fn why_not(s: &Session, id: Id) -> String {
    crate::truss::worked(&s.model, id).unwrap().as_ref().clone().expect_err("it can't be worked out")
}

fn element(s: &mut Session, id: Id) -> Value {
    let all = run(s, "elements", json!({"category": "truss"}))["elements"].as_array().unwrap().clone();
    all.into_iter().find(|e| e["id"].as_u64() == Some(id)).unwrap()
}

/// The same pieces, piece for piece.
fn alike(a: &Shape, b: &Shape) {
    assert_eq!(a.pieces.len(), b.pieces.len());
    for (p, q) in a.pieces.iter().zip(&b.pieces) {
        assert_eq!((&p.key, p.role, p.ring.len()), (&q.key, q.role, q.ring.len()));
        assert!(p.ring.iter().zip(&q.ring).all(|(x, y)| x.dist(*y) < 0.01), "{}: {:?} isn't {:?}", p.key, p.ring, q.ring);
    }
}

/// How many pieces of `role` there are.
fn count(x: &Shape, role: Role) -> usize {
    x.pieces.iter().filter(|p| p.role == role).count()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 0.02, "{a} isn't {b}");
}

/// No piece runs into another, nor over the roof's underside, nor under the bearing.
fn sound(x: &Shape) {
    let convex = |r: &[P2]| {
        let n = r.len();
        (0..n).all(|i| (r[(i + 1) % n] - r[i]).cross(r[(i + 2) % n] - r[(i + 1) % n]) > -1e-6)
    };
    for p in &x.pieces {
        assert!(geom::area(&p.ring) > 1.0, "{} is counter-clockwise: {:?}", p.key, p.ring);
        for q in &p.ring {
            assert!(q.1 <= x.outline.top_at(q.0) + 0.01, "{} is through its roof at {q:?}", p.key);
            assert!(q.1 >= x.outline.bearing - 0.01 || p.role == Role::TopChord, "{} is under its bearing at {q:?}", p.key);
        }
    }
    let mut keys: Vec<&str> = x.pieces.iter().map(|p| p.key.as_str()).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), x.pieces.len(), "each has a key of its own");
    for (i, a) in x.pieces.iter().enumerate() {
        for b in x.pieces.iter().skip(i + 1).filter(|b| convex(&b.ring)) {
            let mut left = a.ring.clone();
            for (p, q) in geom::ring_edges(&b.ring) {
                left = geom::clip(&left, |z| (q - p).cross(z - p));
            }
            assert!(left.len() < 3 || geom::area(&left).abs() < 1.0, "{} runs {:.1} mm² into {}", a.key, geom::area(&left), b.key);
        }
    }
}

/// An 8 by 6 m house of 200 walls centred on their lines, 3 m to Level 2, under a gable roof there at 30 degrees, its ridge
/// along x, its eaves and its gables 500 out from the walls' lines.
fn house() -> (Session, Id) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "height": 3000}));
    let roof = id_of(&run(
        &mut s,
        "roof",
        json!({"boundary": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]], "gables": [1, 3], "slope": 30, "level": "Level 2"}),
    ));
    (s, roof)
}

/// A roof of its own whose underside, across y from -500 to 6500, is `profile` over Level 2.
fn extruded(s: &mut Session, profile: Value) -> Id {
    id_of(&run(
        s,
        "roof",
        json!({"extrusion": {"line": [[0, -500], [0, 6500]], "profile": profile, "from": -8500, "to": 500}, "level": "Level 2"}),
    ))
}

fn across(s: &mut Session, more: Value) -> Id {
    let mut p = json!({"start": [4000, 0], "end": [4000, 6000]});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    id_of(&run(s, "truss", p))
}

#[test]
fn a_fink_takes_its_shape_from_the_gable_roof_over_it() {
    let (mut s, roof) = house();
    let r = run(&mut s, "truss", json!({"start": [4000, 20], "end": [4000, 5950], "on_walls": true, "mark": "T1"}));
    assert_eq!((&r["start"], &r["end"]), (&json!([4000.0, -100.0]), &json!([4000.0, 6100.0])), "to the walls' outside faces: {r}");
    assert_eq!((r["span"].as_f64(), r["offset"].as_f64(), r["attach_top"].as_u64()), (Some(6200.0), Some(0.0), Some(roof)), "{r}");
    assert_eq!(r["notes"], json!([]), "{r}");
    let id = id_of(&r);
    let x = worked(&s, id);
    sound(&x);
    assert_eq!([Role::TopChord, Role::BottomChord, Role::Web, Role::EndPost].map(|r| count(&x, r)), [2, 1, 4, 0]);
    // Its top is the roof's underside: at the eave, at the wall's face 400 in from it, and at the ridge.
    let tan = 30f64.to_radians().tan();
    let [a, b] = x.outline.overhangs();
    near(a, 400.0);
    near(b, 400.0);
    near(x.outline.top_at(-400.0), 3000.0);
    near(x.outline.heels()[0], 400.0 * tan);
    near(x.outline.height(), 3500.0 * tan);
    // What it is made of, longest first: 2 rafters' worth, one bottom chord and two pairs of webs.
    let e = element(&mut s, id);
    assert_eq!(e["cut_list"].as_array().unwrap().iter().map(|c| c["count"].as_u64().unwrap()).collect::<Vec<_>>(), [2, 1, 2, 2], "{e}");
    assert_eq!((e["length"].as_f64(), e["mark"].as_str(), e["slopes"].clone()), (Some(6200.0), Some("T1"), json!([30.0, -30.0])), "{e}");
}

#[test]
fn a_truss_follows_its_roof_and_every_edit_leaves_it_worked_out_again() {
    let (mut s, roof) = house();
    let id = across(&mut s, json!({"on_walls": true}));
    let before = crate::truss::worked(&s.model, id).unwrap();
    // An edit beside it leaves the very same one: nothing is worked out again.
    run(&mut s, "wall", json!({"points": [[20000, 0], [22000, 0]]}));
    assert!(Arc::ptr_eq(&before, &crate::truss::worked(&s.model, id).unwrap()), "kept through an edit elsewhere");
    let r = run(&mut s, "modify", json!({"id": roof, "slope": 45}));
    assert!(r.get("trusses").is_none(), "nothing to say of it: {r}");
    let x = worked(&s, id);
    sound(&x);
    near(x.outline.height(), 3500.0);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(worked(&s, id), before.as_ref().as_ref().unwrap().places[0].shape.as_ref().clone());
    // Its type's chords deeper.
    let t = run(&mut s, "type", json!({"category": "truss", "name": "Fink 2x4", "top_chord": {"depth": 140}}));
    assert_eq!((t["type"]["top_chord"]["depth"].as_f64(), t["type"]["top_chord"].get("size")), (Some(140.0), None), "no longer a 2x4: {t}");
    let x = worked(&s, id);
    sound(&x);
    near(x.outline.drop_at(0.0), 140.0 / 30f64.to_radians().cos());
}

/// A hip roof of 30 degrees over an `x` by 6 m house, 500 out from it all round.
fn hip(x: f64) -> Session {
    let mut s = Session::new();
    let edge = json!([[-500, -500], [x + 500.0, -500], [x + 500.0, 6500], [-500, 6500]]);
    run(&mut s, "roof", json!({"boundary": edge, "slope": 30, "level": "Level 2"}));
    s
}

#[test]
fn through_a_hip_roofs_peak_or_a_hair_off_it_a_truss_has_its_two_slopes() {
    let peak = 3500.0 * 30f64.to_radians().tan();
    // The middle of a pyramid, and each end of a long roof's ridge, where its last common truss stands.
    for (long, x) in [(6000.0, 3000.0), (12000.0, 3000.0), (12000.0, 9000.0), (12000.0, 6000.0)] {
        let mut s = hip(long);
        for off in [0.0, 0.004, 0.4, -0.4, 1.0, -1.0, 20.0, -20.0] {
            let r = run(&mut s, "truss", json!({"start": [x + off, 0], "end": [x + off, 6000]}));
            assert_eq!(r["notes"], json!([]), "{long} at {x} and {off}: {r}");
            let shape = worked(&s, id_of(&r));
            sound(&shape);
            assert_eq!((count(&shape, Role::Web), shape.outline.top.len()), (4, 3), "{long} at {x} and {off}: {:?}", shape.outline.top);
            let height = shape.outline.height();
            assert!(height <= peak + 0.02 && height > peak - f64::abs(off) - 0.02, "{long} at {x} and {off}: {height} of {peak}");
            assert_eq!(shape.outline.overhangs().map(f64::round), [500.0, 500.0]);
        }
    }
}

#[test]
fn along_a_ridge_a_truss_goes_up_one_hip_end_level_and_down_the_other() {
    let mut s = hip(12000.0);
    let r = run(&mut s, "truss", json!({"start": [0, 3000], "end": [12000, 3000]}));
    let x = worked(&s, id_of(&r));
    sound(&x);
    let slopes: Vec<f64> = x.outline.slopes().into_iter().map(f64::round).collect();
    assert_eq!(slopes, [30.0, 0.0, -30.0], "{:?}", x.outline.top);
    assert!(x.notes.iter().any(|n| n.contains("no peak")), "{:?}", x.notes);
}

#[test]
fn an_end_past_a_wall_is_not_on_it_and_one_on_an_inside_wall_has_no_tail() {
    let (mut s, _) = house();
    // In line with the house's walls, 12 m off it: on nothing, at the height it is drawn at.
    let r = run(&mut s, "truss", json!({"start": [20000, 0], "end": [20000, 6000], "level": "Level 1", "on_walls": true}));
    assert_eq!((&r["start"], &r["end"], r["offset"].as_f64()), (&json!([20000.0, 0.0]), &json!([20000.0, 6000.0]), Some(0.0)), "{r}");
    run(&mut s, "wall", json!({"points": [[0, 3500], [8000, 3500]], "height": 3000, "level": "Level 1"}));
    let id = id_of(&run(&mut s, "truss", json!({"start": [4000, 0], "end": [4000, 3500], "on_walls": true})));
    let x = worked(&s, id);
    sound(&x);
    assert_eq!(x.outline.overhangs().map(f64::round), [400.0, 0.0], "to the eave, and none past the inside wall");
    assert_eq!((truss(&s.model, id).overhang_start, truss(&s.model, id).overhang_end), (None, Some(0.0)));
    // What it has is told apart from what was asked of it.
    let e = element(&mut s, id);
    assert!(e["overhang_start"].is_null() && e["overhang_end"].as_f64() == Some(0.0), "{e}");
    assert_eq!((e["tail_start"].as_f64().map(f64::round), e["tail_end"].as_f64()), (Some(400.0), Some(0.0)), "{e}");
    // Asked for, it has one; asked for none in particular, it goes on to the edge.
    run(&mut s, "modify", json!({"id": id, "overhang_end": 250}));
    assert_eq!(worked(&s, id).outline.overhangs().map(f64::round), [400.0, 250.0]);
    run(&mut s, "modify", json!({"id": id, "overhang_end": null, "overhang_start": 0}));
    assert_eq!(worked(&s, id).outline.overhangs().map(f64::round), [0.0, 2900.0]);
}

#[test]
fn on_walls_attached_to_its_roof_it_bears_where_they_would_end_unattached() {
    let (mut s, roof) = house();
    let walls: Vec<Id> = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).collect();
    for id in walls {
        run(&mut s, "modify", json!({"id": id, "attach_top": roof}));
    }
    let r = run(&mut s, "truss", json!({"start": [4000, 0], "end": [4000, 6000], "level": "Level 1", "on_walls": true}));
    assert_eq!(r["offset"].as_f64(), Some(3000.0), "{r}");
    assert_eq!(r["notes"], json!([]), "{r}");
}

#[test]
fn a_roof_too_low_for_it_is_never_refused_and_the_reply_says_which_truss() {
    let (mut s, roof) = house();
    let id = across(&mut s, json!({"on_walls": true}));
    let r = run(&mut s, "modify", json!({"id": roof, "offset": -200}));
    let note = r["trusses"][0]["note"].as_str().unwrap();
    assert!(note.contains("its heel at its start is 31 mm") && note.contains("by 72 mm"), "31 of the 103 its chord takes: {note}");
    sound(&worked(&s, id));
    let r = run(&mut s, "modify", json!({"id": roof, "offset": -250}));
    assert_eq!(r["trusses"][0]["id"].as_u64(), Some(id), "{r}");
    let note = r["trusses"][0]["note"].as_str().unwrap();
    assert!(
        note.contains("no heel at its start") && note.contains("19 mm under its bearing") && note.contains("by 122 mm"),
        "250 less the 231 it had: {note}"
    );
    sound(&worked(&s, id));
    // Another command says nothing of it again.
    let r = run(&mut s, "wall", json!({"points": [[20000, 0], [22000, 0]]}));
    assert!(r.get("trusses").is_none(), "{r}");
    // So low that the roof is under its bearing at the ridge: it isn't drawn, its line is still there, and it comes back.
    let r = run(&mut s, "modify", json!({"id": roof, "offset": -2500}));
    assert_eq!(r["trusses"][0]["id"].as_u64(), Some(id), "{r}");
    assert!(why_not(&s, id).contains("raise the roof or lower the truss"));
    assert!(element(&mut s, id)["note"].as_str().unwrap().contains("raise the roof"));
    run(&mut s, "modify", json!({"id": roof, "offset": 0}));
    assert!(worked(&s, id).notes.is_empty());
    // Off the roof's side: said, and drawn when it is back.
    let r = run(&mut s, "move", json!({"ids": [id], "by": [0, 3000]}));
    assert!(r["trusses"][0]["note"].as_str().unwrap().contains("doesn't cover it"), "{r}");
}

/// The family a new project has for `layout`, as a file of format 76 called it.
fn family(layout: &str) -> &'static str {
    crate::truss::starters::LAYOUTS.iter().find(|(l, _)| *l == layout).unwrap().1
}

/// Where the webs of `layout` went, foot and head along the truss, by the rules the program had before truss families drew them.
fn before_families(layout: &str, panel: f64, o: &crate::truss::Outline, posts: [Option<f64>; 2]) -> Vec<[f64; 2]> {
    let span = o.span;
    let breaks: Vec<f64> = o.top.iter().map(|q| q.0).filter(|s| *s > 1.0 && *s < span - 1.0).collect();
    match (layout, breaks.as_slice()) {
        ("king_post", [p]) => return vec![[*p; 2]],
        ("fink", [p]) => {
            let (b0, b1) = (p * 2.0 / 3.0, p + (span - p) / 3.0);
            return vec![[b0, p / 2.0], [b0, *p], [b1, *p], [b1, (p + span) / 2.0]];
        }
        _ => {}
    }
    let mut at = vec![posts[0].unwrap_or(0.0)];
    for to in breaks.iter().copied().chain([posts[1].unwrap_or(span)]) {
        let from = *at.last().unwrap();
        let n = ((to - from) / panel - 1e-6).ceil().max(1.0);
        at.extend((1..=n as usize).map(|k| from + (to - from) / n * k as f64));
    }
    let n = at.len();
    let meets = |i: usize| (i > 0 || posts[0].is_some()) && (i + 1 < n || posts[1].is_some());
    let mut webs = Vec::new();
    for i in 0..n - 1 {
        let (a, b) = (at[i], at[i + 1]);
        if i > 0 {
            webs.push([a, a]);
        }
        let rise = o.top_at(b) - o.top_at(a);
        let level = rise.abs() <= 1.0;
        let onward = if level { (a + b) / 2.0 <= span / 2.0 } else { rise > 0.0 };
        let (outer, inner) = if onward { ((i, a), (i + 1, b)) } else { ((i + 1, b), (i, a)) };
        let (foot, head) = if (layout == "howe") != level { (inner, outer) } else { (outer, inner) };
        if meets(foot.0) && meets(head.0) {
            webs.push([foot.1, head.1]);
        }
    }
    webs
}

#[test]
fn the_ready_made_families_draw_what_the_layouts_before_them_did_under_every_roof_with_a_peak() {
    // Each roof's underside, whether it has a peak, and how many webs a Fink and a king post have under it.
    let shapes = [
        ("a gable", json!([[0, 0], [3500, 2000], [7000, 0]]), true, [4, 1]),
        ("two slopes, the ridge off the middle", json!([[0, 0], [2000, 1600], [7000, 0]]), true, [4, 1]),
        // Half a Fink, its V to the high end; a king post is the post there.
        ("one slope", json!([[0, 0], [7000, 1500]]), false, [2, 0]),
        ("flat", json!([[0, 900], [7000, 900]]), false, [4, 1]),
        ("two slopes with a flat top", json!([[0, 0], [2500, 1400], [4500, 1400], [7000, 0]]), false, [4, 1]),
        ("a gambrel", json!([[0, 0], [1200, 1500], [3500, 2300], [5800, 1500], [7000, 0]]), true, [4, 1]),
        ("a butterfly", json!([[0, 1500], [3500, 700], [7000, 1500]]), true, [0, 0]),
    ];
    for (what, profile, peaked, [fink, king]) in shapes {
        let mut s = Session::new();
        let bends = profile.as_array().unwrap().len() - 2;
        let roof = extruded(&mut s, profile);
        for layout in ["king_post", "fink", "howe", "pratt"] {
            run(&mut s, "type", json!({"category": "truss", "name": layout, "family": family(layout), "panel": 1500}));
            let r = run(&mut s, "truss", json!({"start": [4000, 0], "end": [4000, 6000], "type": layout, "offset": 0}));
            let id = id_of(&r);
            let x = worked(&s, id);
            assert_eq!(r["attach_top"].as_u64(), Some(roof));
            sound(&x);
            let repeats = matches!(layout, "howe" | "pratt");
            let webs = count(&x, Role::Web);
            match (what, layout) {
                ("a butterfly", _) => assert_eq!(webs, 0),
                (_, "fink") => assert_eq!(webs, fink, "a Fink under {what}: {:?}", x.notes),
                (_, "king_post") => assert_eq!(webs, king, "a king post under {what}: {:?}", x.notes),
                _ => assert!(webs > 2, "{layout} under {what}"),
            }
            let quiet = what != "a butterfly" && (repeats || peaked);
            assert_eq!(x.notes.is_empty(), quiet, "{layout} under {what} says when it isn't as asked: {:?}", x.notes);
            if what == "a butterfly" || !repeats && bends != 1 {
                continue;
            }
            let ty = &s.model.types.truss[layout];
            let laid = crate::truss::layout::lay(ty, &s.model.families[&ty.family], &x.outline);
            let post = |key: &str| laid.bars.iter().find(|b| b.key == key).map(|b| b.from.0);
            let posts = [post("end_post/s"), post("end_post/e")].map(|p| p.or(None));
            let mut was = before_families(layout, ty.panel, &x.outline, posts);
            let mut now: Vec<[f64; 2]> = laid.bars.iter().filter(|b| b.role == Role::Web).map(|b| [b.from.0, b.to.0]).collect();
            for webs in [&mut was, &mut now] {
                webs.sort_by(|a, b| (a[0] + a[1], a[0]).partial_cmp(&(b[0] + b[1], b[0])).unwrap());
            }
            assert_eq!(was.len(), now.len(), "{layout} under {what}: {was:?} then {now:?}");
            assert!(
                was.iter().zip(&now).all(|(a, b)| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01),
                "{layout} under {what}: {was:?} then {now:?}"
            );
        }
    }
}

#[test]
fn a_family_of_ones_own_draws_a_trusss_webs_and_its_edits_reach_its_trusses_alone() {
    let (mut s, _) = house();
    // A Warren: each panel a V, no verticals.
    let warren = json!({"name": "Warren", "category": "truss", "webs": [
        {"bottom": 0, "top": "Panel / 2", "repeat": true},
        {"bottom": "Panel", "top": "Panel / 2", "repeat": true}
    ]});
    run(&mut s, "family", warren);
    let f = &s.model.families["Warren"];
    assert_eq!(f.parameters.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Span", "Peak", "Height", "Panel"], "given to it");
    assert!(f.webs.iter().all(|w| w.id != 0 && !w.guid.is_nil()));
    let first = f.webs[0].guid;
    run(&mut s, "type", json!({"category": "truss", "name": "Warren 2x4", "family": "Warren", "panel": 1700}));
    assert_eq!(s.model.types.truss["Warren 2x4"].family_type, "Standard", "its own type, not the Fink's");
    let own = across(&mut s, json!({"on_walls": true, "type": "Warren 2x4"}));
    let fink = id_of(&run(&mut s, "truss", json!({"start": [6000, 0], "end": [6000, 6000], "on_walls": true})));
    let x = worked(&s, own);
    sound(&x);
    // Two panels a side, a V in each but for the web into each heel.
    assert_eq!(count(&x, Role::Web), 6, "{:?}", x.pieces.iter().map(|p| &p.key).collect::<Vec<_>>());
    assert_eq!(element(&mut s, own)["family"], "Warren");
    // A web more keeps every other's key.
    let keys = |x: &Shape| x.pieces.iter().map(|p| p.key.clone()).collect::<std::collections::BTreeSet<_>>();
    let was = crate::truss::worked(&s.model, fink).unwrap();
    let mut webs = serde_json::to_value(&s.model.families["Warren"].webs).unwrap();
    webs.as_array_mut().unwrap().insert(0, json!({"bottom": "Panel / 2", "top": "Panel / 2", "repeat": true}));
    run(&mut s, "family", json!({"name": "Warren", "webs": webs}));
    let y = worked(&s, own);
    assert_eq!(count(&y, Role::Web), 10);
    assert!(keys(&x).is_subset(&keys(&y)), "{:?} in {:?}", keys(&x), keys(&y));
    assert!(std::sync::Arc::ptr_eq(&was, &crate::truss::worked(&s.model, fink).unwrap()), "the Fink isn't worked out again");
    // One web moved by its GUID.
    run(&mut s, "family", json!({"name": "Warren", "web": {"guid": first, "bottom": "Panel / 4"}}));
    assert_ne!(worked(&s, own), y);
    // The first taken out, given as the command's words alone: each other keeps the GUID it had.
    let kept: Vec<crate::ids::Guid> = s.model.families["Warren"].webs[1..].iter().map(|w| w.guid).collect();
    let mut webs = serde_json::to_value(&s.model.families["Warren"].webs).unwrap();
    let first_out = webs.as_array_mut().unwrap();
    let out = first_out.remove(0);
    for w in &mut *first_out {
        w.as_object_mut().unwrap().retain(|k, _| k != "id" && k != "guid");
    }
    run(&mut s, "family", json!({"name": "Warren", "webs": webs}));
    assert_eq!(s.model.families["Warren"].webs.iter().map(|w| w.guid).collect::<Vec<_>>(), kept);
    let mut back = webs;
    back.as_array_mut().unwrap().insert(0, json!({"bottom": out["bottom"], "top": out["top"], "repeat": true}));
    run(&mut s, "family", json!({"name": "Warren", "webs": back}));
    assert_eq!(s.model.families["Warren"].webs[1..].iter().map(|w| w.guid).collect::<Vec<_>>(), kept);
    // Renamed, its type follows; in use, it can't go.
    run(&mut s, "family", json!({"name": "Warren", "rename": "Zigzag"}));
    assert_eq!(s.model.types.truss["Warren 2x4"].family, "Zigzag");
    let e = err(&mut s, "family", json!({"name": "Zigzag", "delete": true}));
    assert!(e.contains("Warren 2x4"), "{e}");
    let back = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert_eq!((back.0.families["Zigzag"].webs.len(), back.1), (3, vec![]));
    alike(&of(&back.0, own), &worked(&s, own));
}

#[test]
fn a_web_that_has_no_place_in_a_truss_is_left_out_with_a_note_and_a_family_that_makes_no_sense_is_refused() {
    let (mut s, _) = house();
    // 5 m along is on the 7.2 m truss it is drawn against, and off a 3 m one.
    let webs = json!([{"bottom": "Peak", "top": "Peak"}, {"bottom": 5000, "top": "Peak"}]);
    run(&mut s, "family", json!({"name": "Mine", "category": "truss", "webs": webs}));
    run(&mut s, "type", json!({"category": "truss", "name": "Mine", "family": "Mine"}));
    let long = across(&mut s, json!({"on_walls": true, "type": "Mine"}));
    assert_eq!((count(&worked(&s, long), Role::Web), worked(&s, long).notes.len()), (2, 0));
    let short =
        id_of(&run(&mut s, "truss", json!({"start": [20000, 0], "end": [20000, 3000], "type": "Mine", "height": 900, "level": "Level 1"})));
    let x = worked(&s, short);
    assert_eq!(count(&x, Role::Web), 1);
    assert!(x.notes.iter().any(|n| n.contains("web 2's foot") && n.contains("5000 mm")), "{:?}", x.notes);
    let family = |more: Value| {
        let mut p = json!({"name": "Bad", "category": "truss", "webs": []});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        p
    };
    let span = |formula: &str| json!([{"name": "Span", "kind": "length", "value": 6000, "formula": formula}]);
    let form = json!([{"profile": [[0, 0], [100, 0], [100, 100]], "from": 0, "to": 100, "material": ""}]);
    for (p, says) in [
        (family(json!({"webs": [{"bottom": 9000, "top": 0}]})), "web 1's foot"),
        (family(json!({"webs": [{"bottom": 0, "top": "Peak / 0"}]})), "web 1's head"),
        (family(json!({"webs": [{"bottom": 0, "top": "Middle"}]})), "Middle"),
        (family(json!({"webs": [{"bottom": 0}]})), "top"),
        (family(json!({"webs": vec![json!({"bottom": 0, "top": 0}); 201]})), "200"),
        (family(json!({"parameters": span("Peak * 2")})), "the truss sets it"),
        (family(json!({"parameters": [{"name": "Height", "kind": "length", "value": 0}]})), "`Height`"),
        (family(json!({"parameters": [{"name": "Peak", "kind": "length", "value": 9000}]})), "`Peak` from 0"),
        (family(json!({"forms": form})), "forms"),
        (json!({"name": "Bad", "category": "generic", "types": {"T": {}}, "webs": [{"bottom": 0, "top": 0}]}), "only a truss family"),
        (json!({"name": "Mine", "delete_parameter": ["Panel"]}), "Panel"),
    ] {
        let e = err(&mut s, "family", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
    for (p, says) in [
        (json!({"category": "truss", "name": "Mine", "family": "Warren"}), "Warren"),
        (json!({"category": "truss", "name": "Mine", "family": "Table"}), "isn't a truss family"),
        (json!({"category": "truss", "name": "Mine", "family_type": "Tall"}), "Tall"),
    ] {
        let e = err(&mut s, "type", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
    let e = err(&mut s, "component", json!({"family": "Mine", "at": [0, 0]}));
    assert!(e.contains("truss"), "{e}");
}

#[test]
fn a_file_from_before_truss_families_has_its_layouts_as_families() {
    let (mut s, _) = house();
    run(&mut s, "type", json!({"category": "truss", "name": "H", "family": "Howe Truss", "panel": 1500}));
    let ids = [across(&mut s, json!({"on_walls": true})), across(&mut s, json!({"on_walls": true, "type": "H"}))];
    let mut v = serde_json::to_value(&*s.model).unwrap();
    v["format"] = json!(76);
    for (ty, layout) in [("Fink 2x4", "fink"), ("H", "howe")] {
        let t = v["types"]["truss"][ty].as_object_mut().unwrap();
        assert!(t.remove("family").is_some() && t.remove("family_type").is_some() && !t.contains_key("layout"));
        t.insert("layout".into(), json!(layout));
    }
    // Its project had another family of the name.
    let table = v["families"]["Table"].clone();
    for (_, name) in crate::truss::starters::LAYOUTS {
        v["families"].as_object_mut().unwrap().remove(name);
    }
    v["families"]["Howe Truss"] = table;
    let (m, left_out) = Model::read(&v.to_string()).unwrap();
    assert_eq!(left_out, Vec::<String>::new());
    assert_eq!((m.types.truss["Fink 2x4"].family.as_str(), m.types.truss["H"].family.as_str()), ("Fink Truss", "Howe Truss 2"));
    // All four are there to choose from, as in a new project, though its types named two layouts.
    assert_eq!(m.families.values().filter(|f| f.is_truss()).count(), 4);
    m.check().unwrap();
    for id in ids {
        let (was, now) = (worked(&s, id), of(&m, id));
        let rings = |x: &Shape| x.pieces.iter().map(|p| p.ring.clone()).collect::<Vec<_>>();
        assert_eq!(rings(&was), rings(&now));
    }
}

#[test]
fn howe_diagonals_push_and_pratt_diagonals_pull() {
    let mut s = Session::new();
    extruded(&mut s, json!([[0, 0], [3500, 2000], [7000, 0]]));
    for (layout, down_to_the_middle) in [("howe", true), ("pratt", false)] {
        run(&mut s, "type", json!({"category": "truss", "name": layout, "family": family(layout), "panel": 1000}));
        let id = across(&mut s, json!({"type": layout, "offset": 0}));
        let x = worked(&s, id);
        // A web is given from its foot to its head.
        let slanted: Vec<[P2; 2]> =
            x.pieces.iter().filter(|p| p.role == Role::Web && (p.axis[0].0 - p.axis[1].0).abs() > 1.0).map(|p| p.axis).collect();
        assert!(slanted.len() >= 4, "{layout}: {slanted:?}");
        for [foot, head] in slanted {
            let foot_inside = (foot.0 - 3000.0).abs() < (head.0 - 3000.0).abs();
            assert_eq!(foot_inside, down_to_the_middle, "{layout}: {foot:?} to {head:?}");
        }
    }
}

#[test]
fn a_piece_by_a_bearing_keeps_its_key_when_the_truss_grows() {
    let mut s = Session::new();
    extruded(&mut s, json!([[0, 1200], [7000, 1200]]));
    run(&mut s, "type", json!({"category": "truss", "name": "P", "family": "Pratt Truss", "panel": 1000}));
    let id = across(&mut s, json!({"type": "P", "offset": 0}));
    // The diagonal's, the panel by each bearing.
    let guid = s.model.families["Pratt Truss"].webs[2].guid;
    let ends = |x: &Shape| {
        let at = |key: String| x.pieces.iter().find(|p| p.key == key).map(|p| p.axis).unwrap_or_else(|| panic!("no {key}"));
        [at(format!("web/{guid}/s0"))[0].0, x.outline.span - at(format!("web/{guid}/e0"))[0].0]
    };
    let x = worked(&s, id);
    let (was, n) = (ends(&x), count(&x, Role::Web));
    run(&mut s, "modify", json!({"id": id, "start": [4000, -400], "end": [4000, 6400]}));
    let x = worked(&s, id);
    assert!(count(&x, Role::Web) > n);
    for (a, b) in was.into_iter().zip(ends(&x)) {
        assert!((a - b).abs() < 100.0, "the first web is still the one by the bearing: {a} and {b}");
    }
}

#[test]
fn a_truss_on_no_roof_is_a_gable_as_high_as_it_is_told() {
    let mut s = Session::new();
    let id = across(&mut s, json!({"height": 1500, "overhang_start": 300, "overhang_end": 600, "level": "Level 1", "offset": 2700}));
    let x = worked(&s, id);
    sound(&x);
    near(x.outline.height(), 1500.0);
    near(x.outline.under_at(0.0), 2700.0);
    near(x.outline.under_at(6000.0), 2700.0);
    let [a, b] = x.outline.overhangs();
    near(a, 300.0);
    near(b, 600.0);
    // Left out, a quarter of its span: 6 in 12.
    let id = across(&mut s, json!({}));
    assert_eq!(truss(&s.model, id).height, 1500.0);
}

#[test]
fn a_truss_whose_roof_goes_stands_as_it_stood() {
    let (mut s, roof) = house();
    let id = across(&mut s, json!({"on_walls": true}));
    let was = worked(&s, id);
    let detached = |s: &Session| {
        let (t, x) = (truss(&s.model, id), worked(s, id));
        assert_eq!(t.attach_top, None);
        near(x.outline.height(), (was.outline.height() * 100.0).round() / 100.0);
        assert_eq!(x.outline.overhangs().map(f64::round), was.outline.overhangs().map(f64::round));
        assert_eq!(x.outline.bearing, was.outline.bearing);
        sound(&x);
    };
    run(&mut s, "modify", json!({"id": id, "attach_top": null}));
    detached(&s);
    run(&mut s, "undo", json!({}));
    assert_eq!(worked(&s, id), was);
    run(&mut s, "delete", json!({"ids": [roof]}));
    detached(&s);
    run(&mut s, "undo", json!({}));
    assert_eq!(worked(&s, id), was);
}

#[test]
fn plies_stand_side_by_side_about_the_line_as_closed_solids() {
    let (mut s, _) = house();
    let id = across(&mut s, json!({"on_walls": true, "plies": 3}));
    let (t, x) = (truss(&s.model, id).clone(), worked(&s, id));
    let ty = &s.model.types.truss[&t.type_name];
    let solids = crate::truss::solids(ty, &t, &x);
    assert_eq!(solids.len(), 3 * x.pieces.len());
    let volume = |tris: &[[P3; 3]]| {
        let v = |[a, b, c]: &[P3; 3]| {
            a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
        };
        tris.iter().map(v).sum::<f64>() / 6.0
    };
    let whole: f64 = solids.iter().map(|(_, tris)| volume(tris)).sum();
    let drawn = crate::truss::volume(ty, &t, &[crate::truss::Alike { shape: &x, numbers: vec![1] }]);
    assert!((whole / drawn - 1.0).abs() < 1e-6, "closed, facing out: {whole} of {drawn} mm³");
    let xs: Vec<f64> = solids.iter().flat_map(|(_, tris)| tris.iter().flatten().map(|p| p[0])).collect();
    let (lo, hi) = xs.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    near(lo, 4000.0 - 57.0);
    near(hi, 4000.0 + 57.0);
    let e = element(&mut s, id);
    assert!(e["weight_kg"].as_f64().unwrap() > 0.0, "the project's timber has a density: {e}");
}

#[test]
fn copies_mirrors_and_moves_go_with_their_line_and_a_copy_with_its_roof_to_the_roofs_copy() {
    let (mut s, roof) = house();
    let id = across(&mut s, json!({"on_walls": true}));
    run(&mut s, "move", json!({"ids": [id], "by": [600, 0]}));
    assert_eq!(truss(&s.model, id).start, P2(4600.0, -100.0));
    let r = run(&mut s, "copy", json!({"ids": [id, roof], "by": [20000, 0]}));
    let copies: Vec<Id> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    let copy = *copies.iter().find(|c| matches!(s.model.elements.get(**c), Some(Element::Truss(_)))).unwrap();
    let other = *copies.iter().find(|c| matches!(s.model.elements.get(**c), Some(Element::Roof(_)))).unwrap();
    assert_eq!(truss(&s.model, copy).attach_top, Some(s.model.guid(other)));
    alike(&worked(&s, copy), &worked(&s, id));
    // By itself it is on the same roof, wherever it goes under it.
    let r = run(&mut s, "copy", json!({"ids": [id], "by": [600, 0]}));
    let copy = r["ids"][0].as_u64().unwrap();
    assert_eq!(truss(&s.model, copy).attach_top, Some(s.model.guid(roof)));
    // Another level under it, where it stands.
    run(&mut s, "change_level", json!({"ids": [copy], "level": "Level 1"}));
    assert_eq!(truss(&s.model, copy).offset, 3000.0);
    alike(&worked(&s, copy), &worked(&s, id));
}

#[test]
fn a_truss_is_drawn_in_plan_and_in_3d_is_written_to_ifc_scheduled_and_read_again() {
    let (mut s, roof) = house();
    let before = crate::view3d::solids(&s.model).len();
    let id = across(&mut s, json!({"on_walls": true, "mark": "T1", "plies": 2}));
    assert_eq!(crate::view3d::solids(&s.model).len(), before + 2 * 7, "a mesh a piece");
    let plan = |s: &Session, level: usize| {
        let view = crate::render::View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1200, height: 900 };
        let d = crate::render::draw(&s.model, s.model.levels()[level].0, view);
        let mine = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id));
        mine.filter_map(|(p, _)| if let crate::render::Prim::Line { dash, .. } = p { Some(dash.is_some()) } else { None })
            .collect::<Vec<_>>()
    };
    // Fine, as plans are: as wide as each ply is. Solid where the plan's cut goes through its roof.
    assert_eq!(plan(&s, 1), [false; 2], "a rectangle a ply");
    assert_eq!(plan(&s, 0), Vec::<bool>::new(), "nothing on the plan of the storey under it");
    run(&mut s, "detail", json!({"view": "Level 2", "detail": "coarse"}));
    assert_eq!(plan(&s, 1), [false; 4], "a line a ply, and a tick at each bearing");
    let level = s.model.levels()[1].0;
    run(&mut s, "modify", json!({"id": level, "view_range": {"cut": 5000, "top": 6000}}));
    assert_eq!(plan(&s, 1), [true, true, false, false], "hidden under its roof, seen from over it: dashed, but for the ticks");
    run(&mut s, "graphics", json!({"view": "Level 2", "hide": ["roof"]}));
    assert_eq!(plan(&s, 1), [false; 4], "solid with the roof hidden");
    // Cut across, each ply's chords are shapes of its own; seen along, it is in the section's picture, picked from there.
    let cut = id_of(&run(&mut s, "section", json!({"start": [9000, 1000], "end": [-1000, 1000]})));
    let seen = crate::render::section(&s.model, cut, crate::render::section_fit(&s.model, cut, 1200, 900));
    assert!(seen.owners.iter().filter(|o| **o == Some(id)).count() >= 4, "two chords a ply are cut");
    let along = id_of(&run(&mut s, "section", json!({"start": [5000, -1000], "end": [5000, 7000]})));
    let (work, view) = (crate::render::SectionWork::new_for_view(&s.model, along), crate::render::section_fit(&s.model, along, 1200, 900));
    let mut at = (0..1200).step_by(8).flat_map(|x| (0..900).step_by(8).map(move |y| (f64::from(x), f64::from(y))));
    assert!(at.any(|p| crate::render::section_pick_all(&s.model, &work, along, view, p).iter().any(|c| c.id == id)), "picked");
    let ifc = crate::ifc::export(&s.model);
    let of =
        |class: &str| ifc.lines().filter(|l| l.contains(&format!("={class}(")) || l.contains(&format!("= {class}("))).collect::<Vec<_>>();
    let whole = of("IFCELEMENTASSEMBLY");
    assert_eq!(whole.len(), 1);
    assert!(whole[0].contains(".TRUSS.") && whole[0].contains(&format!("'{id}'")), "{whole:?}");
    let pieces = of("IFCMEMBER");
    assert_eq!((pieces.len(), pieces.iter().filter(|l| l.contains(".CHORD.")).count()), (14, 6));
    assert!(pieces.iter().any(|l| l.contains("'web 1'")) && !ifc.contains("'web/"), "a web's tag is its number: {pieces:?}");
    let ent = whole[0].split('=').next().unwrap().trim();
    let parts = of("IFCRELAGGREGATES").into_iter().find(|l| l.contains(&format!(",{ent},("))).expect("its pieces are its parts");
    assert_eq!(parts.matches('#').count(), 1 + 1 + 14, "{parts}");
    let fields = ["Mark", "Type", "Span", "Truss Height", "Plies", "Overhang at Start", "Heel at End", "Truss Notes"];
    let r = run(&mut s, "schedule", json!({"name": "Trusses", "category": "truss", "fields": fields})).to_string();
    assert!(r.contains("T1") && r.contains("Fink 2x4") && r.contains("6200"), "{r}");
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!((back.elements.get(id), &back.types.truss), (s.model.elements.get(id), &s.model.types.truss));
    let _ = roof;
}

#[test]
fn what_cannot_be_a_truss_is_refused_with_what_to_fix() {
    let (mut s, roof) = house();
    let line = json!({"start": [4000, 0], "end": [4000, 6000]});
    let with = |k: &str, v: Value| {
        let mut p = line.clone();
        p[k] = v;
        p
    };
    for (p, says) in [
        (json!({"start": [0, 0]}), "`end`"),
        (json!({"start": [0, 0], "end": [100, 0]}), "300 mm or longer"),
        (with("type", json!("Nope")), "no truss type"),
        (with("plies", json!(0)), "1 to 12"),
        (with("plies", json!(1.5)), "1 to 12"),
        (with("height", json!(-1)), "more than 0"),
        (with("overhang_start", json!(-5)), "0 to 100000"),
        (with("overhang_end", json!("far")), "overhang_end"),
        (with("overhang", json!([5, 5])), "overhang"),
        (with("height", json!(1e8)), "up to 100000"),
        (with("attach_top", json!(100000)), "isn't a roof"),
        (with("colour", json!("red")), "colour"),
    ] {
        let e = err(&mut s, "truss", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
    for (p, says) in [
        (json!({"layout": "fink"}), "layout"),
        (json!({"panel": 5}), "300 to 20000"),
        (json!({"web": {"width": 0}}), "10 to 1000"),
        (json!({"web": {"wide": 5}}), "wide"),
        (json!({"web": {"material": "Unobtainium"}}), "Unobtainium"),
        (json!({"web": 5}), "a section"),
    ] {
        let mut q = p.clone();
        (q["category"], q["name"]) = (json!("truss"), json!("T"));
        let e = err(&mut s, "type", q);
        assert!(e.contains(says), "{p}: {e}");
    }
    let id = id_of(&run(&mut s, "truss", line));
    err(&mut s, "modify", json!({"id": id, "attach_top": id}));
    assert!(err(&mut s, "modify", json!({"id": id, "plies": 1.5})).contains("whole number"));
    run(&mut s, "modify", json!({"id": id, "plies": 2.0}));
    assert_eq!(truss(&s.model, id).plies, 2);
    assert!(err(&mut s, "create_group", json!({"ids": [id, roof], "name": "G"})).contains("truss"));
}

#[test]
fn a_file_from_before_trusses_gets_the_type_with_its_first() {
    let mut s = Session::new();
    s.model_mut().types.truss.clear();
    let id = across(&mut s, json!({}));
    assert_eq!(truss(&s.model, id).type_name, crate::truss::DEFAULT_TYPE);
}
