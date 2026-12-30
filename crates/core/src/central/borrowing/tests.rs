use super::*;

fn shared() -> (tempfile::TempDir, [Id; 2], Id) {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::new();
    let walls = [1000, 7000].map(|y| {
        let id = session.model.next_id;
        session.execute("wall", &json!({"points": [[0, y], [6000, y]]})).unwrap();
        id
    });
    let door = session.model.next_id;
    session.execute("door", &json!({"wall": walls[0], "offset": 2000})).unwrap();
    folder::Folder::create_at(dir.path(), (*session.model).clone()).unwrap();
    (dir, walls, door)
}

fn move_wall(id: Id, y: i64) -> Value {
    json!({"ids": [id], "by": [0, y]})
}

#[test]
fn create_joins_the_new_folder_with_a_shareable_model() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("central");
    let replica = BorrowingReplica::create_at(&path, "Desktop", Model::new("Site")).unwrap();
    let peer = BorrowingReplica::open_at(&path, "Desktop").unwrap();
    assert_eq!(replica.replica().author, "Desktop");
    assert_eq!(replica.replica().version(), 0);
    assert_ne!(replica.folder().writer(), peer.folder().writer());
    assert_eq!(replica.shared_model().as_ref(), peer.replica().model());
    assert!(Arc::ptr_eq(&replica.shared_model(), &replica.shared_model()));
    assert!(replica.clipboard().is_none());
    assert!(!replica.needs_release());
}

#[test]
fn preview_and_undo_do_not_release_a_held_element() {
    let (dir, [wall, _], _) = shared();
    let mut local = BorrowingReplica::open_at(dir.path(), "Desktop").unwrap();
    let before = local.shared_model();
    let params = move_wall(wall, 10);
    local.script_dry_run(&format!("move {params}")).unwrap();
    local.run("copy_to_clipboard", &json!({"ids":[wall]})).unwrap();
    let clipboard = local.clipboard().unwrap();
    assert!(local.run("paste", &json!({})).unwrap_err().contains("clipboard is empty"));
    assert!(local.script("paste {}").unwrap_err().contains("clipboard is empty"));
    assert_eq!(local.clipboard().as_deref(), Some(clipboard.as_ref()));
    assert!(Arc::ptr_eq(&before, &local.shared_model()));
    assert!(!local.needs_release());
    local.run("move", &params).unwrap();
    assert!(local.needs_release());
    local.undo_lines(1).unwrap();
    assert!(local.needs_release());
    local.release(&[]).unwrap();
    assert!(!local.needs_release());
}

#[test]
fn batch_borrows_all_changes_or_keeps_none() {
    let (dir, [host, other], door) = shared();
    let mut holder = BorrowingReplica::open_at(dir.path(), "Door editor").unwrap();
    let mut local = BorrowingReplica::open_at(dir.path(), "Desktop").unwrap();
    holder.run("modify", &json!({"id": door, "mark": "D1"})).unwrap();
    let before = local.shared_model();
    let changes = [("move", move_wall(other, 25)), ("delete", json!({"ids": [host]}))];
    assert!(local.batch(&changes).unwrap_err().contains("Door editor"));
    assert!(Arc::ptr_eq(&local.shared_model(), &before));
    assert!(local.replica().replies().is_empty());
    assert_eq!(local.folder().leases().len(), 1);
    assert!(!local.folder().leases().contains_key(&before.guid(other)));

    holder.discard().unwrap();
    assert_eq!(local.batch(&changes).unwrap().len(), 2);
    let leases = local.folder().leases();
    let grants = [host, other, door].map(|id| &leases[&before.guid(id)]);
    assert!(grants.iter().all(|grant| grant.writer == local.folder().writer() && grant.version == grants[0].version));
}

