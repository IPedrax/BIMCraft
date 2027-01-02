//! A picture on a curved surface ([`lay`](super::lay)): at its real size round it, unbroken from facet to facet, and right side up.

use serde_json::json;

use super::gpu::{LAID, Mesh};
use super::lay::{Lay, Place, Roll};
use super::{P3, Scene, Tri, basis, dot, sub};
use crate::engine::Session;
use crate::graphics::Look;
use crate::model::{Element, Id};

fn new_session() -> Session {
    let mut s = Session::new();
    s.execute(
        "type",
        &json!({"category": "wall", "name": "Brick wall", "layers": [
            {"function": "finish", "material": "Brick", "thickness": 100},
            {"function": "structure", "material": "Concrete block", "thickness": 100}]}),
    )
    .unwrap();
    s
}

fn family(s: &mut Session, name: &str, form: serde_json::Value) {
    s.execute("family", &json!({"name": name, "category": "generic", "types": {"A": {}}, "forms": [form]})).unwrap();
}

fn place(s: &mut Session, family: &str, at: [f64; 2], angle: f64) -> Id {
    s.execute("component", &json!({"family": family, "at": at, "angle": angle})).unwrap()["id"].as_u64().unwrap() as Id
}

fn wall(s: &mut Session, params: serde_json::Value) -> Id {
    s.execute("wall", &params).unwrap()["ids"][0].as_u64().unwrap() as Id
}

/// Element `id`'s textured curved triangles, each with its lay.
fn laid(scene: &Scene, id: Id) -> Vec<(Tri, Lay)> {
    let at = scene.span(id).unwrap().at.clone();
    at.filter_map(|t| Some((scene.tris.get(t)?, scene.lay_of(t).copied()))).filter_map(|(t, l)| Some((t, l?))).collect()
}

fn length(p: P3) -> f64 {
    dot(p, p).sqrt()
}

/// The corners of `t` a hair inside it, on its own side of a seam that runs along its edge, as every pixel of it is.
fn inside(t: &Tri) -> [P3; 3] {
    let middle: P3 = std::array::from_fn(|k| (t.p[0][k] + t.p[1][k] + t.p[2][k]) / 3.0);
    t.p.map(|p| std::array::from_fn(|k| p[k] + (middle[k] - p[k]) * 1e-6))
}

/// Every edge of `tris` is as long in the picture as it is in the model within `off` of it, and the picture isn't mirrored: seen
/// from outside, across, up and out are right-handed.
fn true_to_size(tris: &[(Tri, Lay)], off: f64, what: &str) {
    assert!(!tris.is_empty(), "{what}: laid");
    for (t, lay) in tris {
        let uv = inside(t).map(|p| lay.at(p));
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (long, drawn) = (length(sub(t.p[a], t.p[b])), (uv[a].0 - uv[b].0).hypot(uv[a].1 - uv[b].1));
            assert!((long - drawn).abs() <= off * long + 0.01, "{what}: an edge of {long} is {drawn} in the picture: {t:?} {lay:?}");
        }
        let turned = (uv[1].0 - uv[0].0) * (uv[2].1 - uv[0].1) - (uv[2].0 - uv[0].0) * (uv[1].1 - uv[0].1);
        assert!(turned > 0.0, "{what}: mirrored: {uv:?} {lay:?}");
    }
}

/// Two triangles that share a corner have it at one place of the picture, but across the seam `apart` mm wide.
fn unbroken(tris: &[(Tri, Lay)], apart: Option<f64>, what: &str) {
    let mut at: std::collections::HashMap<[i64; 3], (f64, f64)> = std::collections::HashMap::new();
    let mut seams = 0;
    for (t, lay) in tris {
        for (p, q) in t.p.into_iter().zip(inside(t)) {
            let uv = lay.at(q);
            let was = *at.entry(p.map(|v| (v * 100.0).round() as i64)).or_insert(uv);
            let off = (uv.0 - was.0).hypot(uv.1 - was.1);
            if off > 0.05 {
                seams += 1;
                assert!(apart.is_some_and(|a| (off - a).abs() < 0.01 * a), "{what}: broken by {off} at {p:?}");
            }
        }
    }
    assert!(seams <= tris.len() / 4, "{what}: {seams} corners on the seam");
}

