//! Align Material ([`face_align`](super::face_align)): a face's picture and pattern start, turn and grow together, on every kind of
//! face, and nothing but the faces told so is touched.

use std::sync::Arc;

use serde_json::{Value, json};

use super::face_align::{Faces, KEY};
use super::{P3, Scene, dot, sub};
use crate::engine::Session;
use crate::model::{Element, Id, Model};

fn session() -> Session {
    let mut s = Session::new();
    for (category, name) in [("wall", "Bricks"), ("floor", "Brick floor"), ("roof", "Brick roof"), ("ceiling", "Brick ceiling")] {
        let layers = json!([{"function": "structure", "material": "Brick", "thickness": 200}]);
        s.execute("type", &json!({"category": category, "name": name, "layers": layers})).unwrap();
    }
    s
}

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap() as Id
}

/// Where point `p` of element `id`'s face that looks along `n` is in its picture, mm of the picture as the material makes it.
fn picture(m: &Model, id: Id, p: P3, n: P3) -> (f64, f64) {
    let scene = Scene::new(m);
    picture_in(&scene, id, p, n)
}

fn picture_in(scene: &Scene, id: Id, p: P3, n: P3) -> (f64, f64) {
    let far = |t: usize| {
        let c = scene.tris.get(t).unwrap().p;
        let w = super::unit(super::cross(sub(c[1], c[0]), sub(c[2], c[0])));
        // On its plane, and as near its middle as may be.
        let middle: P3 = std::array::from_fn(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
        (dot(w, n) > 0.9).then(|| (dot(w, sub(p, c[0])).abs() * 1e3 + dot(sub(p, middle), sub(p, middle)).sqrt(), t))
    };
    let at = scene.span(id).unwrap().at.clone();
    let (_, t) = at.filter_map(far).min_by(|a, b| a.0.total_cmp(&b.0)).expect("a face that way");
    let tri = scene.tris.get(t).unwrap();
    assert_ne!(tri.texture(), 0, "textured");
    if let Some(lay) = scene.lay_of(t) {
        return lay.at(p);
    }
    let frame = scene.frames.get(&id).copied();
    let [across, up, n] = super::basis(&tri, frame.map(|[_, _, turn]| turn));
    let p = match frame {
        Some([x, y, _]) if n[2] > super::PAVED => [p[0] - x, p[1] - y, p[2]],
        _ => p,
    };
    (dot(p, across), dot(p, up))
}

fn near(a: (f64, f64), b: (f64, f64), what: &str) {
    assert!((a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05, "{what}: {a:?}, not {b:?}");
}

/// A straight wall running into a curved one that carries on its line.
fn joined(s: &mut Session) -> (Id, Id) {
    let straight = id_of(&run(s, "wall", json!({"points": [[0, 0], [4130, 0]], "type": "Bricks", "height": 3000})));
    // A quarter circle that sets off along x: its chord at 45°.
    let curved = id_of(&run(s, "wall", json!({"points": [[4130, 0], [7130, 3000]], "arc": 90, "type": "Bricks", "height": 3000})));
    (straight, curved)
}

#[test]
fn a_straight_walls_bricks_run_on_round_the_curved_wall_it_meets_once_both_start_on_their_edge() {
    let mut s = session();
    let (straight, curved) = joined(&mut s);
    // The outside is south: 100 mm off both walls' line, where they meet.
    let (edge, south) = ([4130.0, -100.0, 0.0], [0.0, -1.0, 0.0]);
    let apart = |s: &Session| {
        let (a, b) = (picture(&s.model, straight, edge, south), picture(&s.model, curved, edge, south));
        (a.0 - b.0, a.1 - b.1)
    };
    assert!(apart(&s).0.abs() > 1.0, "as made, each starts where it likes: {:?}", apart(&s));
    for id in [straight, curved] {
        let r = run(&mut s, "align_material", json!({"id": id, "at": edge, "normal": south, "origin": edge}));
        assert_eq!((r["aligned"].as_bool(), r["scale"].as_f64()), (Some(true), Some(1.0)), "{r}");
        let face = r["face"].as_str().unwrap();
        assert!(["exterior", "interior"].contains(&face), "{r}");
    }
    near(picture(&s.model, straight, edge, south), (0.0, 0.0), "the straight wall's starts there");
    near(picture(&s.model, curved, edge, south), (0.0, 0.0), "the curved one's too");
    // A brick's length to either side: before it on one wall, past it round the other, and as high.
    near(picture(&s.model, straight, [3880.0, -100.0, 750.0], south), (-250.0, 750.0), "along the straight wall");
    let (sin, cos) = (250.0f64 / 3100.0).sin_cos();
    let round = [4130.0 + 3100.0 * sin, 3000.0 - 3100.0 * cos, 750.0];
    near(picture(&s.model, curved, round, [sin, -cos, 0.0]), (250.0, 750.0), "round the curved one");
}

#[test]
fn every_kind_of_face_takes_its_start_its_turn_and_its_size() {
    let mut s = session();
    let square = json!([[10000, 0], [14000, 0], [14000, 3000], [10000, 3000]]);
    run(&mut s, "type", json!({"category": "column", "name": "Brick column", "width": 600, "depth": 400, "material": "Brick"}));
    run(&mut s, "type", json!({"category": "column", "name": "Round brick", "round": true, "width": 900, "material": "Brick"}));
    let form = json!({"profile": [[-500, -400], [500, -400], [500, 400], [-500, 400]], "to": 1000, "material": "Brick"});
    run(&mut s, "family", json!({"name": "Crate", "category": "generic", "types": {"A": {}}, "forms": [form]}));
    let wall = id_of(&run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Bricks", "height": 3000})));
    let slanted = id_of(&run(&mut s, "wall", json!({"points": [[0, 5000], [5000, 5000]], "type": "Bricks", "height": 3000, "slant": 12})));
    let column = id_of(&run(&mut s, "column", json!({"at": [7000, 0], "angle": 30, "type": "Brick column", "height": 3000})));
    let round = id_of(&run(&mut s, "column", json!({"at": [7000, 3000], "type": "Round brick", "height": 3000})));
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": square, "type": "Brick floor"})));
    let ceiling = id_of(&run(&mut s, "ceiling", json!({"boundary": square, "type": "Brick ceiling", "offset": 2600})));
    let roof = id_of(&run(
        &mut s,
        "roof",
        json!({"boundary": [[20000, 0], [26000, 0], [26000, 5000], [20000, 5000]], "type": "Brick roof", "slope": 30}),
    ));
    let crate_ = id_of(&run(&mut s, "component", json!({"family": "Crate", "at": [17000, 0], "angle": 25})));
    // Each a point of it and the way out there.
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let (s25, c25) = 25f64.to_radians().sin_cos();
    let (lean, up) = 12f64.to_radians().sin_cos();
    let slope = 0.5; // sin 30°
    let faces: [(&str, Id, P3, P3); 11] = [
        ("a wall's side", wall, [2000.0, -100.0, 1000.0], [0.0, -1.0, 0.0]),
        ("its other side", wall, [2000.0, 100.0, 1000.0], [0.0, 1.0, 0.0]),
        ("its end", wall, [5000.0, 0.0, 1000.0], [1.0, 0.0, 0.0]),
        ("a leaning wall's side", slanted, [2000.0, 4900.0, 500.0], [0.0, -up, lean]),
        ("a column's side", column, [7000.0 + 300.0 * cos, 300.0 * sin, 1500.0], [cos, sin, 0.0]),
        ("a round column", round, [7450.0, 3000.0, 1500.0], [1.0, 0.0, 0.0]),
        ("a floor's top", floor, [12000.0, 1500.0, 0.0], [0.0, 0.0, 1.0]),
        ("a floor's edge", floor, [12000.0, 0.0, -100.0], [0.0, -1.0, 0.0]),
        ("a ceiling's underside", ceiling, [12000.0, 1500.0, 2600.0], [0.0, 0.0, -1.0]),
        ("a roof's slope", roof, [23000.0, 800.0, 3000.0], [0.0, -slope, 1.0 - slope * slope / 2.0]),
        ("a component's face", crate_, [17000.0 + 500.0 * c25, 500.0 * s25, 500.0], [c25, s25, 0.0]),
    ];
    for (what, id, at, way) in faces {
        let face = Faces::of(&s.model, id).unwrap().at(&s.model, at, Some(way)).unwrap();
        // A place on it, off where it was picked.
        let q = face.flat(at);
        let origin = face.point(crate::geom::P2(q.0 + 60.0, q.1 + 40.0));
        let before = s.model.clone();
        let r = run(&mut s, "align_material", json!({"id": id, "at": at, "normal": way, "origin": origin}));
        assert_eq!(r["aligned"].as_bool(), Some(true), "{what}, moved alone: {r}");
        near(picture(&s.model, id, origin, face.normal), (0.0, 0.0), what);
        let r = run(&mut s, "align_material", json!({"id": id, "at": at, "normal": way, "origin": origin, "angle": 20, "scale": 2}));
        assert_eq!((r["angle"].as_f64().map(f64::round), r["scale"].as_f64()), (Some(20.0), Some(2.0)), "{what}: {r}");
        let n = face.normal;
        near(picture(&s.model, id, origin, n), (0.0, 0.0), what);
        // 100 mm across it from there: half as far in the picture, which is turned under it.
        let along = face.point(crate::geom::P2(q.0 + 160.0, q.1 + 40.0));
        let (sin, cos) = 20f64.to_radians().sin_cos();
        near(picture(&s.model, id, along, n), (50.0 * cos, -50.0 * sin), what);
        // Said again of the same face, it is said once; put back, it is as it was made.
        run(&mut s, "align_material", json!({"id": id, "at": at, "normal": way, "scale": 3}));
        near(picture(&s.model, id, origin, n), (0.0, 0.0), what);
        run(&mut s, "align_material", json!({"id": id, "at": at, "normal": way, "reset": true}));
        assert_eq!(json!(s.model.elements.get(id)), json!(before.elements.get(id)), "{what}: reset");
    }
}

#[test]
fn a_face_goes_with_its_element_and_comes_back_from_its_file() {
    let mut s = session();
    run(&mut s, "type", json!({"category": "column", "name": "Brick column", "width": 600, "depth": 400, "material": "Brick"}));
    let column = id_of(&run(&mut s, "column", json!({"at": [0, 0], "type": "Brick column", "height": 3000})));
    let floor =
        id_of(&run(&mut s, "floor", json!({"boundary": [[5000, 0], [9000, 0], [9000, 3000], [5000, 3000]], "type": "Brick floor"})));
    run(&mut s, "align_material", json!({"id": column, "at": [300, 0, 1000], "normal": [1, 0, 0], "origin": [300, 50, 700], "angle": 10}));
    run(&mut s, "align_material", json!({"id": floor, "at": [7000, 0, -100], "normal": [0, -1, 0], "origin": [6000, 0, -50]}));
    near(picture(&s.model, column, [300.0, 50.0, 700.0], [1.0, 0.0, 0.0]), (0.0, 0.0), "as told");
    run(&mut s, "move", json!({"ids": [column, floor], "by": [1000, 2000]}));
    near(picture(&s.model, column, [1300.0, 2050.0, 700.0], [1.0, 0.0, 0.0]), (0.0, 0.0), "moved along with it");
    near(picture(&s.model, floor, [7000.0, 2000.0, -50.0], [0.0, -1.0, 0.0]), (0.0, 0.0), "a floor's edge too");
    run(&mut s, "rotate", json!({"ids": [column], "about": [1000, 2000], "angle": 90}));
    near(picture(&s.model, column, [950.0, 2300.0, 700.0], [0.0, 1.0, 0.0]), (0.0, 0.0), "and turned");
    let copy = id_of(&run(&mut s, "copy", json!({"ids": [column], "by": [5000, 0]})));
    near(picture(&s.model, copy, [5950.0, 2300.0, 700.0], [0.0, 1.0, 0.0]), (0.0, 0.0), "and copied");
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(json!(back.elements.get(column)), json!(s.model.elements.get(column)));
    assert!(s.model.elements.get(column).unwrap().params().unwrap().contains_key(KEY));
}

#[test]
fn only_the_elements_told_so_are_laid_and_an_edit_makes_only_its_own_again() {
    let mut s = session();
    let walls: Vec<Id> = (0..30)
        .map(|i| id_of(&run(&mut s, "wall", json!({"points": [[0, i * 3000], [5000, i * 3000]], "type": "Bricks", "height": 3000}))))
        .collect();
    let scene = Scene::new(&s.model);
    assert!(scene.spans.iter().all(|s| s.laid.is_none()), "nothing told, nothing held");
    let before = s.model.clone();
    run(&mut s, "align_material", json!({"id": walls[2], "at": [2000, 5900, 1000], "normal": [0, -1, 0], "origin": [500, 5900, 200]}));
    let scene = scene.update(&before, &s.model);
    let held = |scene: &Scene| scene.spans.iter().filter(|s| s.laid.is_some()).map(|s| s.id).collect::<Vec<Id>>();
    assert_eq!(held(&scene), [walls[2]]);
    let lay = scene.span(walls[2]).unwrap().laid.clone().unwrap();
    let before = s.model.clone();
    run(&mut s, "align_material", json!({"id": walls[5], "at": [2000, 14900, 1000], "normal": [0, -1, 0], "scale": 2}));
    let scene = scene.update(&before, &s.model);
    assert_eq!(held(&scene), [walls[2], walls[5]]);
    assert!(Arc::ptr_eq(&lay, scene.span(walls[2]).unwrap().laid.as_ref().unwrap()), "the other's is the one it had");
}

#[test]
fn a_plans_and_an_elevations_pattern_start_and_grow_with_the_picture() {
    let mut s = session();
    let bricks = s.model.fill_patterns.keys().find(|n| n.to_lowercase().contains("brick")).cloned().expect("a brick pattern");
    run(&mut s, "material", json!({"name": "Brick", "surface": bricks}));
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "type": "Brick floor"})));
    let level = s.model.levels()[0].0;
    let lines = |s: &Session, id: Id| -> usize {
        let view = crate::render::plan_fit(&s.model, level, 1600, 1200, false);
        let d = crate::render::draw(&s.model, level, view);
        d.owners.iter().zip(&d.parts).filter(|(o, p)| **o == Some(id) && p.laid()).count()
    };
    let one = lines(&s, floor);
    assert!(one > 20, "{one}");
    run(&mut s, "align_material", json!({"id": floor, "at": [2000, 1500, 0], "normal": [0, 0, 1], "scale": 2}));
    let two = lines(&s, floor);
    assert!(two * 3 < one && two > 0, "twice as big, a quarter as many bricks: {one} lines, then {two}");
    let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("a floor") };
    assert_eq!(f.pattern_scale.0, 2.0);
}

