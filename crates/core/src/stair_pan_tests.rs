//! Steel pan stairs: filled pans between closed stringers, risers of plate leaning out to the nosing, channel stringers.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::graphics::StairPart as K;
use crate::model::{Element, Stair};
use crate::stairs::{self, Role, Solid};
use crate::view3d::P3;

const PAN: &str = "Steel Pan - Channel Stringers";

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A session with a stair of the starter pan type changed by `with`, and its id.
fn stair(with: Value, own: Value) -> (Session, u64) {
    let mut s = Session::new();
    let mut t = json!({"category": "stair", "name": PAN});
    t.as_object_mut().unwrap().extend(with.as_object().unwrap().clone());
    run(&mut s, "type", t);
    let mut p = json!({"start": [0, 0], "angle": 0, "width": 1200, "type": PAN});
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

/// How far `tris` reach along axis `i`.
fn reach(tris: &[[P3; 3]], i: usize) -> (f64, f64) {
    tris.iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])))
}

/// The volume inside a closed mesh turned out.
fn volume(tris: &[[P3; 3]]) -> f64 {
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
    assert!(edges.values().all(|n| *n == 0), "a solid is open");
    let six: f64 = tris
        .iter()
        .map(|[a, b, c]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]))
        .sum();
    assert!(six > 0.0, "a solid is turned in: {six}");
    six / 6.0
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn a_new_project_has_a_steel_pan_stair_whose_treads_are_sheet_and_fill() {
    let (s, id) = stair(json!({}), json!({}));
    let st = of(&s, id);
    let t = s.model.types.stair[PAN].clone();
    let (n, each, _) = s.model.flight(&st);
    let all = solids(&s, id);
    for x in &all {
        volume(&x.shape.tris());
    }
    // A tread's worth of fill for each riser but the last, and what the last leans out over.
    let fills: Vec<&Solid> = all.iter().filter(|x| x.role == Role::Fill && x.kind == K::Runs).collect();
    assert_eq!(fills.len(), n as usize - 1);
    assert!(fills.iter().all(|x| x.material(&t) == "Concrete"));
    let first = fills[0].shape.tris();
    // Level with the step's top, as deep as the type says less the sheet, between the stringers' webs.
    let (low, high) = reach(&first, 2);
    assert!(near(high, each) && near(low, each - 50.0), "{low} {high}");
    let (y0, y1) = reach(&first, 1);
    assert!(near(y0, -525.0) && near(y1, 525.0), "{y0} {y1}");
    // Its sheet right under it.
    let sheet = all.iter().find(|x| x.kind == K::Runs && x.role == Role::Body).unwrap();
    assert_eq!(sheet.material(&t), "Metal");
    let (low, high) = reach(&sheet.shape.tris(), 2);
    assert!(near(low, each - 53.0) && near(high, each - 50.0), "{low} {high}");
    // The plate under its edge leans out from the riser's line to the nosing, and the second stands down behind the first pan.
    let plates: Vec<Vec<[P3; 3]>> = all.iter().filter(|x| x.kind == K::Risers).map(|x| x.shape.tris()).collect();
    assert_eq!(plates.len(), n as usize);
    assert!(near(reach(&plates[0], 0).0, -25.0) && near(reach(&plates[0], 2).0, 0.0));
    assert!(near(reach(&plates[1], 2).0, each - 53.0), "{:?}", reach(&plates[1], 2));
}

#[test]
fn channel_stringers_have_a_web_on_the_treads_and_their_toes_out() {
    let (s, id) = stair(json!({}), json!({}));
    let supports = |s: &Session, id| -> Vec<Vec<[P3; 3]>> {
        solids(s, id).into_iter().filter(|x| x.kind == K::Supports).map(|x| x.shape.tris()).collect()
    };
    let made = supports(&s, id);
    // Nothing of the left one is between its web and its toes but the flanges: the web's far face is 8 out from the treads'.
    let webs: Vec<(f64, f64)> = made.iter().map(|t| reach(t, 1)).filter(|(lo, hi)| near(hi - lo, 8.0)).collect();
    assert!(webs.iter().any(|(lo, _)| near(*lo, 525.0)) && webs.iter().any(|(_, hi)| near(*hi, -525.0)), "{webs:?}");
    let toes: Vec<(f64, f64)> = made.iter().map(|t| reach(t, 1)).filter(|(lo, hi)| near(hi - lo, 67.0)).collect();
    assert!(toes.iter().any(|(lo, hi)| near(*lo, 533.0) && near(*hi, 600.0)) && toes.iter().any(|(lo, _)| near(*lo, -600.0)), "{toes:?}");
    // Less steel than a board of the same size.
    let steel: f64 = made.iter().map(|t| volume(t)).sum();
    let (plain, p) = stair(json!({"stringer_web": 0, "stringer_flange": 0}), json!({}));
    let board: f64 = supports(&plain, p).iter().map(|t| volume(t)).sum();
    assert!(steel < board * 0.35, "{steel} {board}");
}

