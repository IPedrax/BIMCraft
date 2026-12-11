//! Copying a wall and its hosted door must keep the rest of the open project shared.
use super::*;
use crate::geom::P2;
use crate::ids::Changed;
use std::collections::BTreeSet;
use std::sync::Arc;

#[test]
fn makemut_paste_keeps_unrelated_chunks_and_the_wall_doors_exact_output() {
    let mut s = Session::new();
    let wall = ids(&run(&mut s, "wall", json!({"points":[[0,0],[6000,0]]})))[0];
    let door = run(&mut s, "door", json!({"at":[1200,0],"mark":"1"}))["id"].as_u64().unwrap();
    // Sparse IDs put old elements in two distinct 1,024-ID chunks, and new ones into a third.
    s.model_mut().next_id = 105471;
    let far = ids(&run(&mut s, "wall", json!({"points":[[20000,0],[26000,0]]})))[0];
    assert_eq!(s.model.next_id, 105472);
    run(&mut s, "copy_to_clipboard", json!({"ids":[wall,door],"view":100000}));
    let before = Arc::clone(&s.model);
    let old_revisions = before.elements.revision_snapshot();
    let old_bytes = before.to_json().unwrap();
    let result = run(&mut s, "paste", json!({"view":100000,"by":[0,5000]}));
    let [new_wall, new_door] = [105472, 105473];
    assert_eq!(result, json!({"ids":[new_wall,new_door],"left_out":[]}));
    let added = BTreeSet::from([new_wall, new_door]);
    let after = Arc::clone(&s.model);
    let w_guid = after.guid(new_wall);
    let d_guid = after.guid(new_door);
    assert_ne!(w_guid, d_guid);
    assert!(!before.elements.contains_key(w_guid) && !before.elements.contains_key(d_guid));
    let mut expected = (*before).clone();
    // Keep the actual fresh GUIDs. The independent construction checks bytes including the host
    // reference, mark, numeric IDs, untouched originals, project settings and all library entries.
    let mut w = before.wall(wall).unwrap().clone();
    w.start = w.start + P2(0., 5000.);
    w.end = w.end + P2(0., 5000.);
    let Some(Element::Door(original)) = before.elements.get(door) else { panic!("expected source door") };
    let mut d = original.clone();
    d.host = w_guid;
    d.mark = "2".into();
    for (id, g, e) in [(new_wall, w_guid, Element::Wall(w)), (new_door, d_guid, Element::Door(d))] {
        assert_eq!(expected.fresh_id(), id);
        expected.elements.insert_as(id, g, e).unwrap();
    }
    let actual_bytes = after.to_json().unwrap();
    let wanted = expected.to_json().unwrap();
    assert!(
        wanted == actual_bytes,
        "different serialization at byte {:?}",
        wanted.bytes().zip(actual_bytes.bytes()).position(|(a, b)| a != b)
    );
    assert_eq!(after.elements.id(w_guid), Some(new_wall));
    assert_eq!(after.elements.id(d_guid), Some(new_door));
    run(&mut s, "undo", json!({}));
    assert!(s.model.to_json().unwrap() == old_bytes, "undo restores the original file bytes");
    run(&mut s, "redo", json!({}));
    assert!(s.model.to_json().unwrap() == actual_bytes, "redo preserves the new GUIDs and exact file bytes");

    let revisions = after.elements.revision_snapshot().changed_since(&old_revisions);
    let journal = after.elements.touched();
    let chunks = after.elements.detached_chunks_from(&before.elements);
    let changed = after.changed_since(&before);
    println!(
        "paste far {far} {:?} -> {:?}; revisions {revisions:?}; journal {journal:?}; delta {changed:?}; detached existing chunks {chunks}",
        before.elements.revision(far),
        after.elements.revision(far)
    );
    assert_eq!(after.elements.revision(far), before.elements.revision(far), "an untouched wall in another chunk");
    assert_eq!(revisions, added);
    assert_eq!(journal, Some(added.clone()));
    assert_eq!(changed, Changed::Ids(added));
    assert_eq!(chunks, 0, "both pre-existing chunks stay shared when the pasted IDs occupy a new one");
}
