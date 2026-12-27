//! An edit's patch (`patch.rs`) held to the scene brought up to date: for every element it made again, the same triangles,
//! planes, faces, normals and textures; and a table over a base numbering as a copy of the base does.

use super::*;
use crate::engine::Session;
use serde_json::{Value, json};

fn of(s: &Session, category: &str) -> Vec<Id> {
    s.model.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, _)| *id).collect()
}

/// Columns far off, so that an edit of a small model reaches less than a quarter of its elements, past which the scene is
/// made whole (`update::MOST`).
fn far_columns(s: &mut Session) {
    for k in 0..60 {
        s.execute("column", &json!({"at": [100_000 + 1000 * (k % 10), 100_000 + 1000 * (k / 10)]})).unwrap();
    }
}

/// A house with doors, a window, a floor and tables; and a framed one, whose members are its walls' triangles.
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
    far_columns(&mut s);
    s
}

fn framed() -> Session {
    let mut s = Session::new();
    s.script(
        r#"type {"category": "wall", "name": "2x4", "layers": [{"function": "finish", "material": "Plaster", "thickness": 13}, {"function": "structure", "material": "Timber", "thickness": 89}]}
           wall {"points": [[0,0],[6000,0],[6000,4000],[0,4000]], "closed": true, "type": "2x4", "height": 2448}
           window {"wall": 100002, "offset": 2000}"#,
    )
    .unwrap();
    let walls = of(&s, "wall");
    s.execute("frame", &json!({"ids": walls})).unwrap();
    far_columns(&mut s);
    s
}

fn tower() -> Session {
    let mut s = Session::new();
    s.reset(crate::sample::tower::tower_on(crate::sample::tower::Plate::SMALL, 2).unwrap(), None);
    s
}

#[test]
fn a_table_over_a_base_numbers_every_triangle_as_a_copy_of_the_base_does() {
    for (what, mut s) in [("house", house()), ("framed", framed()), ("tower", tower())] {
        let base = Scene::new(&s.model);
        let (next, cells) = (base.table.next, base.table.found.len());
        // Triangles of another state of the model: some on planes, faces and curves the base has, some on new ones.
        let walls = of(&s, "wall");
        assert!(walls.iter().any(|w| s.execute("move", &json!({"ids": [w], "by": [0, 250]})).is_ok()), "{what}: a wall moved");
        s.execute("wall", &json!({"points": [[1000, 1000], [3000, 2500]]})).unwrap();
        let other = Scene::new(&s.model);
        let mut copy = base.table.clone();
        let mut over = PlaneTable::over(&base.table);
        assert_eq!(over.next, base.table.next, "{what}: numbering goes on from the base's");
        assert!(over.found.is_empty() && over.faces.is_empty() && over.curves.is_empty(), "{what}: nothing of its own yet");
        for (k, t) in other.tris.iter().chain(base.tris.iter()).enumerate() {
            assert_eq!(over.assign_over(&base.table, &t), copy.assign(&t), "{what}: triangle {k}");
        }
        assert_eq!(over.next, copy.next, "{what}: as many numbers given");
        assert_eq!((base.table.next, base.table.found.len()), (next, cells), "{what}: the base is as it was");
    }
}

