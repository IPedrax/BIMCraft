//! Joining the first wall and slab removes one overlap. The second wall still needs coordination.
#![allow(clippy::unwrap_used, clippy::panic)]
use bimcraft_core::engine::Session;
use serde_json::{Value, json};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn drawing() -> (Session, Value, Value, Value) {
    let mut s = Session::new();
    let r = s
        .script(
            r#"type {"category":"wall","name":"Test wall","thickness":200}
type {"category":"floor","name":"Test floor","thickness":150}
@w = wall {"type":"Test wall","level":"Level 1","height":3000,"points":[[800,1000],[4200,1000]]}
@b = wall {"type":"Test wall","level":"Level 1","height":3000,"points":[[800,2200],[4200,2200]]}
@s = floor {"type":"Test floor","level":"Level 2","boundary":[[0,0],[5000,0],[5000,3000],[0,3000]]}"#,
        )
        .unwrap();
    (s, r[2]["ids"][0].clone(), r[3]["ids"][0].clone(), r[4]["id"].clone())
}

fn check(s: &mut Session, expected: usize) -> Value {
    let model = s.model.clone();
    let r = run(s, "clash", json!({"a":["wall"],"b":["floor"]}));
    assert!(std::sync::Arc::ptr_eq(&model, &s.model));
    assert!(r["skipped_geometry"].as_array().unwrap().is_empty(), "{r}");
    assert_eq!(r["clashes"].as_array().unwrap().len(), expected, "{r}");
    r["clashes"].clone()
}

#[test]
fn a_joined_floor_still_clashes_with_the_other_wall() {
    let (mut s, a, b, f) = drawing();
    let original = check(&mut s, 2);
    run(&mut s, "join_geometry", json!({"first":a,"second":f}));
    let hits = check(&mut s, 1);
    assert_eq!(hits[0]["a"]["id"], b);
    assert_eq!(hits[0]["b"]["id"], f);
    assert_eq!(hits[0]["at"], json!([2500.0, 2200.0, 2925.0]));
    assert!((hits[0]["volume_mm3"].as_f64().unwrap() - 102_000_000.0).abs() < 0.001);
    run(&mut s, "join_geometry", json!({"first":b,"second":f}));
    check(&mut s, 0);
    run(&mut s, "unjoin_geometry", json!({"first":b,"second":f}));
    assert_eq!(check(&mut s, 1), hits);
    run(&mut s, "unjoin_geometry", json!({"first":a,"second":f}));
    assert_eq!(check(&mut s, 2), original);
}

#[test]
fn cutting_the_wall_instead_does_not_skip_it() {
    let (mut s, a, b, f) = drawing();
    let join = json!({"first":f,"second":a});
    run(&mut s, "join_geometry", join.clone());
    let hits = check(&mut s, 1);
    assert_eq!(hits[0]["a"]["id"], b);
    run(&mut s, "switch_join_order", join);
    let switched = check(&mut s, 1);
    for field in ["a", "b", "bounds", "at"] {
        assert_eq!(hits[0][field], switched[0][field]);
    }
}

#[test]
fn the_remaining_pair_can_be_opened_from_bcf() {
    let (mut s, a, b, f) = drawing();
    run(&mut s, "join_geometry", json!({"first":a,"second":f}));
    let temp = tempfile::tempdir().unwrap();
    for version in ["2.1", "3.0"] {
        let path = temp.path().join(format!("joined-{version}.bcfzip"));
        let export = run(&mut s, "clash_export", json!({"a":["wall"],"b":["floor"],"version":version,"path":path}));
        assert_eq!(export["topics"], 1, "{export}");
        let archive = run(&mut s, "bcf_read", json!({"path":path}));
        let view = run(&mut s, "bcf_view", json!({"path":path,"topic":archive["topics"][0]["guid"]}));
        let selected = view["selected"].as_array().unwrap();
        assert_eq!(selected.len(), 2);
        assert!(selected.contains(&b) && selected.contains(&f));
    }
}