const WALL: &str = "a curved wall";

#[test]
fn a_curved_walls_picture_runs_round_each_side_at_its_real_size_level_with_the_walls_beside_it() {
    let mut s = new_session();
    let id = wall(&mut s, json!({"points": [[4000, 0], [7000, 3000]], "arc": 90, "type": "Brick wall", "height": 3000}));
    let scene = Scene::new(&s.model);
    let tris = laid(&scene, id);
    true_to_size(&tris, 0.002, WALL);
    let radii: std::collections::BTreeSet<i64> = tris
        .iter()
        .map(|(t, l)| match l.roll {
            Roll::Round { radius, along } => {
                assert_eq!(along, 1.0);
                radius.round() as i64
            }
            other => panic!("a cylinder: {other:?} of {t:?}"),
        })
        .collect();
    assert_eq!(radii, [2900, 3000, 3100].into(), "each side of each layer by its own radius");
    for (t, l) in &tris {
        for p in t.p {
            assert!((l.at(p).1 - p[2]).abs() < 1e-6, "courses are counted from the project's zero, as a straight wall's");
        }
        // The middle of the wall is where its pattern starts in an elevation too.
        let middle = 0.5f64.sqrt() * 3000.0;
        let (u, _) = l.at([4000.0 + middle, 3000.0 - middle, 0.0]);
        assert!(u.abs() < 1e-6, "{u}");
    }
    // Cut by a door, what is left lies as it did.
    s.execute("door", &json!({"wall": id, "at": [5500, 402]})).unwrap();
    let scene = Scene::new(&s.model);
    let cut = laid(&scene, id);
    true_to_size(&cut, 0.01, "cut by a door");
    for (t, l) in &cut {
        let was = tris.iter().map(|(_, w)| w).find(|w| w.roll == l.roll && w.turn == l.turn);
        // A reveal is no side of the wall.
        if let Some(was) = was {
            assert!(was.near(l), "{t:?}: {was:?} {l:?}");
        }
    }
}

#[test]
fn a_leaning_curved_walls_picture_runs_round_its_cone() {
    for (slant, arc) in [(15, 120), (-10, 60), (12, -90)] {
        let mut s = new_session();
        let id = wall(&mut s, json!({"points": [[0, 0], [5000, 0]], "arc": arc, "slant": slant, "type": "Brick wall", "height": 3000}));
        let scene = Scene::new(&s.model);
        let tris = laid(&scene, id);
        assert!(!tris.is_empty());
        for (t, l) in &tris {
            assert!(matches!(l.roll, Roll::Round { along, .. } if along > 1.0), "a cone: {l:?} of {t:?}");
            let across = |p: P3| l.at(p).0;
            // Round it, it is true at its middle height; up its slope it is everywhere.
            let level: Vec<P3> = t.p.into_iter().filter(|p| (p[2] - 1500.0).abs() < 1.0).collect();
            if let [a, b] = level[..] {
                assert!((across(a) - across(b)).abs() / length(sub(a, b)) > 0.98);
            }
        }
        let faces = tris.iter().map(|(_, l)| format!("{:?}", l.turn)).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(faces.len(), 2, "its outside and its inside each to the right of whoever looks: {faces:?}");
        unbroken(&tris.iter().filter(|(_, l)| l == &tris[0].1).copied().collect::<Vec<_>>(), None, "one side");
    }
}