/// What the patch holds of `id`, and what `full` does: triangles, plane numbers, faces and normals, in order.
type Of = (Vec<Tri>, Vec<u32>, Vec<&'static str>, Vec<Option<Arc<[P3; 3]>>>);

fn held_of(scene: &Scene, id: Id) -> Option<Of> {
    let span = scene.spans.iter().find(|s| s.id == id)?;
    let at = span.at.clone();
    Some((
        scene.tris.range(at.clone())?.into_owned(),
        scene.planes.get(at.clone())?.to_vec(),
        at.clone().map(|i| scene.faces.get(i).unwrap_or("")).collect(),
        scene.smooth.get(at)?.to_vec(),
    ))
}

/// The patch of `base` (of `first`) for `now`, held to the scene of `base` brought up to date: what it says is gone is what
/// making again finds, and each of those is as the scene brought up to date holds it. Whether it was a patch.
fn same(base: &Scene, first: &Model, now: &Model, what: &str) -> bool {
    let full = base.update(first, now);
    let made = match made_again(base, first, now, &|| false) {
        MadeAgain::Some(made) => Some(made.into_keys().collect::<BTreeSet<Id>>()),
        _ => None,
    };
    let patch = match (base.patch(first, now, &|| false), made) {
        (Patched::Some(patch), Some(made)) => {
            let shafts = shafts_redrawn(first, now, &made);
            assert_eq!(patch.gone, &made | &shafts, "{what}: gone is what was made again, and the shafts that follow its slabs");
            patch
        }
        (Patched::Whole, None) => return false,
        (Patched::Cancelled, _) => panic!("{what}: cancelled with nothing asking"),
        (Patched::Some(_), None) => panic!("{what}: a patch where the scene is made whole"),
        (Patched::Whole, Some(_)) => panic!("{what}: made whole where the scene is brought up to date"),
    };
    let p = &patch.scene;
    let ids: Vec<Id> = p.spans.iter().map(|s| s.id).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "{what}: in id order, an element once");
    assert!(ids.iter().all(|id| patch.gone.contains(id)), "{what}: only what was made again");
    assert_eq!(p.tris.len(), p.spans.iter().map(|s| s.at.len()).sum::<usize>(), "{what}: every triangle an element's");
    assert_eq!((p.planes.len(), p.smooth.len()), (p.tris.len(), p.tris.len()), "{what}: a plane and normals a triangle");
    for id in &patch.gone {
        let (mine, theirs) = (held_of(p, *id), held_of(&full, *id));
        assert!(mine == theirs, "{what}: element {id:?}: the patch's\n  {mine:?}\nthe scene brought up to date's\n  {theirs:?}");
        if let Some(span) = p.spans.iter().find(|s| s.id == *id) {
            let theirs = full.spans.iter().find(|s| s.id == *id).map(|s| s.bounds);
            assert_eq!(Some(span.bounds), theirs, "{what}: element {id:?}'s box");
        }
    }
    for t in p.tris.iter() {
        let k = t.texture() as usize;
        assert_eq!(p.skins.get(k).is_some_and(Option::is_some), full.skins.get(k).is_some_and(Option::is_some), "{what}: texture {k}");
    }
    let drawn = |strokes: &[super::Stroke]| {
        let mut out: Vec<String> = strokes.iter().map(|s| format!("{s:?}")).collect();
        out.sort();
        out
    };
    let mut both: Vec<_> = base.strokes.iter().filter(|s| !patch.gone.contains(&s.owner)).cloned().collect();
    both.extend(p.strokes.iter().cloned());
    assert_eq!(drawn(&both), drawn(&full.strokes), "{what}: the lines both draw");
    assert_eq!(drawn(&full.strokes), drawn(&strokes_of(now)), "{what}: the lines of a scene made whole");
    assert!(p.placements.is_empty() && p.shapes.is_empty(), "{what}: no copies held once");
    assert!(p.levels.is_empty() && p.boxes.is_empty() && p.scans.is_empty() && p.masses.is_empty(), "{what}: the scene before's");
    assert!(p.table.next >= base.table.next, "{what}: numbered past the scene before's planes");
    true
}

/// Each edit in turn on `s`, every patch over the scene of the model before the first, as a view keeps it until it is made
/// whole: how many were patches.
fn edits(s: &mut Session, edits: &[(&str, Value)]) -> usize {
    let first = Arc::clone(&s.model);
    let base = Scene::new(&first);
    let mut patched = 0;
    for (cmd, p) in edits {
        if s.execute(cmd, p).is_err() {
            continue;
        }
        if same(&base, &first, &s.model, &format!("{cmd} {p}")) {
            patched += 1;
        }
    }
    patched
}

#[test]
fn a_patch_holds_what_the_scene_brought_up_to_date_holds_of_each_element_it_made_again() {
    let mut s = house();
    let walls = of(&s, "wall");
    let table = of(&s, "component")[0];
    let door = of(&s, "door")[0];
    let edits_made = [
        ("move", json!({"ids": [walls[1]], "by": [500, 0]})),
        ("move", json!({"ids": [walls[0]], "by": [0, 300], "end": "end"})),
        ("modify", json!({"id": walls[2], "height": 4000})),
        ("paint", json!({"ids": [walls[0]], "face": "exterior", "material": "Timber"})),
        ("shaft", json!({"boundary": [[3000, 3000], [4000, 3000], [4000, 4000], [3000, 4000]]})),
        ("move", json!({"ids": [table], "by": [1000, 500]})),
        ("copy", json!({"ids": [table], "by": [0, 1500]})),
        ("component", json!({"family": "Chair", "at": [6000, 1000]})),
        ("delete", json!({"ids": [door]})),
        ("wall", json!({"points": [[4000, 0], [4000, 6000]]})),
        ("delete", json!({"ids": [walls[3]]})),
    ];
    let patched = edits(&mut s, &edits_made);
    assert!(patched >= edits_made.len() - 2, "most of a house's edits are patches: {patched} of {}", edits_made.len());
}

