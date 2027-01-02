//! Closing a three-way framed corner must not leave three short plates around an empty junction (issue 1425).
#![allow(clippy::unwrap_used, clippy::panic)]

use bimcraft_core::engine::Session;
use bimcraft_core::framing::{self, Role};
use bimcraft_core::geom::P2;
use serde_json::{Value, json};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn stud(s: &mut Session, p: [[f64; 2]; 2]) -> u64 {
    run(s, "wall", json!({"points":p,"type":"Stud","height":2800}))["ids"][0].as_u64().unwrap()
}

fn junction(offset: f64, angle: f64, reversed: u8, order: [usize; 3]) -> (Session, [u64; 3]) {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category":"framing","name":"Stud frame","depth":90}));
    run(
        &mut s,
        "type",
        json!({"category":"wall","name":"Stud","layers":[{"function":"structure","material":"Pine","framed":true,"thickness":90}],"framing":"Stud frame"}),
    );
    let x = P2(angle.cos(), angle.sin());
    let rotate = |[u, v]: [f64; 2]| {
        let p = x * u + x.perp() * v;
        [p.0, p.1]
    };
    let walls = [[[offset, 0.0], [offset, 200.0]], [[-1800.0, 0.0], [0.0, 0.0]], [[0.0, -6000.0], [0.0, 0.0]]];
    let mut ids = [0; 3];
    for i in order {
        let mut pts = walls[i].map(rotate);
        if reversed & (1 << i) != 0 {
            pts.reverse();
        }
        ids[i] = stud(&mut s, pts);
    }
    (s, ids)
}

fn check(offset: f64, angle: f64, reversed: u8, order: [usize; 3]) {
    let (s, ids) = junction(offset, angle, reversed, order);
    let x = P2(angle.cos(), angle.sin());
    // In the original coordinate system the cross wall spans both branch faces. No ply is cut at the
    // short arm's apparent tee. A lap from each side would occupy the same space twice.
    let expected = [(x.perp(), 45.0, 200.0), (x, -1800.0, offset.max(0.0) + 45.0), (x.perp(), -6000.0, -45.0)];
    for (id, (axis, from, to)) in ids.into_iter().zip(expected) {
        let f = framing::wall(&s.model, id).unwrap().unwrap();
        let outline = bimcraft_core::walls::outline(&s.model, id);
        assert_eq!(outline.len(), 4, "a square end in plan, with no diagonal left across the framing: {outline:?}");
        for p in outline {
            let along = p.dot(axis);
            assert!((along - from).abs() < 1e-5 || (along - to).abs() < 1e-5, "wall {id} has an unexpected plan corner at {along}");
        }
        let plates = f.members.iter().filter(|m| matches!(m.role, Role::BottomPlate | Role::TopPlate));
        assert_eq!(plates.clone().count(), 3, "{id} {:?}", f.warnings);
        for member in plates {
            let ring = f.ring(member);
            let lo = ring.iter().map(|q| q.dot(axis)).fold(f64::INFINITY, f64::min);
            let hi = ring.iter().map(|q| q.dot(axis)).fold(f64::NEG_INFINITY, f64::max);
            assert!(
                (lo - from).abs() < 1e-5 && (hi - to).abs() < 1e-5,
                "{} of wall {id} spans {lo}..{hi}, expected {from}..{to}",
                member.key
            );
        }
    }
}

#[test]
fn the_22_mm_offset_does_not_leave_the_origin_empty() {
    check(-22.0, 0.0, 0, [0, 1, 2]);
}

#[test]
fn reversing_mirroring_or_rotating_the_join_keeps_it_closed() {
    check(22.0, 0.0, 7, [2, 1, 0]);
    check(-44.0, 0.37, 4, [1, 0, 2]);
    check(-22.0, -0.21, 3, [2, 0, 1]);
    check(0.0, 0.0, 2, [1, 2, 0]);
}

#[test]
fn a_real_side_tee_still_laps_the_upper_plate_farther_along_the_same_wall() {
    let (mut s, [_, cross, _]) = junction(-22.0, 0.0, 0, [0, 1, 2]);
    let side = stud(&mut s, [[-900.0, 0.0], [-900.0, 800.0]]);
    let f = framing::wall(&s.model, cross).unwrap().unwrap();
    let upper: Vec<_> = f.members.iter().filter(|m| m.key.starts_with("top_plate/0/")).map(|m| m.s).collect();
    assert_eq!(upper, [[0.0, 855.0], [945.0, 1845.0]]);
    let f = framing::wall(&s.model, side).unwrap().unwrap();
    assert!(f.members.iter().any(|m| m.key.starts_with("top_plate/0/") && m.s[0] == -45.0));
}
