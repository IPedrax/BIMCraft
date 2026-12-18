use super::*;
use crate::ids::Id;
use crate::model::{Face, Model};
use std::collections::BTreeSet;
use std::sync::Arc;

fn far_wall(s: &mut Session) -> Id {
    // Leave an untouched element in another 1,024-id chunk.
    s.model_mut().next_id += 2048;
    run(s, "wall", json!({"points": [[0, 5000], [8000, 5000]]}))["ids"][0].as_u64().unwrap()
}

fn check_flip_edits(before: &Model, after: &Model, ids: &[Id]) {
    let expected: BTreeSet<_> = ids.iter().copied().collect();
    let revisions = after.elements.revision_snapshot().changed_since(&before.elements.revision_snapshot());
    let chunks = after.elements.detached_chunks_from(&before.elements);
    let journal = after.elements.touched();
    println!("flip: {chunks} detached chunks; {} revised elements; journal {journal:?}; expected {expected:?}", revisions.len());
    assert_eq!(revisions, expected);
    assert_eq!(journal, Some(expected));
    assert_eq!(chunks, 1);
    assert_eq!(*after.lookup(), crate::derived::Lookup::of(&after.elements));
}

#[test]
fn makemut_flipping_one_door_only_writes_its_chunk_and_keeps_the_saved_model_and_history() {
    let mut s = Session::new();
    let host = wall(&mut s);
    let door = run(&mut s, "door", json!({"wall": host, "offset": 2000}))["id"].as_u64().unwrap();
    far_wall(&mut s);
    let before = Arc::clone(&s.model);
    let mut expected = (*before).clone();
    let Some(Element::Door(o)) = expected.elements.get_mut(door) else { panic!("door") };
    o.flip_hand = true;
    let expected_bytes = expected.to_json().unwrap();

    let result = run(&mut s, "flip", json!({"ids": [door], "cycle": "auto"}));
    assert_eq!(result["states"][door.to_string()], json!({"hand": true, "facing": false}));
    assert_eq!(s.model.to_json().unwrap(), expected_bytes);
    let after = Arc::clone(&s.model);
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.to_json().unwrap(), before.to_json().unwrap());
    run(&mut s, "redo", json!({}));
    assert_eq!(s.model.to_json().unwrap(), expected_bytes);
    check_flip_edits(&before, &after, &[door]);
}

#[test]
fn makemut_flipping_a_wall_updates_its_face_host_and_jamb_dimension_but_not_unchanged_dimensions() {
    let mut s = Session::new();
    let host = wall(&mut s);
    let door = run(&mut s, "door", json!({"wall": host, "offset": 2000}))["id"].as_u64().unwrap();
    run(
        &mut s,
        "family",
        json!({"name":"Block","category":"generic","types":{"A":{}},
        "options":{"work_plane_based":true},"forms":[{"profile":[[0,0],[100,0],[100,100],[0,100]],"to":100}]}),
    );
    let block = run(
        &mut s,
        "component",
        json!({"family":"Block","at":[2500,100,1000],
        "host":{"face":{"element":host,"face":"exterior"}}}),
    )["id"]
        .as_u64()
        .unwrap();
    let dim = run(
        &mut s,
        "dimension",
        json!({"refs":[{"id":host,"face":"start"},{"id":door},{"id":door,"face":"end"}],
        "at":[0,-1000]}),
    )["id"]
        .as_u64()
        .unwrap();
    let far = far_wall(&mut s);
    let unchanged = run(&mut s, "dimension", json!({"refs":[{"id":host},{"id":far}],"at":[-1000,0]}))["id"].as_u64().unwrap();
    let before = Arc::clone(&s.model);

    run(&mut s, "flip", json!({"ids":[host]}));
    let Element::Door(o) = &s.model.elements[&door] else { panic!("door") };
    assert_eq!((o.offset, o.flip_hand, o.flip_facing), (6000., true, true));
    let Element::Component(cp) = &s.model.elements[&block] else { panic!("block") };
    let Element::Component(original) = &before.elements[&block] else { panic!("original block") };
    assert_eq!(cp.host.as_ref().unwrap().uv[0], 8000. - original.host.as_ref().unwrap().uv[0]);
    let Element::Dimension(d) = &s.model.elements[&dim] else { panic!("dimension") };
    let faces: Vec<_> = d.refs.iter().map(|r| r.face).collect();
    assert_eq!(faces, [Face::End, Face::Centre, Face::Start]);
    assert_eq!(s.model.elements[&unchanged], before.elements[&unchanged]);
    check_flip_edits(&before, &s.model, &[host, door, block, dim]);
}