#[test]
fn a_framed_wall_s_members_and_a_tower_s_edits_are_patched_as_brought_up_to_date() {
    let mut s = framed();
    let (walls, window) = (of(&s, "wall"), of(&s, "window")[0]);
    let edits_made = [
        ("move", json!({"ids": [window], "by": [700, 0]})),
        ("modify", json!({"id": window, "sill": 400})),
        ("move", json!({"ids": [walls[1]], "by": [400, 0]})),
        ("wall", json!({"points": [[3000, 0], [3000, 4000]], "type": "2x4", "height": 2448})),
    ];
    assert!(edits(&mut s, &edits_made) >= 3);
    let mut s = tower();
    let (walls, columns, components) = (of(&s, "wall"), of(&s, "column"), of(&s, "component"));
    let mut edits_made = vec![
        ("move", json!({"ids": [walls[0]], "by": [0, 100]})),
        ("move", json!({"ids": [walls[3]], "by": [150, 0]})),
        ("delete", json!({"ids": [walls[5]]})),
    ];
    if let Some(c) = columns.first() {
        edits_made.push(("move", json!({"ids": [c], "by": [200, 200]})));
    }
    if let Some(c) = components.first() {
        edits_made.push(("move", json!({"ids": [c], "by": [300, 0]})));
    }
    let n = edits_made.len();
    assert_eq!(edits(&mut s, &edits_made), n, "every local edit of a tower is a patch");
}

#[test]
fn a_library_edit_is_the_whole_scene_no_edit_is_an_empty_patch_and_a_cancelled_one_nothing() {
    let mut s = house();
    let first = Arc::clone(&s.model);
    let base = Scene::new(&first);
    match base.patch(&first, &first, &|| false) {
        Patched::Some(p) => {
            assert!(p.gone.is_empty() && p.scene.tris.len() == 0 && p.scene.spans.is_empty(), "nothing changed, nothing made")
        }
        _ => panic!("the same model is an empty patch"),
    }
    let walls = of(&s, "wall");
    s.execute("move", &json!({"ids": [walls[0]], "by": [0, 100]})).unwrap();
    assert!(matches!(base.patch(&first, &s.model, &|| true), Patched::Cancelled), "cancelled");
    s.execute("material", &json!({"name": "Timber", "color": [200, 40, 40]})).unwrap();
    assert!(matches!(base.patch(&first, &s.model, &|| false), Patched::Whole), "the library: the whole scene");
}

/// The box round each of `ids`' triangles, found from the triangles themselves.
fn boxed_by_triangles(scene: &Scene, ids: &std::collections::HashSet<Id>) -> BTreeMap<Id, (P3, P3)> {
    let mut out: BTreeMap<Id, (P3, P3)> = BTreeMap::new();
    for t in scene.tris.iter().filter(|t| ids.contains(&t.owner)) {
        let (lo, hi) = out.entry(t.owner).or_insert(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]));
        for p in &t.p {
            for i in 0..3 {
                (lo[i], hi[i]) = (lo[i].min(p[i]), hi[i].max(p[i]));
            }
        }
    }
    out
}

/// The Move tool's 3D preview asks a scene for the boxes of what moves on every frame, and a tower's scene holds millions of
/// triangles: the boxes come from each element's span, which must be the box round its triangles in a scene made whole, one
/// brought up to date and an edit's patch alike, and none for what the scene doesn't draw.
#[test]
fn each_span_boxes_its_elements_triangles_in_every_scene() {
    for (what, mut s) in [("house", house()), ("framed", framed()), ("tower", tower())] {
        let first = s.model.clone();
        let base = Scene::new(&first);
        let walls = of(&s, "wall");
        assert!(walls.iter().any(|w| s.execute("move", &json!({"ids": [w], "by": [0, 250]})).is_ok()), "{what}: a wall moved");
        let full = base.update(&first, &s.model);
        let Patched::Some(patch) = base.patch(&first, &s.model, &|| false) else { panic!("{what}: a patch") };
        let all: std::collections::HashSet<Id> = s.model.elements.keys().copied().chain([999_999]).collect();
        for (scene, of) in [(&base, "made whole"), (&full, "brought up to date"), (&patch.scene, "the patch")] {
            let boxes = scene.boxes(&all);
            assert!(!boxes.is_empty(), "{what}, {of}: something boxed");
            assert_eq!(boxes, boxed_by_triangles(scene, &all), "{what}, {of}");
            assert!(!boxes.contains_key(&999_999), "{what}, {of}: nothing the scene doesn't draw");
        }
    }
}

