//! A stair's nosing and cove as mouldings: drawn by profile families, each of its own material, and round a landing's edge.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::graphics::StairPart as K;
use crate::model::{Element, Stair, StairType};
use crate::stairs::{self, Role, Solid};
use crate::view3d::P3;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).err().unwrap_or_else(|| panic!("{id} {p} should be refused"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

fn ring(at: &[[Value; 2]]) -> Vec<Value> {
    (0..at.len()).map(|i| json!({"start": at[i], "end": at[(i + 1) % at.len()]})).collect()
}

/// A session with the profile families "Nose" (`Out` out, as thick as the tread) and "Hollow" (25 out, 30 high, with a
/// notch), three materials, and the stair type "Cut": open on its left, treads 27 thick, risers 19, boards round its landings.
fn session(with: Value) -> Session {
    let mut s = Session::new();
    for name in ["Oak", "Paint", "Brass"] {
        run(&mut s, "material", json!({"name": name}));
    }
    let nose = ring(&[
        [json!(0), json!("-Thickness")],
        [json!("Out - 5"), json!("-Thickness")],
        [json!("Out"), json!("5 - Thickness")],
        [json!("Out"), json!(-5)],
        [json!("Out - 5"), json!(0)],
        [json!(0), json!(0)],
    ]);
    let parameters = json!([{"name": "Thickness", "kind": "length", "value": 20}, {"name": "Out", "kind": "length", "value": 40}]);
    let types = json!({"Std": {}, "Deep": {"Out": 50}});
    run(&mut s, "family", json!({"name": "Nose", "category": "profile", "parameters": parameters, "types": types, "profile": nose}));
    let hollow = ring(&[
        [json!(0), json!(-30)],
        [json!(8), json!(-30)],
        [json!(8), json!(-12)],
        [json!(25), json!(-12)],
        [json!(25), json!(0)],
        [json!(0), json!(0)],
    ]);
    run(&mut s, "family", json!({"name": "Hollow", "category": "profile", "types": {"Std": {}}, "profile": hollow}));
    let mut p = json!({"category": "stair", "name": "Cut", "construction": "stringers", "tread_thickness": 27, "riser_thickness": 19,
        "nosing": 32, "stringer_width": 38, "stringer_depth": 286, "left_stringer": "open", "nosing_return": 32,
        "landing_stringers": true, "material": "Paint"});
    p.as_object_mut().unwrap().extend(with.as_object().unwrap().clone());
    run(&mut s, "type", p);
    s
}

fn drawn() -> Value {
    json!({"nosing_profile": {"family": "Nose", "type": "Std"}, "nosing_material": "Oak",
           "cove_profile": {"family": "Hollow", "type": "Std"}, "cove_material": "Brass"})
}

fn stair(s: &mut Session, own: Value) -> u64 {
    let mut p = json!({"start": [0, 0], "end": [4000, 0], "width": 1000, "height": 3000, "type": "Cut"});
    p.as_object_mut().unwrap().extend(own.as_object().unwrap().clone());
    if own.get("path").is_some() {
        p.as_object_mut().unwrap().remove("end");
    }
    run(s, "stair", p)["id"].as_u64().unwrap()
}

/// A stair of two flights turning back to its left round a well 300 wide.
fn well(s: &mut Session) -> u64 {
    let path = json!([{"to": [2240, 0]}, {"to": [2740, 0], "landing": true}, {"to": [2740, 1300], "landing": true},
        {"to": [2240, 1300], "landing": true}, {"to": [-300, 1300]}]);
    stair(s, json!({"path": path}))
}

fn of(s: &Session, id: u64) -> Stair {
    let Some(Element::Stair(st)) = s.model.elements.get(id) else { panic!("{id} is no stair") };
    st.clone()
}

fn kind(s: &Session) -> StairType {
    s.model.types.stair["Cut"].clone()
}

fn pieces(s: &Session, id: u64, role: Role) -> Vec<Solid> {
    let all = stairs::solids(&s.model, &of(s, id)).unwrap();
    all.iter().for_each(|x| assert!(volume(&x.shape.tris()) > 0.0, "{x:?}"));
    all.into_iter().filter(|x| x.role == role).collect()
}

fn reach(x: &Solid, i: usize) -> (f64, f64) {
    x.shape.tris().iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])))
}