#[test]
fn batch_preserves_literal_prefixes_and_rejects_invalid_command_names() {
    let (dir, _, _) = shared();
    let mut local = BorrowingReplica::open_at(dir.path(), "Desktop").unwrap();
    let names = ["@literal", "$last", "@@already", "$$already"];
    let commands = names.map(|name| ("MATERIAL", json!({"name": name, "density": 2200})));
    let invalid = [commands[0].clone(), ("material\nwall", json!({"name": "invalid"}))];
    assert!(local.batch(&invalid).is_err());
    assert!(local.replica().replies().is_empty());
    assert!(!local.replica().model().materials.contains_key(names[0]));

    assert_eq!(local.batch(&commands).unwrap().len(), names.len());
    assert!(names.iter().all(|name| local.replica().model().materials.contains_key(*name)));
    local.sync().unwrap().unwrap().release.unwrap();
    assert!(names.iter().all(|name| local.folder().central().head().materials.contains_key(*name)));
}

#[test]
fn undo_lines_takes_back_exactly_a_batch_and_keeps_earlier_work() {
    let (dir, [first, second], _) = shared();
    let mut local = BorrowingReplica::open_at(dir.path(), "Desktop").unwrap();
    local.run("move", &move_wall(first, 5)).unwrap();
    let kept = local.shared_model();
    let pending = local.replica().pending();
    let replies = local.replica().replies().to_vec();
    local.batch(&[("move", move_wall(first, 10)), ("move", move_wall(second, 20))]).unwrap();
    let before = local.shared_model();
    assert!(local.undo_lines(0).is_err());
    assert!(local.undo_lines(4).is_err());
    assert!(Arc::ptr_eq(&local.shared_model(), &before));
    local.undo_lines(2).unwrap();
    assert_eq!(local.shared_model(), kept);
    assert_eq!(local.replica().pending(), pending);
    assert_eq!(local.replica().replies(), replies);
    assert_eq!(local.folder().leases().len(), 2);
}

#[test]
fn edit_context_remains_replayable_until_pending_work_is_synced() {
    let (dir, [_, wall], _) = shared();
    let mut local = BorrowingReplica::open_at(dir.path(), "Desktop").unwrap();
    let selected = MadeIn { phase: Some(local.replica().model().phases[1].clone()), ..MadeIn::default() };
    local.set_edit_context(selected.clone()).unwrap();
    local.run("move", &move_wall(wall, 10)).unwrap();
    let pending = local.replica().pending();
    local.set_edit_context(selected.clone()).unwrap();
    assert!(local.set_edit_context(MadeIn::default()).unwrap_err().contains("Sync"));
    assert_eq!(local.replica().made_in(), selected);
    assert_eq!(local.replica().pending(), pending);

    let synced = local.sync().unwrap().unwrap();
    synced.release.unwrap();
    let commit = local.folder().central().history().iter().find(|change| change.version == synced.accepted.version).unwrap();
    assert_eq!(commit.made_in, selected);
    local.set_edit_context(MadeIn::default()).unwrap();
    assert_eq!(local.replica().made_in(), MadeIn::default());
}

