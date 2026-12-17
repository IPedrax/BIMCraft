use crate::engine::Session;
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, args: Value) -> Value {
    s.execute(command, &args).unwrap_or_else(|why| panic!("{command} {args}: {why}"))
}

#[test]
fn clash_finds_closed_solid_intersection_and_reports_source_guids() {
    let mut s = Session::new();
    let beam = run(&mut s, "beam", json!({"points":[[0,0],[4000,0]]}))["ids"][0].as_u64().unwrap();
    let pipe = run(&mut s, "pipe", json!({"points":[[2000,-800],[2000,800]],"offset":-250}))["ids"][0].as_u64().unwrap();
    run(&mut s, "pipe", json!({"points":[[3000,-800],[3000,800]],"offset":1000}));
    let before = s.model.clone();
    let result = run(&mut s, "clash", json!({"a":["beam"],"b":["pipe"]}));
    assert!(std::sync::Arc::ptr_eq(&before, &s.model));
    let clashes = result["clashes"].as_array().unwrap();
    assert_eq!(clashes.len(), 1, "{result}");
    assert_eq!(clashes[0]["a"]["id"], beam);
    assert_eq!(clashes[0]["b"]["id"], pipe);
    assert!(clashes[0]["a"]["guid"].is_string());
    assert!(clashes[0]["b"]["guid"].is_string());
    assert!(clashes[0]["volume_mm3"].as_f64().unwrap() > 0.0);
    assert!(result["skipped_geometry"].as_array().unwrap().is_empty(), "{result}");
}

#[test]
fn a_clash_bcf_keeps_both_components_and_opens_a_view() {
    let mut s = Session::new();
    run(&mut s, "beam", json!({"points":[[0,0],[4000,0]]}));
    run(&mut s, "pipe", json!({"points":[[2000,-800],[2000,800]],"offset":-250}));
    let temp = tempfile::tempdir().unwrap();
    for version in ["2.1", "3.0"] {
        let path = temp.path().join(format!("{version}.bcfzip"));
        let report = run(&mut s, "clash_export", json!({"a":["beam"],"b":["pipe"],"path":path,"version":version}));
        assert_eq!(report["topics"], 1);
        let archive = run(&mut s, "bcf_read", json!({"path":path}));
        assert_eq!(archive["version"], version);
        let topic = &archive["topics"][0];
        if version == "2.1" {
            let fov = topic["viewpoints"][0]["camera"]["vertical_fov"].as_f64().unwrap();
            assert!((45.0..=60.0).contains(&fov), "{fov}");
        }
        assert_eq!(topic["viewpoints"][0]["selection"].as_array().unwrap().len(), 2);
        let opened = run(&mut s, "bcf_view", json!({"path":path,"topic":topic["guid"]}));
        assert_eq!(opened["selected"].as_array().unwrap().len(), 2);
        assert!(opened["view"].is_number(), "{opened}");
    }
}

