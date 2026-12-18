//! A patch's mesh (`patch.rs`) held to the mesh of the scene brought up to date: the same vertices for what it made again,
//! owners numbered on from the base's with the gone ones hidden, and the same picks through both as through the whole.

use super::*;
use crate::engine::Session;
use crate::model::Model;
use crate::view3d::{AZIMUTH, ELEVATION, Patched as ScenePatched};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn of(s: &Session, category: &str) -> Vec<Id> {
    s.model.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, _)| *id).collect()
}

fn house() -> Session {
    let mut s = Session::new();
    s.script(
        r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
           door {"at": [2000, 0]}
           window {"at": [8000, 3000]}
           floor {}
           component {"family": "Table", "type": "1600 x 900", "at": [2000, 3000], "angle": 30}
           component {"family": "Table", "type": "1600 x 900", "at": [5000, 3000]}"#,
    )
    .unwrap();
    // Columns beside it, so that an edit reaches less than a quarter of the elements, past which the scene is made whole.
    for k in 0..60 {
        s.execute("column", &json!({"at": [12_000 + 900 * (k % 10), 600 + 900 * (k / 10)]})).unwrap();
    }
    s
}

/// The meshes of one edit: the base's (of the scene before), the patch's and the patched pair, and the mesh of the scene
/// brought up to date, whole and flat (each triangle its own); none where the edit is the whole scene.
struct Edit {
    patched: Patched,
    patch: Box<crate::view3d::Patch>,
    full: Mesh,
    flat: Mesh,
    scene: Scene,
}

fn edit(first: &Model, base: &Scene, base_mesh: &Arc<Mesh>, now: &Model) -> Option<Edit> {
    let ScenePatched::Some(patch) = base.patch(first, now, &|| false) else { return None };
    let look = Look::of_3d(now);
    let mesh = Mesh::patch(base_mesh, &patch, &look, &|| false).expect("drawn over the base").expect("not cancelled");
    let scene = base.update(first, now);
    let full = Mesh::new(&scene, &look).unwrap();
    let flat = Mesh::flat(&scene, &look).unwrap();
    let patched = Patched::new(Arc::clone(base_mesh), Arc::new(mesh), patch.gone.clone());
    Some(Edit { patched, patch, full, flat, scene })
}

/// Each edit in turn, every one patched over the scene of the model before the first; `check` asked of each.
fn edits(check: impl Fn(&Edit, &str)) -> usize {
    let mut s = house();
    let first = Arc::clone(&s.model);
    let base = Scene::new(&first);
    let base_mesh = Arc::new(Mesh::new(&base, &Look::of_3d(&first)).unwrap());
    let walls = of(&s, "wall");
    let (table, door) = (of(&s, "component")[0], of(&s, "door")[0]);
    let list: [(&str, Value); 6] = [
        ("move", json!({"ids": [walls[1]], "by": [500, 0]})),
        ("move", json!({"ids": [table], "by": [1000, 500]})),
        ("paint", json!({"ids": [walls[0]], "face": "exterior", "material": "Timber"})),
        ("delete", json!({"ids": [door]})),
        ("wall", json!({"points": [[4000, 0], [4000, 6000]]})),
        ("component", json!({"family": "Chair", "at": [6000, 1000]})),
    ];
    let mut n = 0;
    for (cmd, p) in &list {
        s.execute(cmd, p).unwrap();
        if let Some(e) = edit(&first, &base, &base_mesh, &s.model) {
            check(&e, &format!("{cmd} {p}"));
            n += 1;
        }
    }
    n
}