#[test]
fn first_edit_borrows_by_writer_and_undo_keeps_the_grant_until_release() {
    let (dir, [_, wall], _) = shared();
    let mut first = BorrowingReplica::open_at(dir.path(), "Shared display name").unwrap();
    let mut second = BorrowingReplica::open_at(dir.path(), "Shared display name").unwrap();
    let before = first.replica().model().clone();
    let guid = before.guid(wall);
    let writer = first.folder().writer().to_owned();
    assert_ne!(writer, second.folder().writer());

    first.run("inspect", &json!({"brief": true})).unwrap();
    first.run("move", &move_wall(wall, 0)).unwrap();
    assert_eq!(first.folder().version(), 0);
    assert!(first.folder().leases().is_empty());
    assert!(first.replica().pending().is_empty());

    first.run("move", &move_wall(wall, 10)).unwrap();
    let grant = first.folder().leases()[&guid].clone();
    assert_eq!(grant.writer, writer);
    assert_eq!(grant.version, 1);
    assert_eq!(first.replica().version(), 0);
    assert_eq!(first.folder().central().head().as_ref(), &before);

    first.run("move", &move_wall(wall, 20)).unwrap();
    assert_eq!(first.folder().version(), grant.version);
    assert_eq!(first.folder().leases()[&guid], grant);
    let error = second.run("move", &move_wall(wall, 30)).unwrap_err();
    assert!(error.contains("Shared display name"), "{error}");
    assert_eq!(second.replica().model(), &before);
    assert!(second.replica().pending().is_empty());
    assert!(second.release(&[guid]).is_err());

    first.undo_pending().unwrap();
    assert_eq!(first.replica().replies().len(), 1);
    assert!(first.release(&[guid]).is_err());
    first.undo_pending().unwrap();
    assert_eq!(first.replica().model(), &before);
    assert_eq!(first.folder().leases()[&guid], grant);
    assert_eq!(first.release(&[guid]).unwrap(), 2);

    second.run("move", &move_wall(wall, 30)).unwrap();
    assert_eq!(second.folder().leases()[&guid].writer, second.folder().writer());
    assert_eq!(second.discard().unwrap(), 4);
    assert!(second.folder().leases().is_empty());
    assert!(second.replica().pending().is_empty());
    assert_eq!(second.replica().model(), &before);
}

#[test]
fn edits_to_a_locally_created_element_sync_without_a_grant() {
    let (dir, _, _) = shared();
    let mut replica = BorrowingReplica::open_at(dir.path(), "Builder").unwrap();
    let replies = replica
        .script(
            r#"@wall = wall {"points": [[0, 14000], [6000, 14000]]}
move {"ids": ["@wall.ids.0"], "by": [0, 10]}"#,
        )
        .unwrap();
    let local_id = replies[0]["ids"][0].as_u64().unwrap();
    replica.run("move", &move_wall(local_id, 20)).unwrap();
    assert_eq!(replica.folder().version(), 0);
    assert!(replica.folder().leases().is_empty());
    assert_eq!(replica.replica().model().wall(local_id).unwrap().start.1, 14030.0);

    let synced = replica.sync().unwrap().unwrap();
    assert_eq!(synced.accepted.version, 1);
    assert_eq!(synced.release.unwrap(), synced.accepted.version);
    let committed_id = synced.accepted.results[0]["ids"][0].as_u64().unwrap();
    assert_eq!(replica.folder().central().head().wall(committed_id).unwrap().start.1, 14030.0);
    assert!(replica.replica().pending().is_empty());
    assert!(replica.folder().leases().is_empty());
}

#[test]
fn refused_cascade_and_failing_script_preserve_earlier_work_and_phase() {
    let (dir, [host, other], door) = shared();
    let mut holder = BorrowingReplica::open_at(dir.path(), "Door editor").unwrap();
    let mut replica = BorrowingReplica::open_at(dir.path(), "Wall editor").unwrap();
    let (host_guid, door_guid, other_guid) = {
        let model = replica.replica().model();
        (model.guid(host), model.guid(door), model.guid(other))
    };
    holder.run("modify", &json!({"id": door, "mark": "D1"})).unwrap();
    assert!(holder.folder().leases().contains_key(&door_guid));
    assert!(!holder.folder().leases().contains_key(&host_guid));
    replica.run("move", &move_wall(other, 25)).unwrap();
    let before = replica.replica().model().clone();
    let context = replica.replica().made_in();
    let pending = replica.replica().pending();
    let replies = replica.replica().replies().to_vec();
    let phase = json!({"now": before.phases[1]});

    let invalid = format!("phase {phase}\nmove {}\nmove {}", move_wall(other, 25), move_wall(Id::MAX, 10));
    assert!(replica.script(&invalid).unwrap_err().contains("line 3"));
    let delete = json!({"ids": [host]});
    let blocked = format!("phase {phase}\nwall {{\"points\": [[0, 14000], [6000, 14000]]}}\ndelete {delete}");
    assert!(replica.script(&blocked).unwrap_err().contains("Door editor"));
    assert_eq!(replica.replica().model(), &before);
    assert_eq!(replica.replica().made_in(), context);
    assert_eq!(replica.replica().pending(), pending);
    assert_eq!(replica.replica().replies(), replies);
    assert_eq!(replica.folder().version(), 2);
    assert!(!replica.folder().leases().contains_key(&host_guid));
    assert_eq!(replica.folder().leases()[&other_guid].writer, replica.folder().writer());

    holder.discard().unwrap();
    replica.run("delete", &delete).unwrap();
    for guid in [host_guid, door_guid] {
        assert_eq!(replica.folder().leases()[&guid].writer, replica.folder().writer());
        assert!(!replica.replica().model().elements.contains_key(guid));
    }
    let synced = replica.sync().unwrap().unwrap();
    assert_eq!(synced.accepted.touched, BTreeSet::from([host_guid, door_guid, other_guid]));
    assert!(synced.release.unwrap() > synced.accepted.version);
    assert!(replica.folder().leases().is_empty());
}

