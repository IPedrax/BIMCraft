//! Exercise the public client and actual filesystem through independent handles.

use super::*;
use crate::engine::Session;
use crate::model::Id;
use serde_json::{Value, json};
use std::fs;

fn example() -> (tempfile::TempDir, Folder, Id) {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::new();
    let id = session.model.next_id;
    session.execute("wall", &json!({"points":[[0,0],[3000,0]]})).unwrap();
    let client = Folder::create_at(dir.path(), (*session.model).clone()).unwrap();
    (dir, client, id)
}

fn step(id: Id) -> Batch {
    Batch::Commands(vec![("move".into(), json!({"ids":[id],"by":[0,1]}))])
}

fn tamper(root: &Path, file: &str, modify: impl FnOnce(&mut Value)) {
    let path = root.join(file);
    let mut data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    modify(&mut data);
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
}

#[test]
fn central_folder_reopens_the_snapshot_and_replays_later_changes() {
    let (dir, mut client, id) = example();
    let mut following = Folder::open_at(dir.path()).unwrap();
    for version in 1..=EVERY + 1 {
        let reply = client.submit("writer", version - 1, step(id)).unwrap().unwrap();
        assert_eq!(reply.version, version);
    }
    assert!(dir.path().join(project(EVERY)).is_file());
    let mut latest = Folder::open_at(dir.path()).unwrap();
    assert_eq!(latest.central().floor(), EVERY);
    following.refresh().unwrap();
    assert_eq!(latest.version(), EVERY + 1);
    assert_eq!(latest.central().head(), following.central().head());
    assert_eq!(latest.central().head(), client.central().head());
    // An edit based on the version before a checkpoint has the same conflict
    // information whether we opened at that checkpoint or followed the log.
    let before = EVERY - 1;
    let clash = latest.submit("late", before, step(id)).unwrap();
    assert!(matches!(clash, Err(Rejected::Conflict { .. })));
    assert_eq!(clash, following.submit("late", before, step(id)).unwrap());
    fs::remove_file(dir.path().join("HEAD")).unwrap();
    let from_zero = Folder::open_at(dir.path()).unwrap();
    assert_eq!(from_zero.central().floor(), 0);
    assert_eq!(from_zero.central().head(), client.central().head());
}

