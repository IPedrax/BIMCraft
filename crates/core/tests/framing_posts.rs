//! An existing post and a derived wall stud must not silently count twice (issue 1422).
#![allow(clippy::unwrap_used, clippy::panic)]

use bimcraft_core::engine::Session;
use serde_json::{Value, json};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn wall() -> (Session, u64) {
    let mut s = Session::new();
    let w = run(&mut s,"wall",json!({"points":[[0,0],[3000,0]],"level":"Level 1","top_level":"Level 2","type":"Timber Frame - 134mm"}))["ids"][0].as_u64().unwrap();
    run(&mut s, "type", json!({"category":"structuralcolumn","name":"Post","width":114,"depth":89}));
    (s, w)
}

fn post(s: &mut Session, x: f64, y: f64, height: i32, angle: i32) -> u64 {
    run(s, "structural_column", json!({"type":"Post","at":[x,y],"height":height,"angle":angle,"level":"Level 1"}))["id"].as_u64().unwrap()
}

fn frame(s: &mut Session, w: u64, studs: u64) -> Value {
    let f = run(s, "framing", json!({"id":w}));
    let rows = f["cut_list"].as_array().unwrap();
    assert_eq!(rows.iter().filter(|r| r["role"] == "stud").map(|r| r["count"].as_u64().unwrap()).sum::<u64>(), studs);
    assert_eq!(f["members"].as_array().unwrap().len() as u64, studs + 3);
    f
}