#[test]
fn a_patch_s_owners_follow_the_base_s_and_hide_what_is_gone() {
    let n = edits(|e, what| {
        let (base, patch) = (&e.patched.base, &e.patched.patch);
        assert_eq!(patch.owners_from as usize, base.owners.len(), "{what}: numbered on from the base's");
        let owners = e.patched.owners();
        assert_eq!(owners.len(), base.owners.len() + patch.owners.len(), "{what}: the base's, then the patch's");
        for (k, (o, hidden)) in owners.iter().enumerate() {
            if k < base.owners.len() {
                assert_eq!(*o, base.owners[k], "{what}: owner {k} is the base's");
                assert_eq!(*hidden, e.patch.gone.contains(&o.id), "{what}: owner {k} ({:?}) hidden only if gone", o.id);
            } else {
                assert_eq!(*o, patch.owners[k - base.owners.len()], "{what}: owner {k} is the patch's");
                assert!(!hidden, "{what}: the patch's own are drawn");
            }
        }
        for v in &patch.vertices {
            let o = v.owner.checked_sub(1).and_then(|k| owners.get(k as usize)).expect("a vertex's owner");
            assert!(v.owner as usize > base.owners.len(), "{what}: a patch vertex's owner is one of the patch's");
            assert!(e.patch.gone.contains(&o.0.id), "{what}: of an element made again");
        }
        assert!(patch.shapes.is_empty() && patch.instances.is_empty(), "{what}: every triangle its own");
    });
    assert!(n >= 5, "{n} edits patched");
}

/// Each vertex of `mesh` (with `owners` and `origin`) of an element in `ids`, as a key that two meshes share: where it is to a
/// tenth of a millimetre, its colour, plane, texture and normal to a thousandth.
/// A vertex's key: its element, where it is, its colour, plane and texture, and its normal.
type Key = (Id, [i64; 3], u32, u32, u32, [i64; 3]);

fn keys(mesh: &Mesh, owners: &[Owner], ids: &BTreeSet<Id>) -> Vec<Key> {
    let mut out: Vec<_> = mesh
        .vertices
        .iter()
        .filter_map(|v| {
            let id = owners.get(v.owner.checked_sub(1)? as usize)?.id;
            ids.contains(&id).then(|| {
                let at = std::array::from_fn(|k| ((f64::from(v.position[k]) + mesh.origin[k]) * 10.0).round() as i64);
                let n = std::array::from_fn(|k| (f64::from(v.normal[k]) * 1000.0).round() as i64);
                (id, at, v.color, v.plane, v.tex, n)
            })
        })
        .collect();
    out.sort_unstable();
    out
}

#[test]
fn a_patch_s_mesh_has_the_vertices_the_mesh_brought_up_to_date_has_of_what_it_made_again() {
    let n = edits(|e, what| {
        let owners: Vec<Owner> = e.patched.owners().into_iter().map(|(o, _)| o).collect();
        let mine = keys(&e.patched.patch, &owners, &e.patch.gone);
        let theirs = keys(&e.flat, &e.flat.owners, &e.patch.gone);
        assert_eq!(mine.len(), theirs.len(), "{what}: as many vertices of what was made again");
        assert!(mine == theirs, "{what}: the same vertices");
        assert_eq!(e.patched.patch.origin, e.patched.base.origin, "{what}: from the base's origin");
    });
    assert!(n >= 5);
}

#[test]
fn picks_through_a_patch_and_its_base_are_those_through_the_mesh_brought_up_to_date() {
    let n = edits(|e, what| {
        assert!(e.patched.prepare_picking_cancellable(&|| false));
        e.full.prepare_picking();
        let cam = e.scene.fit(AZIMUTH, ELEVATION, 160, 120);
        let (mut samples, mut differ) = (0, Vec::new());
        for y in (0..120).step_by(3) {
            for x in (0..160).step_by(3) {
                let at = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                samples += 1;
                let mine = e.patched.pick_capped(&cam, &[], None, None, at).map(|h| h.id);
                let theirs = e.full.pick_capped(&cam, &[], None, None, at).map(|h| h.id);
                if mine != theirs {
                    differ.push((x, y, mine, theirs));
                    continue;
                }
                let (p, q) = (e.patched.point(&cam, at.0, at.1), e.full.point(&cam, at.0, at.1));
                match (p, q) {
                    (Some(p), Some(q)) => assert!((0..3).all(|k| (p[k] - q[k]).abs() < 1.0), "{what}: ({x}, {y}) at {p:?}, not {q:?}"),
                    (None, None) => {}
                    _ => panic!("{what}: ({x}, {y}) a point {p:?} where the whole has {q:?}"),
                }
                let (s, t) = (e.patched.surface_capped(&cam, &[], None, None, at), e.full.surface_capped(&cam, &[], None, None, at));
                assert_eq!(s.map(|s| s.id), t.map(|t| t.id), "{what}: ({x}, {y}) the surface's element");
            }
        }
        // Where two surfaces are as near (an edge two elements share) the whole takes the first in the scene: a few.
        assert!(differ.len() * 100 <= samples, "{what}: {} of {samples} picks differ: {:?}", differ.len(), &differ[..differ.len().min(8)]);
    });
    assert!(n >= 5);
}

