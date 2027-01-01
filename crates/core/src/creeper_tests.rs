//! Creepers driven through commands ([planting](../../../docs/areas/planting.md#creepers)).

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::graphics::Look;
use crate::model::{Element, Id, Model};
use crate::site::creeper::{Creeper, DEFAULT_TYPE, LeafStyle, MAX_DRAWN, TILT, leaves, mesh};
use crate::view3d::{P3, Scene, cross, dot, gpu, sub, unit, update};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// The Hedera helix type changed as `p` says, made if there is none.
fn ivy(s: &mut Session, mut p: Value) {
    (p["category"], p["name"]) = (json!("creeper"), json!("Hedera helix"));
    run(s, "type", p);
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}")) as Id
}

fn of(s: &Session, id: Id) -> Creeper {
    match s.model.elements.get(id) {
        Some(Element::Creeper(x)) => x.clone(),
        other => panic!("{other:?}"),
    }
}

/// The south face of a wall along y = 0, 4 m by 2.5 m, counter-clockwise seen from the south.
fn facade() -> Value {
    json!([[0, 0, 0], [4000, 0, 0], [4000, 0, 2500], [0, 0, 2500]])
}

fn tilts(s: &Session, id: Id) -> Vec<f64> {
    let x = of(s, id);
    mesh(&s.model, id, false)
        .0
        .iter()
        .map(|[a, b, c]| dot(unit(cross(sub(*b, *a), sub(*c, *a))), x.normal).clamp(-1.0, 1.0).acos().to_degrees())
        .collect()
}

#[test]
fn a_creeper_on_a_wall_grows_its_density_of_leaves_tilted_from_it_and_hanging() {
    let mut s = Session::new();
    ivy(&mut s, json!({"density": 150}));
    let r = run(&mut s, "creeper", json!({"boundary": facade(), "plant": "Hedera helix"}));
    let id = id_of(&r);
    assert_eq!(
        (&r["category"], &r["count"], &r["area_m2"], &r["slope"]),
        (&json!("creeper"), &json!(1500), &json!(10.0), &json!(90.0)),
        "{r}"
    );
    assert_eq!((&r["plant"]["botanical"], &r["type"]), (&json!("Hedera helix"), &json!("Hedera helix")), "{r}");
    let x = of(&s, id);
    assert!((x.normal[1] + 1.0).abs() < 1e-9, "it faces south: {:?}", x.normal);
    let tilts = tilts(&s, id);
    assert_eq!(tilts.len(), 1500);
    assert!(tilts.iter().all(|t| (TILT[0] - 1e-6..=TILT[1] + 1e-6).contains(t)));
    assert!(tilts.iter().any(|t| *t < 27.0) && tilts.iter().any(|t| *t > 48.0), "over the whole of 25 to 50");
    // Every leaf starts on the face, inside it, and stands off it to the south; most hang.
    let tris = mesh(&s.model, id, false).0;
    assert!(tris.iter().flatten().all(|p| p[1] < 1e-6));
    let leaves = leaves(&x, x.kind(&s.model).unwrap());
    assert!(leaves.iter().all(|l| crate::geom::contains(&x.boundary, l.at)));
    let hanging = leaves.iter().filter(|l| l.turn.to_radians().sin() < 0.0).count();
    assert!(hanging > 1000, "{hanging} of 1500 hang");
    // Evenly: each quarter of the wall has its quarter.
    let left = leaves.iter().filter(|l| l.at.0 < 2000.0 && l.at.1 < 1250.0).count();
    assert!((330..=420).contains(&left), "{left}");
}