#[test]
fn landings_and_winders_of_a_steel_pan_stair_are_pans_too() {
    let (s, id) = stair(json!({}), json!({"landings": [{"at": 9, "turn": 180}]}));
    let all = solids(&s, id);
    let landing: Vec<&Solid> = all.iter().filter(|x| x.kind == K::Landings && x.role == Role::Fill).collect();
    assert!(landing.iter().any(|x| near(reach(&x.shape.tris(), 2).1 - reach(&x.shape.tris(), 2).0, 50.0)));
    for own in [json!({"landings": [{"at": 6, "turn": 90, "winders": 3}]}), json!({"spiral": {"radius": 1200}})] {
        let (s, id) = stair(json!({}), own);
        let all = solids(&s, id);
        let (n, ..) = s.model.flight(&of(&s, id));
        let count = |k: K, r: Role| all.iter().filter(|x| x.kind == k && x.role == r).count();
        assert_eq!(count(K::Runs, Role::Fill), n as usize - 1);
        assert_eq!(count(K::Risers, Role::Body), n as usize);
        for x in &all {
            volume(&x.shape.tris());
        }
    }
}

#[test]
fn open_risers_leave_the_pans_edge_and_no_plate() {
    let (s, id) = stair(json!({"riser_thickness": 0}), json!({}));
    let (_, each, _) = s.model.flight(&of(&s, id));
    let edge = solids(&s, id).into_iter().find(|x| x.kind == K::Risers).unwrap().shape.tris();
    assert!(near(reach(&edge, 2).0, each - 53.0) && near(reach(&edge, 2).1, each));
}

#[test]
fn a_pan_that_cannot_be_made_is_refused_and_says_why() {
    let mut s = Session::new();
    for (with, says) in [
        (json!({"pan": 60}), "no room for its fill"),
        (json!({"left_stringer": "open"}), "closed stringers"),
        (json!({"nosing_cove": 10}), "`nosing_cove`"),
        (json!({"stringer_web": 0}), "both"),
        (json!({"stringer_web": 80}), "don't fit"),
        (json!({"fill_material": "Nothing such"}), "isn't in the library"),
    ] {
        let mut p = json!({"category": "stair", "name": PAN});
        p.as_object_mut().unwrap().extend(with.as_object().unwrap().clone());
        let e = s.execute("type", &p).unwrap_err().to_string();
        assert!(e.contains(says), "{p}: {e}");
    }
    // Carried another way, its pan waits: switching back finds it.
    run(&mut s, "type", json!({"category": "stair", "name": PAN, "construction": "carriage"}));
    assert!(!s.model.types.stair[PAN].pans() && s.model.types.stair[PAN].pan == 3.0);
}

#[test]
fn turning_the_camera_makes_no_pan_again() {
    let (s, id) = stair(json!({}), json!({}));
    let st = of(&s, id);
    stairs::treads::shaped(&s.model, &st);
    let before = stairs::treads::builds();
    for _ in 0..3 {
        solids(&s, id);
    }
    assert_eq!(stairs::treads::builds(), before);
}