#[test]
fn disjoint_borrowers_sync_and_an_agent_still_edits_optimistically() {
    let (dir, [wall, other], _) = shared();
    let mut first = BorrowingReplica::open_at(dir.path(), "First editor").unwrap();
    let mut second = BorrowingReplica::open_at(dir.path(), "Second editor").unwrap();
    let mut agent_folder = folder::Folder::open_at(dir.path()).unwrap();
    let mut agent = Replica::join_folder(&agent_folder, "Agent").unwrap();
    let other_guid = second.replica().model().guid(other);

    first.run("move", &move_wall(wall, 10)).unwrap();
    second.run("move", &move_wall(other, 20)).unwrap();
    agent.run("move", &move_wall(other, 30)).unwrap();
    assert_eq!(agent_folder.version(), 0);
    let pending = agent.pending();
    assert!(matches!(agent.push_to(&mut agent_folder).unwrap(), Err(Rejected::Held { .. })));
    assert_eq!(agent.pending(), pending);

    let first_sync = first.sync().unwrap().unwrap();
    assert!(first_sync.release.unwrap() > first_sync.accepted.version);
    assert_eq!(first.folder().leases()[&other_guid].writer, second.folder().writer());
    let second_sync = second.sync().unwrap().unwrap();
    assert_eq!(second_sync.accepted.rebased_over, [(first_sync.accepted.version, "First editor".to_string())]);
    assert!(second_sync.release.unwrap() > second_sync.accepted.version);
    assert!(second.folder().leases().is_empty());

    agent.pull_from(&mut agent_folder).unwrap();
    agent.push_to(&mut agent_folder).unwrap().unwrap();
    let head = agent_folder.central().head();
    assert_eq!(head.wall(wall).unwrap().start.1, 1010.0);
    assert_eq!(head.wall(other).unwrap().start.1, 7050.0);
    assert!(agent_folder.leases().is_empty());
}

#[test]
fn refused_cut_restores_the_clipboard_and_prior_settings() {
    let (dir, [first, second], _) = shared();
    let mut holder = BorrowingReplica::open_at(dir.path(), "Other writer").unwrap();
    let mut local = BorrowingReplica::open_at(dir.path(), "Local").unwrap();
    local.run("material", &json!({"name": "Survey stone", "density": 2200})).unwrap();
    local.run("copy_to_clipboard", &json!({"ids": [first]})).unwrap();
    let clipboard = local.replica.session.clipboard.clone();
    assert!(clipboard.is_some());
    assert_eq!(local.folder().version(), 0);
    let pending = local.replica().pending();
    let before = local.replica().model().clone();
    holder.run("move", &move_wall(second, 25)).unwrap();
    let error = local.run("cut_to_clipboard", &json!({"ids": [second]})).unwrap_err();
    assert!(error.contains("Other writer"), "{error}");
    assert_eq!(local.replica.session.clipboard, clipboard);
    assert_eq!(local.replica().pending(), pending);
    assert_eq!(local.replica().model(), &before);
    assert_eq!(local.folder().version(), 1);
}

