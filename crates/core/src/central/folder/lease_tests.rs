use super::*;
use crate::engine::Session;
use crate::ids::Guid;
use crate::model::Id;
use serde_json::json;
use std::time::{Duration, Instant};

fn lease_project() -> (tempfile::TempDir, Folder, [Id; 2]) {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::new();
    let walls = [0, 6000].map(|y| {
        let id = session.model.next_id;
        session.execute("wall", &json!({"points": [[0, y], [3000, y]]})).unwrap();
        id
    });
    let holder = Folder::create(LocalShare::new(dir.path()), "writer-a", (*session.model).clone()).unwrap();
    (dir, holder, walls)
}

fn move_wall(id: Id) -> Batch {
    Batch::Commands(vec![("move".into(), json!({"ids": [id], "by": [0, 10]}))])
}

fn assert_lease(folder: &Folder, guid: Guid, writer: &str, author: &str, version: u64) {
    let lease = &folder.leases()[&guid];
    assert_eq!(lease.writer, writer);
    assert_eq!(lease.author, author);
    assert_eq!(lease.version, version);
}

#[test]
fn central_folder_leases_belong_to_writers_with_the_same_author() {
    let (dir, mut first, [wall, other_wall]) = lease_project();
    let author = "same author";
    let original = first.central().head();
    let (guid, other_guid) = (original.guid(wall), original.guid(other_wall));
    assert_eq!(first.lease(author, &[guid]).unwrap(), 1);
    assert_eq!(first.central().head(), original);

    let mut second = Folder::open(LocalShare::new(dir.path()), "writer-b").unwrap();
    assert_lease(&second, guid, "writer-a", author, 1);
    assert!(second.release(author, &[guid]).is_err());
    assert!(matches!(second.submit(author, 1, move_wall(wall)).unwrap(), Err(Rejected::Held { .. })));
    assert_eq!(second.version(), 1);
    assert_eq!(second.lease(author, &[other_guid]).unwrap(), 2);
    assert_eq!(second.central().head(), original);

    let accepted = first.submit(author, 2, move_wall(wall)).unwrap().unwrap();
    assert_eq!(accepted.version, 3);
    assert!(accepted.touched.contains(&guid));
    let edited = first.central().head();
    assert_eq!(first.release(author, &[]).unwrap(), 4);
    assert!(!first.leases().contains_key(&guid));
    assert_lease(&first, other_guid, "writer-b", author, 2);

    assert_eq!(second.release(author, &[other_guid]).unwrap(), 5);
    let mut reopened = Folder::open(LocalShare::new(dir.path()), "reader").unwrap();
    assert!(reopened.leases().is_empty());
    assert_eq!(reopened.central().head(), edited);
    assert!(reopened.take_breaks().is_empty());
    let log = reopened.changes(0, None).unwrap();
    assert_eq!(
        log.iter().map(|entry| (entry.version, entry.kind)).collect::<Vec<_>>(),
        [(1, Kind::Lease), (2, Kind::Lease), (3, Kind::Commit), (4, Kind::Release), (5, Kind::Release)]
    );
    for entry in log.iter().filter(|entry| entry.kind != Kind::Commit) {
        assert!(entry.touched.is_empty() && entry.settings.is_empty());
    }
    let versions = |folder: &mut Folder, since, kind| {
        folder.changes(since, Some(kind)).unwrap().into_iter().map(|entry| entry.version).collect::<Vec<_>>()
    };
    assert_eq!(versions(&mut reopened, 1, Kind::Lease), [2]);
    assert_eq!(versions(&mut reopened, 0, Kind::Commit), [3]);
    assert_eq!(versions(&mut reopened, 0, Kind::Release), [4, 5]);
    assert!(versions(&mut reopened, 0, Kind::Break).is_empty());
}