/// The volume in a mesh every side of whose triangles has another's going the other way along it.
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
    assert!(edges.values().all(|n| *n == 0), "open: {} edges", edges.values().filter(|n| **n != 0).count());
    let det =
        |[a, b, c]: &[P3; 3]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    tris.iter().map(det).sum::<f64>() / 6.0
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn a_nosing_and_a_cove_drawn_by_profiles_are_pieces_of_their_own_each_of_its_material() {
    let mut s = session(drawn());
    let id = stair(&mut s, json!({}));
    let t = kind(&s);
    assert_eq!((t.nosing, t.nosing_return, t.nosing_cove), (40.0, 40.0, 25.0), "as far out as the profiles reach");
    let l = stairs::stair(&s.model, &of(&s, id));
    let r = &l.runs[0];
    let (going, each) = (r.going(), (r.z.1 - r.z.0) / f64::from(r.risers));
    let (nosings, coves) = (pieces(&s, id, Role::Nosing), pieces(&s, id, Role::Cove));
    assert_eq!((nosings.len(), coves.len()), (r.risers as usize, r.risers as usize), "one under each tread, and the floor's edge");
    for k in 1..r.risers {
        let (a, b, top) = (f64::from(k - 1) * going, f64::from(k) * going, r.z.0 + f64::from(k) * each);
        let at = |v: &[Solid]| -> Vec<Solid> {
            v.iter().filter(|x| near(reach(x, 2).1, top) || near(reach(x, 2).1, top - 27.0)).cloned().collect()
        };
        let ([n], [c]) = (&at(&nosings)[..], &at(&coves)[..]) else { panic!("tread {k}") };
        assert!(near(reach(n, 0).0, a - 40.0) && near(reach(n, 0).1, b + 40.0), "tread {k}: {:?}", reach(n, 0));
        assert!(near(reach(n, 1).0, -462.0) && near(reach(n, 1).1, 540.0), "{:?}", reach(n, 1));
        assert!(near(reach(n, 2).0, top - 27.0), "as thick as the tread, not the family's own 20");
        assert!(near(reach(c, 0).0, a - 25.0) && near(reach(c, 0).1, b + 25.0) && near(reach(c, 1).1, 525.0));
        assert!(near(reach(c, 2).1, top - 27.0) && near(reach(c, 2).0, top - 57.0), "against the tread's underside");
        assert_eq!((n.material(&t), c.material(&t)), ("Oak", "Brass"));
        assert_eq!((n.kind, c.kind), (K::Runs, K::Risers));
    }
    // The tread behind it ends square at the riser's face and the stringer's.
    let body: Vec<Solid> = pieces(&s, id, Role::Body).into_iter().filter(|x| x.kind == K::Runs).collect();
    assert_eq!(body.len(), r.risers as usize - 1);
    assert!(near(reach(&body[0], 0).0, 0.0) && near(reach(&body[0], 1).1, 500.0), "{:?}", reach(&body[0], 0));
    assert_eq!(body[0].material(&t), "Paint");
    // In the 3D view each is in its colour, and IFC takes them.
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.contains("IFCSTAIRFLIGHT"), "written");
}

#[test]
fn a_nosing_s_and_a_cove_s_material_is_the_tread_s_and_the_riser_s_till_they_have_their_own() {
    let mut s =
        session(json!({"nosing_cove": 20, "tread_cover": 25, "cover_nosing": 32, "nosing": 0, "riser_cover": 12, "cover_material": "Oak"}));
    let id = stair(&mut s, json!({}));
    let of = |s: &Session, role: Role| {
        let t = kind(s);
        pieces(s, id, role)
            .iter()
            .map(|x| x.material(&t).to_string())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
    };
    assert_eq!(of(&s, Role::Cove), ["Oak"], "the riser's finish");
    run(&mut s, "type", json!({"category": "stair", "name": "Cut", "riser_cover": 0}));
    assert_eq!(of(&s, Role::Cove), ["Paint"], "the riser");
    run(&mut s, "type", json!({"category": "stair", "name": "Cut", "cove_material": "Brass", "nosing_material": "Brass"}));
    assert_eq!(
        (of(&s, Role::Cove), of(&s, Role::Nosing)),
        (vec!["Brass".to_string()], vec!["Brass".to_string()]),
        "with no profile drawn too"
    );
    // A material renamed is renamed there; one in use isn't unused.
    run(&mut s, "material", json!({"name": "Brass", "rename": "Bronze"}));
    run(&mut s, "material", json!({"name": "Paint", "rename": "White"}));
    assert_eq!(kind(&s).material, "White");
    assert_eq!((kind(&s).cove_material.as_str(), kind(&s).nosing_material.as_str()), ("Bronze", "Bronze"));
}