#[test]
fn a_round_column_a_vault_a_dome_and_a_rounded_box_are_each_told_what_they_are() {
    let mut s = new_session();
    family(&mut s, "Column", json!({"circle": {"centre": [0, 0], "radius": 600}, "from": 0, "to": 3000, "material": "Brick"}));
    family(
        &mut s,
        "Vault",
        json!({"plane": "xz", "sketch": [
            {"start": [1500, 0], "end": [-1500, 0], "turn": 180}, {"start": [-1500, 0], "end": [-1300, 0]},
            {"start": [-1300, 0], "end": [1300, 0], "turn": -180}, {"start": [1300, 0], "end": [1500, 0]}],
            "from": 0, "to": 3000, "material": "Brick"}),
    );
    family(
        &mut s,
        "Dome",
        json!({"plane": "xz", "sketch": [
            {"start": [0, 0], "end": [1500, 0]}, {"start": [1500, 0], "end": [0, 1500], "turn": 90}, {"start": [0, 1500], "end": [0, 0]},
            {"start": [0, -100], "end": [0, 1600], "axis": true}], "from": 0, "to": 360, "material": "Brick"}),
    );
    family(
        &mut s,
        "Box",
        json!({"sketch": [
            {"start": [-1000, -700], "end": [1000, -700]}, {"start": [1000, -700], "end": [1300, -400], "turn": 90},
            {"start": [1300, -400], "end": [1300, 400]}, {"start": [1300, 400], "end": [1000, 700], "turn": 90},
            {"start": [1000, 700], "end": [-1000, 700]}, {"start": [-1000, 700], "end": [-1300, 400], "turn": 90},
            {"start": [-1300, 400], "end": [-1300, -400]}, {"start": [-1300, -400], "end": [-1000, -700], "turn": 90}],
            "from": 0, "to": 2500, "material": "Brick"}),
    );
    let at = |s: &mut Session, f: &str, x: f64| place(s, f, [x, 0.0], 0.0);
    let (column, vault, dome, rounded) =
        (at(&mut s, "Column", 0.0), at(&mut s, "Vault", 5000.0), at(&mut s, "Dome", 10_000.0), at(&mut s, "Box", 15_000.0));
    let scene = Scene::new(&s.model);

    let tris = laid(&scene, column);
    assert!(tris.iter().all(|(_, l)| matches!(l.roll, Roll::Round { radius, .. } if (radius - 600.0).abs() < 0.1)), "{:?}", tris[0].1);
    true_to_size(&tris, 0.01, "a column");
    unbroken(&tris, Some(std::f64::consts::TAU * 600.0), "a column");
    let (u, _) = tris[0].1.at([0.0, -600.0, 0.0]);
    assert!(u.abs() < 1e-6, "its seam is behind it, away from the front: {u}");

    let tris = laid(&scene, vault);
    true_to_size(&tris, 0.01, "a vault");
    for (t, l) in &tris {
        assert!(matches!(l.roll, Roll::Round { .. }), "{l:?}");
        // Its courses run along it, level.
        let (a, b) = (l.at(t.p[0]), l.at([t.p[0][0], t.p[0][1] + 100.0, t.p[0][2]]));
        assert!(((b.0 - a.0).abs() - 100.0).abs() < 1e-6 && (b.1 - a.1).abs() < 1e-6, "{a:?} {b:?}");
    }

    let tris = laid(&scene, dome);
    assert!(tris.iter().all(|(_, l)| matches!(l.roll, Roll::Sphere { radius } if (radius - 1500.0).abs() < 1.0)), "{:?}", tris[0].1);
    // True up it everywhere, and round it at its foot.
    for (t, l) in tris.iter().filter(|(t, _)| t.p.iter().all(|p| p[2] < 300.0)) {
        true_to_size(&[(*t, *l)], 0.03, "a dome's foot");
    }

    let tris = laid(&scene, rounded);
    true_to_size(&tris, 0.001, "a rounded box");
    let round = 2.0 * (2000.0 + 800.0) + std::f64::consts::TAU * 300.0;
    unbroken(&tris, Some(round), "a rounded box");
    // Its widest flat lies as a flat face does: what joins it goes on from there.
    let (t, l) = tris.iter().find(|(t, _)| t.p.iter().all(|p| (p[1] + 700.0).abs() < 1e-6)).unwrap();
    let [across, ..] = basis(t, None);
    assert!((l.at(t.p[0]).0 - l.at(t.p[1]).0 - dot(sub(t.p[0], t.p[1]), across)).abs() < 1e-6);
}