#[test]
fn what_it_cant_align_it_refuses_and_leaves_the_model_as_it_was() {
    let mut s = session();
    let wall = id_of(&run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Bricks", "height": 3000})));
    let bare = id_of(&run(&mut s, "column", json!({"at": [8000, 0], "height": 3000})));
    let level = s.model.levels()[0].0;
    let before = json!(&*s.model);
    let at = json!([2000, -100, 1000]);
    for (p, says) in [
        (json!({"id": wall, "origin": [0, 0, 0]}), "`at`"),
        (json!({"id": wall, "at": at}), "`origin`"),
        (json!({"id": wall, "at": at, "scale": 0}), "scale"),
        (json!({"id": wall, "at": at, "scale": 1e9}), "scale"),
        (json!({"id": wall, "at": at, "angle": 1e9}), "angle"),
        (json!({"id": wall, "at": [1e300, 0, 0], "angle": 1}), "at"),
        (json!({"id": wall, "at": at, "normal": [0, 0, 0], "angle": 1}), "normal"),
        (json!({"id": wall, "at": at, "angle": 1, "reset": true}), "reset"),
        (json!({"id": wall, "at": at, "angle": 1, "face": "top"}), "face"),
        (json!({"id": level, "at": at, "angle": 1}), "face"),
        (json!({"id": bare, "at": [8000, -300, 1000], "angle": 1}), "picture"),
    ] {
        let e = s.execute("align_material", &p).expect_err(&p.to_string());
        assert!(e.contains(says), "{p}: {e}");
    }
    assert_eq!(json!(&*s.model), before);
}

#[test]
fn one_copy_told_otherwise_leaves_the_others_drawn_from_their_one_shape() {
    let mut s = session();
    let form = json!({"profile": [[-500, -400], [500, -400], [500, 400], [-500, 400]], "from": 0, "to": 1000, "material": "Brick"});
    run(&mut s, "family", json!({"name": "Crate", "category": "generic", "types": {"A": {}}, "forms": [form]}));
    let ids: Vec<Id> = (0..12).map(|k| id_of(&run(&mut s, "component", json!({"family": "Crate", "at": [k * 3000, 0]})))).collect();
    let mesh = |s: &Session| {
        let mesh = super::gpu::Mesh::new(&Scene::new(&s.model), &crate::graphics::Look::of_3d(&s.model)).unwrap();
        (mesh.shapes.len(), mesh.instances.len(), mesh.lays.len())
    };
    assert_eq!(mesh(&s), (1, 12, 0), "nothing told: no lay at all");
    // The first of them, which its shape's others are held to.
    run(&mut s, "align_material", json!({"id": ids[0], "at": [0, -400, 500], "normal": [0, -1, 0], "origin": [100, -400, 200]}));
    assert_eq!(mesh(&s), (1, 11, 1), "eleven of one shape, and one lay for the face told");
}

/// Zoomed in, a round component is made again of more facets (`refine`), and how its picture lies is worked out from those: it
/// stays where it was, on a column as made and on one told otherwise, and goes back with the zoom.
#[test]
fn a_round_column_made_finer_for_the_zoom_keeps_its_picture_where_it_was() {
    let mut s = session();
    let form = json!({"circle": {"centre": [0, 0], "radius": 600}, "from": 0, "to": 3000, "material": "Brick"});
    run(&mut s, "family", json!({"name": "Column", "category": "generic", "types": {"A": {}}, "forms": [form]}));
    let ids = [0.0, 1300.0].map(|x| id_of(&run(&mut s, "component", json!({"family": "Column", "at": [x, 0], "angle": 37}))));
    let told = json!({"id": ids[1], "at": [1300, -600, 1000], "normal": [0, -1, 0], "origin": [1300, -600, 1000], "angle": 20, "scale": 2});
    run(&mut s, "align_material", told);
    let camera = |scale: f64| super::Camera {
        azimuth: -90.0,
        elevation: 0.0,
        scale,
        target: [650.0, 0.0, 1000.0],
        width: 4000,
        height: 3000,
        lens: None,
        oblique: None,
    };
    let look = crate::graphics::Look::of_3d(&s.model);
    let coarse = Scene::new(&s.model);
    let fine = coarse.refined(&s.model, &camera(4.0), &look).expect("made finer");
    assert_eq!(fine.refined_count(), 2);
    let back = fine.refined(&s.model, &camera(0.05), &look).expect("made as it was");
    assert_eq!(back.refined_count(), 0);
    let mut turned = 0;
    for (id, x) in ids.into_iter().zip([0.0, 1300.0]) {
        assert!(fine.span(id).unwrap().at.len() > coarse.span(id).unwrap().at.len(), "more facets");
        for k in 0..24 {
            let (sin, cos) = (f64::from(k) * 15.0 + 4.0).to_radians().sin_cos();
            let (p, n) = ([x + 600.0 * cos, 600.0 * sin, 700.0 + 50.0 * f64::from(k)], [cos, sin, 0.0]);
            let was = picture_in(&coarse, id, p, n);
            near(picture_in(&fine, id, p, n), was, &format!("{id} at {k}, finer"));
            near(picture_in(&back, id, p, n), was, &format!("{id} at {k}, and back"));
            turned += usize::from((was.1 - p[2]).abs() > 1.0);
        }
    }
    assert!(turned >= 20, "the one told otherwise is laid otherwise: {turned}");
    // The card's mesh of the finer scene lays them too.
    let mesh = super::gpu::Mesh::new(&fine, &look).unwrap();
    assert!(mesh.lays.len() >= 2, "{}", mesh.lays.len());
}
