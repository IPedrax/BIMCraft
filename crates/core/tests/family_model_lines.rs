use bimcraft_core::{
    engine::Session,
    family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, DimRef, constraints},
    model::{Element, Model},
};
use serde_json::json;

const LINE: &str = "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8";
const EDGE: &str = "3d4e5f60-7182-4c93-8db4-c5d6e7f8091a";

#[test]
fn a_model_line_locked_to_a_plane_follows_the_type_and_survives_a_project_round_trip() {
    let mut s = Session::new();
    let family = json!({"name":"Frame", "parameters":[{"name":"Depth","value":300}], "types":{"A":{},"B":{"Depth":500}},
        "ref_planes":[{"guid":EDGE,"name":"Edge","start":[-1000,-300,0],"end":[1000,-300,0],"up":[0,0,1]}],
        "model_lines":[{"guid":LINE,"start":[0,-300,0],"end":[400,-300,0]}],
        "dimensions":[{"refs":[{"plane":CENTER_FRONT_BACK.to_string()},{"plane":EDGE}],"at":[-600,-150,0],"label":"Depth"},
            {"refs":[{"plane":EDGE},{"model_line":LINE}],"at":[200,-300,0],"alignment":true,"locked":[{"segment":0,"length":0}]}]});
    s.execute("family", &family).unwrap();
    let placed = s.execute("component", &json!({"family":"Frame","at":[1000,2000],"type":"B"})).unwrap();
    let id = placed["id"].as_u64().unwrap();
    let (opened, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let f = &opened.families["Frame"];
    for (name, y) in [("A", -300.0), ("B", -500.0)] {
        let values = f.values(name, &Default::default()).unwrap();
        let flexed = f.flexed(&values).unwrap();
        let line = &flexed.model_lines[0];
        assert_eq!(line.guid.to_string(), LINE);
        for end in [line.start, line.end] {
            assert!((end[1] - y).abs() < 1e-6);
        }
    }
    let Element::Component(c) = opened.elements.get(id).unwrap() else { panic!("expected the placed component") };
    let lines = opened.component_model_lines(c, None, false);
    assert_eq!(lines.len(), 1);
    assert!((lines[0].0[0][1] - 1500.0).abs() < 1e-6);

    s.execute("family", &json!({"name":"Frame","delete_model_line":[LINE]})).unwrap();
    let f = &s.model.families["Frame"];
    assert!(f.model_lines.is_empty());
    assert_eq!(f.dimensions.len(), 1);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.model.families["Frame"].dimensions.len(), 2);
}

#[test]
fn a_dimension_stretches_a_model_line_to_its_labelled_end_and_align_targets_its_edge() {
    let mut s = Session::new();
    let family = json!({"name":"Bar","parameters":[{"name":"Length","value":400}],
        "types":{"A":{},"Long":{"Length":700}},
        "model_lines":[{"guid":LINE,"start":[0,-200,0],"end":[400,-200,0]}],
        "dimensions":[{"refs":[{"plane":CENTER_LEFT_RIGHT.to_string()},{"model_line":LINE,"point":"end"}],
        "at":[200,-250,0],"label":"Length"}]});
    s.execute("family", &family).unwrap();
    let f = &s.model.families["Bar"];
    let values = f.values("Long", &Default::default()).unwrap();
    let line = &f.flexed(&values).unwrap().model_lines[0];
    assert!(line.start[0].abs() < 1e-5);
    assert!((line.end[0] - 700.0).abs() < 1e-5);
    let target = DimRef::ModelLine(line.guid);
    let edits = constraints::align(f, &values, &DimRef::Plane(CENTER_FRONT_BACK), &target).unwrap();
    assert!(matches!(&edits[..], [constraints::Edit::Line(g, by)] if *g == line.guid && (by[1] - 200.0).abs() < 1e-6));
}