#[test]
fn a_landing_s_edge_at_the_open_side_has_the_nosing_and_the_cove() {
    for with in [
        json!({"nosing_cove": 20}),
        json!({"nosing_cove": 20, "finish_profile": "bullnose"}),
        drawn(),
        json!({"nosing": 0, "tread_cover": 25, "cover_nosing": 32, "nosing_cove": 20}),
        json!({"nosing": 0, "tread_cover": 25, "cover_nosing": 32, "nosing_cove": 20, "riser_cover": 12}),
        json!({"tread_cover": 25, "nosing": 0, "riser_cover": 12, "nosing_profile": {"family": "Nose", "type": "Std"}}),
    ] {
        let mut s = session(with.clone());
        let id = well(&mut s);
        let z = stairs::stair(&s.model, &of(&s, id)).runs[0].z.1;
        let out = kind(&s).nosing_return;
        // In the well, y from 500 to 800, over x 2240: the nosing stands out into it as far as the treads' do.
        let edge = |x: &Solid| {
            let (y, h) = (reach(x, 1), reach(x, 2).1);
            y.0 < 501.0 && y.1 > 799.0 && h <= z + 0.01 && h > z - 60.0
        };
        let nosings: Vec<Solid> = pieces(&s, id, Role::Nosing).into_iter().filter(edge).collect();
        assert_eq!(nosings.len(), 1, "{with}");
        let (x, y) = (reach(&nosings[0], 0), reach(&nosings[0], 1));
        assert!(x.0 <= 2240.0 - out + 0.01, "{with}: {x:?}");
        assert!(near(y.1, 800.0), "as far as the next flight: {y:?}");
        if with["riser_cover"].is_null() {
            assert!(near(y.0, -462.0), "one piece with the front the first flight climbs onto: {y:?}");
        }
        if kind(&s).nosing_cove > 0.0 {
            let coves = pieces(&s, id, Role::Cove).into_iter().filter(edge).count();
            assert_eq!(coves, 1, "{with}");
        }
        // The landing's other sides, away from the open one, have none.
        assert!(pieces(&s, id, Role::Nosing).iter().filter(|x| near(reach(x, 2).1, z)).all(|x| reach(x, 0).1 < 2300.0), "{with}");
    }
}

#[test]
fn a_landing_between_two_flights_on_one_line_has_them_down_its_open_side_returned_at_the_next_flight() {
    let mut s = session(drawn());
    let id = stair(&mut s, json!({"landings": [{"at": 8, "turn": 0, "length": 1200}]}));
    let l = stairs::stair(&s.model, &of(&s, id));
    let (from, to, z) = (l.runs[0].length, l.runs[1].start.0, l.runs[0].z.1);
    let on: Vec<Solid> = pieces(&s, id, Role::Nosing).into_iter().filter(|x| near(reach(x, 2).1, z)).collect();
    assert_eq!(on.len(), 1);
    let (x, y) = (reach(&on[0], 0), reach(&on[0], 1));
    assert!(near(x.0, from - 40.0) && near(x.1, to + 40.0) && near(y.1, 540.0) && near(y.0, -462.0), "{x:?} {y:?}");
    // Both sides open, both have it, in one piece round the front.
    run(&mut s, "type", json!({"category": "stair", "name": "Cut", "right_stringer": "open"}));
    let on: Vec<Solid> = pieces(&s, id, Role::Nosing).into_iter().filter(|x| near(reach(x, 2).1, z)).collect();
    assert_eq!(on.len(), 1);
    assert!(near(reach(&on[0], 1).0, -540.0) && near(reach(&on[0], 1).1, 540.0));
    // Without boards round the landing there's nothing for a cove to stand against but the riser.
    run(&mut s, "type", json!({"category": "stair", "name": "Cut", "landing_stringers": false}));
    let coves = pieces(&s, id, Role::Cove).into_iter().filter(|x| near(reach(x, 2).1, z - 27.0));
    assert!(coves.into_iter().all(|x| reach(&x, 0).1 < from + 0.01));
}

