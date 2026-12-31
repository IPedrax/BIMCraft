use super::{opening_items, run, wall_filled_at};
use crate::engine::Session;
use crate::family::{CENTER_FRONT_BACK, HOST_EXTERIOR, HOST_INTERIOR};
use crate::model::Id;
use serde_json::{Value, json};

/// A triangular door cutter; the extrusion starts on Exterior and ends on Interior.
fn door(origin_y: i32, locked: bool) -> (Session, Id, Id, Value) {
    let mut s = Session::new();
    let cutter = "22222222-2222-4222-8222-000000000011";
    let align = |plane, end| {
        json!({"refs":[{"plane":plane},{"form":cutter,"end":end}], "view":"plan",
        "at":[0,0,0], "alignment":true, "locked":[{"segment":0,"length":0}]})
    };
    let dimensions = if locked { vec![align(HOST_EXTERIOR, "start"), align(HOST_INTERIOR, "end")] } else { Vec::new() };
    let result = run(
        &mut s,
        "family",
        json!({
            "name":"Triangular Door","category":"door","types":{"A":{}},
            "parameters":[{"name":"Width","value":900},{"name":"Height","value":2100}],
            "ref_planes":[{"guid":"11111111-cccc-4111-8111-111111111111","start":[-1000,origin_y,0],
                "end":[1000,origin_y,0],"up":[0,0,1],"defines_origin":true}],
            "forms":[{"guid":cutter,"host":{"plane":CENTER_FRONT_BACK},"void":true,"cuts":"host",
                "profile":[[-450,0],[450,0],[0,2100]],"from":-100,"to":100}],
            "dimensions":dimensions
        }),
    );
    run(&mut s, "type", json!({"category":"wall","name":"Host 200","thickness":200}));
    let wall = run(&mut s, "wall", json!({"points":[[0,0],[6000,0]],"height":3000,"type":"Host 200"}))["ids"][0].as_u64().unwrap();
    let door = run(&mut s, "door", json!({"family":"Triangular Door","wall":wall,"offset":3000}))["id"].as_u64().unwrap();
    (s, wall, door, result["warnings"].clone())
}

#[test]
fn a_face_locked_triangle_cuts_the_same_wall_at_zero_and_offset_family_origins() {
    for origin in [0, 250] {
        let (mut s, wall, door, _) = door(origin, true);
        let f = &s.model.families["Triangular Door"];
        let v = f.values_in("A", &Default::default(), 200.).unwrap();
        let shape = &f.shapes(&v)[0];
        assert_eq!([shape.min[1], shape.max[1]], [f64::from(origin - 100), f64::from(origin + 100)], "solved cutter");
        let meshes = s.model.opening_voids(&s.model.elements[&door]);
        assert_eq!(meshes.len(), 1, "origin {origin}: a wall-cutting triangle");
        let (e, local) = (&s.model.elements[&door], s.model.opening_voids_local(&s.model.elements[&door]));
        let solids = s.model.opening_void_solids_local(e);
        assert!(solids.iter().map(|(tris, _)| tris).eq(&local) && solids[0].1.is_some(), "origin {origin}: the same void, exact");
        let ys = meshes[0].iter().flatten().map(|v| v[1]);
        assert_eq!((ys.clone().fold(f64::INFINITY, f64::min), ys.fold(f64::NEG_INFINITY, f64::max)), (-100., 100.));
        for y in [-77., 77.] {
            let filled = wall_filled_at(&mut s, wall, y);
            assert!(!filled(3000., 1000.), "open under the apex at y={y}");
            assert!(filled(2620., 1800.), "wall above the slope at y={y}; a rectangular opening removes it");
        }
    }
}