#[test]
fn a_new_borrow_rejects_an_overlapping_commit_until_the_copy_is_current() {
    let (dir, [wall, _], _) = shared();
    let mut editor = BorrowingReplica::open_at(dir.path(), "First").unwrap();
    let mut late = BorrowingReplica::open_at(dir.path(), "Second").unwrap();
    editor.run("move", &move_wall(wall, 10)).unwrap();
    editor.sync().unwrap().unwrap().release.unwrap();
    let error = late.run("move", &move_wall(wall, 15)).unwrap_err();
    assert!(error.contains("First") && error.contains("version 2"), "{error}");
    assert!(late.replica().pending().is_empty());
    assert!(late.folder().leases().is_empty());
    assert_eq!(late.replica().model().wall(wall).unwrap().start.1, 1000.0);
    late.discard().unwrap();
    late.run("move", &move_wall(wall, 15)).unwrap();
    assert_eq!(late.replica().model().wall(wall).unwrap().start.1, 1025.0);
}

#[test]
fn undo_cannot_reinstate_an_edit_after_releasing_a_clean_grant_to_another_writer() {
    let (dir, [first, second], _) = shared();
    let mut local = BorrowingReplica::open_at(dir.path(), "Local").unwrap();
    let mut peer = BorrowingReplica::open_at(dir.path(), "Peer").unwrap();
    let grant = local.replica().model().guid(second);
    local.run("move", &move_wall(first, 15)).unwrap();
    local.run("move", &move_wall(second, 10)).unwrap();
    local.run("move", &move_wall(second, -10)).unwrap();
    assert!(local.release(&[]).is_err());
    local.release(&[grant]).unwrap();
    peer.run("move", &move_wall(second, 20)).unwrap();
    let before = local.replica().model().clone();
    let pending = local.replica().pending();
    assert!(local.undo_pending().unwrap_err().contains("Peer"));
    assert_eq!(local.replica().pending(), pending);
    assert_eq!(local.replica().model(), &before);
    peer.discard().unwrap();
    local.undo_pending().unwrap();
    assert_eq!(local.folder().leases()[&grant].writer, local.folder().writer());
    assert_eq!(local.replica().model().wall(second).unwrap().start.1, 7010.0);
}

#[test]
fn repeat_edits_stay_local_while_the_log_is_unavailable_but_new_grants_and_sync_must_wait() {
    use std::fs;
    let (dir, [first, second], _) = shared();
    let mut local = BorrowingReplica::open_at(dir.path(), "Local").unwrap();
    local.run("move", &move_wall(first, 10)).unwrap();
    let log = dir.path().join("log");
    let hidden = dir.path().join("offline");
    fs::rename(&log, &hidden).unwrap();
    fs::write(&log, []).unwrap();
    local.run("move", &move_wall(first, 20)).unwrap();
    let pending = local.replica().pending();
    assert!(local.run("move", &move_wall(second, 50)).is_err());
    assert!(local.sync().is_err());
    assert_eq!(local.replica().pending(), pending);
    fs::remove_file(&log).unwrap();
    fs::rename(&hidden, &log).unwrap();
    local.sync().unwrap().unwrap().release.unwrap();
    let head = local.folder().central().head();
    assert_eq!(head.wall(first).unwrap().start.1, 1030.0);
    assert_eq!(head.wall(second).unwrap().start.1, 7000.0);
}