#[test]
fn it_is_sketched_on_any_plane_and_on_the_3d_views_work_plane() {
    let mut s = Session::new();
    let square = json!([[0, 0], [2000, 0], [2000, 1000], [0, 1000]]);
    // On the default work plane, the lowest level.
    let flat = id_of(&run(&mut s, "creeper", json!({"boundary": square})));
    assert_eq!(of(&s, flat).normal, [0.0, 0.0, 1.0]);
    // On a picked one, sloped.
    run(&mut s, "work_plane", json!({"points": [[0, 0, 1000], [1000, 0, 1000], [0, 1000, 2000]]}));
    let sloped = run(&mut s, "creeper", json!({"boundary": square, "openings": [[[500, 200], [900, 200], [900, 600], [500, 600]]]}));
    assert_eq!((&sloped["slope"], &sloped["area_m2"]), (&json!(45.0), &json!(1.84)));
    let x = of(&s, id_of(&sloped));
    assert!(leaves(&x, x.kind(&s.model).unwrap()).iter().all(|l| !crate::geom::contains(&x.openings[0], l.at)));
    assert!(tilts(&s, id_of(&sloped)).iter().all(|t| (24.99..=50.01).contains(t)));
    // On a surface, a level and lines of a sketch.
    let on = |s: &mut Session, plane: Value| {
        run(s, "creeper", json!({"sketch": [[[0, 0], [900, 0]], [[900, 0], [0, 900]], [[0, 900], [0, 0]]], "plane": plane}))
    };
    let east = on(&mut s, json!({"surface": {"point": [5000, 0, 0], "normal": [2, 0, 0]}, "offset": 10}));
    assert_eq!(of(&s, id_of(&east)).origin[0], 5010.0);
    on(&mut s, json!({"level": "Level 1", "offset": 500}));
    let no = |s: &mut Session, p: Value| s.execute("creeper", &p).unwrap_err();
    assert!(no(&mut s, json!({"boundary": [[0, 0, 0], [1000, 0, 0], [1000, 1000, 300], [0, 1000, 0]]})).contains("plane"));
    assert!(no(&mut s, json!({"boundary": square, "density": 50})).contains("its type's"));
    assert!(no(&mut s, json!({"boundary": square, "type": "Nothing"})).contains("Hedera helix"));
    assert!(no(&mut s, json!({"boundary": square, "type": "Hedera helix", "plant": "Hedera helix"})).contains("not both"));
    assert!(no(&mut s, json!({"boundary": [[0, 0], [100000, 0], [100000, 100000], [0, 100000]]})).contains("100000 at most"));
    assert!(no(&mut s, json!({"boundary": [[0, 0], [1000, 1000], [1000, 0], [0, 900]]})).contains("simple"));
    assert!(no(&mut s, json!({"boundary": square, "plant": "No such plant"})).contains("plant"));
    assert!(no(&mut s, json!({})).contains("boundary"));
}

#[test]
fn a_3d_view_draws_it_as_its_type_says_or_not_at_all_as_a_subcategory_of_planting() {
    let mut s = Session::new();
    ivy(&mut s, json!({"density": 100}));
    let id = id_of(&run(&mut s, "creeper", json!({"boundary": facade()})));
    let tris = |s: &Session| Scene::new(&s.model).points_of(id).len() / 3;
    assert_eq!(tris(&s), 1000);
    assert!(Scene::new(&s.model).soft_owners().contains(&id), "never outlined");
    // The view's plants low-poly, its leaves are still its type's.
    run(&mut s, "graphics", json!({"view": "{3D}", "plants": "low_poly"}));
    assert_eq!(tris(&s), 1000);
    ivy(&mut s, json!({"leaves": "low_poly"}));
    assert_eq!(tris(&s), 2000);
    let shades: std::collections::BTreeSet<_> =
        Scene::new(&s.model).shaded_of(id, &Look::of_3d(&s.model)).into_iter().map(|c| (c.0, c.1, c.2)).collect();
    assert_eq!(shades.len(), 3, "the climber's three tones: {shades:?}");
    run(&mut s, "graphics", json!({"view": "{3D}", "plants": "none"}));
    assert_eq!((tris(&s), Scene::new(&s.model).sizes().1), (0, 0));
    run(&mut s, "graphics", json!({"view": "{3D}", "plants": "simple"}));
    let shown = |s: &Session| Scene::new(&s.model).shaded_of(id, &Look::of_3d(&s.model)).len();
    assert!(shown(&s) > 0);
    for hidden in ["creeper", "planting"] {
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": [hidden]}));
        assert_eq!(shown(&s), 0, "{hidden} hidden");
        run(&mut s, "graphics", json!({"view": "{3D}", "show": [hidden]}));
    }
}