#[test]
fn a_patch_is_cancelled_when_asked_and_drawn_nowhere_a_wireframe() {
    let mut s = house();
    let first = Arc::clone(&s.model);
    let base = Scene::new(&first);
    let base_mesh = Mesh::new(&base, &Look::of_3d(&first)).unwrap();
    let walls = of(&s, "wall");
    s.execute("move", &json!({"ids": [walls[1]], "by": [500, 0]})).unwrap();
    let ScenePatched::Some(patch) = base.patch(&first, &s.model, &|| false) else { panic!("a patch") };
    let look = Look::of_3d(&s.model);
    assert!(matches!(Mesh::patch(&base_mesh, &patch, &look, &|| true), Ok(None)), "cancelled");
    s.execute("visual_style", &json!({"style": "wireframe"})).unwrap();
    let wire = Look::of_3d(&s.model);
    assert_eq!(wire.style(), VisualStyle::Wireframe);
    assert!(Mesh::patch(&base_mesh, &patch, &wire, &|| false).is_err(), "a wireframe is made whole");
}

/// A component's model lines (FE-15) through a patch, as the mesh brought up to date has them: drawn and picked where the edit
/// put them, and nowhere they were.
#[test]
fn a_patch_draws_and_picks_an_edited_component_s_model_lines_where_the_edit_put_them() {
    let mut s = house();
    let line = json!({"start": [-900, 0, 200], "end": [-300, 0, 800], "host": {"plane": crate::family::CENTER_FRONT_BACK.to_string()}});
    s.execute(
        "family",
        &json!({"name": "P", "category": "generic", "types": {"A": {}},
                "forms": [{"profile": [[0, 0], [100, 0], [100, 50], [0, 50]], "to": 10}], "model_lines": [line]}),
    )
    .unwrap();
    let id = s.execute("component", &json!({"family": "P", "at": [3000, -3000]})).unwrap()["id"].as_u64().unwrap();
    let first = Arc::clone(&s.model);
    let base = Scene::new(&first);
    let base_mesh = Arc::new(Mesh::new(&base, &Look::of_3d(&first)).unwrap());
    s.execute("move", &json!({"ids": [id], "by": [-1500, -1500]})).unwrap();
    let e = edit(&first, &base, &base_mesh, &s.model).expect("a patch");
    let sorted = |mut v: Vec<([P3; 2], Rgb)>| {
        v.sort_by_key(|l| format!("{l:?}"));
        v
    };
    let red = Rgb(255, 0, 0);
    for tints in [vec![], vec![(id, red)]] {
        let (mine, theirs) = (e.patched.strokes_cut(&tints, None), e.full.strokes_cut(&tints, None));
        assert_eq!(theirs.len(), 1, "the whole mesh has the line");
        assert_eq!(sorted(mine), sorted(theirs), "drawn as the whole mesh draws it, tinted {tints:?}");
    }
    assert!(e.patched.prepare_picking_cancellable(&|| false));
    e.full.prepare_picking();
    let cam = e.scene.fit(AZIMUTH, ELEVATION, 400, 300);
    let mut on_line = 0;
    for middle in [[2400.0, -3000.0, 500.0], [900.0, -4500.0, 500.0]] {
        let (x, y, _) = cam.project(middle);
        for (dx, dy) in (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (f64::from(dx), f64::from(dy)))) {
            let at = (x + dx, y + dy);
            let mine = e.patched.pick_capped(&cam, &[], None, None, at).map(|h| h.id);
            let theirs = e.full.pick_capped(&cam, &[], None, None, at).map(|h| h.id);
            assert_eq!(mine, theirs, "picked at {at:?} near {middle:?} as through the whole mesh");
            on_line += usize::from(theirs == Some(id));
        }
    }
    assert!(on_line > 0, "the moved line is picked somewhere");
}