#[test]
fn a_host_void_near_the_family_datum_but_outside_the_actual_wall_is_excluded() {
    let (s, _, id, warnings) = door(250, false);
    assert!(s.model.opening_voids_local(&s.model.elements[&id]).is_empty(), "the fixed cutter spans −100…100, the wall spans 150…350");
    assert!(s.model.opening_void_solids_local(&s.model.elements[&id]).is_empty(), "nor does it cut exactly");
    assert!(warnings.to_string().contains("cuts nothing"), "{warnings}");
}

#[test]
fn a_face_locked_void_reaching_the_offset_wall_is_recognised_by_family_validation() {
    let (_, _, _, warnings) = door(250, true);
    assert!(!warnings.to_string().contains("cuts nothing"), "{warnings}");
}

#[test]
fn the_ifc_opening_is_the_face_locked_triangle_placed_at_the_offset_origin() {
    use crate::step::V;
    let (s, _, _, _) = door(250, true);
    // Exact, it is the triangle swept through the wall; as triangles, each corner is told where it stands.
    assert_eq!(opening_items(&crate::ifc::export(&s.model)), ["IFCEXTRUDEDAREASOLID"]);
    let text = crate::ifc::exact::faceted(|| crate::ifc::export(&s.model));
    assert_eq!(opening_items(&text), ["IFCTRIANGULATEDFACESET"]);
    let file = crate::step::parse(text.as_bytes()).unwrap();
    let product = file.entities.values().find(|e| e.name == "IFCOPENINGELEMENT").unwrap();
    let entity = |v: &V| {
        let V::Ref(id) = v else { panic!("expected IFC reference: {v:?}") };
        &file.entities[id]
    };
    let one = |v: &V| {
        let V::List(items) = v else { panic!("expected IFC list: {v:?}") };
        assert_eq!(items.len(), 1);
        entity(&items[0])
    };
    let coords = |x, y, z| V::List(vec![V::Real(x), V::Real(y), V::Real(z)]);
    let placement = entity(&product.args[5]);
    let axis = entity(&placement.args[1]);
    assert_eq!(entity(&axis.args[0]).args[0], coords(450., -250., 0.));
    let body = one(&entity(&product.args[6]).args[2]);
    let item = one(&body.args[3]);
    let V::List(points) = &entity(&item.args[0]).args[0] else { panic!("expected mesh vertices") };
    assert_eq!(points.len(), 6);
    for y in [150., 350.] {
        for (x, z) in [(-450., 0.), (450., 0.), (0., 2100.)] {
            assert!(points.contains(&coords(x, y, z)), "missing triangle corner at ({x}, {y}, {z}): {points:?}");
        }
    }
}

#[test]
fn a_format_17_triangular_door_keeps_its_wall_cut_after_the_family_is_normalized_and_reopened() {
    use crate::model::Model;
    let (s, _, id, _) = door(0, false);
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    file["format"] = json!(17);
    let family = file["families"]["Triangular Door"].as_object_mut().unwrap();
    family.remove("planes");
    // FORMAT 17 put extrusions on the old XZ plane, with no cuts field or family origin.
    family.insert("forms".into(), json!([{"void":true,"plane":"xz","profile":[[-450,0],[450,0],[0,2100]],"from":-100,"to":100}]));
    let normalized = Model::from_json(&file.to_string()).unwrap();
    let reopened = Model::from_json(&normalized.to_json().unwrap()).unwrap();
    for m in [&*s.model, &normalized, &reopened] {
        let meshes = m.opening_voids(&m.elements[&id]);
        assert_eq!(meshes.len(), 1);
        let volume = crate::ifc_geometry_tests::volume(&meshes[0]).abs();
        assert!((volume - 189_000_000.).abs() < 1e-3, "900 × 2100 / 2 × 200 mm³: {volume}");
        assert_eq!(opening_items(&crate::ifc::export(m)), ["IFCEXTRUDEDAREASOLID"]);
        assert_eq!(opening_items(&crate::ifc::exact::faceted(|| crate::ifc::export(m))), ["IFCTRIANGULATEDFACESET"]);
    }
}
