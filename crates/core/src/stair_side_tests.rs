//! Stairs with an open side: the stringer cut under the treads, the nosing and the cove returned round their ends.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::graphics::StairPart as K;
use crate::model::{Element, Stair};
use crate::stairs::{self, Shape, Solid};
use crate::view3d::P3;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, p: Value) -> String {
    s.execute("type", &p).err().unwrap_or_else(|| panic!("{p} should be refused")).to_string()
}

/// A type open on its left with a 32 mm return, its treads 27 thick, bullnosed 32 over the risers, a 20 mm cove under them;
/// `with` on top.
fn typed(with: Value) -> Value {
    let mut p = json!({"category": "stair", "name": "Cut", "construction": "stringers", "tread_thickness": 27, "riser_thickness": 19,
        "nosing": 32, "stringer_width": 38, "stringer_depth": 286, "finish_profile": "bullnose", "left_stringer": "open",
        "nosing_return": 32, "nosing_cove": 20});
    p.as_object_mut().unwrap().extend(with.as_object().unwrap().clone());
    p
}

/// A session with a straight stair east of the origin of that type, and its id.
fn stair(with: Value, own: Value) -> (Session, u64) {
    let mut s = Session::new();
    let t = typed(with);
    run(&mut s, "type", t);
    let mut p = json!({"start": [0, 0], "end": [4000, 0], "width": 1000, "type": "Cut"});
    p.as_object_mut().unwrap().extend(own.as_object().unwrap().clone());
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    (s, id)
}

fn of(s: &Session, id: u64) -> Stair {
    let Some(Element::Stair(st)) = s.model.elements.get(id) else { panic!("{id} is no stair") };
    st.clone()
}

fn solids(s: &Session, id: u64) -> Vec<Solid> {
    stairs::solids(&s.model, &of(s, id)).unwrap()
}

fn meshes(s: &Session, id: u64, kind: K) -> Vec<Vec<[P3; 3]>> {
    let mesh = |x: Solid| if let Shape::Mesh { tris, .. } = x.shape { (x.kind == kind).then_some(tris) } else { None };
    solids(s, id).into_iter().filter_map(mesh).collect()
}

/// How far `tris` reach along axis `i`.
fn reach(tris: &[[P3; 3]], i: usize) -> (f64, f64) {
    tris.iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])))
}

/// Every side of a triangle has another's going the other way along it, and the whole is turned out: what is inside is more
/// than nothing. Its volume.
fn closed(tris: &[[P3; 3]]) -> f64 {
    let key = |p: P3| p.map(|v| (v * 1e4).round() as i64);
    let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
    for t in tris {
        for k in 0..3 {
            let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
            if a != b {
                *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
            }
        }
    }
    assert!(edges.values().all(|n| *n == 0), "open or turned in: {} edges", edges.values().filter(|n| **n != 0).count());
    let six: f64 = tris
        .iter()
        .map(|[a, b, c]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]))
        .sum();
    assert!(six > 0.0, "turned in: {six}");
    six / 6.0
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn an_open_side_s_stringer_is_one_solid_cut_under_every_tread() {
    let (s, id) = stair(json!({}), json!({}));
    let l = stairs::stair(&s.model, &of(&s, id));
    let r = &l.runs[0];
    let (going, each) = (r.going(), (r.z.1 - r.z.0) / f64::from(r.risers));
    let cut = meshes(&s, id, K::Supports);
    assert_eq!(cut.len(), 1, "one solid, no seams");
    closed(&cut[0]);
    assert_eq!((reach(&cut[0], 1).0, reach(&cut[0], 1).1), (462.0, 500.0), "38 thick, flush with the stair's left");
    // Its top is flat under each tread: a face there from behind one riser to behind the next.
    for k in 1..r.risers {
        let z = r.z.0 + f64::from(k) * each - 27.0;
        let flat: Vec<[P3; 3]> = cut[0].iter().copied().filter(|t| t.iter().all(|p| near(p[2], z))).collect();
        let from = f64::from(k - 1) * going + 19.0;
        let to = (from + going).min(r.length);
        assert!(near(reach(&flat, 0).0, from) && near(reach(&flat, 0).1, to), "tread {k}: {:?}, not {from} to {to}", reach(&flat, 0));
    }
    // Its underside is the board's width, square to the slope, from the notches' outside corners.
    let slope = each / going;
    let (z, x) = cut[0]
        .iter()
        .flatten()
        .filter(|p| near(p[0], r.length))
        .map(|p| (p[2], p[0]))
        .fold((f64::MAX, 0.0), |a, b| if b.0 < a.0 { b } else { a });
    let corner = (19.0, each - 27.0);
    let off = (corner.1 + slope * (x - corner.0) - z) / (1.0 + slope * slope).sqrt();
    assert!((off - 286.0).abs() < 0.01, "{off}");
}