#[test]
fn ifc_has_the_fill_as_a_covering_of_its_own_material() {
    let (s, _) = stair(json!({}), json!({"landings": [{"at": 9, "turn": 180}]}));
    let text = crate::ifc::export(&s.model);
    let line = text.lines().find(|l| l.contains("'Stair Pan Fill'")).expect("a covering");
    let name = line.split('=').next().unwrap();
    assert!(line.contains("IFCCOVERING") && line.contains(".FLOORING."), "{line}");
    let tied = text.lines().find(|l| l.contains("IFCRELASSOCIATESMATERIAL") && l.contains(&format!("({name})"))).unwrap();
    let material = tied.rsplit('#').next().unwrap().trim_end_matches(");");
    assert!(text.lines().any(|l| l.starts_with(&format!("#{material}=")) && l.contains("Concrete")), "{tied}");
}

#[test]
fn a_landing_is_framed_all_round_but_where_its_flights_meet_it() {
    let (s, id) = stair(json!({}), json!({"landings": [{"at": 9, "turn": 180}]}));
    let st = of(&s, id);
    let l = stairs::stair(&s.model, &st);
    let pad = l.pads.iter().find(|p| !p.tread).unwrap();
    let round = stairs::landing_stringers(&l, pad, 75.0);
    // Never across the foot or the head of a flight, where it would stand 50 over the landing in the way.
    for ((a, _), (b, _)) in &round {
        let mid = (*a + *b) * 0.5;
        for r in &l.runs {
            let across = |q: crate::geom::P2| (q - r.start).dot(r.u.perp()).abs() < r.width / 2.0 - 1.0;
            for end in [r.start, r.end()] {
                assert!((mid - end).dot(r.u).abs() > 1.0 || !across(mid), "a stringer across a flight at {mid:?}");
            }
        }
    }
    // Its far side and its two ends, mitred: each inner edge shorter than its outer one.
    let long: Vec<_> = round.iter().filter(|((a, _), (b, _))| a.dist(*b) > 1000.0).collect();
    assert_eq!(long.len(), 3);
    let far = long.iter().map(|((a, c), (b, d))| a.dist(*b) - c.dist(*d)).fold(0.0, f64::max);
    assert!(near(far, 150.0), "{far}");
    // The pan and its fill lie between their webs.
    let x = |x: &Solid| reach(&x.shape.tris(), 0).1;
    let fill = solids(&s, id).iter().filter(|x| x.kind == K::Landings && x.role == Role::Fill).map(x).fold(0.0, f64::max);
    let edge = pad.ring.iter().map(|q| q.0).fold(0.0, f64::max);
    assert!(near(fill, edge - 75.0), "{fill} {edge}");
}

#[test]
fn no_pan_or_fill_reaches_into_a_stringer() {
    let turns = json!([{"at": 6, "turn": 90, "winders": 3}]);
    let narrower = json!([{"to": [2520, 0]}, {"to": [3920, 0], "landing": true}, {"to": [6720, 0], "width": 900}]);
    for own in [
        json!({"landings": turns}),
        json!({"spiral": {"radius": 1200}}),
        json!({"path": narrower}),
        json!({"landings": [{"at": 9, "turn": 180}]}),
    ] {
        let (s, id) = stair(json!({}), own.clone());
        let all = solids(&s, id);
        let (pans, steel): (Vec<&Solid>, Vec<&Solid>) = all.iter().partition(|x| x.role == Role::Fill);
        let mut held = 0;
        for x in steel.iter().filter(|x| x.kind == K::Supports) {
            let tris = x.shape.tris();
            let (low, high) = reach(&tris, 2);
            let c = crate::geom::centroid(x.shape.plain().0);
            for p in &pans {
                let (z0, z1) = reach(&p.shape.tris(), 2);
                // A stringer's web and its flanges, where the fill is at their height.
                if z1 > low && z0 < high {
                    held += 1;
                    assert!(!crate::geom::contains(p.shape.plain().0, c), "{own}: fill in the stringer at {c:?}");
                }
            }
        }
        assert!(held > 0, "{own}");
        for x in &all {
            volume(&x.shape.tris());
        }
    }
}

#[test]
fn a_flight_s_stringers_reach_as_far_as_its_first_riser_leans() {
    let (s, id) = stair(json!({}), json!({}));
    let foot = |k: K| solids(&s, id).iter().filter(|x| x.kind == k).map(|x| reach(&x.shape.tris(), 0).0).fold(f64::MAX, f64::min);
    assert!(near(foot(K::Risers), -25.0) && near(foot(K::Supports), -25.0));
}