#[test]
fn linked_clashes_use_placement_and_keep_the_source_identity() {
    let mut linked = Session::new();
    let pipe_id = run(&mut linked, "pipe", json!({"points":[[0,-800],[0,800]],"offset":-250}))["ids"][0].as_u64().unwrap();
    let guid = linked.model.guid(pipe_id).to_string();
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("services.bimc");
    run(&mut linked, "save", json!({"path":source}));

    let mut host = Session::new();
    run(&mut host, "beam", json!({"points":[[0,0],[4000,0]]}));
    run(&mut host, "link", json!({"path":source,"name":"Services","at":[2000,0]}));
    run(&mut host, "link", json!({"path":source,"name":"Moved","at":[8000,0]}));
    let args = json!({"a":["beam"],"b":["pipe"],"links":true});
    let r = run(&mut host, "clash", args.clone());
    assert_eq!(r["links"].as_array().unwrap().len(), 2, "{r}");
    assert_eq!(r["clashes"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["clashes"][0]["b"]["guid"], guid);
    assert_eq!(r["clashes"][0]["b"]["path"], json!(source));
    assert!(r["clashes"][0]["b"]["link"].is_string());
    assert_eq!(r["nested_links_checked"], false);

    let mut excluded = args.clone();
    excluded["exclude"] = json!(["Services"]);
    let r = run(&mut host, "clash", excluded);
    assert!(r["clashes"].as_array().unwrap().is_empty(), "{r}");
    assert!(r["links"].as_array().unwrap().iter().any(|l| l["name"] == "Services" && l["status"] == "excluded"));

    let path = temp.path().join("federated.bcfzip");
    let mut export = args;
    export["path"] = json!(path);
    run(&mut host, "clash_export", export);
    let topics = run(&mut host, "bcf_read", json!({"path":path}));
    let topic = topics["topics"][0]["guid"].clone();
    let opened = run(&mut host, "bcf_view", json!({"path":path,"topic":topic}));
    assert_eq!(opened["selected"].as_array().unwrap().len(), 2, "{opened}");
    assert!(opened["unresolved"].as_array().unwrap().is_empty(), "{opened}");
}

#[test]
fn an_existing_orthogonal_bcf_export_opens_a_parallel_view() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points":[[0,0],[1000,0]]}));
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("model.bcfzip");
    let report = run(&mut s, "export", json!({"format":"bcf3","path":path}));
    assert!(report["failed"].as_array().unwrap().is_empty(), "{report}");
    let archive = run(&mut s, "bcf_read", json!({"path":path}));
    let topic = archive["topics"][0]["guid"].clone();
    let opened = run(&mut s, "bcf_view", json!({"path":path,"topic":topic}));
    let view = opened["view"].as_u64().unwrap();
    let Some(crate::model::Element::View3D(v)) = s.model.elements.get(view) else {
        panic!("{opened}");
    };
    let camera = crate::view3d::placed_camera(v, 640, 480).unwrap();
    assert!(camera.lens.is_none());
    let encoded = &archive["topics"][0]["viewpoints"][0]["camera"];
    assert!((480.0 / camera.scale - encoded["height"].as_f64().unwrap()).abs() < 0.001);
    assert_eq!(v.name, opened["name"].as_str().unwrap());
    run(&mut s, "undo", json!({}));
    assert!(s.model.elements.get(view).is_none());
}

#[test]
fn a_bcf_viewpoint_cannot_reference_another_folder() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("outside.bcfzip");
    let guid = "12345678-1234-1234-1234-123456789abc";
    let markup = format!(
        "<Markup><Topic Guid=\"{guid}\"><Title>Bad viewpoint</Title></Topic><Viewpoints Guid=\"{guid}\"><Viewpoint>../outside.bcfv</Viewpoint></Viewpoints></Markup>"
    );
    let archive = crate::xlsx::zip(&[
        crate::xlsx::Part { name: "bcf.version", data: b"<Version VersionId=\"2.1\"/>", store: false },
        crate::xlsx::Part { name: &format!("{guid}/markup.bcf"), data: markup.as_bytes(), store: false },
    ]);
    std::fs::write(&path, archive).unwrap();
    let e = Session::new().execute("bcf_read", &json!({"path":path})).unwrap_err();
    assert!(e.contains("topic folder"), "{e}");
}

#[test]
fn federation_checks_two_placements_but_ignores_internal_pairs_in_each_link() {
    let mut source = Session::new();
    run(&mut source, "beam", json!({"points":[[0,0],[4000,0]]}));
    run(&mut source, "pipe", json!({"points":[[2000,-800],[2000,800]],"offset":-250}));
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("discipline.bimc");
    run(&mut source, "save", json!({"path":path}));

    let mut host = Session::new();
    run(&mut host, "link", json!({"name":"First","path":path}));
    let query = json!({"a":["beam"],"b":["pipe"],"links":true});
    let one = run(&mut host, "clash", query.clone());
    assert!(one["clashes"].as_array().unwrap().is_empty(), "{one}");
    run(&mut host, "link", json!({"name":"Second","path":path,"at":[1500,0]}));
    let two = run(&mut host, "clash", query);
    let hits = two["clashes"].as_array().unwrap();
    assert_eq!(hits.len(), 2, "{two}");
    assert!(hits.iter().all(|h| h["a"]["link"].is_string() && h["b"]["link"].is_string() && h["a"]["link"] != h["b"]["link"]));
}
