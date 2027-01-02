//! What a selection is made of ([`crate::material_use`]), told through the command.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::face_void_tests::{id_of, run};
use crate::ids::Id;

fn used(s: &mut Session, ids: &[Id]) -> Vec<(String, Vec<Id>)> {
    let list = run(s, "materials_used", json!({"ids": ids}))["materials"].as_array().unwrap().clone();
    let ids = |x: &Value| x["elements"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    list.iter().map(|x| (x["name"].as_str().unwrap().to_string(), ids(x))).collect()
}

fn names(s: &mut Session, id: Id) -> Vec<String> {
    used(s, &[id]).into_iter().map(|(n, _)| n).collect()
}

fn wall(s: &mut Session, t: &str, y: f64) -> Id {
    run(s, "wall", json!({"points": [[0, y], [5000, y]], "type": t, "height": 3000}))["ids"][0].as_u64().unwrap()
}

/// The layers of a wall and a floor, each material once with who is made of it and which layers it is.
#[test]
fn a_compound_element_is_made_of_its_layers_materials() {
    let mut s = Session::new();
    let l = |f: &str, m: &str, t: f64| json!({"function": f, "material": m, "thickness": t});
    let layers = [l("finish", "Plaster", 15.0), l("structure", "Concrete", 200.0), l("finish", "Plaster", 15.0)];
    run(&mut s, "type", json!({"category": "wall", "name": "Core", "layers": layers}));
    run(
        &mut s,
        "type",
        json!({"category": "floor", "name": "Slab", "layers": [l("finish", "Ceramic tile", 20.0), l("structure", "Concrete", 200.0)]}),
    );
    let w = wall(&mut s, "Core", 0.0);
    let f = id_of(&run(&mut s, "floor", json!({"boundary": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "type": "Slab"})));
    let of = |n: &str, ids: &[Id]| (n.to_string(), ids.to_vec());
    assert_eq!(used(&mut s, &[w]), [of("Concrete", &[w]), of("Plaster", &[w])]);
    assert_eq!(used(&mut s, &[w, f]), [of("Ceramic tile", &[f]), of("Concrete", &[w, f]), of("Plaster", &[w])]);
    let said = run(&mut s, "materials_used", json!({"id": w}));
    assert_eq!(said["materials"][1]["layers"], json!([{"type": "Core", "layer": 1}, {"type": "Core", "layer": 3}]));
    assert_eq!(said["materials"][0]["priority"], 900);
    run(&mut s, "material", json!({"name": "Concrete", "priority": 720}));
    assert_eq!(run(&mut s, "materials_used", json!({"id": w}))["materials"][0]["priority"], 720);
}

#[test]
fn a_building_part_lists_its_effective_material_and_the_layer_it_inherits() {
    let mut s = Session::new();
    let layers = json!([
        {"function": "finish", "material": "Plaster", "thickness": 15},
        {"function": "structure", "material": "Concrete", "thickness": 200},
        {"function": "finish", "material": "Plaster", "thickness": 15}
    ]);
    run(&mut s, "type", json!({"category": "wall", "name": "Core", "layers": layers}));
    let w = wall(&mut s, "Core", 0.0);
    let parts = run(&mut s, "create_parts", json!({"id": w}));
    let id = parts["ids"][2].as_u64().unwrap();
    let said = |s: &mut Session| run(s, "materials_used", json!({"id": id}));
    let inherited = said(&mut s);
    assert_eq!(inherited["materials"].as_array().unwrap().len(), 1);
    assert_eq!(inherited["materials"][0]["name"], "Plaster");
    assert_eq!(inherited["materials"][0]["elements"], json!([id]));
    assert_eq!(inherited["materials"][0]["layers"], json!([{"type": "Core", "layer": 3}]));

    for own in ["Plaster", "Concrete"] {
        run(&mut s, "part", json!({"id": id, "material": own}));
        let changed = said(&mut s);
        assert_eq!(changed["materials"].as_array().unwrap().len(), 1);
        assert_eq!(changed["materials"][0]["name"], own);
        assert_eq!(changed["materials"][0]["elements"], json!([id]));
        assert_eq!(changed["materials"][0]["layers"], json!([]));
    }
}

/// Of one material each: a column, a beam, a footing, by their types; one that names none is of none.
#[test]
fn a_framing_element_is_made_of_its_types_material() {
    let mut s = Session::new();
    let c = id_of(&run(&mut s, "structural_column", json!({"at": [0, 0], "type": "HEB 300"})));
    let b = run(&mut s, "beam", json!({"points": [[0, 0], [5000, 0]], "type": "IPE 300"}))["ids"][0].as_u64().unwrap();
    let f = id_of(&run(&mut s, "footing", json!({"at": [3000, 0]})));
    assert_eq!(names(&mut s, f), Vec::<String>::new(), "no material");
    run(&mut s, "material_priorities", json!({"on": true}));
    assert_eq!((names(&mut s, c), names(&mut s, f)), (vec!["Metal".to_string()], vec!["Concrete".to_string()]));
    assert_eq!(names(&mut s, b).len(), 1);
}

/// A family's element is made of what its own type builds, not of what its family's other types would.
#[test]
fn a_component_is_made_of_what_its_own_type_builds() {
    let mut s = Session::new();
    let forms = |of: &str| json!([{"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "from": 0, "to": 400, "material": of}]);
    for (name, of) in [("Oak stool", "Wood"), ("Steel stool", "Metal")] {
        run(&mut s, "family", json!({"name": name, "category": "furniture", "types": {"One": {}}, "forms": forms(of)}));
    }
    let at = |s: &mut Session, f: &str, x: f64| id_of(&run(s, "component", json!({"family": f, "at": [x, 0]})));
    let (oak, steel) = (at(&mut s, "Oak stool", 0.0), at(&mut s, "Steel stool", 2000.0));
    assert_eq!((names(&mut s, oak), names(&mut s, steel)), (vec!["Wood".to_string()], vec!["Metal".to_string()]));
}

/// A group is made of what its members are; a curtain wall of its panels' and its mullions' materials.
#[test]
fn a_group_and_a_curtain_wall_are_made_of_their_parts() {
    let mut s = Session::new();
    let w = wall(&mut s, "Exterior - 300mm", 0.0);
    let own = names(&mut s, w);
    assert!(own.len() >= 3, "{own:?}");
    let g = id_of(&run(&mut s, "create_group", json!({"ids": [w], "name": "One wall"})));
    assert_eq!(names(&mut s, g), own);
    let curtain = s.model.types.wall.iter().find(|(_, t)| t.curtain.is_some()).map(|(n, _)| n.clone()).unwrap();
    let c = wall(&mut s, &curtain, 5000.0);
    let made = names(&mut s, c);
    assert!(!made.is_empty(), "{curtain}");
}

/// Every element of the sample house is asked, and every layer's material is there.
#[test]
fn nothing_of_a_whole_house_is_missed() {
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    let ids: Vec<Id> = s.model.elements.iter().map(|(id, _)| *id).collect();
    let all = crate::material_use::of(&s.model, &ids);
    for (_, e) in s.model.elements.iter() {
        for l in crate::view3d::weave::layers(&s.model, e, None).iter().filter(|l| !l.material.is_empty()) {
            assert!(all.contains_key(&l.material), "{} of a {}", l.material, e.category());
        }
    }
    assert!(all.len() > 5 && all.len() < s.model.materials.len(), "{:?}", all.keys());
}

#[test]
fn what_is_no_selection_is_refused() {
    let mut s = Session::new();
    for p in [json!({}), json!({"ids": [424242]}), json!({"ids": "all"}), json!({"ids": [-1]})] {
        assert!(s.execute("materials_used", &p).is_err(), "{p}");
    }
    assert_eq!(run(&mut s, "materials_used", json!({"ids": []}))["materials"], json!([]));
}