#[test]
fn it_moves_turns_and_mirrors_with_its_plane_and_is_lifted_and_copied() {
    let mut s = Session::new();
    let id = id_of(&run(&mut s, "creeper", json!({"boundary": facade()})));
    let world = |s: &Session, id: Id| -> Vec<P3> { of(s, id).rings(&s.model).remove(0) };
    let has = |all: &[P3], p: P3| all.iter().any(|q| sub(*q, p).iter().all(|d| d.abs() < 0.01));
    run(&mut s, "move", json!({"ids": [id], "by": [1000, 500, 300]}));
    assert!(has(&world(&s, id), [1000.0, 500.0, 300.0]) && has(&world(&s, id), [5000.0, 500.0, 2800.0]));
    run(&mut s, "undo", json!({}));
    run(&mut s, "rotate", json!({"ids": [id], "about": [0, 0], "angle": 90}));
    assert!(has(&world(&s, id), [0.0, 4000.0, 2500.0]), "{:?}", world(&s, id));
    assert!((of(&s, id).normal[0] - 1.0).abs() < 1e-6, "{:?}", of(&s, id).normal);
    run(&mut s, "undo", json!({}));
    run(&mut s, "mirror", json!({"ids": [id], "axis": [[0, 1000], [1000, 1000]], "copy": false}));
    assert!(has(&world(&s, id), [4000.0, 2000.0, 0.0]) && (of(&s, id).normal[1] - 1.0).abs() < 1e-6, "{:?}", of(&s, id));
    assert!(crate::geom::area(&of(&s, id).boundary) > 0.0);
    run(&mut s, "undo", json!({}));
    let copy = run(&mut s, "copy", json!({"ids": [id], "by": [0, 3000]}))["ids"][0].as_u64().unwrap();
    assert!(has(&world(&s, copy), [0.0, 3000.0, 0.0]) && has(&world(&s, id), [0.0, 0.0, 0.0]));
}

#[test]
fn it_is_edited_by_its_command_modify_and_edit_boundary_and_carries_parameters() {
    let mut s = Session::new();
    let id = id_of(&run(
        &mut s,
        "creeper",
        json!({"boundary": facade(), "openings": [[[1000, 0, 1000], [2000, 0, 1000], [2000, 0, 2000], [1000, 0, 2000]]]}),
    ));
    assert_eq!(run(&mut s, "creeper", json!({"id": id, "openings": []}))["area_m2"], 10.0);
    run(&mut s, "modify", json!({"id": id, "name": "Ivy", "params": {"Comments": "south face", "Mark": "C1"}}));
    let x = of(&s, id);
    assert_eq!((x.name.as_str(), &x.params["Comments"], &x.params["Mark"]), ("Ivy", &json!("south face"), &json!("C1")));
    let sketch = run(&mut s, "edit_boundary", json!({"id": id}))["sketch"].clone();
    assert_eq!(sketch.as_array().unwrap().len(), 4);
    run(
        &mut s,
        "edit_boundary",
        json!({"id": id, "sketch": [[[0, 0], [1000, 0]], [[1000, 0], [1000, 1000]], [[1000, 1000], [0, 1000]], [[0, 1000], [0, 0]]]}),
    );
    assert_eq!(of(&s, id).area(), 1e6);
    assert_eq!(of(&s, id).normal, x.normal);
    assert!(s.execute("modify", &json!({"id": id, "normal": [0, 0, 5]})).unwrap_err().contains("unit vector"));
    // Its level carries it.
    let z = |s: &Session| of(s, id).frame(&s.model).origin[2];
    let before = z(&s);
    let level = s.model.elements.id(of(&s, id).level);
    run(&mut s, "modify", json!({"id": level, "elevation": 700}));
    assert_eq!(z(&s), before + 700.0);
}