#[test]
fn a_round_column_and_a_round_slabs_edge_drawn_a_facet_at_a_time_are_laid_as_round() {
    let mut s = new_session();
    s.execute("type", &json!({"category": "column", "name": "Round", "round": true, "width": 900, "material": "Brick"})).unwrap();
    let column = s.execute("column", &json!({"at": [300, 200], "type": "Round", "height": 3000})).unwrap()["id"].as_u64().unwrap() as Id;
    s.execute("type", &json!({"category": "floor", "name": "Slab", "layers": [{"material": "Brick", "thickness": 600}]})).unwrap();
    let ring: Vec<[f64; 2]> =
        (0..48).map(|k| f64::from(k) * std::f64::consts::TAU / 48.0).map(|a| [9000.0 + 1500.0 * a.cos(), 1500.0 * a.sin()]).collect();
    let slab = s.execute("floor", &json!({"type": "Slab", "boundary": ring})).unwrap()["id"].as_u64().unwrap() as Id;
    let square =
        s.execute("floor", &json!({"type": "Slab", "boundary": [[20_000, 0], [24_000, 0], [24_000, 4000], [20_000, 4000]]})).unwrap()["id"]
            .as_u64()
            .unwrap() as Id;
    let scene = Scene::new(&s.model);
    for (id, radius) in [(column, 450.0), (slab, 1500.0)] {
        let tris = laid(&scene, id);
        assert!(tris.iter().all(|(_, l)| matches!(l.roll, Roll::Round { radius: r, .. } if (r - radius).abs() < 1.0)), "{:?}", tris[0].1);
        assert!(tris.iter().all(|(t, _)| t.p.iter().any(|p| p[2] != t.p[0][2])), "its sides alone: its top is flat");
        unbroken(&tris, Some(std::f64::consts::TAU * radius), "round");
    }
    assert!(scene.span(square).unwrap().laid.is_none(), "a square slab holds nothing");
}

#[test]
fn a_surface_of_no_such_shape_takes_its_picture_from_the_side_each_facet_faces_and_neighbours_share_it() {
    let mut s = new_session();
    family(
        &mut s,
        "Ring",
        json!({"plane": "xz", "sketch": [{"centre": [1000, 400], "radius": 400}, {"start": [0, -100], "end": [0, 1600], "axis": true}],
            "from": 0, "to": 360, "material": "Brick"}),
    );
    let id = place(&mut s, "Ring", [3000.0, 0.0], 0.0);
    let scene = Scene::new(&s.model);
    let tris = laid(&scene, id);
    assert_eq!(tris.len(), scene.span(id).unwrap().at.len(), "every facet");
    let lays = scene.laid_at(scene.span(id).unwrap().at.start).unwrap().0.lays.len();
    assert_eq!(lays, 6, "a side each way");
}

#[test]
fn nothing_flat_and_nothing_without_a_texture_is_laid() {
    let mut s = new_session();
    let flat = wall(&mut s, json!({"points": [[0, 0], [4000, 0]], "type": "Brick wall"}));
    let bare = wall(&mut s, json!({"points": [[0, 5000], [4000, 5000]], "arc": 90}));
    for m in ["Brick", "Concrete block"] {
        s.execute("material", &json!({"name": m, "texture": {"kind": "brick"}})).unwrap();
    }
    let ty = match s.model.elements.get(bare) {
        Some(Element::Wall(w)) => w.type_name.clone(),
        other => panic!("a wall: {other:?}"),
    };
    for l in s.model.type_layers("wall", &ty).iter().map(|l| l.material.clone()).collect::<Vec<_>>() {
        if s.model.materials.contains_key(&l) {
            s.execute("material", &json!({"name": l, "texture": null})).unwrap();
        }
    }
    let scene = Scene::new(&s.model);
    for id in [flat, bare] {
        assert!(scene.span(id).unwrap().laid.is_none(), "{id}: holds nothing");
    }
}