#[test]
fn a_shaft_draws_its_opening_contour_on_the_host_floor_in_3d() {
    let mut s = Session::new();
    s.script(
        r#"floor {"boundary": [[0,0],[6000,0],[6000,6000],[0,6000]]}
           shaft {"boundary": [[2000,2000],[3000,2000],[3000,3000],[2000,3000]], "base_offset": -1000, "height": 3000}"#,
    )
    .unwrap();
    let shaft = of(&s, "shaft")[0];
    let strokes: Vec<_> = strokes_of(&s.model).into_iter().filter(|stroke| stroke.owner == shaft).collect();
    assert_eq!(strokes.len(), 4, "the shaft owns the four edges of its opening on the floor surface");
    assert!(strokes.iter().all(|stroke| stroke.ends.iter().all(|p| p[2].is_finite())));
}

/// The ground's contours and the shafts' outlines are lines of the scene, in a project with no family that has model lines too.
#[test]
fn an_edit_keeps_the_grounds_contours_and_moves_the_shafts_outlines() {
    let mut s = Session::new();
    s.script(
        r#"floor {"boundary": [[0,0],[6000,0],[6000,6000],[0,6000]]}
           shaft {"boundary": [[2000,2000],[3000,2000],[3000,3000],[2000,3000]], "base_offset": -1000, "height": 5000}"#,
    )
    .unwrap();
    far_columns(&mut s);
    assert!(s.model.families.values().all(|f| f.model_lines.is_empty()));
    let (floor, shaft) = (of(&s, "floor")[0], of(&s, "shaft")[0]);
    let ground = json!({"boundary": [[10000, 0], [30000, 0], [30000, 20000], [10000, 20000]], "points": [[10000, 0, 0], [30000, 0, 0], [30000, 20000, 4000], [10000, 20000, 4000]]});
    let first = Arc::clone(&s.model);
    let base = Scene::new(&first);
    let owned = |m: &Model, id: Id| strokes_of(m).iter().filter(|s| s.owner == id).count();
    assert_eq!(owned(&first, shaft), 4);

    let solid = s.execute("toposolid", &ground).unwrap()["id"].as_u64().unwrap();
    assert!(owned(&s.model, solid) > 0, "contours");
    assert!(same(&base, &first, &s.model, "the first ground"));
    // The outline follows the slab up, and none is left where it was.
    s.execute("modify", &json!({"id": floor, "offset": 500})).unwrap();
    assert!(same(&base, &first, &s.model, "a slab under a shaft raised"));

    let grounded = Arc::clone(&s.model);
    let base = Scene::new(&grounded);
    s.execute("move", &json!({"ids": [solid], "by": [500, 0]})).unwrap();
    assert!(same(&base, &grounded, &s.model, "the ground moved"));
    s.execute("delete", &json!({"ids": [floor]})).unwrap();
    assert_eq!(owned(&s.model, shaft), 0, "no slab to open");
    assert!(same(&base, &grounded, &s.model, "the slab under a shaft deleted"));
}

/// A picture of one pixel for each of `owners`, each showing its patterned face.
fn patterned(faces: &[(Id, f64)]) -> Image {
    let n = faces.len() as u32;
    let face = |(owner, x): &(Id, f64)| super::PatternedFace { owner: *owner, material: 1, tris: vec![[[*x, 0.0, 0.0]; 3]] };
    Image {
        hit: std::sync::Arc::new((0..n).collect()),
        owners: std::sync::Arc::new(faces.iter().map(|(id, _)| *id).collect()),
        surfaces: Some(std::sync::Arc::new(super::Surfaces {
            list: faces.iter().map(face).collect(),
            of: (0..n).map(|k| (k, k)).collect(),
        })),
        ..Image::blank(n, 1)
    }
}

#[test]
fn a_picture_joined_from_parts_keeps_each_parts_patterned_faces() {
    let mut whole = Image::blank(4, 1);
    // The second face of the left part goes on in the right one.
    whole.put(&patterned(&[(1, 0.0), (2, 5.0)]), (0, 0), (0, 0), (2, 1));
    whole.put(&patterned(&[(2, 5.0), (3, 9.0)]), (0, 0), (2, 0), (2, 1));
    let all = whole.surfaces.as_ref().unwrap();
    assert_eq!(all.list.iter().map(|f| f.owner).collect::<Vec<_>>(), [1, 2, 3], "a face in two parts is held once");
    let shown: Vec<Id> = whole.hit.iter().map(|t| all.list[all.of[t] as usize].owner).collect();
    assert_eq!(shown, [1, 2, 2, 3]);
}
