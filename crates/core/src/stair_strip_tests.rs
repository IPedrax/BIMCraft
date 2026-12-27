//! Contrast strips along a stair's steps (`strip_width`), through what the 3D view, plans and IFC make of them.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::stairs::{self, Role, Solid};

fn run(s: &mut Session, name: &str, p: Value) -> Value {
    s.execute(name, &p).unwrap_or_else(|e| panic!("{name} {p}: {e}"))
}

/// A stair as `more` says, of a steel pan type with strips as `strips` says.
fn stair(more: Value, strips: Value) -> (Session, u64) {
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Yellow", "color": [240, 200, 20]}));
    let mut t = json!({"category": "stair", "name": "Steel Pan - Channel Stringers"});
    t.as_object_mut().unwrap().extend(strips.as_object().unwrap().clone());
    run(&mut s, "type", t);
    let mut p = json!({"start": [0, 0], "angle": 0, "height": 3000, "width": 1200, "riser": 170, "tread": 280,
                       "type": "Steel Pan - Channel Stringers"});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    (s, id)
}

fn st(s: &Session, id: u64) -> crate::model::Stair {
    match s.model.elements.get(id) {
        Some(crate::model::Element::Stair(st)) => st.clone(),
        _ => panic!("a stair"),
    }
}

/// The strips among a stair's solids, each as the box it stands in: x, y and z from and to.
fn strips(s: &Session, id: u64) -> Vec<[f64; 6]> {
    let boxed = |s: &Solid| {
        s.shape.tris().iter().flatten().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN, f64::MAX, f64::MIN], |b, p| {
            [b[0].min(p[0]), b[1].max(p[0]), b[2].min(p[1]), b[3].max(p[1]), b[4].min(p[2]), b[5].max(p[2])]
        })
    };
    stairs::solids(&s.model, &st(s, id)).unwrap().iter().filter(|x| x.role == Role::Strip).map(boxed).collect()
}

const STRIP: fn() -> Value = || json!({"strip_width": 50, "strip_setback": 10, "strip_material": "Yellow"});

#[test]
fn every_step_has_a_strip_back_from_its_edge_between_the_stringers() {
    let (s, id) = stair(json!({}), STRIP());
    let (n, each, _) = s.model.flight(&st(&s, id));
    let made = strips(&s, id);
    assert_eq!(made.len(), n as usize, "one on each step and one at the head");
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    for (i, b) in made.iter().enumerate() {
        // The step's edge stands 25 mm out past its riser.
        let front = i as f64 * 280.0 - 25.0 + 10.0;
        assert!(near(b[0], front) && near(b[1], front + 50.0), "{i}: {b:?}");
        assert!(near(b[2], -525.0) && near(b[3], 525.0), "{i}: {b:?}");
        assert!(near(b[4], (i + 1) as f64 * each) && b[5] > b[4], "{i}: {b:?}");
    }
    let t = &s.model.types.stair["Steel Pan - Channel Stringers"];
    let solids = stairs::solids(&s.model, &st(&s, id)).unwrap();
    assert!(solids.iter().filter(|x| x.role == Role::Strip).all(|x| x.material(t) == "Yellow"));
}

#[test]
fn strips_at_the_ends_only_are_on_each_flight_s_first_and_last_step() {
    let mut strip = STRIP();
    strip["strip_ends"] = json!(true);
    let (s, id) = stair(json!({"landings": [{"at": 9, "turn": 180}]}), strip);
    assert_eq!(strips(&s, id).len(), 4);
    // Winders carry the flight on round their turn: the bottom and the top of it all, and nothing between.
    let mut strip = STRIP();
    strip["strip_ends"] = json!(true);
    let (s, id) = stair(json!({"landings": [{"at": 6, "turn": 90, "winders": 3}]}), strip);
    assert_eq!(strips(&s, id).len(), 2);
}

#[test]
fn a_winder_and_a_spiral_have_strips_that_stay_on_their_treads() {
    for more in [json!({"landings": [{"at": 6, "turn": 90, "winders": 3}]}), json!({"spiral": {"radius": 900, "sweep": 300}})] {
        let (s, id) = stair(more.clone(), STRIP());
        let l = stairs::stair(&s.model, &st(&s, id));
        let t = s.model.types.stair["Steel Pan - Channel Stringers"].clone();
        let made = stairs::strip::strips(&s.model, &st(&s, id), &t, &l);
        let (n, ..) = s.model.flight(&st(&s, id));
        assert!(made.len() + 1 >= n as usize && made.len() <= n as usize, "{more}: {} of {n}", made.len());
        for strip in &made {
            let c = crate::geom::centroid(&strip.ring);
            let on_pad = l.pads.iter().any(|p| (p.z - strip.z).abs() < 1.0 && crate::geom::contains(&p.ring, c));
            let on_run = l.runs.iter().any(|r| r.risers > 0 && strip.z > r.z.0 && strip.z <= r.z.1 + 1.0);
            assert!(on_pad || on_run || strip.z >= 2999.0, "{more}: a strip at {c:?}, {} high, is on no tread", strip.z);
        }
    }
}

#[test]
fn a_plan_draws_the_strips_and_ifc_gives_them_their_material() {
    let lines = |strip: Value| {
        let (s, id) = stair(json!({}), strip);
        let level = s.model.levels()[0].0;
        let view = crate::render::View { angle: 0.0, scale: 0.1, cx: 2000.0, cy: 0.0, width: 800, height: 600 };
        (crate::render::draw(&s.model, level, view).prims.len(), s, id)
    };
    let (without, ..) = lines(json!({}));
    let (with, s, _) = lines(STRIP());
    assert!(with >= without + 17, "{without} lines without, {with} with");
    let ifc = crate::ifc::export(&s.model);
    assert_eq!(ifc.matches("'Stair Nosing Strip'").count(), 1);
    assert!(ifc.contains("Yellow"));
}

#[test]
fn a_type_without_strips_makes_none_and_a_bad_one_is_refused() {
    let (mut s, id) = stair(json!({}), json!({}));
    assert!(strips(&s, id).is_empty());
    for bad in [json!({"strip_width": -1}), json!({"strip_setback": 1e9}), json!({"strip_material": "Nope"}), json!({"strip_ends": 3})] {
        let mut p = json!({"category": "stair", "name": "Steel Pan - Channel Stringers"});
        p.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone());
        assert!(s.execute("type", &p).is_err(), "{bad}");
    }
}
