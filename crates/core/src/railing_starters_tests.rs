//! The starter library's railings for public stairs and ramps: each stands on a stair, a ramp and a line of its own.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, RailingPartKind, Side};
use crate::railings::starters::{GLASS, MESH, MIDDLE, PERFORATED, PICKETS, RAMP, TYPES, WALL};
use crate::railings::{self, Part, Piece};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn session() -> Session {
    let mut s = Session::new();
    let r = run(&mut s, "starters", json!({"category": "railing", "names": TYPES}));
    assert_eq!(r["added"].as_array().unwrap().len(), TYPES.len(), "{r}");
    s
}

fn of(s: &Session, id: &Value) -> crate::model::Railing {
    match s.model.elements.get(id.as_u64().unwrap()) {
        Some(Element::Railing(rl)) => rl.clone(),
        e => panic!("a railing, not {e:?}"),
    }
}

fn rails(all: &[Part], name: &str) -> Vec<Vec<crate::view3d::P3>> {
    let path = |p: &Part| if let Piece::Sweep { path, .. } = &p.piece { Some(path.clone()) } else { None };
    all.iter().filter(|p| p.at.kind == RailingPartKind::Rail && p.at.name == name && !p.bracket).filter_map(path).collect()
}

#[test]
fn a_ramp_comes_with_its_handrails_and_a_curb_on_its_open_side_in_one_step() {
    let mut s = session();
    // The wall along its left side, going up along x.
    run(&mut s, "wall", json!({"start": [-500, 700], "end": [9000, 700], "height": 3000}));
    let r = run(
        &mut s,
        "ramp",
        json!({"start": [0, 0], "end": [100, 0], "height": 600, "width": 1200, "slope": 8, "railings": {"type": RAMP, "wall_type": WALL}}),
    );
    let made = r["railings"].as_array().unwrap();
    assert_eq!(made.len(), 2, "{r}");
    let long = r["length"].as_f64().unwrap();
    let mut seen = Vec::new();
    for id in made {
        let rl = of(&s, id);
        seen.push((rl.side, rl.type_name.clone()));
        let all = railings::parts(&s.model, &rl);
        // Its handrail runs on level, a foot past both ends.
        let hand = rails(&all, "Handrail").concat();
        let (lo, hi) = hand.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q[0]), hi.max(q[0])));
        assert!((lo + 304.8).abs() < 60.0 && (hi - long - 304.8).abs() < 60.0, "{lo} to {hi} on a ramp {long} long");
        let curbs = rails(&all, "Curb").concat();
        if rl.type_name == WALL {
            assert!(curbs.is_empty());
            continue;
        }
        // The curb stands on the ramp, 4 inches high, as long as it.
        for q in &curbs {
            let under = q[0].clamp(0.0, long) * 0.08;
            assert!((q[2] - under - 50.8).abs() < 2.0, "the curb's middle at {q:?}");
        }
        let (lo, hi) = curbs.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q[0]), hi.max(q[0])));
        assert!(lo.abs() < 60.0 && (hi - long).abs() < 60.0, "{lo} to {hi}");
    }
    seen.sort_by_key(|x| x.0 == Some(Side::Right));
    assert_eq!(seen, [(Some(Side::Left), WALL.to_string()), (Some(Side::Right), RAMP.to_string())]);
    // Another word for them is refused, and so is the ramp.
    let n = s.model.elements.len();
    let e = s.execute("ramp", &json!({"start": [0, 9000], "end": [100, 9000], "height": 600, "railings": {"kind": RAMP}})).unwrap_err();
    assert!(e.to_string().contains("wall_type"), "{e}");
    assert_eq!(s.model.elements.len(), n);
}

