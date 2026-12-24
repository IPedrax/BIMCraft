//! An edit's patch on the card (`Gpu::set_patch`): drawn over its base mesh, which leaves out what the patch names gone, it
//! draws the picture of the mesh brought up to date, and picks what that one shows.

use super::*;
use bimcraft_core::engine::Session;
use bimcraft_core::graphics::Look;
use bimcraft_core::model::Model;
use bimcraft_core::view3d::{AZIMUTH, ELEVATION, Patched as ScenePatched, Scene};
use serde_json::{Value, json};

fn of(s: &Session, category: &str) -> Vec<Id> {
    s.model.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, _)| *id).collect()
}

/// The element each pixel of a picture read back shows (none: nothing), by the owners it was drawn with.
fn elements(back: &ReadBack, owners: &[Id]) -> Vec<Option<Id>> {
    back.ids.iter().map(|[_, owner]| owner.checked_sub(1).and_then(|k| owners.get(k as usize)).copied()).collect()
}

/// How many of the pixels of `a` and `b` differ by more than six levels of a channel, or show another element.
fn differ(a: &ReadBack, b: &ReadBack, ea: &[Option<Id>], eb: &[Option<Id>]) -> usize {
    let colour =
        a.rgba.as_chunks::<4>().0.iter().zip(b.rgba.as_chunks::<4>().0).filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 6));
    colour.count() + ea.iter().zip(eb).filter(|(x, y)| x != y).count()
}

#[test]
fn a_patch_drawn_over_its_base_is_the_picture_of_the_mesh_brought_up_to_date() {
    let Some(mut gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's patch is not drawn");
        return;
    };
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
    let first: Arc<Model> = Arc::clone(&s.model);
    let base = Scene::new(&first);
    let base_mesh = Arc::new(Mesh::new(&base, &Look::of_3d(&first)).unwrap());
    let walls = of(&s, "wall");
    let (table, door) = (of(&s, "component")[0], of(&s, "door")[0]);
    let edits: [(&str, Value); 5] = [
        ("move", json!({"ids": [walls[1]], "by": [500, 0]})),
        ("move", json!({"ids": [table], "by": [1000, 500]})),
        ("delete", json!({"ids": [door]})),
        ("wall", json!({"points": [[4000, 0], [4000, 6000]]})),
        ("modify", json!({"id": walls[2], "height": 4000})),
    ];
    let mut patched_edits = 0;
    for (cmd, p) in &edits {
        s.execute(cmd, p).unwrap();
        let ScenePatched::Some(patch) = base.patch(&first, &s.model, &|| false) else { continue };
        let look = Look::of_3d(&s.model);
        let Ok(Some(mesh)) = Mesh::patch(&base_mesh, &patch, &look, &|| false) else { panic!("{cmd}: a patch's mesh") };
        let patched = Arc::new(Patched::new(Arc::clone(&base_mesh), Arc::new(mesh), patch.gone.clone()));
        let scene = base.update(&first, &s.model);
        let full = Arc::new(Mesh::new(&scene, &look).unwrap());
        let cam = scene.fit(AZIMUTH, ELEVATION, 320, 240);
        // The mesh brought up to date, whole.
        gpu.set_patch(None);
        gpu.draw(&full, &cam, &[], bimcraft_core::render::PAPER).unwrap();
        let whole = gpu.read_back().unwrap();
        let whole_ids = elements(&whole, &full.owners.iter().map(|o| o.id).collect::<Vec<_>>());
        // The base with the patch over it.
        gpu.set_patch(Some(&patched));
        gpu.draw(&base_mesh, &cam, &[], bimcraft_core::render::PAPER).unwrap();
        let over = gpu.read_back().unwrap();
        let over_ids = elements(&over, &patched.owners().iter().map(|(o, _)| o.id).collect::<Vec<_>>());
        assert!(over_ids.iter().flatten().all(|id| s.model.elements.contains_key(*id)), "{cmd}: nothing gone is drawn");
        let n = differ(&whole, &over, &whole_ids, &over_ids);
        // The meshes are placed from other origins, so an edge's pixel may round the other way.
        assert!(n * 100 <= whole.rgba.len() / 4, "{cmd} {p}: {n} pixels differ");
        // The base alone again: the patch let go, the elements it made again drawn as the base has them.
        gpu.set_patch(None);
        gpu.draw(&base_mesh, &cam, &[], bimcraft_core::render::PAPER).unwrap();
        let alone = gpu.read_back().unwrap();
        let alone_ids = elements(&alone, &base_mesh.owners.iter().map(|o| o.id).collect::<Vec<_>>());
        assert!(
            alone_ids.iter().flatten().any(|id| patch.gone.contains(id)) || patch.gone.iter().all(|id| !first.elements.contains_key(*id))
        );
        patched_edits += 1;
    }
    assert!(patched_edits >= 4, "{patched_edits} edits patched");
}
