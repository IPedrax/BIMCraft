//! Tags on the real elements made by framing_members, as distinct from a framed host's computed members (issue 1417).

#![allow(clippy::unwrap_used, clippy::panic)]

use bimcraft_core::engine::Session;
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Model};
use bimcraft_core::{element_json, render};
use serde_json::{Value, json};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn joist(key: &str, y: i32) -> Value {
    json!({"key":key,"role":"joist","width":90,"depth":300,"start":[0,y,500],"end":[4000,y,500]})
}

fn tag_head(m: &Model, id: u64) -> (P2, P2) {
    let Some(Element::Tag(t)) = m.elements.get(id) else { panic!("no tag {id}") };
    m.tag_head(t).unwrap()
}

#[test]
fn a_joists_tag_follows_its_key_and_reads_its_current_length() {
    let mut s = Session::new();
    let mut a = joist("A", 200);
    let members = run(&mut s, "framing_members", json!({"members":[a]}));
    let host = members["members"][0]["id"].as_u64().unwrap();
    let tag = run(&mut s, "tag", json!({"level":"Level 1","ids":[host],"offset":[0,500]}))["ids"][0].as_u64().unwrap();
    assert_eq!(tag_head(&s.model, tag), (P2(2000.0, 200.0), P2(2000.0, 700.0)));
    assert_eq!(element_json(&s.model, tag)["text"], "90 x 300");
    run(&mut s, "tag_type", json!({"name":"Member length","of":"structuralframing","parts":[{"parameter":"Length"}]}));
    let tag =
        run(&mut s, "tag", json!({"ids":[host],"type":"Member length","orientation":"model","offset":[500,0]}))["ids"][0].as_u64().unwrap();
    assert_eq!(element_json(&s.model, tag)["text"], "4000");
    a["end"] = json!([0, 5200, 500]);
    let update = run(&mut s, "framing_members", json!({"members":[a]}));
    assert_eq!(update["members"][0]["guid"], members["members"][0]["guid"]);
    assert_eq!(tag_head(&s.model, tag).0, P2(0.0, 2700.0));
    assert_eq!(s.model.tag_point(host), Some([0.0, 2700.0, 500.0]));
    assert_eq!(element_json(&s.model, tag)["text"], "5000");
    let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty());
    assert_eq!(element_json(&back, tag)["text"], "5000");
    let view = render::View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 2700.0, width: 800, height: 700 };
    let d = render::draw(&back, 100000, view);
    let (mut x, mut y) = ((f32::MAX, f32::MIN), (f32::MAX, f32::MIN));
    for (p, owner) in d.prims.iter().zip(&d.owners) {
        if *owner == Some(tag)
            && let render::Prim::Line { pts, .. } = p
        {
            for &(u, v) in pts {
                x = (x.0.min(u), x.1.max(u));
                y = (y.0.min(v), y.1.max(v));
            }
        }
    }
    assert!(x.1 > x.0 && y.1 - y.0 > x.1 - x.0, "length reads along the turned joist: {x:?} {y:?}");
}

#[test]
fn tag_all_skips_hidden_and_already_tagged_members_and_handles_an_upright() {
    let mut s = Session::new();
    let mut post = joist("B", 1500);
    post["role"] = json!("stud");
    post["end"] = json!([0, 1500, 3200]);
    let r = run(&mut s, "framing_members", json!({"members":[joist("A",200),post,joist("C",3000)]}));
    let ids: Vec<u64> = r["members"].as_array().unwrap().iter().map(|m| m["id"].as_u64().unwrap()).collect();
    run(&mut s, "tag", json!({"ids":[ids[0]]}));
    run(&mut s, "graphics", json!({"hide_elements":[ids[2]],"view":"Level 1"}));
    let tagged = run(&mut s, "tag", json!({"category":"structuralframing","orientation":"model"}));
    assert_eq!(tagged["ids"].as_array().unwrap().len(), 1);
    let id = tagged["ids"][0].as_u64().unwrap();
    assert_eq!(tag_head(&s.model, id).0, P2(0.0, 1500.0));
    assert_eq!(s.model.tag_direction(ids[1]), None);
    assert_eq!(s.model.tag_point(ids[1]), Some([0.0, 1500.0, 1850.0]));
}