#[test]
fn it_is_saved_scheduled_exported_and_drawn() {
    let mut s = Session::new();
    let id = id_of(&run(&mut s, "creeper", json!({"boundary": facade(), "plant": "Hedera helix"})));
    let again = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(again.elements.get(id), s.model.elements.get(id));
    let rows = run(&mut s, "schedule", json!({"category": "creeper"}));
    assert_eq!(rows["rows"].as_array().unwrap().len(), 1, "{rows}");
    let plants = run(&mut s, "schedule", json!({"category": "planting", "fields": ["Botanical Name", "Count", "Area"]}));
    assert!(plants["rows"][0].to_string().contains("Hedera helix"), "{plants}");
    let ifc = crate::ifc::export(&s.model);
    assert_eq!(ifc.matches("'Creeper'").count(), 1);
    assert!(ifc.contains("BIMCraft_Creeper") && ifc.contains("BIMCraft_Planting") && ifc.contains("IFCTRIANGULATEDFACESET"));
    // On a plan its leaves stand off the wall's line.
    let level = s.model.elements.id(of(&s, id).level).unwrap();
    let d =
        crate::render::draw(&s.model, level, crate::render::View { scale: 0.1, cx: 2000.0, cy: 0.0, width: 800, height: 600, angle: 0.0 });
    assert!(d.owners.iter().filter(|o| **o == Some(id)).count() >= 2);
    assert_eq!(s.model.anchor(id).map(|P2(x, y)| (x.round(), y.round())), Some((2000.0, 0.0)));
}

#[test]
fn its_type_holds_its_plant_its_leaves_and_their_material_for_every_creeper_of_it() {
    let mut s = Session::new();
    // A project with no creeper type gets common ivy's with its first creeper.
    assert!(s.model.types.creeper.is_empty());
    let one = id_of(&run(&mut s, "creeper", json!({"boundary": facade()})));
    let t = s.model.types.creeper["Hedera helix"].clone();
    assert_eq!((t.density, t.leaf_size, t.seed, t.leaves, t.material.as_str()), (200.0, 100.0, 1, LeafStyle::Simple, ""));
    let beside = json!([[5000, 0, 0], [8000, 0, 0], [8000, 0, 2000], [5000, 0, 2000]]);
    // Another plant's is made with it, and found again.
    let two = run(&mut s, "creeper", json!({"boundary": beside, "plant": "Parthenocissus tricuspidata"}));
    assert_eq!(two["type"], "Parthenocissus tricuspidata", "{two}");
    run(&mut s, "creeper", json!({"id": one, "plant": "Parthenocissus tricuspidata"}));
    assert_eq!((of(&s, one).type_name.as_str(), s.model.types.creeper.len()), ("Parthenocissus tricuspidata", 2));
    run(&mut s, "modify", json!({"id": one, "type": "Hedera helix"}));
    // One type of a plant beside another, with its own leaves and material.
    run(&mut s, "material", json!({"name": "Red Leaves", "color": [180, 40, 30]}));
    let thick = json!({"category": "creeper", "name": "Ivy, autumn", "plant": "Hedera helix", "density": 400, "leaf_size": 60, "seed": 7,
        "leaves": "low_poly", "material": "Red Leaves"});
    run(&mut s, "type", thick);
    let r = run(&mut s, "creeper", json!({"id": one, "type": "Ivy, autumn"}));
    assert_eq!((&r["count"], &r["density"], &r["leaf_size"]), (&json!(4000), &json!(400.0), &json!(60.0)), "{r}");
    let (tones, material) = crate::site::creeper::tones(&s.model, &of(&s, one));
    assert_eq!(material, Some("Red Leaves"));
    assert!(tones.iter().all(|c| c.0 > c.1 && c.0 > c.2), "{tones:?}");
    // The plant's own foliage again; and what is no type says so.
    run(&mut s, "type", json!({"category": "creeper", "name": "Ivy, autumn", "material": null}));
    assert_ne!(crate::site::creeper::tones(&s.model, &of(&s, one)).1, Some("Red Leaves"));
    for (bad, said) in [
        (json!({"density": 1e9}), "density"),
        (json!({"leaf_size": 1}), "leaf_size"),
        (json!({"leaves": "round"}), "low_poly"),
        (json!({"material": "None such"}), "material"),
        (json!({"seed": -1}), "seed"),
        (json!({"width": 5}), "width"),
        (json!({"plant": "No such plant"}), "plant"),
    ] {
        let mut p = bad.clone();
        (p["category"], p["name"]) = (json!("creeper"), json!("Ivy, autumn"));
        let e = s.execute("type", &p).unwrap_err();
        assert!(e.contains(said), "{bad}: {e}");
    }
    // Renamed everywhere, saved by GUID, and its planting type is in use.
    run(&mut s, "rename_type", json!({"category": "creeper", "type": "Ivy, autumn", "name": "Autumn"}));
    assert_eq!(of(&s, one).type_name, "Autumn");
    let again = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(again.types.creeper, s.model.types.creeper);
    assert!(s.execute("delete_type", &json!({"category": "creeper", "type": "Autumn"})).is_err(), "a creeper is of it");
}