#[test]
fn a_tread_s_nosing_and_its_cove_go_round_the_open_end_and_back_past_the_riser() {
    let (s, id) = stair(json!({}), json!({}));
    let l = stairs::stair(&s.model, &of(&s, id));
    let r = &l.runs[0];
    let going = r.going();
    let treads = meshes(&s, id, K::Runs);
    assert_eq!(treads.len(), r.risers as usize - 1);
    for (k, t) in treads.iter().enumerate() {
        closed(t);
        let (a, b) = (k as f64 * going, (k + 1) as f64 * going);
        let ((x0, x1), (y0, y1)) = (reach(t, 0), reach(t, 1));
        assert!(near(x0, a - 32.0) && near(x1, b + 32.0), "tread {k} from {x0} to {x1}, its risers at {a} and {b}");
        assert!(near(y0, -462.0) && near(y1, 532.0), "between the closed side's stringer and past the open one: {y0} {y1}");
        // Past the next riser only outside the stringer.
        assert!(t.iter().flatten().filter(|p| p[0] > b + 0.01).all(|p| p[1] >= 500.0 - 0.01));
        // The corner is mitred: every point of the front's round on that end is as far from the side as from the front.
        let corner = |p: &&P3| p[0] < a - 32.0 + 13.6 && p[1] > 532.0 - 13.6;
        assert!(t.iter().flatten().filter(corner).all(|p| near(p[0] - x0, y1 - p[1])));
    }
    let coves = meshes(&s, id, K::Risers);
    assert_eq!(coves.len(), r.risers as usize, "one under each tread and one under the floor's edge");
    for (k, c) in coves.iter().enumerate().take(treads.len()) {
        closed(c);
        let (a, b) = (k as f64 * going, (k + 1) as f64 * going);
        assert!(near(reach(c, 0).0, a - 20.0) && near(reach(c, 0).1, b + 20.0) && near(reach(c, 1).1, 520.0), "{k}");
        assert!(near(reach(c, 2).1, reach(&treads[k], 2).0), "against the tread's underside");
    }
}

#[test]
fn the_side_that_is_open_stays_the_same_side_of_the_house_mirrored_and_flipped() {
    let open_at = |s: &Session, id: u64| {
        let cut = meshes(s, id, K::Supports);
        assert_eq!(cut.len(), 1);
        let (lo, hi) = reach(&cut[0], 1);
        (lo + hi) / 2.0
    };
    let (mut s, id) = stair(json!({}), json!({}));
    assert!(open_at(&s, id) > 0.0, "its left, north");
    // Climbing the other way, its left is south; what was open is still north.
    run(&mut s, "flip", json!({"ids": [id]}));
    assert!(open_at(&s, id) > 0.0, "flipped");
    run(&mut s, "flip", json!({"ids": [id]}));
    assert!(!of(&s, id).swap_stringers, "and back");
    // Mirrored in the wall south of it, the open side is the far one from that wall again.
    let copy = run(&mut s, "mirror", json!({"ids": [id], "axis": [[0, -500], [1000, -500]], "copy": true}));
    let copy = copy["ids"][0].as_u64().unwrap();
    assert!(open_at(&s, copy) < -1000.0, "mirrored: {}", open_at(&s, copy));
    // The other hand from the same type.
    let (s, id) = stair(json!({}), json!({"swap_stringers": true}));
    assert!(open_at(&s, id) < 0.0);
}