#[test]
fn each_starter_railing_stands_on_a_stair_a_ramp_and_a_line() {
    let mut s = session();
    let w = json!([{"to": [0, 3000]}, {"to": [1400, 3000], "landing": true}, {"to": [1400, 0]}]);
    let st = run(&mut s, "stair", json!({"start": [0, 0], "path": w, "width": 1200}))["id"].clone();
    let ramp = run(&mut s, "ramp", json!({"start": [9000, 0], "end": [9000, 100], "height": 600}))["id"].clone();
    for name in TYPES {
        for p in [
            json!({"host": st, "side": "right", "type": name}),
            json!({"host": ramp, "side": "left", "type": name}),
            json!({"path": [[20000, 0], [24000, 0], [24000, 3000]], "type": name}),
        ] {
            let r = run(&mut s, "railing", p.clone());
            let rl = of(&s, &r["ids"][0]);
            let all = railings::parts(&s.model, &rl);
            let t = &s.model.types.railing[name];
            for r in &t.rails {
                assert!(
                    all.iter().any(|x| x.at.kind == RailingPartKind::Rail && x.at.name == r.name && !x.bracket),
                    "{name} {p}: no {}",
                    r.name
                );
                assert!(r.bracket.is_none() || all.iter().any(|x| x.bracket), "{name} {p}: nothing carries its {}", r.name);
            }
            assert_eq!(all.iter().any(|x| x.at.kind == RailingPartKind::Post), !t.posts.is_empty(), "{name} {p}");
            assert_eq!(all.iter().any(|x| x.at.kind == RailingPartKind::Panel), t.panel.is_some(), "{name} {p}");
            run(&mut s, "undo", json!({}));
        }
    }
    // The ones with a guard have it at 42 inches, and a handrail lower down.
    for name in [PICKETS, GLASS, MESH, PERFORATED] {
        assert!((s.model.types.railing[name].height - 1066.8).abs() < 1e-6, "{name}");
    }
    assert_eq!(s.model.types.railing[MIDDLE].rails.len(), 1);
}

#[test]
fn a_mesh_panel_is_wires_as_far_apart_as_asked_in_the_sheet_it_replaces() {
    let mut s = session();
    let st = run(&mut s, "stair", json!({"start": [0, 0], "end": [4000, 0], "width": 1000}))["id"].clone();
    let id = run(&mut s, "railing", json!({"host": st, "side": "left", "type": MESH}))["ids"][0].clone();
    let all = railings::parts(&s.model, &of(&s, &id));
    let mut plumb = Vec::new();
    let mut seen = 0;
    for p in &all {
        let Piece::Mesh { sheet: (ring, bottom, top), wires } = &p.piece else { continue };
        seen += 1;
        let (lo, hi) = ring.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
        for (r, b, t) in wires {
            let (a, z) = r.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
            assert!(a >= lo - 1e-6 && z <= hi + 1e-6, "within its sheet across");
            for q in [P2(a, r[0].1), P2(z, r[0].1)] {
                assert!(b.at(q) >= bottom.at(q) - 1e-6 && t.at(q) <= top.at(q) + 1e-6, "within its sheet up");
            }
            if z - a < 6.0 {
                plumb.push((p.at.index, (a + z) / 2.0));
            }
        }
    }
    assert!(seen > 1, "a panel in each bay");
    for w in plumb.windows(2).filter(|w| w[0].0 == w[1].0) {
        // One cut where the stretch changes is counted in each.
        let d = (w[1].1 - w[0].1).abs();
        assert!(d < 5.0 || (d - 50.8).abs() < 5.0, "{d} apart");
    }
    // It draws, and exports as one plate for each bay.
    let plan = run(&mut s, "render", json!({"view": "Level 1"}));
    assert!(!plan.is_null());
    for (mesh, why) in [
        (json!({"wire": 60, "across": 100, "up": 100}), "thick"),
        (json!({"wire": 5, "across": 5, "up": 100}), "apart"),
        (json!({"wire": 5, "across": 50, "up": 1e9}), "apart"),
    ] {
        let p = json!({"category": "railing", "name": "Bad", "height": 1000, "panel": {"thickness": 5, "mesh": mesh}});
        let e = s.execute("type", &p).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    }
}
