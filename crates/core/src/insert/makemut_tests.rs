//! The cleanup shared by Paste and Insert from File drops only references missing after insertion.
use super::*;
use crate::geom::P2;
use crate::graphics::{Graphics, Linework, Override};
use crate::model::Level;

fn ink(model: &mut Model, view: Id) -> &mut Graphics {
    model.elements.get_mut(view).and_then(graphics::graphics_mut).unwrap()
}

#[test]
fn makemut_graphics_cleanup_retains_existing_guids_and_only_touches_views_with_dangling_references() {
    let mut s = crate::engine::Session::new();
    let wall = s.execute("wall", &serde_json::json!({"points":[[0,0],[4500,0]]})).unwrap()["ids"][0].as_u64().unwrap();
    let wall_guid = s.model.guid(wall);
    let absent = Guid::seeded(1243, 405);
    let m = s.model_mut();
    // Two views in different chunks require distinct repairs, a third view in its own chunk is clean.
    let bad_element = 100000;
    m.next_id = 103424;
    let bad_line = m.insert(Element::Level(Level::new("Linework", 6000.)));
    m.next_id = 105472;
    let clean = m.insert(Element::Level(Level::new("Untouched", 9000.)));
    assert!(!m.elements.contains_key(absent));
    let valid = Override { hidden: true, ..Default::default() };
    let line = |g| Linework { element: g, from: P2(0., 0.), to: P2(4500., 0.), style: None };
    for target in [bad_element, bad_line, clean] {
        let g = ink(m, target);
        g.elements.insert(wall_guid, valid.clone());
        g.linework.push(line(wall_guid));
    }
    ink(m, bad_element).elements.insert(absent, Override::default());
    ink(m, bad_line).linework.insert(0, line(absent));
    // A numeric placeholder can find the wall through Elements::get, but is not its stored GUID.
    // The original cleanup removes it wherever a full GUID is required.
    let pending = Guid::of_id(wall);
    assert!(m.elements.contains_key(pending));
    ink(m, bad_element).elements.insert(pending, Override::default());
    ink(m, bad_line).linework.push(line(pending));
    let before = std::sync::Arc::clone(&s.model);
    let mut expected = (*before).clone();
    // Reference implementation as on the old fork: identical input, including every GUID in
    // the post-insert model, with no normalization of either serialization.
    let known: BTreeSet<Guid> = expected.elements.with_guids().map(|(_, g, _)| g).collect();
    for graphics in expected.elements.values_mut().filter_map(graphics::graphics_mut) {
        graphics.elements.retain(|g, _| known.contains(g));
        graphics.linework.retain(|l| known.contains(&l.element));
    }
    let mut actual = (*before).clone();
    tidy_graphics(&mut actual);
    let bytes = actual.to_json().unwrap();
    assert!(bytes == expected.to_json().unwrap(), "cleanup must produce the original file bytes");
    for view in [bad_element, bad_line, clean] {
        let g = graphics::graphics_of(&actual, view).unwrap();
        assert_eq!(g.elements.iter().collect::<Vec<_>>(), vec![(&wall_guid, &valid)]);
        assert_eq!(g.linework, [line(wall_guid)]);
    }
    let delta = actual.elements.revision_snapshot().changed_since(&before.elements.revision_snapshot());
    let journal = actual.elements.touched();
    let chunks = actual.elements.detached_chunks_from(&before.elements);
    let changed = BTreeSet::from([bad_element, bad_line]);
    println!("cleanup dirty {changed:?}; revisions {delta:?}; journal {journal:?}; detached existing chunks {chunks}");
    assert_eq!(delta, changed);
    assert_eq!(journal, Some(changed));
    assert_eq!(actual.elements.revision(clean), before.elements.revision(clean));
    assert_eq!(chunks, 2);
}

#[test]
fn makemut_insert_from_file_cleans_the_selected_view_and_preserves_destination_wall_revisions() {
    use serde_json::json;
    let mut to = crate::engine::Session::new();
    let wall = to.execute("wall", &json!({"points":[[0,0],[4500,0]]})).unwrap()["ids"][0].as_u64().unwrap();
    to.model_mut().next_id = 103423;
    let far = to.execute("wall", &json!({"points":[[0,10000],[4500,10000]]})).unwrap()["ids"][0].as_u64().unwrap();
    let known = to.model.guid(wall);
    let level = 100000;
    let mut from = to.clone();
    let other = from.execute("wall", &json!({"points":[[0,5000],[4500,5000]]})).unwrap()["ids"][0].as_u64().unwrap();
    let foreign = from.model.guid(other);
    let line = |element| Linework { element, from: P2(0., 0.), to: P2(4500., 0.), style: None };
    let keep = Override { hidden: true, ..Default::default() };
    let g = ink(from.model_mut(), level);
    for key in [known, foreign] {
        g.elements.insert(key, keep.clone());
        g.linework.push(line(key));
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("view.bimcraft");
    from.execute("save", &json!({"path":path})).unwrap();

    let before = std::sync::Arc::clone(&to.model);
    let r = to.execute("insert", &json!({"path":path,"ids":[level]})).unwrap();
    let view = r["ids"][level.to_string()].as_u64().unwrap();
    assert_ne!(view, level);
    assert!(to.model.elements.id(foreign).is_none(), "an override alone does not import its foreign wall");
    let g = graphics::graphics_of(&to.model, view).unwrap();
    assert_eq!(g.elements.iter().collect::<Vec<_>>(), [(&known, &keep)]);
    assert_eq!(g.linework, [line(known)]);
    assert!(graphics::graphics_of(&to.model, level).unwrap().elements.is_empty());
    assert_eq!(to.model.elements.revision(far), before.elements.revision(far));
    assert_eq!(to.model.elements.touched(), Some(BTreeSet::from([view])));
    assert_eq!(to.model.elements.detached_chunks_from(&before.elements), 0);
}