#[test]
fn a_thin_return_a_cover_and_no_stringer_still_make_closed_treads() {
    for with in [
        json!({"nosing_return": 5, "nosing_cove": 0}),
        json!({"nosing": 4, "nosing_cove": 0}),
        json!({"nosing_return": 0}),
        json!({"left_stringer": "none"}),
        json!({"right_stringer": "open"}),
        json!({"right_stringer": "none", "left_stringer": "none"}),
        json!({"tread_cover": 25, "riser_cover": 12, "cover_nosing": 25, "nosing": 0}),
        json!({"riser_thickness": 0, "nosing_cove": 0}),
        json!({"stringer_depth": 60}),
        json!({"finish_profile": "rounded"}),
        json!({"finish_profile": "chamfered"}),
        json!({"finish_profile": "square"}),
        json!({"construction": "treads", "nosing_return": 0, "nosing_cove": 0}),
    ] {
        let (s, id) = stair(with.clone(), json!({"landings": [{"at": 8, "turn": 90}]}));
        let l = stairs::stair(&s.model, &of(&s, id));
        let steps: usize = l.runs.iter().map(|r| r.risers as usize - 1).sum();
        let mut on = 0;
        for x in solids(&s, id) {
            assert!(closed(&x.shape.tris()) > 0.0, "{with}: {x:?}");
            on += usize::from(x.kind == K::Runs && matches!(x.shape, Shape::Mesh { .. }));
        }
        assert_eq!(on, steps, "{with}: a tread on every step");
    }
}

#[test]
fn a_cover_has_the_return_and_the_riser_s_cover_goes_out_to_the_open_side() {
    let (s, id) = stair(json!({"tread_cover": 25, "riser_cover": 12, "cover_nosing": 25, "nosing": 0}), json!({}));
    let tops = meshes(&s, id, K::Finishes);
    assert!(near(reach(&tops[0], 1).1, 532.0) && near(reach(&tops[0], 0).0, -37.0), "{:?}", reach(&tops[0], 0));
    let under = meshes(&s, id, K::Runs);
    assert!(near(reach(&under[0], 1).1, 500.0), "the tread under it flush with the stringer");
    let faces = solids(&s, id).into_iter().filter(|x| x.kind == K::Finishes && matches!(x.shape, Shape::Prism(..)));
    let upright = faces.filter(|x| x.shape.tris().iter().flatten().any(|p| near(p[0], -12.0)));
    for x in upright {
        assert!(near(reach(&x.shape.tris(), 1).1, 500.0));
    }
}

#[test]
fn a_type_s_open_side_is_refused_where_it_can_t_be_built() {
    let mut s = Session::new();
    for (with, says) in [
        (json!({"nosing_cove": 40}), "nosing_cove"),
        (json!({"nosing_return": 10}), "nosing_return"),
        (json!({"riser_thickness": 0}), "riser"),
        (json!({"nosing_return": 1e9}), "5000"),
        (json!({"left_stringer": "ajar"}), "closed"),
        (json!({"cover_side": 20}), "cover_side"),
    ] {
        let t = typed(with);
        let e = fails(&mut s, t);
        assert!(e.contains(says), "{e}");
    }
}

#[test]
fn a_stair_with_closed_sides_and_square_treads_is_as_it_was() {
    let plain = json!({"left_stringer": "closed", "finish_profile": "square", "nosing_return": 0, "nosing_cove": 0});
    let (s, id) = stair(plain, json!({}));
    assert!(solids(&s, id).iter().all(|x| matches!(x.shape, Shape::Prism(..))));
}

#[test]
fn plans_show_the_treads_past_an_open_side_and_a_stringer_on_the_closed_one() {
    let (s, id) = stair(json!({}), json!({}));
    let d = crate::render::plan(&s.model, of(&s, id).level, 1600, 1200);
    let level = |y: f64| {
        let row = d.view.px(P2(0.0, y)).1;
        d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)).any(|(p, _)| {
            let crate::render::Prim::Line { pts, .. } = p else { return false };
            pts.windows(2).any(|w| (w[0].1 - row).abs() < 0.2 && (w[1].1 - row).abs() < 0.2 && (w[0].0 - w[1].0).abs() > 20.0)
        })
    };
    assert!(level(532.0), "the ends of the treads");
    assert!(level(-462.0) && level(-500.0), "the closed side's stringer");
    assert!(!level(462.0) && !level(500.0), "nothing of the cut one");
}