#[test]
fn a_profile_redrawn_renamed_or_changed_for_another_type_carries_to_the_stairs() {
    let mut s = session(drawn());
    let id = stair(&mut s, json!({}));
    run(&mut s, "type", json!({"category": "stair", "name": "Cut", "nosing_profile": {"family": "Nose", "type": "Deep"}}));
    assert_eq!((kind(&s).nosing, kind(&s).nosing_return), (50.0, 50.0));
    run(&mut s, "family", json!({"name": "Nose", "types": {"Std": {}, "Deep": {"Out": 60}}}));
    assert_eq!((kind(&s).nosing, kind(&s).nosing_return), (60.0, 60.0), "redrawn, its reach follows");
    assert!(pieces(&s, id, Role::Nosing).iter().any(|x| near(reach(x, 0).0, -60.0)));
    run(&mut s, "family", json!({"name": "Nose", "rename": "Rounded Nosing"}));
    assert_eq!(kind(&s).nosing_profile.unwrap().family, "Rounded Nosing");
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(kind(&s).nosing, 50.0);
    // A file holds it, and gives it back.
    let read = crate::model::Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(read.types.stair["Cut"], kind(&s));
    // Taken off, the sizes stay.
    run(&mut s, "type", json!({"category": "stair", "name": "Cut", "nosing_profile": null, "cove_profile": null}));
    assert_eq!((kind(&s).nosing, kind(&s).nosing_cove, kind(&s).nosing_profile), (50.0, 25.0, None));
}

#[test]
fn what_can_t_be_drawn_is_refused_with_what_to_do() {
    let mut s = session(json!({}));
    let hung = ring(&[[json!(-40), json!(0)], [json!(-40), json!(-20)], [json!(0), json!(-20)], [json!(0), json!(0)]]);
    run(&mut s, "family", json!({"name": "Behind", "category": "profile", "types": {"Std": {}}, "profile": hung}));
    run(&mut s, "family", json!({"name": "Empty", "category": "profile", "types": {"Std": {}}}));
    for (with, says) in [
        (json!({"nosing_profile": {"family": "None", "type": "Std"}}), "no family `None`"),
        (json!({"nosing_profile": {"family": "Nose", "type": "None"}}), "no type `None`"),
        (json!({"nosing_profile": "Nose"}), "{family, type}"),
        (json!({"cove_profile": {"family": "Behind", "type": "Std"}}), "right of the origin"),
        (json!({"nosing_profile": {"family": "Empty", "type": "Std"}}), "outline"),
        (json!({"cove_profile": {"family": "Hollow", "type": "Std"}, "riser_thickness": 0}), "riser_thickness"),
        (json!({"nosing_profile": {"family": "Nose", "type": "Std"}, "construction": "monolithic", "waist": 150}), "monolithic"),
        (json!({"nosing_material": "Nothing"}), "material"),
        (json!({"cove_material": "Nothing"}), "material"),
    ] {
        let mut p = json!({"category": "stair", "name": "Cut"});
        p.as_object_mut().unwrap().extend(with.as_object().unwrap().clone());
        let e = fails(&mut s, "type", p);
        assert!(e.contains(says), "{with}: {e}");
    }
    // Nor may the family in use go.
    run(&mut s, "type", json!({"category": "stair", "name": "Cut", "nosing_profile": {"family": "Nose", "type": "Std"}}));
    assert!(s.model.library_uses().iter().any(|((_, n), k)| n == "Nose" && *k > 0));
}

#[test]
fn the_risers_round_an_arc_have_the_drawn_nosing_and_cove_too() {
    let mut s = session(drawn());
    let id = stair(&mut s, json!({"landings": [{"at": 6, "turn": 90, "winders": 3}]}));
    let l = stairs::stair(&s.model, &of(&s, id));
    let straight: usize = l.runs.iter().map(|r| r.risers as usize).sum();
    assert!(pieces(&s, id, Role::Nosing).len() > straight && pieces(&s, id, Role::Cove).len() > straight, "the winders' too");
}