#[test]
fn sync_refuses_to_delete_a_door_added_after_the_local_wall_was_deleted() {
    let (dir, [_, wall], _) = shared();
    let mut editor = BorrowingReplica::open_at(dir.path(), "Wall editor").unwrap();
    let mut peer = BorrowingReplica::open_at(dir.path(), "Door editor").unwrap();
    editor.run("delete", &json!({"ids": [wall]})).unwrap();
    let pending = editor.replica().pending();
    peer.run("door", &json!({"wall": wall, "offset": 3000})).unwrap();
    let added = peer.sync().unwrap().unwrap();
    added.release.unwrap();
    let id = added.accepted.results[0]["id"].as_u64().unwrap();
    let guid = peer.replica().model().guid(id);
    // The overlapping commit is reported before the final ownership check.
    let rejected = editor.sync().unwrap().unwrap_err();
    let Rejected::Conflict { guids, with, .. } = &rejected else { panic!("{rejected:?}") };
    assert!(guids.contains(&guid), "{rejected:?}");
    assert_eq!(with, &[(added.accepted.version, "Door editor".to_owned())]);
    assert_eq!(editor.replica().pending(), pending);
    assert!(editor.folder().central().head().elements.contains_key(guid));
    assert_eq!(editor.folder().leases().len(), 1);
    editor.discard().unwrap();
    assert!(editor.replica().model().elements.contains_key(guid));
}

#[test]
fn lost_ownership_requires_reborrowing_before_sync() {
    let (dir, [wall, _], _) = shared();
    let mut editor = BorrowingReplica::open_at(dir.path(), "Editor").unwrap();
    let guid = editor.replica().model().guid(wall);
    editor.run("move", &move_wall(wall, 10)).unwrap();
    let pending = editor.replica().pending();
    // Simulate the state after observing a break. The fake share covers the break itself.
    editor.folder.release("Editor", &[guid]).unwrap();
    assert!(matches!(editor.sync().unwrap(), Err(Rejected::Held { .. })));
    assert_eq!(editor.replica().pending(), pending);
    editor.reborrow().unwrap();
    assert_eq!(editor.folder().leases()[&guid].writer, editor.folder().writer());
    editor.sync().unwrap().unwrap().release.unwrap();
    assert_eq!(editor.replica().model().wall(wall).unwrap().start.1, 1010.0);
    assert!(editor.folder().leases().is_empty());
}

/// Two people draw past the edge of the same plan, on a sheet: its viewport, moved along for the drawing to stay still, is
/// neither's to borrow, before or after an undo.
#[test]
fn a_view_kept_still_on_its_sheet_is_not_borrowed() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::new();
    session.execute("wall", &json!({"points": [[0, 0], [6000, 0]]})).unwrap();
    session.execute("sheet", &json!({"number": "A1", "name": "Plan", "title_block": "none"})).unwrap();
    let view = session.execute("place", &json!({"sheet": "A1", "view": "Level 1", "scale": 100, "at": [200, 150]})).unwrap()["id"].clone();
    folder::Folder::create_at(dir.path(), (*session.model).clone()).unwrap();
    let mut ana = BorrowingReplica::open_at(dir.path(), "Ana").unwrap();
    let mut bo = BorrowingReplica::open_at(dir.path(), "Bo").unwrap();
    let before = ana.shared_model();
    let id = view.as_u64().unwrap();
    for y in [5000, 9000] {
        ana.run("wall", &json!({"points": [[0, y], [6000, y]]})).unwrap();
    }
    assert_ne!(ana.shared_model().elements.get(id), before.elements.get(id), "the plan's frame grew");
    assert!(ana.folder().leases().is_empty());
    ana.undo_lines(1).unwrap();
    ana.reborrow().unwrap();
    assert!(ana.folder().leases().is_empty());
    bo.run("move", &json!({"ids": [id], "by": [10, 0]})).unwrap();
    assert_eq!(bo.folder().leases().len(), 1, "moved by hand, it is Bo's");
    ana.run("wall", &json!({"points": [[0, 9000], [6000, 9000]]})).unwrap();
    let head = ana.folder().central().head().elements.get(id).cloned();
    ana.sync().unwrap().unwrap();
    assert_eq!(ana.shared_model().elements.get(id).cloned(), head, "the one Bo holds is left where it stands");
    bo.sync().unwrap().unwrap();
    assert_ne!(bo.shared_model().elements.get(id).cloned(), head);
}