#[test]
fn ifc_writes_an_open_side_as_face_sets_and_a_closed_stair_as_before() {
    let (mut s, _) = stair(json!({}), json!({}));
    let path = std::env::temp_dir().join(format!("open-side-{}.ifc", std::process::id()));
    run(&mut s, "export", json!({"format": "ifc4", "path": path}));
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(text.contains("IFCSTAIRFLIGHT") && text.contains(".STRINGER."));
    assert!(text.contains("IFCTRIANGULATEDFACESET"), "its treads");
    // The stringers' shape: a member's representation is one of face sets.
    let line = |n: &str| text.lines().find(|l| l.starts_with(&format!("{n}="))).unwrap_or_default().to_string();
    let member = text.lines().find(|l| l.contains("IFCMEMBER(") && l.contains(".STRINGER.")).unwrap();
    let shape = member.split(',').nth(6).unwrap();
    let shown = line(shape);
    let rep = shown.split(['(', ')']).skip(1).find(|p| p.starts_with('#')).unwrap();
    assert!(line(rep).contains("'Tessellation'"), "{}", line(rep));
}

#[test]
fn a_stair_turning_back_keeps_its_well_side_open_on_both_flights_and_on_every_storey() {
    // Turning back to its left, the well is on the left of both flights.
    let (mut s, id) = stair(json!({}), json!({"height": 3000, "landings": [{"at": 8, "turn": 180}]}));
    let boards = |s: &Session| {
        let all = meshes(s, id, K::Supports);
        all.iter().for_each(|tris| assert!(closed(tris) > 0.0));
        all.iter().map(|tris| reach(tris, 1)).collect::<Vec<_>>()
    };
    let before = boards(&s);
    let [low, high] = before[..] else { panic!("one to a flight: {before:?}") };
    assert!(near(low.1, 500.0), "the first flight's left is its north side: {low:?}");
    assert!(high.0 > 500.0 - 1e-6 && near(high.1 - high.0, 38.0), "the second's its south side: {high:?}");
    run(&mut s, "modify", json!({"id": id, "swap_stringers": true}));
    let after = boards(&s);
    assert!(near(after[0].0, -500.0) && after[1].1 > high.1, "swapped, the outside is open: {after:?}");
}

#[test]
fn a_stair_whose_winders_end_flush_says_so() {
    let (mut s, _) = stair(json!({}), json!({}));
    let plain = run(&mut s, "elements", json!({"category": "stair"}));
    assert!(plain["elements"][0]["warnings"].is_null(), "{plain}");
    let wound = json!({"start": [0, 9000], "end": [4000, 9000], "type": "Cut", "landings": [{"at": 6, "turn": 90, "winders": 3}]});
    let said = run(&mut s, "stair", wound);
    assert!(said["warnings"][0].as_str().is_some_and(|w| w.starts_with("3 of its treads")), "{said}");
}

#[test]
fn a_section_snaps_to_a_cut_stringer_as_it_is_drawn_and_not_to_the_box_round_it() {
    use crate::snap::{Kind, Reach, Snaps, snap};
    let (mut s, id) = stair(json!({"right_stringer": "none", "tread_thickness": 27}), json!({}));
    let cut = &solids(&s, id).into_iter().find(|x| x.kind == K::Supports && matches!(x.shape, Shape::Mesh { .. })).unwrap();
    // Its creases are its corners' edges: none between the triangles of its flat side, so none slopes but its underside's.
    let sloped = |[a, b]: &[P3; 2]| near(a[1], b[1]) && !near(a[0], b[0]) && !near(a[2], b[2]);
    let creases = cut.shape.creases();
    assert_eq!(creases.iter().filter(|e| sloped(e)).count(), 2, "{creases:?}");
    let top = reach(&cut.shape.tris(), 2).1;
    let section = run(&mut s, "section", json!({"start": [-1000, 0], "end": [6000, 0], "depth": 2000}))["id"].as_u64().unwrap();
    let reached = Reach { point: 20.0, line: 20.0 };
    // Over the foot, at the height of its top step, nothing is drawn.
    let f = snap(&s.model, section, P2(1019.0, top), reached, &[], false, &Snaps::default());
    assert_ne!(f.kind, Kind::Endpoint, "{f:?}");
    // Its own top corner, at the head, is there.
    let head = reach(&cut.shape.tris(), 0).1;
    let f = snap(&s.model, section, P2(1000.0 + head + 5.0, top - 5.0), reached, &[], false, &Snaps::default());
    assert_eq!(f.kind, Kind::Endpoint, "{f:?}");
}