#[test]
fn model_line_edit_checks_the_host_and_refuses_dangling_or_malformed_references_atomically() {
    let mut s = Session::new();
    s.execute("family", &json!({"name":"Bar","types":{"A":{}},"model_lines":[{"guid":LINE,"start":[0,0,0],"end":[400,0,0]}]})).unwrap();
    let id = s.model.families["Bar"].model_lines[0].id;
    s.execute("family", &json!({"name":"Bar","model_line":{"id":id,"end":[500,0,0]}})).unwrap();
    let before = s.model.to_json().unwrap();
    for invalid in [
        json!({"model_line":{"guid":LINE,"end":[500,0,10]}}),
        json!({"delete_model_line":true}),
        json!({"dimensions":[{"refs":[{"plane":CENTER_LEFT_RIGHT.to_string()},{"model_line":EDGE}],"at":[0,0,0]}]}),
        json!({"dimensions":[{"refs":[{"plane":CENTER_LEFT_RIGHT.to_string()},{"model_line":LINE,"point":"centre"}],"at":[0,0,0]}]}),
    ] {
        let mut args = invalid;
        args["name"] = json!("Bar");
        assert!(s.execute("family", &args).is_err(), "{args}");
        assert!(s.model.to_json().unwrap() == before);
    }
}

#[test]
fn a_second_family_loaded_from_the_same_definition_keeps_its_own_dimension_targets() {
    let mut s = Session::new();
    let definition = json!({"types":{"A":{}},"model_lines":[{"guid":LINE,"start":[0,-200,0],"end":[400,-200,0]}],
        "dimensions":[{"refs":[{"plane":CENTER_FRONT_BACK.to_string()},{"model_line":LINE}],"at":[150,-100,0]}]});
    for name in ["First", "Second"] {
        s.execute("family", &json!({"name":name,"definition":definition})).unwrap();
    }
    let first = &s.model.families["First"];
    let second = &s.model.families["Second"];
    assert_ne!(first.model_lines[0].guid, second.model_lines[0].guid);
    for f in [first, second] {
        assert_eq!(f.dimensions[0].refs[1], DimRef::ModelLine(f.model_lines[0].guid));
    }
}

#[test]
fn a_family_plan_draws_the_model_line_where_align_finds_its_edge() {
    use bimcraft_core::{
        family::views::{self, Which},
        geom::P2,
    };
    let mut s = Session::new();
    s.execute(
        "family",
        &json!({"name":"Bar","types":{"A":{}},"model_lines":[
            {"guid":LINE,"start":[200,500,0],"end":[1000,500,0]}
        ]}),
    )
    .unwrap();
    let f = &s.model.families["Bar"];
    let values = f.values("A", &Default::default()).unwrap();
    let mut stage = views::stage((*s.model).clone(), f, &values, &|_| true);
    let refs = constraints::line_faces(f, &stage, Which::Plan);
    let line = &f.model_lines[0];
    let reference = DimRef::ModelLine(line.guid);
    assert!(refs.contains(&(reference, P2(200.0, 500.0), P2(1000.0, 500.0))));
    let drawn = stage.draw(Which::Plan, 600, 400, 1.0, P2(0.0, 0.0)).unwrap();
    let mut hidden = views::stage((*s.model).clone(), f, &values, &|g| g != line.guid);
    assert!(constraints::line_faces(f, &hidden, Which::Plan).iter().all(|(r, _, _)| *r != reference));
    let without = hidden.draw(Which::Plan, 600, 400, 1.0, P2(0.0, 0.0)).unwrap();
    for x in [300.0, 500.0, 900.0] {
        let (px, py) = drawn.view.px(P2(x, 500.0));
        let at = px.round() as usize;
        let row = py.round() as usize;
        assert!(
            (row - 1..=row + 1).any(|y| {
                let i = (y * 600 + at) * 4;
                drawn.rgba[i..i + 3] != without.rgba[i..i + 3]
            }),
            "no drawn line at {x} mm"
        );
    }
    if let Some(dir) = std::env::var_os("TMP_DUMP") {
        let png = bimcraft_core::render::png(&drawn.drawing).unwrap();
        std::fs::write(std::path::PathBuf::from(dir).join("family-model-line.png"), png).unwrap();
    }
}