fn warning(f: &Value, w: u64, p: u64, key: &str, action: &str) {
    let rows = f["warnings"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    let text = rows[0].as_str().unwrap();
    for s in [w.to_string(), p.to_string(), key.to_string(), action.to_string()] {
        assert!(text.contains(&s), "{s} missing from {text}");
    }
}

#[test]
fn post_replaces_only_the_coincident_stud_and_the_result_follows_the_post() {
    let (mut s, w) = wall();
    let mut base = frame(&mut s, w, 9);
    let p = post(&mut s, 406.4, -10.0, 3000, 0);
    let f = frame(&mut s, w, 8);
    warning(&f, w, p, "stud/1", "omitted");
    let members = base["members"].as_array_mut().unwrap();
    members.retain(|m| m["key"] != "stud/1");
    assert_eq!(f["members"], base["members"]);
    run(&mut s, "move", json!({"ids":[p],"by":[406.4,0]}));
    let moved = frame(&mut s, w, 8);
    warning(&moved, w, p, "stud/2", "omitted");
    assert!(moved["members"].as_array().unwrap().iter().any(|m| m["key"] == "stud/1"));
    run(&mut s, "delete", json!({"ids":[p]}));
    assert_eq!(frame(&mut s, w, 9)["warnings"], json!([]));
    run(&mut s, "undo", json!({}));
    assert_eq!(frame(&mut s, w, 8), moved);
}

#[test]
fn partial_overlaps_keep_the_stud_for_review() {
    for (x, y, h) in [(464.0, -10.0, 3000), (406.4, 10.0, 3000), (406.4, -10.0, 1800)] {
        let (mut s, w) = wall();
        let p = post(&mut s, x, y, h, 0);
        warning(&frame(&mut s, w, 9), w, p, "stud/1", "kept");
    }
}

#[test]
fn contacts_and_clear_gaps_do_not_warn() {
    for (x, y, h) in [(482.4, -10.0, 3000), (406.4, 79.0, 3000), (406.4, -10.0, 38), (530.0, -10.0, 3000)] {
        let (mut s, w) = wall();
        post(&mut s, x, y, h, 0);
        assert_eq!(frame(&mut s, w, 9)["warnings"], json!([]));
    }
}

#[test]
fn edited_and_end_studs_are_retained_and_a_manual_exclusion_still_works() {
    let (mut s, w) = wall();
    run(&mut s, "framing_member", json!({"id":w,"key":"stud/1","mark":"A1"}));
    let p = post(&mut s, 406.4, -10.0, 3000, 0);
    warning(&frame(&mut s, w, 9), w, p, "stud/1", "kept");
    run(&mut s, "framing_member", json!({"id":w,"key":"stud/1","reset":true}));
    warning(&frame(&mut s, w, 8), w, p, "stud/1", "omitted");
    run(&mut s, "framing_member", json!({"id":w,"key":"stud/1","exclude":true}));
    assert_eq!(frame(&mut s, w, 8)["warnings"], json!([]));
    run(&mut s, "move", json!({"ids":[p],"by":[-387.4,0]}));
    warning(&frame(&mut s, w, 8), w, p, "stud/start", "kept");
}

#[test]
fn use_the_rotated_solid_instead_of_its_bounds() {
    let (mut s, w) = wall();
    let p = post(&mut s, 406.4, -10.0, 3000, 90);
    warning(&frame(&mut s, w, 8), w, p, "stud/1", "omitted");
    let (mut s, w) = wall();
    let p = post(&mut s, 406.4, -10.0, 3000, 45);
    warning(&frame(&mut s, w, 9), w, p, "stud/1", "kept");
}

#[test]
fn only_posts_that_stand_with_the_wall_are_considered() {
    let (mut s, w) = wall();
    let p = post(&mut s, 406.4, -10.0, 3000, 0);
    run(&mut s, "modify", json!({"id":p,"params":{"Phase Created":"New Construction"}}));
    warning(&frame(&mut s, w, 9), w, p, "stud/1", "kept");
    run(&mut s, "modify", json!({"id":w,"params":{"Phase Demolished":"Demolition"}}));
    assert_eq!(frame(&mut s, w, 9)["warnings"], json!([]));
    let (mut s, w) = wall();
    let p = post(&mut s, 406.4, -10.0, 3000, 0);
    run(&mut s, "option", json!({"set":"Design","options":["A","B"]}));
    run(&mut s, "modify", json!({"id":w,"params":{"Design Option":"Design: A"}}));
    run(&mut s, "modify", json!({"id":p,"params":{"Design Option":"Design: B"}}));
    assert_eq!(frame(&mut s, w, 9)["warnings"], json!([]));
    run(&mut s, "modify", json!({"id":p,"params":{"Design Option":"Design: A"}}));
    warning(&frame(&mut s, w, 8), w, p, "stud/1", "omitted");
}

#[test]
fn the_void_in_a_hollow_section_is_not_a_post_and_the_web_does_not_replace_a_stud() {
    let (mut s, w) = wall();
    run(&mut s, "type", json!({"category":"structuralcolumn","name":"Tube","shape":"RHS","width":200,"depth":150,"thickness":8}));
    let p =
        run(&mut s, "structural_column", json!({"type":"Tube","at":[406.4,-10],"level":"Level 1","height":3000}))["id"].as_u64().unwrap();
    assert_eq!(frame(&mut s, w, 9)["warnings"], json!([]));
    run(&mut s, "move", json!({"ids":[p],"by":[95,0]}));
    warning(&frame(&mut s, w, 9), w, p, "stud/1", "kept");
}

#[test]
fn the_framing_schedule_drops_the_same_key_and_the_choice_round_trips_without_an_edit() {
    let (mut s, w) = wall();
    let p = post(&mut s, 406.4, -10.0, 3000, 0);
    let schedule = run(&mut s, "schedule", json!({"name":"Members","category":"framingmembers","fields":["Host","Key"]}));
    let rows = schedule["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 11);
    assert!(rows.iter().all(|row| row[1] != "stud/1"));
    let (model, left_out) = bimcraft_core::model::Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty());
    assert!(model.wall(w).unwrap().framing_edits.is_empty());
    let f = bimcraft_core::framing::wall(&model, w).unwrap().unwrap();
    assert_eq!(f.members.len(), 11);
    assert!(f.warnings[0].contains(&p.to_string()));
}