#[test]
fn a_cut_stringer_off_a_landing_starts_at_its_riser_s_face() {
    let path = json!([{"to": [2240, 0]}, {"to": [3240, 0], "landing": true}, {"to": [5480, 0]}]);
    let mut s = Session::new();
    run(&mut s, "type", typed(json!({})));
    let id =
        run(&mut s, "stair", json!({"start": [0, 0], "path": path, "height": 3000, "width": 1000, "type": "Cut"}))["id"].as_u64().unwrap();
    let l = stairs::stair(&s.model, &of(&s, id));
    let up = &l.runs[1];
    let cut = meshes(&s, id, K::Supports);
    let upper = cut.iter().find(|c| reach(c, 0).1 > up.start.0 + 500.0).expect("the upper flight's");
    closed(upper);
    assert!(near(reach(upper, 0).0, up.start.0), "no slot under the riser: {:?}", reach(upper, 0));
    let foot = upper.iter().flatten().filter(|p| near(p[0], up.start.0)).fold(f64::MIN, |a, p| a.max(p[2]));
    assert!(near(foot, up.z.0), "up to the riser standing on the landing: {foot}");
    // One off the floor still starts behind its riser, which stands on the floor.
    let lower = cut.iter().find(|c| near(reach(c, 0).0, 19.0));
    assert!(lower.is_some());
}

#[test]
fn a_railing_stands_over_the_middle_of_a_closed_stringer() {
    let (mut s, id) = stair(json!({"stringer_width": 60}), json!({}));
    let made = run(&mut s, "railing", json!({"host": id}))["ids"].clone();
    let line = |s: &Session, i: usize| {
        let Some(Element::Railing(rl)) = s.model.elements.get(made[i].as_u64().unwrap()) else { panic!() };
        (stairs::railing(&s.model, rl)[0].0.1, stairs::railing_plan(&s.model, rl)[0].1)
    };
    assert_eq!(line(&s, 0), (450.0, 450.0), "over the open side's treads, as ever");
    assert_eq!(line(&s, 1), (-470.0, -470.0), "over the closed stringer's middle");
    // The type's sides changed, it goes where that side's railing goes.
    run(&mut s, "modify", json!({"id": id, "swap_stringers": true}));
    assert_eq!((line(&s, 0).0, line(&s, 1).0), (470.0, -450.0));
    // Told not to, and one of an older file, stays in from the edge.
    run(&mut s, "modify", json!({"id": made[0], "over_stringer": false}));
    assert_eq!(line(&s, 0).0, 450.0);
}

#[test]
fn a_section_tells_a_nosing_and_a_cove_from_the_tread_they_are_on() {
    use crate::render::{LIGHT_POCHE, Prim};
    let light = |own: Value| {
        let (mut s, id) = stair(json!({}), json!({}));
        run(&mut s, "material", json!({"name": "Oak"}));
        let t = typed(own);
        run(&mut s, "type", t);
        let v = run(&mut s, "section", json!({"start": [-1000, 0], "end": [6000, 0], "depth": 2000}))["id"].as_u64().unwrap();
        let view = crate::render::section_fit(&s.model, v, 2400, 1200);
        let d = crate::render::section(&s.model, v, view);
        d.prims
            .iter()
            .zip(&d.owners)
            .filter(|(p, o)| **o == Some(id) && matches!(p, Prim::Fill { color, .. } if *color == LIGHT_POCHE))
            .count()
    };
    assert_eq!(light(json!({"nosing_cove": 0})), 0, "all of one piece and one material: as it is cut");
    let (s, id) = stair(json!({}), json!({}));
    let risers = stairs::stair(&s.model, &of(&s, id)).runs[0].risers as usize;
    assert!(light(json!({})) >= risers - 1, "a cove under each tread");
    assert!(light(json!({"nosing_cove": 0, "tread_cover": 10, "cover_material": "Oak"})) >= risers - 1, "a finish on each tread");
}