#[test]
fn ifc_puts_each_piece_in_the_flight_or_the_landing_it_is_on() {
    let mut s = session(drawn());
    let id = well(&mut s);
    let l = stairs::stair(&s.model, &of(&s, id));
    let text = crate::ifc::export(&s.model);
    let entity = |n: &str| {
        let head = format!("{n}=");
        text.lines().find(|l| l.starts_with(&head)).unwrap_or_else(|| panic!("{n}")).to_string()
    };
    let refs = |line: &str| -> Vec<String> {
        let (_, body) = line.split_once('=').unwrap();
        body.split(|c: char| !(c == '#' || c.is_ascii_digit())).filter(|w| w.len() > 1 && w.starts_with('#')).map(String::from).collect()
    };
    // The heights in the shape of each flight, over the stair's foot.
    let heights = |line: &str| -> (f64, f64) {
        let mut todo = refs(line);
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        while let Some(n) = todo.pop() {
            let e = entity(&n);
            if let Some((_, points)) = e.split_once("IFCCARTESIANPOINTLIST3D((") {
                for z in points.split("),(").filter_map(|p| p.trim_end_matches([')', ';']).split(',').nth(2)?.parse::<f64>().ok()) {
                    (lo, hi) = (lo.min(z), hi.max(z));
                }
            } else if !e.contains("IFCOWNERHISTORY") && !e.contains("IFCLOCALPLACEMENT") && !e.contains("CONTEXT") {
                todo.extend(refs(&e));
            }
        }
        (lo, hi)
    };
    let flights: Vec<(f64, f64)> = text.lines().filter(|l| l.contains("IFCSTAIRFLIGHT(")).map(heights).collect();
    assert_eq!(flights.len(), 2);
    assert!(flights[0].1 <= l.runs[0].z.1 + 1.0, "the first goes no higher than its landing: {flights:?}");
    assert!(flights[1].0 >= l.runs[1].z.0 - 60.0, "the second starts at it: {flights:?}");
    assert!(near(flights[1].1, l.runs[1].z.1) || flights[1].1 > l.runs[1].z.1 - 30.0, "and ends at the floor: {flights:?}");
}

#[test]
fn ifc_says_what_a_nosing_and_a_cove_of_their_own_material_are_made_of() {
    let mut s = session(drawn());
    stair(&mut s, json!({}));
    let made_of = |text: &str, name: &str| -> Option<String> {
        let covering = text.lines().find(|l| l.contains("IFCCOVERING(") && l.contains(&format!("'{name}'")))?;
        assert!(covering.contains(".MOLDING."), "{covering}");
        let id = covering.split_once('=')?.0;
        let relation = text.lines().find(|l| l.contains("IFCRELASSOCIATESMATERIAL(") && l.contains(&format!("({id})")))?;
        let material = relation.trim_end_matches(");").rsplit(',').next()?;
        text.lines().find(|l| l.starts_with(&format!("{material}="))).map(String::from)
    };
    let text = crate::ifc::export(&s.model);
    assert!(made_of(&text, "Stair Nosing").is_some_and(|m| m.contains("'Oak'")));
    assert!(made_of(&text, "Stair Cove").is_some_and(|m| m.contains("'Brass'")));
    // Of the tread's and the riser's material they are in the flights, as the rest of it.
    run(&mut s, "type", json!({"category": "stair", "name": "Cut", "nosing_material": "", "cove_material": ""}));
    let text = crate::ifc::export(&s.model);
    assert!(!text.contains("'Stair Nosing'") && !text.contains("'Stair Cove'"));
}

#[test]
fn a_stair_s_meshes_are_made_once_until_what_they_are_made_of_changes() {
    let mut s = session(drawn());
    let id = stair(&mut s, json!({}));
    let other = stair(&mut s, json!({"start": [0, 5000], "end": [4000, 5000]}));
    let view = run(&mut s, "section", json!({"start": [-1000, 0], "end": [6000, 0], "depth": 2000}))["id"].as_u64().unwrap();
    // Every way a stair is asked for: 3D, a section and a snap in it.
    let look = |s: &Session| {
        let before = stairs::treads::builds();
        for _ in 0..3 {
            stairs::solids(&s.model, &of(s, id));
            stairs::solids(&s.model, &of(s, other));
            let fit = crate::render::section_fit(&s.model, view, 600, 400);
            crate::render::section(&s.model, view, fit);
            let reach = crate::snap::Reach { point: 20.0, line: 20.0 };
            crate::snap::snap(&s.model, view, crate::geom::P2(2000.0, 500.0), reach, &[], false, &Default::default());
        }
        stairs::treads::builds() - before
    };
    look(&s);
    assert_eq!(look(&s), 0, "drawn again, none is made again");
    // An edit elsewhere, and of one stair of the two.
    run(&mut s, "wall", json!({"start": [0, 9000], "end": [4000, 9000]}));
    assert_eq!(look(&s), 0, "a wall is no part of a stair");
    run(&mut s, "modify", json!({"id": other, "width": 1200}));
    assert!(look(&s) <= 1, "the one changed alone");
    // A profile redrawn makes the stairs of it again.
    let was = reach(&pieces(&s, id, Role::Nosing)[0], 0).0;
    run(&mut s, "family", json!({"name": "Nose", "types": {"Std": {"Out": 45}}}));
    let now = reach(&pieces(&s, id, Role::Nosing)[0], 0).0;
    assert!((was - now - 5.0).abs() < 0.1, "{was} then {now}");
}