#[test]
fn pruning_a_system_removes_only_tags_on_the_lost_members_and_respects_pins() {
    let mut s = Session::new();
    let system = run(&mut s, "framing_system", json!({"kind":"manual","name":"F1"}))["id"].clone();
    let a = joist("A", 200);
    let r = run(&mut s, "framing_members", json!({"system":system,"members":[a,joist("B",2200)]}));
    let ids: Vec<_> = r["members"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    let tags = run(&mut s, "tag", json!({"ids":ids}))["ids"].clone();
    let prune = json!({"system":system,"members":[a],"prune":true});
    run(&mut s, "pin", json!({"ids":[tags[1]]}));
    assert!(s.execute("framing_members", &prune).unwrap_err().contains("pinned"));
    run(&mut s, "unpin", json!({"ids":[tags[1]]}));
    assert_eq!(run(&mut s, "framing_members", prune)["removed"], 1);
    assert!(s.model.elements.get(tags[0].as_u64().unwrap()).is_some());
    assert!(s.model.elements.get(tags[1].as_u64().unwrap()).is_none());
    s.model.check().unwrap();
}

#[test]
fn regenerating_a_contour_keeps_the_survivors_tag() {
    let mut s = Session::new();
    let system = run(
        &mut s,
        "framing_system",
        json!({"kind":"manual","name":"F2","outline":[[0,0],[4000,0],[4000,1800],[0,1800]],
        "rule":{"spacing":600,"depth":300,"thickness":90,"direction":"x"},"generate":true}),
    );
    let result = run(&mut s, "tag", json!({"category":"structuralframing"}));
    let tags = result["ids"].as_array().unwrap();
    assert_eq!(tags.len(), 4);
    let smaller = run(&mut s, "framing_system", json!({"id":system["id"],"outline":[[0,0],[4000,0],[4000,900],[0,900]]}));
    let removed = smaller["generated"]["removed"].as_u64().unwrap() as usize;
    assert!(removed > 0 && removed < tags.len());
    assert!(s.model.elements.get(tags[0].as_u64().unwrap()).is_some());
    assert_eq!(run(&mut s, "elements", json!({"category":"tag"}))["count"], tags.len() - removed);
    s.model.check().unwrap();
}

#[test]
fn a_leader_finds_the_projected_member_including_its_second_ply() {
    let mut s = Session::new();
    let mut b = joist("B", 1000);
    b["end"] = json!([4000, 4000, 500]);
    b["plies"] = json!(2);
    let r = run(&mut s, "framing_members", json!({"members":[joist("A",200),b]}));
    let id = run(&mut s, "tag", json!({"ids":[r["members"][0]["id"]],"leader":true}))["ids"][0].as_u64().unwrap();
    let Some(Element::Tag(t)) = s.model.elements.get(id) else { panic!("no tag") };
    // At x=500 the axis is at y=1375. Off by 80 mm, on the outer ply. Farther away, in its bounding box only.
    assert_eq!(s.model.tag_host_at(t, P2(452.0, 1439.0)), r["members"][1]["id"].as_u64());
    assert_eq!(s.model.tag_host_at(t, P2(500.0, 3700.0)), None);
}

#[test]
fn a_framed_floor_and_an_individual_joist_have_separate_tags() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category":"floor","name":"Deck","layers":[{"function":"structure","material":"Timber","thickness":184}]}));
    run(&mut s, "type", json!({"category":"framing","name":"S1","spacing":400}));
    let floor = run(&mut s, "floor", json!({"type":"Deck","boundary":[[0,0],[4000,0],[4000,2400],[0,2400]]}))["id"].clone();
    run(&mut s, "frame", json!({"id":floor,"type":"S1","angle":90}));
    let member = run(&mut s, "framing_members", json!({"members":[joist("A",200)]}));
    let calculated = run(&mut s, "tag", json!({"category":"structuralframing","ids":[floor]}));
    assert!(calculated["ids"].as_array().unwrap().len() > 1);
    let actual = run(&mut s, "tag", json!({"category":"structuralframing"}));
    assert_eq!(actual["ids"].as_array().unwrap().len(), 1);
    let Some(Element::Tag(t)) = s.model.elements.get(actual["ids"][0].as_u64().unwrap()) else { panic!("no tag") };
    assert_eq!(s.model.elements.id(t.host), member["members"][0]["id"].as_u64());
}

#[test]
fn moving_a_joist_to_the_next_storey_moves_its_tag_between_plans() {
    let mut s = Session::new();
    let mut a = joist("A", 200);
    let r = run(&mut s, "framing_members", json!({"members":[a]}));
    let tag = run(&mut s, "tag", json!({"ids":[r["members"][0]["id"]],"offset":[0,500]}))["ids"][0].as_u64().unwrap();
    let plans = |m: &Model| {
        let view = render::View { angle: 0.0, scale: 0.1, cx: 2000.0, cy: 700.0, width: 700, height: 400 };
        [100000, 100001].map(|level| render::draw(m, level, view).owners.contains(&Some(tag)))
    };
    assert_eq!(plans(&s.model), [true, false]);
    let z = s.model.elevation(s.model.guid(100001)) + 500.0;
    a["start"][2] = json!(z);
    a["end"][2] = json!(z);
    run(&mut s, "framing_members", json!({"members":[a]}));
    assert_eq!(plans(&s.model), [false, true]);
}