#[test]
fn flights_in_each_other_s_way_are_warned_of_and_one_clear_over_another_is_not() {
    let mut s = Session::new();
    let u = |width: f64| {
        json!({"start": [0, 0], "width": width, "height": 3000, "path": [{"to": [2240, 0]}, {"to": [2850, 0], "landing": true},
            {"to": [2850, -1117.6], "landing": true}, {"to": [2240, -1117.6], "landing": true}, {"to": [-300, -1117.6]}]})
    };
    // Apart, side by side, and by no more than a hair over.
    for width in [1000.0, 1117.6, 1118.0] {
        let made = run(&mut s, "stair", u(width));
        assert!(made["warnings"].is_null(), "{width}: {made}");
    }
    let made = run(&mut s, "stair", u(1219.2));
    assert!(made["warnings"][0].as_str().unwrap().contains("overlap by 102 mm"), "{made}");
    let of_id = |s: &mut Session, id: &Value| {
        let all = run(s, "elements", json!({"category": "stair"}));
        all["elements"].as_array().unwrap().iter().find(|e| e["id"] == *id).unwrap().clone()
    };
    let e = of_id(&mut s, &made["id"]);
    assert!(near(e["flights_overlap"].as_f64().unwrap(), 101.6), "{e}");
    assert_eq!(e["warnings"].as_array().unwrap().len(), 1);
    // A small one is said as it is where the project shows whole inches or two places, not as nothing.
    let small = run(&mut s, "stair", u(1124.0));
    for (set, said) in [
        (json!({"length": "ft-in", "decimals": 0}), "overlap by 0'-0 1/4\""),
        (json!({"length": "m", "decimals": 2}), "overlap by 0.006 m"),
        (json!({"length": "mm", "decimals": 0}), "overlap by 6 mm"),
    ] {
        run(&mut s, "units", set);
        let e = of_id(&mut s, &small["id"]);
        assert!(e["warnings"][0].as_str().unwrap().contains(said), "{said}: {e}");
    }
    // Made narrower, it is said no more.
    run(&mut s, "modify", json!({"id": made["id"], "width": 1000}));
    let e = of_id(&mut s, &made["id"]);
    assert!(e["flights_overlap"].is_null() && e["warnings"].is_null(), "{e}");
    // A third flight back over the first, a storey's height above it, is in nobody's way; near over it, it is.
    let twice = |height: f64, l: f64| {
        json!({"start": [0, 0], "width": 1000, "height": height, "path": [{"to": [l, 0]}, {"to": [l + 600.0, 0], "landing": true},
            {"to": [l + 600.0, -1300], "landing": true}, {"to": [l, -1300], "landing": true}, {"to": [0, -1300]},
            {"to": [-600, -1300], "landing": true}, {"to": [-600, 0], "landing": true}, {"to": [0, 0], "landing": true}, {"to": [l, 0]}]})
    };
    let high = run(&mut s, "stair", twice(6000.0, 2800.0));
    assert!(high["warnings"].is_null(), "{high}");
    let low = run(&mut s, "stair", twice(2600.0, 1120.0));
    assert!(low["warnings"][0].as_str().unwrap().contains("overlap by 1000 mm"), "{low}");
    // A turn of a quarter, its flights side by side at the corner, too.
    let quarter = json!({"start": [0, 0], "width": 1000, "height": 3000,
        "path": [{"to": [2240, 0]}, {"to": [2740, 0], "landing": true}, {"to": [2740, 500], "landing": true}, {"to": [2740, 2740]}]});
    let made = run(&mut s, "stair", quarter);
    assert!(made["warnings"].is_null(), "{made}");
}
