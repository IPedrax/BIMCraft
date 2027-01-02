//! An edited step at a framed wall's foot must be empty in both the member list and the solids (issue 1426).
#![allow(clippy::unwrap_used, clippy::panic)]

use bimcraft_core::engine::Session;
use bimcraft_core::framing::{self, Framing, Member, Role};
use bimcraft_core::model::Model;
use serde_json::{Value, json};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn wall(base: i32) -> (Session, u64) {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category":"framing","name":"Stud frame","depth":90}));
    run(
        &mut s,
        "type",
        json!({"category":"wall","name":"Stud","layers":[{"function":"structure","material":"Pine","framed":true,"thickness":90}],"framing":"Stud frame"}),
    );
    let id =
        run(&mut s, "wall", json!({"points":[[0,0],[4200,0]],"type":"Stud","height":2500,"base_offset":base}))["ids"][0].as_u64().unwrap();
    (s, id)
}

fn member<'a>(f: &'a Framing, key: &str) -> &'a Member {
    f.members.iter().find(|m| m.key == key).unwrap_or_else(|| panic!("{key} not framed"))
}

fn step() -> Value {
    json!([[[64, 0], [4200, 0], [4200, 2500], [0, 2500], [0, 1680], [64, 1680]]])
}

#[test]
fn the_recess_raises_the_start_stud_and_splits_the_plate_without_moving_the_grid() {
    let (mut s, id) = wall(0);
    let plain = framing::wall(&s.model, id).unwrap().unwrap();
    let reply = run(&mut s, "edit_profile", json!({"id":id,"profile":step()}));
    assert_eq!(reply["area_m2"], 10.39);
    let f = framing::wall(&s.model, id).unwrap().unwrap();
    assert!(f.warnings.is_empty(), "{:?}", f.warnings);
    for m in &f.members {
        assert!(m.s[0] >= 64.0 || m.bottom.iter().all(|z| *z >= 1680.0), "{} is in the recess", m.key);
    }
    let plates: Vec<_> = f.members.iter().filter(|m| m.role == Role::BottomPlate).map(|m| (m.s, m.bottom)).collect();
    assert_eq!(plates, [([0.0, 64.0], [1680.0; 2]), ([64.0, 4200.0], [0.0; 2])]);
    assert_eq!(member(&f, "stud/start").bottom, [1718.0; 2]);
    assert!(f.members.iter().any(|m| m.role == Role::Stud && m.s == [64.0, 102.0] && m.bottom == [38.0; 2]));
    for m in plain.members.iter().filter(|m| m.s[0] >= 102.0 || m.role == Role::TopPlate) {
        assert_eq!(member(&f, &m.key), m);
    }
    let (saved, errors) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(errors.is_empty());
    assert_eq!(framing::wall(&saved, id).unwrap().unwrap(), f);
    run(&mut s, "undo", json!({}));
    assert_eq!(framing::wall(&s.model, id).unwrap().unwrap(), plain);
}

#[test]
fn a_mirrored_step_and_its_blocking_follow_the_wall_base() {
    let (mut s, id) = wall(300);
    run(&mut s, "type", json!({"category":"framing","name":"Stud frame","blocking":[1200,2000]}));
    run(&mut s, "edit_profile", json!({"id":id,"profile":[[[0,0],[4070,0],[4070,1680],[4200,1680],[4200,2500],[0,2500]]]}));
    let f = framing::wall(&s.model, id).unwrap().unwrap();
    assert_eq!(member(&f, "stud/end").bottom, [2018.0; 2]);
    assert!(f.members.iter().any(|m| m.role == Role::Stud && m.s == [4032.0, 4070.0] && m.bottom == [338.0; 2]));
    assert!(f.members.iter().all(|m| m.s[1] <= 4070.0 || m.bottom.iter().all(|z| *z >= 1980.0)), "a member enters the recess");
    assert!(f.members.iter().any(|m| m.role == Role::Blocking && m.s[0] >= 4070.0));
}

#[test]
fn the_two_top_plates_follow_a_high_and_a_low_part_without_a_diagonal_stud() {
    let (mut s, id) = wall(0);
    run(&mut s, "edit_profile", json!({"id":id,"profile":[[[0,0],[4200,0],[4200,2500],[812,2500],[812,1730],[0,1730]]]}));
    let f = framing::wall(&s.model, id).unwrap().unwrap();
    assert_eq!(f.members.iter().filter(|m| m.role == Role::TopPlate).count(), 4);
    assert_eq!(member(&f, "stud/start").top, [1654.0; 2]);
    assert!(f.members.iter().all(|m| m.s[0] >= 812.0 || m.top.iter().all(|z| *z <= 1730.0)));
    assert!(f.members.iter().all(|m| m.top[0] == m.top[1] && m.bottom[0] == m.bottom[1]));
}

#[test]
fn a_profile_with_an_internal_opening_is_never_silently_treated_as_a_rectangle() {
    let (mut s, id) = wall(0);
    run(
        &mut s,
        "edit_profile",
        json!({"id":id,"profile":[[[0,0],[4200,0],[4200,2500],[0,2500]],[[300,200],[300,1800],[800,1800],[800,200]]]}),
    );
    let result = run(&mut s, "framing", json!({"id":id}));
    let warning = result["warnings"][0].as_str().unwrap();
    assert!(warning.contains("profile") && warning.contains("cut list") && warning.contains(&id.to_string()), "{warning}");
}