#[test]
fn central_folder_breaks_a_frozen_lease_and_checks_the_old_writers_pending_edit() {
    let (dir, mut holder, [wall, _]) = lease_project();
    let guid = holder.central().head().guid(wall);
    let base = holder.lease("holder", &[guid]).unwrap();
    let pending = move_wall(wall);
    drop(holder.heartbeat.take());

    let mut replacement = Folder::open(LocalShare::new(dir.path()), "writer-b").unwrap();
    assert_lease(&replacement, guid, "writer-a", "holder", 1);
    let first_seen = Instant::now();
    let grace = Duration::from_secs(5 * 60);
    let just_before = first_seen + grace - Duration::from_millis(1);
    assert!(replacement.lease_at("replacement", &[guid], first_seen).is_err());
    assert!(replacement.lease_at("replacement", &[guid], just_before).is_err());
    assert_eq!(replacement.version(), 1);
    assert_lease(&replacement, guid, "writer-a", "holder", 1);

    assert_eq!(replacement.lease_at("replacement", &[guid], first_seen + grace).unwrap(), 3);
    assert_lease(&replacement, guid, "writer-b", "replacement", 3);
    let breaks = replacement.changes(base, Some(Kind::Break)).unwrap();
    assert_eq!(breaks.len(), 1);
    assert_eq!(breaks[0].version, 2);
    assert!(breaks[0].touched.is_empty() && breaks[0].settings.is_empty());
    assert_eq!(replacement.submit("replacement", 3, move_wall(wall)).unwrap().unwrap().version, 4);
    assert_eq!(replacement.release("replacement", &[guid]).unwrap(), 5);

    holder.refresh().unwrap();
    assert_eq!(holder.take_breaks(), [guid]);
    assert!(holder.take_breaks().is_empty());
    assert!(holder.leases().is_empty());
    let Err(Rejected::Conflict { with, guids, settings }) = holder.submit("holder", base, pending).unwrap() else {
        panic!("the pending edit must conflict after the lease was broken");
    };
    assert_eq!(with, [(4, "replacement".to_string())]);
    assert_eq!(guids, [guid].into_iter().collect());
    assert!(settings.is_empty());
    assert_eq!(holder.version(), 5);
    assert_eq!(holder.central().head(), replacement.central().head());
}

#[test]
fn central_folder_checkpoint_keeps_an_active_lease_and_replays_its_release() {
    let (dir, mut holder, [wall, other_wall]) = lease_project();
    let guid = holder.central().head().guid(wall);
    let grant = holder.lease("holder", &[guid]).unwrap();
    assert_eq!(grant, 1);
    for base in grant..EVERY {
        assert_eq!(holder.submit("holder", base, move_wall(other_wall)).unwrap().unwrap().version, base + 1);
    }
    assert!(dir.path().join(project(EVERY)).is_file());
    let mut following = Folder::open(LocalShare::new(dir.path()), "follower").unwrap();
    assert_eq!(following.version(), EVERY);
    assert_eq!(following.central().floor(), EVERY);
    assert_lease(&following, guid, "writer-a", "holder", grant);
    assert!(matches!(following.submit("follower", EVERY, move_wall(wall)).unwrap(), Err(Rejected::Held { .. })));

    assert_eq!(holder.release("holder", &[guid]).unwrap(), EVERY + 1);
    following.refresh().unwrap();
    assert!(following.leases().is_empty());
    let mut reopened = Folder::open(LocalShare::new(dir.path()), "reader").unwrap();
    assert_eq!(reopened.version(), EVERY + 1);
    assert_eq!(reopened.central().floor(), EVERY);
    assert!(reopened.leases().is_empty());
    assert_eq!(reopened.central().head(), following.central().head());
    let tail = reopened.changes(EVERY, None).unwrap();
    assert_eq!(tail.len(), 1);
    assert_eq!((tail[0].version, tail[0].kind), (EVERY + 1, Kind::Release));
    assert!(tail[0].touched.is_empty() && tail[0].settings.is_empty());
}
