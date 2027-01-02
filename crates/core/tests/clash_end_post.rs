//! A clash belongs to the two solid parts, even when a distant bend folds a guard's sweep.
#![allow(clippy::unwrap_used, clippy::panic)]

use bimcraft_core::engine::Session;
use serde_json::{Value, json};

fn stair(length: f64, end: f64) -> Session {
    stair_at(length, end, -155.2)
}

fn stair_at(length: f64, end: f64, offset: f64) -> Session {
    let mut s = Session::new();
    s.script(&format!(r#"level {{"elevation":30000,"name":"A"}}
level {{"elevation":33000,"name":"B"}}
type {{"category":"stair","name":"Flight","waist":0,"tread_thickness":38.1,"riser_thickness":0,"nosing":25,"stringer_width":38.1,"stringer_depth":235,"material":"Pine"}}
type {{"category":"railing","name":"Guard","height":1000,"spacing":120}}
type {{"category":"floor","name":"Deck","thickness":38.1}}
@s = stair {{"start":[12000.0,0],"angle":0,"level":"A","top_level":"B","type":"Flight","top_offset":155.2,"width":1219.2,"riser":178,"tread":279.4,"landings":[{{"at":8,"turn":180,"length":{length}}}]}}
railing {{"host":"@s","side":"left","over_stringer":true,"newel_seat":"tread","type":"Guard"}}
floor {{"level":"B","type":"Deck","offset":{offset},"boundary":[[10500.0,-609.6],[{end},-609.6],[{end},1828.8],[10400.048,1828.8],[10400.048,0],[10500.0,0]]}}"#)).unwrap();
    s
}

fn clash(s: &mut Session, a: &str, b: &str) -> Value {
    let r = s.execute("clash", &json!({"a":[a],"b":[b]})).unwrap();
    assert!(r["skipped_geometry"].as_array().unwrap().is_empty(), "{r}");
    r
}

fn check_end_post(r: &Value, width: f64) {
    let hits = r["clashes"].as_array().unwrap();
    assert_eq!(hits.len(), 1, "{r}");
    let h = &hits[0];
    let close = |value: &Value, want: f64| assert!((value.as_f64().unwrap() - want).abs() < 1e-5, "expected {want}, got {value}: {h}");
    close(&h["volume_mm3"], width * 20.0 * 38.1);
    for (axis, (lo, hi)) in [(11990.0, 11990.0 + width), (618.65, 638.65), (32806.7, 32844.8)].into_iter().enumerate() {
        close(&h["bounds"][0][axis], lo);
        close(&h["bounds"][1][axis], hi);
        close(&h["at"][axis], (lo + hi) / 2.0);
    }
}

#[test]
fn a_tight_guard_return_cannot_move_the_clash_outside_the_end_post() {
    let mut s = stair(1150.25, 12000.0);
    check_end_post(&clash(&mut s, "railing", "floor"), 10.0);
    check_end_post(&clash(&mut s, "floor", "railing"), 10.0);
}

#[test]
fn a_real_cut_into_the_rail_itself_survives_a_local_retry() {
    // Raise the deck a metre: just the triangular tip of the 50 mm wide sloping rail is in it.
    for length in [1100.0, 1150.25] {
        let r = clash(&mut stair_at(length, 12000.0, 844.8), "railing", "floor");
        let hits = r["clashes"].as_array().unwrap();
        assert_eq!(hits.len(), 1, "{r}");
        let h = &hits[0];
        let span = |k: usize| h["bounds"][1][k].as_f64().unwrap() - h["bounds"][0][k].as_f64().unwrap();
        assert!((span(1) - 50.0).abs() < 1e-5, "{h}");
        let volume = h["volume_mm3"].as_f64().unwrap();
        assert!((volume - 1140.59).abs() < 0.01, "{h}");
        assert!((volume - span(0) * span(1) * span(2) / 2.0).abs() < 1e-5, "{h}");
    }
}

#[test]
fn the_same_post_intersects_the_floor_with_a_longer_or_shorter_return() {
    for length in [1100.0, 1149.9, 1150.26] {
        check_end_post(&clash(&mut stair(length, 12000.0), "railing", "floor"), 10.0);
    }
}

#[test]
fn no_clash_up_to_contact_and_only_the_part_of_the_post_inside_the_floor_after_it() {
    for end in [11989.0, 11990.0] {
        let r = clash(&mut stair(1150.25, end), "railing", "floor");
        assert!(r["clashes"].as_array().unwrap().is_empty(), "{r}");
    }
    for width in [0.5, 20.0] {
        check_end_post(&clash(&mut stair(1150.25, 11990.0 + width), "railing", "floor"), width);
    }
}