#[test]
fn central_folder_borrow_and_release_do_not_invalidate_a_review() {
    let (_dir, mut writer, wall) = example();
    let revision = writer.submit("Ana", 0, Batch::Script(r#"revision {"description":"Permit set"}"#.into())).unwrap().unwrap();
    let guid = writer.central().head().guid(wall);
    let g = writer.central().head().open_revision().unwrap();
    writer.lease("Bo", &[guid]).unwrap();
    writer.release("Bo", &[guid]).unwrap();
    assert_eq!(writer.version(), revision.version + 2);
    let issue = Batch::Commands(vec![("revision".into(), json!({"id": g, "issued": true}))]);
    let issued = writer.submit("Ana", revision.version, issue).unwrap().unwrap();
    assert_eq!(writer.issue_history(issued.version).unwrap()[0].revision, g);
}

#[test]
fn central_folder_keeps_each_issue_and_its_model_after_checkpoint_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut session = Session::new();
    let wall = session.model.next_id;
    session.execute("wall", &json!({"points":[[0,0],[3000,0]]})).unwrap();
    session.execute("revision", &json!({"description": "Imported issue", "issued": true})).unwrap();
    session.execute("revision", &json!({"description": "First issue"})).unwrap();
    let revision = session.model.revisions[1].clone();
    let mut writer = Folder::create_at(root, (*session.model).clone()).unwrap();

    let mut linked = Session::new();
    linked.execute("wall", &json!({"points":[[0,0],[2400,0]]})).unwrap();
    let link = "links/frame.bimc";
    fs::write(root.join(link), snapshot::encode(&linked.model).unwrap()).unwrap();
    writer.submit("coordinator", 0, Batch::Commands(vec![("link".into(), json!({"path": link}))])).unwrap().unwrap();
    fs::remove_file(root.join(link)).unwrap();
    assert!(writer.issue_history(1).unwrap().is_empty());

    let edit_revision = |params| Batch::Commands(vec![("revision".into(), params)]);
    writer.submit("first reviewer", 1, edit_revision(json!({"id": revision.id, "issued": true}))).unwrap().unwrap();
    let first_model = writer.central().head();
    let first = IssueRecord {
        version: 2,
        revision: revision.guid,
        author: "first reviewer".into(),
        description: "First issue".into(),
        system: revision.system,
        number: "2".into(),
    };
    assert_eq!(writer.issue_history(2).unwrap().as_slice(), std::slice::from_ref(&first));

    writer
        .submit("editor", 2, edit_revision(json!({"id": revision.id, "issued": false, "description": "Second issue", "number": "R2"})))
        .unwrap()
        .unwrap();
    let draft = writer.central().head();
    writer.submit("second reviewer", 3, edit_revision(json!({"id": revision.id, "issued": true}))).unwrap().unwrap();
    let second_model = writer.central().head();
    let second = IssueRecord {
        version: 4,
        author: "second reviewer".into(),
        description: "Second issue".into(),
        number: "R2".into(),
        ..first.clone()
    };
    assert_eq!(writer.issue_history(3).unwrap().as_slice(), std::slice::from_ref(&first));
    assert_eq!(writer.issue_history(4).unwrap(), [first.clone(), second.clone()]);

    writer.central.limits.retain = 1;
    for version in 5..=EVERY + 1 {
        writer.submit("editor", version - 1, step(wall)).unwrap().unwrap();
    }
    assert!(writer.central().model_at(2).is_none());
    assert_eq!(writer.model_at_version(2).unwrap(), first_model);
    let reopened = Folder::open_at(root).unwrap();
    assert_eq!(reopened.central().floor(), EVERY);
    assert_eq!(reopened.issue_history(EVERY + 1).unwrap(), [first, second]);
    assert_eq!(reopened.model_at_version(0).unwrap(), session.model);
    assert_eq!(reopened.model_at_version(2).unwrap(), first_model);
    assert_eq!(reopened.model_at_version(3).unwrap(), draft);
    assert_eq!(reopened.model_at_version(4).unwrap(), second_model);
    assert_eq!(reopened.model_at_version(2).unwrap().loaded[link], linked.model);
    assert!(reopened.model_at_version(EVERY + 2).is_err());
    assert!(reopened.issue_history(EVERY + 2).is_err());

    tamper(root, &log(2), |e| e["change"]["author"] = json!("edited"));
    let reopened = Folder::open_at(root).unwrap();
    assert!(reopened.issue_history(2).unwrap_err().contains("broken hash chain"));
    assert!(reopened.model_at_version(2).err().unwrap().contains("broken hash chain"));
}

#[test]
fn central_folder_checks_each_build_gate_before_preparing_a_writer() {
    let (dir, mut client, id) = example();
    let root = dir.path();
    let current = fs::read(root.join("HEAD")).unwrap();
    let marker = root.join("tmp/reader-unfinished");
    fs::write(&marker, b"keep until a successful join").unwrap();
    let refused = |field: &str| {
        assert!(Folder::open(LocalShare::new(root), "reader").is_err(), "accepted invalid {field}");
        assert!(marker.is_file());
    };
    for (field, value) in [("format", json!(FORMAT + 1)), ("folder_format", json!(2)), ("min_app", json!("different"))] {
        tamper(root, "HEAD", |h| h[field] = value);
        refused(field);
        fs::write(root.join("HEAD"), &current).unwrap();
    }
    client.submit("first", 0, step(id)).unwrap().unwrap();
    fs::write(root.join("HEAD"), &current).unwrap();
    let original = fs::read(root.join(log(1))).unwrap();
    for (field, value) in [
        ("format", json!(FORMAT + 1)),
        ("build", json!("another")),
        ("version", json!(2)),
        ("base", json!(1)),
        ("prev", json!("incorrect")),
        ("unexpected", json!(true)),
    ] {
        tamper(root, &log(1), |e| {
            if matches!(field, "version" | "base") {
                e["change"][field] = value;
            } else {
                e[field] = value;
            }
        });
        refused(field);
        fs::write(root.join(log(1)), &original).unwrap();
    }
    fs::remove_file(root.join("HEAD")).unwrap();
    tamper(root, &record(0), |e| e["head"]["min_app"] = json!("another"));
    refused("initial checkpoint build");
}

#[test]
fn central_folder_detects_an_edited_predecessor_and_partial_json() {
    let (dir, mut client, id) = example();
    let root = dir.path();
    client.submit("first", 0, step(id)).unwrap().unwrap();
    client.submit("second", 1, step(id)).unwrap().unwrap();
    let original = fs::read(root.join(log(1))).unwrap();
    tamper(root, &log(1), |e| e["change"]["author"] = json!("changed"));
    assert!(Folder::open_at(root).err().unwrap().contains("version 2"));
    fs::write(root.join(log(1)), &original[..original.len() / 2]).unwrap();
    assert!(Folder::open_at(root).is_err());
    fs::remove_file(root.join(log(1))).unwrap();
    assert!(Folder::open_at(root).is_err());
}

#[test]
fn central_folder_skips_noops_and_names_the_author_of_a_bad_head() {
    let (dir, mut client, id) = example();
    let noop = client.submit("read", 0, Batch::Commands(Vec::new())).unwrap().unwrap();
    assert_eq!(noop.version, 0);
    assert!(!dir.path().join(log(1)).exists());
    client.submit("first", 0, step(id)).unwrap().unwrap();
    assert!(matches!(client.submit("other", 0, step(id)).unwrap(), Err(Rejected::Conflict { .. })));
    assert!(!dir.path().join(log(2)).exists());
    let mut reader = Folder::open_at(dir.path()).unwrap();
    assert_ne!(client.writer(), reader.writer());
    assert_eq!(reader.version(), 1);
    // Fail both the commit check and the check of the prior head. Passing an
    // invalid model to execute would trip its independent test oracle first.
    reader.central.check = |_| Err("invalid settings".into());
    let Err(Rejected::Invalid { error, .. }) = reader.submit("second", 1, step(id)).unwrap() else { panic!("expected rejection") };
    assert!(error.contains("version 1 by first"), "{error}");
    assert!(!dir.path().join(log(2)).exists());
}

#[test]
fn central_folder_can_finish_an_interrupted_creation_only_for_the_same_project() {
    let (dir, client, _) = example();
    let root = dir.path();
    let original = fs::read(root.join(project(0))).unwrap();
    fs::remove_file(root.join(record(0))).unwrap();
    fs::remove_file(root.join("HEAD")).unwrap();
    assert!(Folder::open_at(root).is_err());
    assert!(Folder::create_at(root, (*Session::new().model).clone()).is_err());
    assert!(!root.join(record(0)).exists());
    let recovered = Folder::create_at(root, (*client.central().head()).clone()).unwrap();
    assert_eq!(fs::read(root.join(project(0))).unwrap(), original);
    assert_eq!(recovered.central().head(), client.central().head());
    assert_eq!(Folder::open_at(root).unwrap().central().head(), client.central().head());
}

#[test]
fn central_folder_never_fills_a_gap_in_the_advertised_log() {
    let (dir, mut writer, id) = example();
    let mut follower = Folder::open_at(dir.path()).unwrap();
    writer.submit("first", 0, step(id)).unwrap().unwrap();
    fs::remove_file(dir.path().join(log(1))).unwrap();
    assert!(follower.submit("other", 0, step(id)).is_err());
    assert!(!dir.path().join(log(1)).exists());
    assert_eq!(follower.version(), 0);
}

#[test]
fn central_folder_reports_a_staging_failure_before_publication() {
    let (dir, mut writer, id) = example();
    let tmp = dir.path().join("tmp");
    let keep = dir.path().join("kept");
    fs::rename(&tmp, &keep).unwrap();
    fs::write(&tmp, b"blocked").unwrap();
    assert!(matches!(writer.submit("writer", 0, step(id)), Err(SubmitError::Failed(_))));
    assert!(writer.pending.is_none());
    assert!(!dir.path().join(log(1)).exists());
    fs::remove_file(&tmp).unwrap();
    fs::rename(keep, tmp).unwrap();
    assert_eq!(writer.submit("writer", 0, step(id)).unwrap().unwrap().version, 1);
}

#[test]
fn central_folder_recognizes_newer_head_with_unknown_fields() {
    let (dir, _client, _) = example();
    tamper(dir.path(), "HEAD", |h| {
        h["folder_format"] = json!(FOLDER_FORMAT + 1);
        h["new_field"] = json!(true);
    });
    let why = Folder::open_at(dir.path()).err().unwrap();
    assert!(why.contains("saved by a newer BIMCraft"), "{why}");
}

#[test]
fn central_folder_declines_history_beyond_the_recovery_window_before_reading() {
    let (_dir, mut client, id) = example();
    client.central.version = RECOVERY_ENTRIES + 1;
    client.central.floor = client.central.version;
    let reply = client.submit("late", 0, step(id)).unwrap();
    assert!(matches!(reply, Err(Rejected::Stale { base: 0, floor }) if floor == RECOVERY_ENTRIES + 1));
}