#[test]
fn its_type_has_the_type_parameters_every_type_has() {
    let mut s = Session::new();
    let id = id_of(&run(&mut s, "creeper", json!({"boundary": facade()})));
    for name in ["Type Mark", "Type Comments", "Description", "Manufacturer", "Model", "URL"] {
        run(&mut s, "type_parameter", json!({"category": "creeper", "type": "Hedera helix", "values": {name: "said"}}));
        let rows = run(&mut s, "schedule", json!({"category": "creeper", "fields": ["Type", name]}));
        assert!(rows["rows"][0].to_string().contains("said"), "{name}: {rows}");
    }
    assert!(s.model.elements.get(id).is_some());
}

/// A wall with a creeper on its south face, and a second creeper of the same plant beside it.
fn grown() -> (Session, Id, [Id; 2]) {
    let mut s = Session::new();
    let wall = run(&mut s, "wall", json!({"points": [[0, 100], [9000, 100]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    ivy(&mut s, json!({"density": 100}));
    let one = id_of(&run(&mut s, "creeper", json!({"boundary": facade()})));
    let beside = json!([[5000, 0, 0], [8000, 0, 0], [8000, 0, 2000], [5000, 0, 2000]]);
    let two = id_of(&run(&mut s, "creeper", json!({"boundary": beside})));
    (s, wall, [one, two])
}

#[test]
fn a_leafs_shape_is_held_once_on_the_card_however_many_leaves_and_creepers_there_are() {
    let (mut s, _, [one, two]) = grown();
    let leaves = 1000 + 600;
    for (plants, shapes, each) in [("simple", 1, 1), ("low_poly", 8, 2)] {
        ivy(&mut s, json!({"leaves": plants}));
        let scene = Scene::new(&s.model);
        assert_eq!(scene.sizes().1, leaves * each, "{plants}: the scene holds every leaf as a copy");
        let look = Look::of_3d(&s.model);
        let (mesh, flat) = (gpu::Mesh::new(&scene, &look).unwrap(), gpu::Mesh::flat(&scene, &look).unwrap());
        assert_eq!((mesh.shapes.len(), mesh.instances.len()), (shapes, leaves), "{plants}");
        // The shapes' own few triangles and the cubes a box standing in is drawn from; none of a leaf's among the rest.
        assert_eq!(flat.vertices.len() - mesh.vertices.len(), leaves * each * 3, "{plants}");
        assert!(mesh.shape_vertices.len() <= shapes * each * 3 + 2 * 36, "{plants}: {}", mesh.shape_vertices.len());
        assert_eq!(scene.points_of(one).len() / 3 + scene.points_of(two).len() / 3, leaves * each);
    }
}

#[test]
fn only_an_edit_of_the_creeper_or_its_type_makes_its_leaves_again() {
    let (mut s, wall, [one, two]) = grown();
    let other_type = json!({"category": "creeper", "name": "Thin", "plant": "Hedera helix", "density": 50});
    run(&mut s, "type", other_type);
    let scene = Scene::new(&s.model);
    let (was, other) = (s.model.creeper_leaves(one), s.model.creeper_leaves(two));
    let made = |scene: &Scene, before: &Model, after: &Model| match update::made_again(scene, before, after, &|| false) {
        update::Made::Some(made) => made.into_keys().collect::<Vec<Id>>(),
        _ => panic!("the whole scene again"),
    };
    // Ballast, so an edit is a small share of the project.
    for i in 0..40 {
        run(&mut s, "wall", json!({"points": [[i * 1000, 50_000], [i * 1000, 53_000]]}));
    }
    let scene = scene.update(&Session::new().model, &s.model);
    // The wall it grows on made higher: the wall is made again, the creeper touching it is not.
    let before = s.model.clone();
    run(&mut s, "modify", json!({"id": wall, "height": 3500}));
    let again = made(&scene, &before, &s.model);
    assert!(again.contains(&wall) && !again.contains(&one) && !again.contains(&two), "{again:?}");
    assert!(Arc::ptr_eq(&was, &s.model.creeper_leaves(one)), "its leaves are those kept");
    let up = scene.update(&before, &s.model);
    assert_eq!(up.points_of(one), Scene::new(&s.model).points_of(one));
    // Of another type: it alone is made again, and the other's leaves are those kept.
    let before = s.model.clone();
    run(&mut s, "creeper", json!({"id": one, "type": "Thin"}));
    let again = made(&up, &before, &s.model);
    assert!(again.contains(&one) && !again.contains(&two) && !again.contains(&wall), "{again:?}");
    assert_eq!(s.model.creeper_leaves(one).len(), 500);
    assert!(Arc::ptr_eq(&other, &s.model.creeper_leaves(two)));
    let up = up.update(&before, &s.model);
    assert_eq!((up.points_of(one), up.sizes()), (Scene::new(&s.model).points_of(one), Scene::new(&s.model).sizes()));
    // A type edited: its own creepers' leaves alone are worked out again; its material alone, none.
    run(&mut s, "type", json!({"category": "creeper", "name": "Thin", "density": 80}));
    assert_eq!(s.model.creeper_leaves(one).len(), 800);
    assert!(Arc::ptr_eq(&other, &s.model.creeper_leaves(two)));
    let kept = s.model.creeper_leaves(one);
    run(&mut s, "type", json!({"category": "creeper", "name": "Thin", "leaves": "low_poly", "material": "Foliage"}));
    assert!(Arc::ptr_eq(&kept, &s.model.creeper_leaves(one)));
}

#[test]
fn a_creeper_of_very_many_leaves_is_drawn_with_fewer_larger_ones() {
    let mut s = Session::new();
    let big = json!([[0, 0, 0], [20000, 0, 0], [20000, 0, 10000], [0, 0, 10000]]);
    let id = id_of(&run(&mut s, "creeper", json!({"boundary": big})));
    ivy(&mut s, json!({"density": 400}));
    let (x, drawn) = (of(&s, id), s.model.creeper_leaves(id));
    assert_eq!((x.count(&s.model), drawn.len()), (80_000, MAX_DRAWN));
    let mean = drawn.iter().map(|l| l.length).sum::<f64>() / drawn.len() as f64;
    assert!((mean - 200.0).abs() < 2.0, "four times fewer, twice as long: {mean}");
    // A type too thick for one of its creepers is refused, whole.
    let e = s.execute("type", &json!({"category": "creeper", "name": "Hedera helix", "density": 2000})).unwrap_err();
    assert!(e.contains("100000 at most"), "{e}");
}

/// What a façade of leaves costs: run in release, `--run-ignored only --no-capture`.
#[test]
#[ignore = "measures"]
fn what_a_creeper_costs() {
    let (mut s, wall, _) = grown();
    ivy(&mut s, json!({"density": 200}));
    let big = json!([[0, -5000, 0], [20000, -5000, 0], [20000, -5000, 5000], [0, -5000, 5000]]);
    let id = id_of(&run(&mut s, "creeper", json!({"boundary": big})));
    let time = |what: &str, f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        println!("{what}: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    };
    time("20,000 leaves placed", &mut || {
        let x = of(&s, id);
        assert_eq!(leaves(&x, x.kind(&s.model).unwrap()).len(), MAX_DRAWN);
    });
    time("worked out and kept", &mut || assert_eq!(s.model.creeper_leaves(id).len(), MAX_DRAWN));
    time("found kept", &mut || assert_eq!(s.model.creeper_leaves(id).len(), MAX_DRAWN));
    // Ballast, so an edit is a small share of the project.
    for i in 0..40 {
        run(&mut s, "wall", json!({"points": [[i * 1000, 50_000], [i * 1000, 53_000]]}));
    }
    let mut scene = Scene::new(&s.model);
    time("the whole scene", &mut || scene = Scene::new(&s.model));
    let look = Look::of_3d(&s.model);
    time("the card's mesh", &mut || {
        let m = gpu::Mesh::new(&scene, &look).unwrap();
        let bytes = m.instances.len() * 60 + m.instance_planes.len() * 4 + m.shape_vertices.len() * 44;
        println!("  {} copies, {} KB on the card", m.instances.len(), bytes / 1024);
    });
    let before = s.model.clone();
    run(&mut s, "modify", json!({"id": wall, "height": 3500}));
    time("the scene after an edit of a wall", &mut || {
        scene.update(&before, &s.model);
    });
}

/// To look at: `CREEPER_PICTURES=<folder>` with `--run-ignored only`.
#[test]
#[ignore = "draws pictures to look at"]
fn pictures() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 100], [5000, 100]], "height": 3000}));
    run(
        &mut s,
        "creeper",
        json!({"boundary": [[300, 0, 0], [3500, 0, 0], [3100, 0, 1500], [2400, 0, 2700], [900, 0, 2400], [500, 0, 1200]], "plant": "Hedera helix"}),
    );
    run(&mut s, "creeper", json!({"boundary": [[3800, -300], [5000, -300], [5000, -1500], [3800, -1500]], "level": "Level 1"}));
    let dir = std::env::var("CREEPER_PICTURES").unwrap();
    for plants in ["simple", "low_poly"] {
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["levels"]}));
        ivy(&mut s, json!({"leaves": plants}));
        let (scene, look) = (Scene::new(&s.model), Look::of_3d(&s.model));
        for (n, az, el) in [("front", -80.0, 15.0), ("side", -25.0, 30.0)] {
            let i = scene.render_in(&scene.fit_in(az, el, 1000, 700, &look), &[], &look);
            std::fs::write(format!("{dir}/{plants}_{n}.png"), i.png().unwrap()).unwrap();
        }
    }
    run(&mut s, "render", json!({"view": "Level 1", "path": format!("{dir}/plan.png")}));
}

