#![allow(clippy::unwrap_used)]

use bimcraft_core::engine::Session;
use serde_json::json;

fn cube() -> serde_json::Value {
    // A 1 m cube's 12 triangles, mm: each face two triangles.
    let mut tris = Vec::new();
    let mut quad = |a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]| {
        tris.push(json!([a, b, c]));
        tris.push(json!([a, c, d]));
    };
    let (o, x, y, z) = (0.0, 1000.0, 1000.0, 1000.0);
    quad([o, o, o], [x, o, o], [x, y, o], [o, y, o]);
    quad([o, o, z], [o, y, z], [x, y, z], [x, o, z]);
    quad([o, o, o], [o, o, z], [x, o, z], [x, o, o]);
    quad([o, y, o], [x, y, o], [x, y, z], [o, y, z]);
    quad([o, o, o], [o, y, o], [o, y, z], [o, o, z]);
    quad([x, o, o], [x, o, z], [x, y, z], [x, y, o]);
    json!(tris)
}

#[test]
fn add_family_mesh_makes_a_library_family_of_the_triangles() {
    let mut s = Session::new();
    let r = s.execute("add_family_mesh", &json!({"name": "Cube", "parts": [{"material": "Brick", "triangles": cube()}]})).unwrap();
    let name = r["family"].as_str().unwrap().to_string();
    let f = s.model.families.get(&name).expect("the family is in the library");
    assert_eq!(f.forms.len(), 1);
    assert_eq!(f.forms[0].mesh.len(), 12);
    assert_eq!(f.forms[0].material, "Brick");
    assert!(s.model.check().is_ok());
    // A second of the same name is numbered on.
    let r2 = s.execute("add_family_mesh", &json!({"name": "Cube", "parts": [{"triangles": cube()}]})).unwrap();
    assert_eq!(r2["family"].as_str().unwrap(), "Cube (2)");
    // Refused: no parts, no triangles, a bad point.
    assert!(s.execute("add_family_mesh", &json!({"parts": []})).is_err());
    assert!(s.execute("add_family_mesh", &json!({"parts": [{"triangles": []}]})).is_err());
    assert!(s.execute("add_family_mesh", &json!({"parts": [{"triangles": [[[0,0,0],[1,0,0]]]}]})).is_err());
    assert!(s.execute("add_family_mesh", &json!({"parts": [{"triangles": [[[0,0,0],[1,0,0],[1e30,0,0]]]}]})).is_err());
}