#[test]
fn copies_of_a_round_component_are_drawn_from_one_shape_and_carry_their_picture_with_them() {
    let mut s = new_session();
    family(&mut s, "Column", json!({"circle": {"centre": [0, 0], "radius": 600}, "from": 0, "to": 3000, "material": "Brick"}));
    let ids: Vec<Id> =
        (0..12).map(|k| place(&mut s, "Column", [f64::from(k) * 2345.678, 100.0 / 3.0 * f64::from(k)], f64::from(k) * 37.0)).collect();
    let scene = Scene::new(&s.model);
    let mesh = Mesh::new(&scene, &Look::of_3d(&s.model)).unwrap();
    assert_eq!((mesh.shapes.len(), mesh.instances.len(), mesh.lays.len()), (1, ids.len(), 1), "one shape, one lay, for them all");
    assert!(mesh.vertices.iter().all(|v| v.tex & LAID == 0), "none drawn of its own");
    // Each in its own axes lies as the first does in its.
    let own = |id: Id| {
        let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!() };
        let p = s.model.component_placement(c);
        laid(&scene, id)[0].1.local(&Place::of(p.origin, p.axes).unwrap())
    };
    for id in &ids {
        assert!(own(*id).near(&own(ids[0])), "{:?} {:?}", own(*id), own(ids[0]));
    }
}

#[test]
fn an_edit_lays_what_it_touched_and_leaves_the_rest_as_it_was() {
    let mut s = new_session();
    let a = wall(&mut s, json!({"points": [[0, 0], [4000, 0]], "arc": 90, "type": "Brick wall"}));
    let b = wall(&mut s, json!({"points": [[20_000, 0], [24_000, 0]], "arc": 90, "type": "Brick wall"}));
    for k in 0..12 {
        wall(&mut s, json!({"points": [[0, 20_000 + k * 3000], [4000, 20_000 + k * 3000]]}));
    }
    let (before, scene) = (s.model.clone(), Scene::new(&s.model));
    s.execute("modify", &json!({"id": a, "arc": 60})).unwrap();
    let after = scene.update(&before, &s.model);
    let of = |x: &Scene, id: Id| x.span(id).unwrap().laid.clone().unwrap();
    assert!(std::sync::Arc::ptr_eq(&of(&scene, b), &of(&after, b)), "the other wall's is the one it had, never worked out again");
    assert_ne!(of(&scene, a), of(&after, a));
    assert_eq!(of(&after, a), of(&Scene::new(&s.model), a), "as the whole scene has it");
}

/// What laying costs, on the benchmark tower with every material textured: a small part of making its scene.
/// `cargo test -p bimcraft-core --lib lays_timed -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn lays_timed() {
    let mut s = Session::new();
    s.execute("highrise", &json!({})).unwrap();
    let names: Vec<String> = s.model.materials.keys().cloned().collect();
    for name in names {
        s.execute("material", &json!({"name": name, "texture": {"kind": "brick"}})).unwrap();
    }
    let start = std::time::Instant::now();
    let scene = Scene::new(&s.model);
    let whole = start.elapsed();
    let own: Vec<(Id, Vec<Tri>)> =
        scene.spans.iter().map(|sp| (sp.id, scene.tris.get(sp.at.clone()).unwrap_or_default().into_owned())).collect();
    let start = std::time::Instant::now();
    let n = own.iter().filter(|(id, own)| super::lay::laid(&s.model, *id, own).is_some()).count();
    println!("{} triangles of {} elements in {whole:?}; {n} laid, one thread: {:?}", scene.triangles(), own.len(), start.elapsed());
}