/// The hostile sweep's: a creeper of the base's own, and commands with its real keys and values no creeper has.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    ivy(base, json!({"density": 5}));
    let id = id_of(&run(base, "creeper", json!({"boundary": facade()})));
    let square = json!([[0, 0], [1000, 0], [1000, 1000], [0, 1000]]);
    vec![
        ("type", json!({"category": "creeper", "name": "Hedera helix", "density": 1e300})),
        ("type", json!({"category": "creeper", "name": "Hedera helix", "leaf_size": -1, "seed": 1e300})),
        ("type", json!({"category": "creeper", "name": "Hedera helix", "leaf_size": f64::MAX, "leaves": 7, "material": [1]})),
        ("type", json!({"category": "creeper", "name": "New", "plant": {"family": 1, "type": null}})),
        ("creeper", json!({"id": id, "type": "", "plant": {}})),
        ("creeper", json!({"id": id, "boundary": [[1e300, 0], [0, 1e300], [f64::MAX, f64::MAX]]})),
        ("creeper", json!({"id": id, "plane": {"surface": {"point": [0, 0, 0], "normal": [0, 0, 0]}}})),
        ("creeper", json!({"id": id, "openings": [[[0, 0], [1e9, 0], [1e9, 1e9]]]})),
        ("creeper", json!({"boundary": square, "plane": {"points": [[0, 0, 0], [0, 0, 0], [0, 0, 0]]}})),
        ("creeper", json!({"boundary": square, "plane": {"level": 1, "offset": 1e300}})),
        ("creeper", json!({"boundary": square, "plane": "up", "plant": 7})),
        ("creeper", json!({"boundary": [[0, 0, 0], [1, 0, 0], [2, 0, 0]]})),
        ("creeper", json!({"boundary": [[0, 0, 0], [1000, 0], [0, 1000, 1000]]})),
        ("creeper", json!({"boundary": [[0, 0], [1000, 1000], [1000, 0], [0, 1000]], "type": "Hedera helix"})),
        ("creeper", json!({"boundary": [[-1e6, -1e6], [1e6, -1e6], [1e6, 1e6], [-1e6, 1e6]]})),
        ("creeper", json!({"sketch": [{"start": [0, 0], "end": [1000, 0]}], "plant": "Nothing at all"})),
        ("creeper", json!({"sketch": "all", "openings": "none"})),
        ("edit_boundary", json!({"id": id, "sketch": [{"start": [0, 0], "end": [f64::MAX, 0]}]})),
        ("modify", json!({"id": id, "normal": [0, 0, 0], "origin": [1e300, 0, 0]})),
        ("mirror", json!({"ids": [id], "axis": [[0, 0], [1, 1]]})),
    ]
}

