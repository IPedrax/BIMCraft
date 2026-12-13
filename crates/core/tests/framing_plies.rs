//! API contract for physical pieces of derived framing.
use bimcraft_core::engine::Session;
use serde_json::json;

#[test]
fn framing_can_report_individual_plies_without_materializing_them() {
    let mut s = Session::new();
    let id = s
        .execute(
            "wall",
            &json!({
                "type":"Timber Frame - 205mm","points":[[1000,2000],[1000,8000]],"height":2800
            }),
        )
        .unwrap()["ids"][0]
        .clone();
    s.execute("framing_member", &json!({"id":id,"key":"stud/2","plies":2})).unwrap();
    let history: Vec<String> = s.history().into_iter().map(str::to_owned).collect();
    s.read_only = Some("fixture");
    let plain = s.execute("framing", &json!({"id":id})).unwrap();
    assert!(plain.get("pieces").is_none());
    assert_eq!(s.execute("framing", &json!({"id":id,"include_plies":false})).unwrap(), plain);
    assert!(s.execute("framing", &json!({"id":id,"include_plies":1})).is_err());
    let mut v = s.execute("framing", &json!({"id":id,"include_plies":true})).unwrap();
    assert_eq!(s.execute("framing", &json!({"id":id,"include_plies":true})).unwrap(), v);
    let list = v.as_object_mut().unwrap().remove("pieces").unwrap();
    assert_eq!(v, plain);
    let pieces = list.as_array().unwrap();
    let count: u64 = plain["members"].as_array().unwrap().iter().map(|m| m["plies"].as_u64().unwrap()).sum();
    assert_eq!(pieces.len() as u64, count);
    let post: Vec<_> = pieces.iter().filter(|m| m["key"] == "stud/2").collect();
    assert_eq!(post.len(), 2);
    for (i, p) in post.iter().enumerate() {
        assert_eq!(p["ply"], i);
        assert_eq!(p["plies"], 1);
        assert_eq!(p["corners"].as_array().unwrap().len(), 8);
        let y = |k: usize| p["corners"][k][1].as_f64().unwrap();
        assert_eq!(y(1) - y(0), 60.);
        assert_eq!(p["corners"][0][0], p["corners"][1][0]);
    }
    assert_eq!(post[0]["corners"][1], post[1]["corners"][0]);
    assert_eq!(s.history(), history);
}

#[test]
fn a_roof_uses_the_members_own_frame() {
    let mut s = Session::new();
    s.execute(
        "type",
        &json!({"category":"roof","name":"Fixture roof",
        "layers":[{"function":"structure","thickness":160}]}),
    )
    .unwrap();
    let id = s
        .execute(
            "roof",
            &json!({
                "type":"Fixture roof","boundary":[[300,500],[8300,500],[8300,6500],[300,6500]],
                "slope":30,"gables":[1,3],"overhang":0
            }),
        )
        .unwrap()["id"]
        .clone();
    s.execute("frame", &json!({"id":id,"type":"KVH 60x160 @ 625"})).unwrap();
    let reply = s.execute("framing", &json!({"id":id,"include_plies":true})).unwrap();
    let mut seen = 0;
    for piece in reply["pieces"].as_array().unwrap() {
        if !piece["frame"].is_object() {
            continue;
        }
        let d = |k: usize| piece["corners"][1][k].as_f64().unwrap() - piece["corners"][0][k].as_f64().unwrap();
        let x = |k: usize| piece["frame"]["x_axis"][k].as_f64().unwrap();
        assert!((d(0) * x(1) - d(1) * x(0)).abs() < 0.02);
        assert!(d(0) * x(0) + d(1) * x(1) > 0.);
        seen += 1;
    }
    assert!(seen > 0);
}

#[test]
fn unsupported_framing_must_not_be_dropped_when_resaving() {
    use bimcraft_core::model::Model;
    let mut s = Session::new();
    let id = s.execute("wall", &json!({"type":"Timber Frame - 205mm","points":[[0,0],[6500,0]],"height":2800})).unwrap()["ids"][0].clone();
    s.execute("framing_member", &json!({"id":id,"key":"stud/2","plies":2})).unwrap();
    let mut v = serde_json::to_value(s.model.as_ref()).unwrap();
    let check = |v: &serde_json::Value| {
        let Err(message) = Model::read(&v.to_string()) else { panic!("Unsupported framing field was dropped") };
        assert!(message.contains("Unsupported framing data"), "{message}");
    };
    // Keep forward-compatible handling of unrelated fields.
    v["optional_note_from_other_version"] = json!(true);
    let (_, ignored) = Model::read(&v.to_string()).unwrap();
    assert!(ignored.iter().any(|p| p == "/optional_note_from_other_version"));
    let mut altered = v.clone();
    altered["elements"][id.to_string()]["framing_edits"][0]["future_member_data"] = json!(111);
    check(&altered);
    let rule = v["types"]["framing"].as_object_mut().unwrap().values_mut().next().unwrap();
    rule["future_layout_rule"] = json!(true);
    check(&v);
}