/// Two projects that loaded different climbers have a family `Plant` each, with its own plant alone: a creeper brought from one
/// to the other brings its plant into that family, with its foliage and its link to the plant database.
#[test]
fn insert_from_file_brings_a_creepers_plant_into_the_family_here() {
    let square = json!([[0, 0], [4000, 0], [4000, 4000], [0, 4000]]);
    let mut there = Session::new();
    there.execute("creeper", &json!({"boundary": square})).unwrap();
    let mut here = Session::new();
    here.execute("plant", &json!({"plant": "Quercus robur"})).unwrap();
    let t = there.model.types.creeper[DEFAULT_TYPE].clone();
    let before = here.model.families.get(&t.family).expect("the same family here").types.clone();
    assert!(!before.contains_key(&t.type_name));
    let path = std::env::temp_dir().join(format!("bimcraft-creeper-insert-{}.bimc", std::process::id()));
    there.execute("save", &json!({"path": path.to_string_lossy()})).unwrap();
    let brought = here.execute("insert", &json!({"path": path.to_string_lossy()}));
    let _ = std::fs::remove_file(&path);
    brought.unwrap();
    let (a, b) = (&there.model.families[&t.family], &here.model.families[&t.family]);
    assert_eq!(b.types[&t.type_name], a.types[&t.type_name]);
    assert_eq!(b.plants.get(&t.type_name), a.plants.get(&t.type_name));
    assert!(before.iter().all(|(n, v)| b.types.get(n) == Some(v)), "the plants here stay as they were");
    for v in b.types[&t.type_name].values().filter_map(|v| v.as_str()).filter(|v| there.model.materials.contains_key(*v)) {
        assert_eq!(here.model.materials.get(v), there.model.materials.get(v), "{v}");
    }
    assert_eq!(here.model.types.creeper[DEFAULT_TYPE], t);
}
